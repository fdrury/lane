//! `lane run <file.lane> --target wasi-wasm32|<block> [-- arguments]`
//! (LN-2031): build the module, then run it under a WASI engine, with
//! the program's folder as the module's folder and the target's stack
//! (LN-2034), as `lane run` runs the program on the VM.
//!
//! The engine is the first of: `LANE_WASM_RUNNER` (a command, the
//! module's path and its arguments after it), the `wasmtime` command,
//! and Python with wasmtime's bindings running the runner the tests use
//! (`tools/wasm/run_wasi.py`, carried in `lane` itself). Lane has no
//! engine of its own: the compiler has no dependencies (R52), and an
//! engine is what the module is built to run on.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// The runner the tests use, carried so `lane run` needs no checkout.
const RUN_WASI: &str = include_str!("../../../../tools/wasm/run_wasi.py");

/// Whether `cmd --version` (or `-c "import wasmtime"`) runs.
fn answers(cmd: &[&str]) -> bool {
    Command::new(cmd[0])
        .args(&cmd[1..])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// The command that runs `module` with `arguments`, in `folder`, with
/// `stack` bytes of call stack; or why there is none.
fn engine(
    module: &Path,
    folder: &Path,
    stack: u64,
    scratch: &Path,
    arguments: &[String],
) -> Result<Command, String> {
    if let Ok(runner) = std::env::var("LANE_WASM_RUNNER") {
        let words: Vec<&str> = runner.split_whitespace().collect();
        if let Some((first, rest)) = words.split_first() {
            let mut c = Command::new(first);
            c.args(rest).arg(module).args(arguments).current_dir(folder);
            return Ok(c);
        }
    }
    if answers(&["wasmtime", "--version"]) {
        let mut c = Command::new("wasmtime");
        c.arg("run")
            .arg("-W")
            .arg(format!("max-wasm-stack={stack}"))
            .arg("--dir")
            .arg(format!("{}::.", folder.display()))
            .arg(module)
            .args(arguments);
        return Ok(c);
    }
    let pythons: &[&[&str]] = &[&["py", "-3"], &["python3"], &["python"]];
    for p in pythons {
        let mut probe = p.to_vec();
        probe.extend(["-c", "import wasmtime"]);
        if answers(&probe) {
            let script = scratch.join("run_wasi.py");
            std::fs::write(&script, RUN_WASI)
                .map_err(|e| format!("cannot write {}: {e}", script.display()))?;
            let mut c = Command::new(p[0]);
            c.args(&p[1..])
                .arg(&script)
                .arg("--dir")
                .arg(folder)
                .arg("--stack")
                .arg(stack.to_string())
                .arg(module)
                .args(arguments);
            return Ok(c);
        }
    }
    Err("no WebAssembly engine was found: install wasmtime (https://wasmtime.dev), or its Python bindings (`py -3 -m pip install --user wasmtime`), or name one with LANE_WASM_RUNNER".to_string())
}

/// Build `file` for the WebAssembly target `target` and run it.
pub fn run_command(
    file: &str,
    entry: Option<&str>,
    target: &str,
    arguments: &[String],
) -> ExitCode {
    let source = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    let path = Path::new(file);
    let options = crate::project::Options {
        target: Some(target.to_string()),
        proven: false,
    };
    let loaded = match crate::project::load_with(path, &source, &options) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(e.exit_code());
        }
    };
    crate::native::report(&loaded.sources, &loaded.diags, false);
    if loaded
        .diags
        .iter()
        .any(|d| d.severity == crate::diag::Severity::Error)
    {
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    if loaded.has_tasks && entry.is_none() {
        let d = super::gen::unsupported(
            crate::span::Span::default(),
            "a program with tasks: Lane's kernel, which runs them, isn't built (LN-511)",
        );
        crate::native::report(&loaded.sources, &[d], false);
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    let Some(entry) = loaded.entry(entry) else {
        eprintln!("{}", crate::no_main_of(&loaded, "lane run"));
        return ExitCode::from(crate::diag::exit::USAGE);
    };
    let built = match super::build_full(&loaded.program, &entry, loaded.sources.file_table())
        .and_then(|b| super::fits(&b, &loaded.target).map(|()| b))
    {
        Ok(b) => b,
        Err(d) => {
            crate::native::report(&loaded.sources, &[d], false);
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    };
    let scratch = std::env::temp_dir().join(format!("lane-run-wasm-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&scratch);
    let module = scratch.join("program.wasm");
    if let Err(e) = std::fs::write(&module, &built.bytes) {
        eprintln!("error: cannot write {}: {e}", module.display());
        return ExitCode::from(crate::diag::exit::CANT_CREATE);
    }
    let folder: PathBuf = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let stack = loaded.target.stack_kibibytes.saturating_mul(1024);
    let status = engine(&module, &folder, stack, &scratch, arguments).and_then(|mut c| {
        c.status()
            .map_err(|e| format!("cannot start the WebAssembly engine: {e}"))
    });
    let _ = std::fs::remove_dir_all(&scratch);
    match status {
        Ok(s) => {
            let code = s.code().unwrap_or(1);
            ExitCode::from(u8::try_from(code).unwrap_or(1))
        }
        Err(message) => {
            eprintln!("{message}");
            // EX_UNAVAILABLE: a service the command needs isn't there.
            ExitCode::from(69)
        }
    }
}
