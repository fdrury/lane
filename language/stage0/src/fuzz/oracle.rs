//! The oracle: a program checks cleanly, then runs on the VM, on the VM
//! with `--audit-checks`, natively on Windows, natively on Linux (in
//! WSL, when it is installed), and as WebAssembly under wasmtime (when
//! its Python bindings are installed, `../wasm/tests.rs`). Standard output, the rendered error, and
//! the exit status must agree, and the audit must never report a
//! soundness failure (L1090).
//!
//! Everything goes through the compiler's entry points: `front_end_formats`
//! (check and lower, with the bakery's one format, `exact`), `run_process` (the VM, as `lane run`),
//! `ranges::set_audit_here` (`--audit-checks` for this thread),
//! `codegen::build_files_for` (`lane build`), and `wasm::build` (`lane
//! build --target wasi-wasm32`).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::diag::{Diagnostic, Severity};
use crate::native::target::Target;
use crate::Recipe;

/// The file name both engines show in an error report.
pub const FILE: &str = "program.lane";
pub const RECIPE_FILE: &str = "types.recipe";
/// The bakery every program has: one format, `exact` (no keys), which
/// shows a float's every digit, since a float in a hole names a format
/// (LN-960).
pub const BAKERY_FILE: &str = "lane.bakery";
pub const BAKERY: &str = "format exact {}
";

pub fn formats() -> Vec<crate::bakery::Format> {
    crate::bakery::parse(BAKERY).0.formats
}

/// What a run showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub stdout: String,
    pub stderr: String,
    pub exit: i32,
}

impl Ran {
    /// The error code of a failed run, if any.
    pub fn code(&self) -> Option<String> {
        let s = self.stderr.split_once('[')?.1;
        Some(s.split_once(']')?.0.to_string())
    }
}

/// Which engines to run besides the VM.
#[derive(Clone, Copy, Debug)]
pub struct Engines {
    pub audit: bool,
    pub windows: bool,
    pub linux: bool,
    /// WebAssembly under wasmtime, in a batch (`run_wasm_batch`).
    pub wasm: bool,
}

impl Engines {
    pub const ALL: Engines = Engines {
        audit: true,
        windows: true,
        linux: true,
        wasm: true,
    };
}

/// One disagreement, or a failure of the compiler itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    /// `audit`, `soundness`, `windows`, `linux`, `build`, `wasm`,
    /// `wasm-build`, or `panic-<phase>`.
    pub engine: String,
    pub detail: String,
}

/// The result of one program on every engine.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Check errors, rendered: the program never ran.
    pub rejected: Vec<(String, String)>,
    /// Errors as diagnostics (for `repair`).
    pub errors: Vec<Diagnostic>,
    pub vm: Option<Ran>,
    pub audit: Option<Ran>,
    pub windows: Option<Ran>,
    /// The native build's own error, when it stopped.
    pub build_error: Option<(String, String)>,
    /// The Linux executable, to run in a batch (`run_linux_batch`).
    pub linux_exe: Option<Vec<u8>>,
    pub linux: Option<Ran>,
    pub mismatches: Vec<Mismatch>,
    /// Why native code didn't build it (L0701), if so.
    pub unsupported: Option<String>,
    /// The WebAssembly module, to run in a batch (`run_wasm_batch`).
    pub wasm_module: Option<Vec<u8>>,
    pub wasm: Option<Ran>,
    /// Why the WebAssembly back end didn't build it (L1320), if so.
    pub wasm_refused: Option<String>,
}

pub fn recipes(recipe: &str) -> Vec<Recipe> {
    vec![Recipe {
        file: RECIPE_FILE.into(),
        source: recipe.into(),
    }]
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "a panic".to_string()
    }
}

/// Check `src` with `recipe`, and run it on the VM (and with the audit,
/// natively on Windows, and built for Linux, as `engines` says).
pub fn evaluate(src: &str, recipe: &str, engines: Engines) -> Outcome {
    let rs = recipes(recipe);
    let render = |d: &Diagnostic| crate::render(d, FILE, src, &rs);
    let mut o = Outcome::default();
    crate::ranges::set_audit_here(false);
    // The conditions are random: some are constant (L0728), and the
    // engines are still to agree on them.
    crate::ranges::allow_constant_conditions_here(true);
    let front = catch_unwind(AssertUnwindSafe(|| {
        crate::front_end_formats(src, &rs, &formats())
    }));
    let (program, diags) = match front {
        Ok(x) => x,
        Err(p) => {
            o.mismatches.push(Mismatch {
                engine: "panic-check".into(),
                detail: panic_text(p),
            });
            return o;
        }
    };
    let errors: Vec<Diagnostic> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .cloned()
        .collect();
    if !errors.is_empty() {
        o.rejected = errors
            .iter()
            .map(|d| (d.code.to_string(), render(d)))
            .collect();
        o.errors = errors;
        return o;
    }
    let vm = match run_vm(program.clone(), diags.clone(), &render) {
        Ok(r) => r,
        Err(p) => {
            o.mismatches.push(Mismatch {
                engine: "panic-vm".into(),
                detail: p,
            });
            return o;
        }
    };
    if engines.audit {
        crate::ranges::set_audit_here(true);
        let audited = catch_unwind(AssertUnwindSafe(|| {
            crate::front_end_formats(src, &rs, &formats())
        }));
        let r = match audited {
            Ok((p, d)) => run_vm(p, d, &render),
            Err(p) => Err(panic_text(p)),
        };
        crate::ranges::set_audit_here(false);
        match r {
            Ok(a) => {
                if a.stderr.contains("[L1090]") {
                    o.mismatches.push(Mismatch {
                        engine: "soundness".into(),
                        detail: a.stderr.clone(),
                    });
                } else if a != vm {
                    o.mismatches.push(Mismatch {
                        engine: "audit".into(),
                        detail: diff("VM", &vm, "audit", &a),
                    });
                }
                o.audit = Some(a);
            }
            Err(p) => o.mismatches.push(Mismatch {
                engine: "panic-audit".into(),
                detail: p,
            }),
        }
    }
    let files = vec![(FILE.to_string(), src.to_string())];
    let build = |target: Target| {
        catch_unwind(AssertUnwindSafe(|| {
            crate::native::codegen::build_files_for(&program, "main", files.clone(), target)
        }))
    };
    if engines.windows {
        match build(Target::WindowsX64) {
            Err(p) => o.mismatches.push(Mismatch {
                engine: "panic-build".into(),
                detail: panic_text(p),
            }),
            Ok(Err(d)) if d.code == "L0701" => o.unsupported = Some(d.message.clone()),
            Ok(Err(d)) => {
                // A build may stop only with the run-time type error the VM
                // stops with every time (R100).
                if !(vm.exit != 0 && vm.stderr.contains(&format!("[{}]", d.code))) {
                    o.mismatches.push(Mismatch {
                        engine: "build".into(),
                        detail: format!("the native build stopped:\n{}\nVM: {vm:?}", render(&d)),
                    });
                }
                o.build_error = Some((d.code.to_string(), render(&d)));
            }
            Ok(Ok(out)) => {
                let w = run_windows(&out.exe);
                if w != vm {
                    o.mismatches.push(Mismatch {
                        engine: "windows".into(),
                        detail: diff("VM", &vm, "Windows", &w),
                    });
                }
                o.windows = Some(w);
            }
        }
    }
    if engines.linux && o.unsupported.is_none() && o.build_error.is_none() && wsl() {
        match build(Target::LinuxX64) {
            Ok(Ok(out)) => o.linux_exe = Some(out.exe),
            Ok(Err(d)) if d.code == "L0701" => o.unsupported = Some(d.message.clone()),
            Ok(Err(d)) => o.mismatches.push(Mismatch {
                engine: "build".into(),
                detail: format!("the Linux build stopped:\n{}", render(&d)),
            }),
            Err(p) => o.mismatches.push(Mismatch {
                engine: "panic-build".into(),
                detail: panic_text(p),
            }),
        }
    }
    if engines.wasm {
        let built = catch_unwind(AssertUnwindSafe(|| {
            crate::wasm::build(&program, "main", files.clone())
        }));
        match built {
            Err(p) => o.mismatches.push(Mismatch {
                engine: "panic-wasm".into(),
                detail: panic_text(p),
            }),
            Ok(Err(d)) if d.code == "L1320" => o.wasm_refused = Some(d.message.clone()),
            Ok(Err(d)) => {
                if !(vm.exit != 0 && vm.stderr.contains(&format!("[{}]", d.code))) {
                    o.mismatches.push(Mismatch {
                        engine: "wasm-build".into(),
                        detail: format!(
                            "the WebAssembly build stopped:\n{}\nVM: {vm:?}",
                            render(&d)
                        ),
                    });
                }
            }
            Ok(Ok(module)) => o.wasm_module = Some(module),
        }
    }
    o.vm = Some(vm);
    o
}

/// After a WebAssembly batch: compare the module's run with the VM's.
pub fn compare_wasm(o: &mut Outcome) {
    if let (Some(vm), Some(w)) = (&o.vm, &o.wasm) {
        if w != vm {
            o.mismatches.push(Mismatch {
                engine: "wasm".into(),
                detail: diff("VM", vm, "WebAssembly", w),
            });
        }
    }
}

/// Run WebAssembly modules in one wasmtime process (starting it takes
/// a moment, as WSL does): each gives its run, or `None` when wasmtime's
/// Python bindings aren't installed.
pub fn run_wasm_batch(modules: Vec<Vec<u8>>) -> Option<Vec<Ran>> {
    if modules.is_empty() {
        return Some(Vec::new());
    }
    let jobs: Vec<crate::wasm::tests::Job> = modules
        .into_iter()
        .map(|module| crate::wasm::tests::Job {
            name: "program".into(),
            module,
            files: Vec::new(),
            args: Vec::new(),
        })
        .collect();
    let runs = crate::wasm::tests::run_batch(&jobs)?;
    Some(
        runs.into_iter()
            .map(|r| Ran {
                stdout: r.stdout,
                stderr: r.stderr,
                exit: r.exit,
            })
            .collect(),
    )
}

/// After a Linux batch: compare the Linux run with the VM's.
pub fn compare_linux(o: &mut Outcome) {
    if let (Some(vm), Some(l)) = (&o.vm, &o.linux) {
        if l != vm {
            o.mismatches.push(Mismatch {
                engine: "linux".into(),
                detail: diff("VM", vm, "Linux", l),
            });
        }
    }
}

fn run_vm(
    program: crate::ast::Program,
    diags: Vec<Diagnostic>,
    render: &dyn Fn(&Diagnostic) -> String,
) -> Result<Ran, String> {
    let mut out = Vec::new();
    let r = catch_unwind(AssertUnwindSafe(|| {
        let process = crate::process::Process::real(Vec::new());
        crate::run_process(
            program,
            diags,
            "main",
            PathBuf::from("."),
            &mut out,
            process,
        )
    }))
    .map_err(panic_text)?;
    let stdout = String::from_utf8_lossy(&out).into_owned();
    Ok(match r {
        Ok((_, status)) => Ran {
            stdout,
            stderr: String::new(),
            exit: i32::from(status),
        },
        Err(errors) => Ran {
            stdout,
            stderr: errors.iter().map(render).collect(),
            exit: i32::from(crate::diag::exit::of_failure(&errors)),
        },
    })
}

/// Two runs, side by side where they differ.
fn diff(a: &str, x: &Ran, b: &str, y: &Ran) -> String {
    let mut s = String::new();
    if x.exit != y.exit {
        s += &format!("exit: {a} {}, {b} {}\n", x.exit, y.exit);
    }
    if x.stderr != y.stderr {
        s += &format!("stderr ({a}):\n{}\nstderr ({b}):\n{}\n", x.stderr, y.stderr);
    }
    if x.stdout != y.stdout {
        let at = x
            .stdout
            .bytes()
            .zip(y.stdout.bytes())
            .position(|(p, q)| p != q)
            .unwrap_or(x.stdout.len().min(y.stdout.len()));
        let from = at.saturating_sub(80);
        let cut = |t: &str| {
            t.get(from..(at + 80).min(t.len()))
                .unwrap_or("")
                .to_string()
        };
        s += &format!(
            "stdout differs at byte {at} (lengths {} and {}):\n{a}: {:?}\n{b}: {:?}\n",
            x.stdout.len(),
            y.stdout.len(),
            cut(&x.stdout),
            cut(&y.stdout)
        );
    }
    s
}

fn scratch(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("lane-fuzz-{}-{tag}-{n}", std::process::id()))
}

/// How long a native program may run: every generated program does a
/// few thousand steps, so this is only a backstop against one that never
/// ends, far above any wait a loaded machine makes (LN-2303).
const TIMEOUT: Duration = Duration::from_secs(300);

fn run_with_timeout(cmd: &mut std::process::Command) -> Ran {
    use std::io::Read;
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("start a native program");
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = out.read_to_end(&mut v);
        v
    });
    let err_reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = err.read_to_end(&mut v);
        v
    });
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break Some(s);
        }
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let stdout = reader.join().unwrap();
    let stderr = err_reader.join().unwrap();
    Ran {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit: status.and_then(|s| s.code()).unwrap_or(-1),
    }
}

fn run_windows(exe: &[u8]) -> Ran {
    let dir = scratch("win");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!(
        "program.{}",
        Target::WindowsX64.extension().unwrap_or("exe")
    ));
    std::fs::write(&path, exe).unwrap();
    let r = run_with_timeout(std::process::Command::new(&path).current_dir(&dir));
    remove(&dir);
    r
}

/// Whether Linux executables can run here (`wsl.exe`), asked once.
pub fn wsl() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        if !cfg!(windows) {
            return false;
        }
        std::process::Command::new("wsl.exe")
            .args(["-e", "true"])
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

/// Run Linux executables in one WSL session (starting WSL takes about a
/// second, so programs are run in batches): each gives its run.
pub fn run_linux_batch(exes: &[&[u8]]) -> Vec<Ran> {
    if exes.is_empty() {
        return Vec::new();
    }
    let dir = scratch("linux");
    std::fs::create_dir_all(&dir).unwrap();
    let mut script = String::from("#!/bin/sh\n");
    for (k, exe) in exes.iter().enumerate() {
        std::fs::write(dir.join(format!("p{k}")), exe).unwrap();
        script += &format!(
            "chmod +x ./p{k}; timeout {} ./p{k} > p{k}.out 2> p{k}.err; echo $? > p{k}.code\n",
            TIMEOUT.as_secs()
        );
    }
    std::fs::write(dir.join("run.sh"), script).unwrap();
    let _ = std::process::Command::new("wsl.exe")
        .arg("--cd")
        .arg(&dir)
        .args(["-e", "sh", "./run.sh"])
        .output();
    let read =
        |p: &Path| String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).into_owned();
    let out = (0..exes.len())
        .map(|k| Ran {
            stdout: read(&dir.join(format!("p{k}.out"))),
            stderr: read(&dir.join(format!("p{k}.err"))),
            exit: read(&dir.join(format!("p{k}.code")))
                .trim()
                .parse()
                .unwrap_or(-1),
        })
        .collect();
    remove(&dir);
    out
}

/// Remove a scratch folder, waiting a moment for the system to let go of
/// its files.
fn remove(dir: &Path) {
    for _ in 0..50 {
        if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `evaluate`, then the Linux run, for one program (the reducer's).
pub fn evaluate_fully(src: &str, recipe: &str, engines: Engines) -> Outcome {
    let mut o = evaluate(src, recipe, engines);
    if let Some(exe) = o.linux_exe.take() {
        o.linux = run_linux_batch(&[&exe]).pop();
        compare_linux(&mut o);
    }
    if let Some(module) = o.wasm_module.take() {
        o.wasm = run_wasm_batch(vec![module]).and_then(|mut r| r.pop());
        compare_wasm(&mut o);
    }
    o
}
