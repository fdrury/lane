//! Differential tests of the WebAssembly back end: each program runs on
//! the VM, as `lane run` does, and as a WebAssembly module under
//! wasmtime's WASI (`tools/wasm/run_wasi.py`, through wasmtime's Python
//! bindings). Standard output, the error report on standard error (as
//! `lane run` renders it), and the exit status must all match. A program
//! the back end doesn't compile yet is refused with L1320 and counted,
//! never run; any other build error must be the VM's own.
//!
//! wasmtime validates every module as it compiles it, so each module
//! built here is also checked to be valid WebAssembly. Without wasmtime
//! (or Python) the modules are still built, and the runs are skipped with
//! a note saying so.
//!
//! The corpus: the shared stage 0 test programs (`crate::tests`), this
//! file's own programs (each feature and each run-time stop), the
//! showcase and example projects, and a slice of the random-program
//! generator's seeds (`LANE_WASM_FUZZ_SEEDS`, 300 by default). With
//! `LANE_WASM_DIFF=1`, every program the native differential tests run
//! (`same_with` in `differential.rs`) is also run as WebAssembly.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

use crate::diag::{Diagnostic, Severity};

/// What a run showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ran {
    pub stdout: String,
    pub stderr: String,
    pub exit: i32,
}

/// The Python with wasmtime's bindings, as a command and its first
/// arguments: `LANE_WASM_PYTHON` if set, else the first of `py -3.14`,
/// `py -3`, `python3`, `python` that can import wasmtime. Asked once;
/// when none can, say so once.
fn python() -> Option<&'static Vec<String>> {
    static FOUND: OnceLock<Option<Vec<String>>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let mut candidates: Vec<Vec<String>> = Vec::new();
            if let Ok(p) = std::env::var("LANE_WASM_PYTHON") {
                candidates.push(p.split_whitespace().map(String::from).collect());
            }
            for c in [
                &["py", "-3.14"][..],
                &["py", "-3"],
                &["python3"],
                &["python"],
            ] {
                candidates.push(c.iter().map(|s| s.to_string()).collect());
            }
            let found = candidates.into_iter().find(|c| {
                std::process::Command::new(&c[0])
                    .args(&c[1..])
                    .args(["-c", "import wasmtime"])
                    .output()
                    .is_ok_and(|o| o.status.success())
            });
            if found.is_none() {
                eprintln!("note: wasmtime's Python bindings are not available (py -3 -m pip install --user wasmtime), so the WebAssembly modules are built and not run");
            }
            found
        })
        .as_ref()
}

fn script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/wasm/run_wasi.py")
}

/// A fresh folder under the system's temporary folder, removed when
/// dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let k = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("lane-wasm-{}-{k}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A module to run: its bytes, the files beside it, its arguments.
pub(crate) struct Job {
    pub name: String,
    pub module: Vec<u8>,
    pub files: Vec<(String, Vec<u8>)>,
    pub args: Vec<String>,
}

/// Run the modules in one wasmtime process: what each showed, or `None`
/// when wasmtime isn't available.
pub(crate) fn run_batch(jobs: &[Job]) -> Option<Vec<Ran>> {
    let python = python()?;
    let root = Dir::new("batch");
    let mut list = String::new();
    let mut paths = Vec::new();
    for (k, job) in jobs.iter().enumerate() {
        let dir = root.0.join(format!("{k}"));
        std::fs::create_dir_all(&dir).unwrap();
        for (f, bytes) in &job.files {
            std::fs::write(dir.join(f), bytes).unwrap();
        }
        let path = dir.join(format!("{}.wasm", job.name));
        std::fs::write(&path, &job.module).unwrap();
        list.push_str(&path.display().to_string());
        for a in &job.args {
            list.push('\t');
            list.push_str(a);
        }
        list.push('\n');
        paths.push(path);
    }
    let jobs_file = root.0.join("jobs.txt");
    std::fs::write(&jobs_file, list).unwrap();
    let out = std::process::Command::new(&python[0])
        .args(&python[1..])
        .arg(script())
        .arg("--batch")
        .arg(&jobs_file)
        .output()
        .expect("run the WebAssembly runner");
    assert!(
        out.status.success(),
        "the runner failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let read = |p: &Path, ext: &str| {
        let mut name = p.as_os_str().to_owned();
        name.push(ext);
        std::fs::read(PathBuf::from(name)).unwrap_or_default()
    };
    Some(
        paths
            .iter()
            .map(|p| Ran {
                stdout: String::from_utf8_lossy(&read(p, ".out")).into_owned(),
                stderr: String::from_utf8_lossy(&read(p, ".err")).into_owned(),
                exit: String::from_utf8_lossy(&read(p, ".status"))
                    .trim()
                    .parse()
                    .unwrap_or(-1),
            })
            .collect(),
    )
}

/// The VM's run of a checked program, as `lane run` shows it.
fn on_vm(
    program: crate::ast::Program,
    diags: Vec<Diagnostic>,
    entry: &str,
    dir: &Path,
    render: &dyn Fn(&Diagnostic) -> String,
) -> Ran {
    let mut out = Vec::new();
    let process = crate::process::Process::real(Vec::new());
    let r = crate::run_process(program, diags, entry, dir.to_path_buf(), &mut out, process);
    let stdout = String::from_utf8_lossy(&out).into_owned();
    match r {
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
    }
}

/// One program of the corpus, built and run on the VM.
struct Case {
    name: String,
    /// The module, or the build's error rendered with its code.
    built: Result<Vec<u8>, (String, String)>,
    vm: Ran,
    files: Vec<(String, Vec<u8>)>,
}

/// Build a checked program and run it on the VM; `None` if it doesn't
/// check (it isn't part of the corpus then).
fn case(
    name: &str,
    program: crate::ast::Program,
    diags: Vec<Diagnostic>,
    files: Vec<(String, String)>,
    dir_files: Vec<(String, Vec<u8>)>,
    entry: &str,
    render: &dyn Fn(&Diagnostic) -> String,
) -> Option<Case> {
    if diags.iter().any(|d| d.severity == Severity::Error) {
        return None;
    }
    crate::start::find(&program, entry).ok()?;
    let built = super::build(&program, entry, files).map_err(|d| (d.code.to_string(), render(&d)));
    let dir = Dir::new(name);
    for (f, bytes) in &dir_files {
        std::fs::write(dir.0.join(f), bytes).unwrap();
    }
    let vm = on_vm(program, diags, entry, &dir.0, render);
    Some(Case {
        name: name.to_string(),
        built,
        vm,
        files: dir_files,
    })
}

fn source_case(name: &str, src: &str, entry: &str) -> Option<Case> {
    let (program, diags) = crate::front_end_formats(src, &[], &crate::tests::exact_format());
    let files = vec![("program.lane".to_string(), src.to_string())];
    let render = |d: &Diagnostic| crate::diag::render_human(d, "program.lane", src);
    case(name, program, diags, files, Vec::new(), entry, &render)
}

/// `source_case` for a program with recipes and a bakery's formats.
fn recipe_case(
    name: &str,
    src: &str,
    recipes: &[crate::Recipe],
    formats: &[crate::bakery::Format],
    entry: &str,
) -> Option<Case> {
    let (program, diags) = crate::front_end_formats(src, recipes, formats);
    let files = vec![("program.lane".to_string(), src.to_string())];
    let render = |d: &Diagnostic| crate::render(d, "program.lane", src, recipes);
    case(name, program, diags, files, Vec::new(), entry, &render)
}

/// A program on disk, loaded with its project, run in a folder holding
/// `dir_files`.
fn disk_case(
    path: &Path,
    name: &str,
    entry: &str,
    dir_files: Vec<(String, Vec<u8>)>,
) -> Option<Case> {
    let source = std::fs::read_to_string(path).ok()?;
    let loaded = crate::project::load(path, &source).ok()?;
    let render = |d: &Diagnostic| loaded.sources.render(d);
    case(
        name,
        loaded.program.clone(),
        loaded.diags.clone(),
        loaded.sources.file_table(),
        dir_files,
        entry,
        &render,
    )
}

/// The tally of a corpus: how many agreed, how many were refused (by
/// reason), and every disagreement.
#[derive(Default)]
struct Tally {
    agreed: usize,
    refused: BTreeMap<String, usize>,
    stopped_alike: usize,
    built: usize,
    failures: Vec<String>,
}

impl Tally {
    fn report(&self, what: &str) {
        let refused: usize = self.refused.values().sum();
        eprintln!(
            "{what}: {} built, {} agreed with the VM, {} stopped when building as the VM did, {refused} refused (L1320)",
            self.built, self.agreed, self.stopped_alike
        );
        let mut reasons: Vec<(&String, &usize)> = self.refused.iter().collect();
        reasons.sort_by(|a, b| b.1.cmp(a.1));
        for (r, n) in reasons.iter().take(12) {
            eprintln!("  {n:4}  {r}");
        }
    }
}

/// Run every built case and compare it with the VM.
fn compare(cases: Vec<Case>, tally: &mut Tally) {
    let mut jobs = Vec::new();
    let mut expected = Vec::new();
    for c in cases {
        match c.built {
            Ok(module) => {
                tally.built += 1;
                jobs.push(Job {
                    name: "program".into(),
                    module,
                    files: c.files,
                    args: Vec::new(),
                });
                expected.push((c.name, c.vm));
            }
            Err((code, text)) if code == "L1320" => {
                let reason = text
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim_start_matches("error[L1320]: the WebAssembly back end doesn't compile ")
                    .trim_end_matches(" yet")
                    .to_string();
                *tally.refused.entry(reason).or_default() += 1;
            }
            Err((code, text)) => {
                if c.vm.exit != 0 && c.vm.stderr.contains(&format!("[{code}]")) {
                    tally.stopped_alike += 1;
                } else {
                    tally.failures.push(format!(
                        "{}: the build stopped, and the VM didn't stop so:\n{text}\nVM: {:?}",
                        c.name, c.vm
                    ));
                }
            }
        }
    }
    let Some(runs) = run_batch(&jobs) else {
        return;
    };
    for ((name, vm), ran) in expected.into_iter().zip(runs) {
        if ran == vm {
            tally.agreed += 1;
        } else {
            tally.failures.push(format!(
                "{name}: WebAssembly and VM disagree\n  wasm: {ran:?}\n  vm:   {vm:?}"
            ));
        }
    }
}

fn finish(tally: Tally, what: &str) {
    tally.report(what);
    if !tally.failures.is_empty() {
        panic!(
            "{} failure(s):\n{}",
            tally.failures.len(),
            tally.failures.join("\n\n")
        );
    }
}

// ---------------------------------------------------------------------
// The opt-in hooks (`LANE_WASM_DIFF=1`)
// ---------------------------------------------------------------------

/// Is the WebAssembly back end to run every program the other tests run
/// (`LANE_WASM_DIFF=1`)?
pub(crate) fn everywhere() -> bool {
    std::env::var("LANE_WASM_DIFF").is_ok_and(|v| v == "1")
}

/// A program another test ran on the VM (`differential.rs`):
/// built and run as WebAssembly too, when `everywhere()`. A refusal
/// (L1320) is counted; a disagreement fails the test. `stderr` is the
/// VM's report, rendered with `render`.
pub(crate) fn also(
    name: &str,
    program: &crate::ast::Program,
    entry: &str,
    files: Vec<(String, String)>,
    dir_files: &[(&str, &[u8])],
    vm: (&str, &str, i32),
    render: &dyn Fn(&Diagnostic) -> String,
) {
    if !everywhere() {
        return;
    }
    static COUNTS: [AtomicUsize; 3] = [
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    ];
    let (stdout, stderr, exit) = vm;
    let built = match super::build(program, entry, files) {
        Ok(m) => m,
        Err(d) if d.code == "L1320" => {
            COUNTS[1].fetch_add(1, Ordering::Relaxed);
            return;
        }
        Err(d) => {
            assert!(
                exit != 0 && stderr.contains(&format!("[{}]", d.code)),
                "{name}: the WebAssembly build stopped, and the VM didn't stop so:\n{}",
                render(&d)
            );
            return;
        }
    };
    let job = Job {
        name: "program".into(),
        module: built,
        files: dir_files
            .iter()
            .map(|(f, b)| (f.to_string(), b.to_vec()))
            .collect(),
        args: Vec::new(),
    };
    let Some(runs) = run_batch(&[job]) else {
        return;
    };
    let want = Ran {
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
        exit,
    };
    assert_eq!(runs[0], want, "{name}: WebAssembly and VM disagree");
    let agreed = COUNTS[0].fetch_add(1, Ordering::Relaxed) + 1;
    eprintln!(
        "wasm: {name} agrees ({agreed} agreed, {} refused so far)",
        COUNTS[1].load(Ordering::Relaxed)
    );
}

// ---------------------------------------------------------------------
// The corpus
// ---------------------------------------------------------------------

/// Programs of this file: each feature the back end compiles, and each
/// run-time stop it reports as the VM does.
const OWN: &[(&str, &str)] = &[
    (
        "loop_and_call",
        "function square__count_i(n__count_i range 0 .. 1_000__count_i) range 0 .. 1_000_000__count_i {
    return n__count_i * n__count_i;
} end square__count_i;

procedure main(void) {
    variable total__count_i range 0 .. 1_000_000__count_i := 0;
    start loop_sum if loop_sum.restarts() < 10__count_i {
        total__count_i := total__count_i + square__count_i(loop_sum.restarts());
        restart loop_sum;
    } end loop_sum;
    write_output(\"total {total__count_i}\\n\");
    return;
} end main;
",
    ),
    (
        "range_stop",
        "procedure main(void) {
    variable total__count_i range 0 .. 100__count_i := 0;
    start loop_sum if loop_sum.restarts() < 10__count_i {
        total__count_i := total__count_i + (loop_sum.restarts() * 5__count_i);
        write_output(\"at {total__count_i}\\n\");
        restart loop_sum;
    } end loop_sum;
    return;
} end main;
",
    ),
    (
        "overflow_stop",
        "procedure main(void) {
    variable big__count_i range -9_223_372_036_854_775_808__count_i .. 9_223_372_036_854_775_807__count_i := 1__count_i;
    start loop_double if loop_double.restarts() < 70__count_i {
        big__count_i := big__count_i * 2__count_i;
        write_output(\"{big__count_i}\\n\");
        restart loop_double;
    } end loop_double;
    return;
} end main;
",
    ),
    (
        "roundings",
        "procedure show(x__count_i range -100__count_i .. 100__count_i, y__count_i range -10__count_i .. 10__count_i) {
    constant Z__COUNT_I := (x__count_i / y__count_i).round_toward_zero();
    constant A__COUNT_I := (x__count_i / y__count_i).round_away_from_zero();
    constant N__COUNT_I := (x__count_i / y__count_i).round_toward_negative();
    constant P__COUNT_I := (x__count_i / y__count_i).round_toward_positive();
    constant E__COUNT_I := (x__count_i / y__count_i).round_nearest_even();
    constant R__COUNT_I := x__count_i rem y__count_i;
    constant M__COUNT_I := x__count_i mod y__count_i;
    write_output(\"{Z__COUNT_I} {A__COUNT_I} {N__COUNT_I} {P__COUNT_I} {E__COUNT_I} {R__COUNT_I} {M__COUNT_I}\\n\");
    return;
} end show;

procedure main(void) {
    show(7__count_i, 2__count_i);
    show(-7__count_i, 2__count_i);
    show(7__count_i, -2__count_i);
    show(-7__count_i, -2__count_i);
    show(5__count_i, 2__count_i);
    show(-5__count_i, 2__count_i);
    show(9__count_i, 4__count_i);
    show(-9__count_i, 4__count_i);
    show(10__count_i, 5__count_i);
    show(1__count_i, 3__count_i);
    show(-1__count_i, 3__count_i);
    show(0, 0);
    return;
} end main;
",
    ),
    (
        "nullable",
        "function half__count_i_n(n__count_i range -100__count_i .. 100__count_i) range -50__count_i .. 50__count_i {
    return null if (n__count_i rem 2__count_i) != 0;
    return (n__count_i / 2__count_i).round_toward_zero();
} end half__count_i_n;

procedure show_count(n__count_i_n range -1_000__count_i .. 1_000__count_i, if_null__count_i range -1_000__count_i .. 1_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output(\"{if_null__count_i}\\n\");
            leave context_show;
        }
        not null {
            write_output(\"{n__count_i_n}\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure main(void) {
    variable q__count_i_n range -1_000__count_i .. 1_000__count_i := 4__count_i;
    show_count(q__count_i_n, -1__count_i);
    q__count_i_n := null;
    show_count(q__count_i_n, -1__count_i);
    show_count(half__count_i_n(6__count_i), -1__count_i);
    show_count(half__count_i_n(7__count_i), -2__count_i);
    q__count_i_n := half__count_i_n(10__count_i);
    start context_q if q__count_i_n is not null {
        constant D__COUNT_I := q__count_i_n * 3__count_i;
        write_output(\"{D__COUNT_I}\\n\");
        leave context_q;
    } end context_q;
    return;
} end main;
",
    ),
    (
        // LN-2310: a whole number passed for a nullable parameter is two
        // values, and the `or` in the next argument ends the block with
        // both on the stack.
        "nullable_argument_across_or",
        "function is_none__flag(n__count_i_n range -100__count_i .. 100__count_i, f__flag) {
    return n__count_i_n is null;
} end is_none__flag;

procedure main(void) {
    variable a__flag := false;
    variable b__flag := true;
    variable t__text[5__count_i] := \"abc\";
    start context_show if is_none__flag(t__text.used(), a__flag or b__flag) {
        write_output(\"null\\n\");
        leave context_show;
    } else {
        write_output(\"present\\n\");
        leave context_show;
    } end context_show;
    return;
} end main;
",
    ),
];

#[test]
fn own_programs_agree_with_the_vm() {
    let cases: Vec<Case> = OWN
        .iter()
        .filter_map(|(name, src)| {
            let c = source_case(name, src, "main");
            assert!(c.is_some(), "{name} doesn't check");
            c
        })
        .collect();
    let mut tally = Tally::default();
    compare(cases, &mut tally);
    assert!(tally.refused.is_empty(), "{:?}", tally.refused);
    finish(tally, "wasm, own programs");
}

/// The stage 0 test programs every engine runs (`crate::tests`).
#[test]
fn shared_programs_agree_with_the_vm() {
    use crate::tests as t;
    let programs: &[(&str, &str)] = &[
        ("contexts_guards_and_calls", t::CONTEXTS_GUARDS_AND_CALLS),
        ("check_bounds", t::CHECK_BOUNDS),
        ("check_divide", t::CHECK_DIVIDE),
        ("check_zero", t::CHECK_ZERO),
        ("check_ordered", t::CHECK_ORDERED),
        ("if_and_while", t::IF_AND_WHILE),
        ("arms_flags_and_contracts", t::ARMS_FLAGS_AND_CONTRACTS),
        ("increments", t::INCREMENTS),
        ("compound_assignment", t::COMPOUND_ASSIGNMENT),
        ("length_and_size", t::LENGTH_AND_SIZE),
        ("bit_patterns", t::BIT_PATTERNS),
        ("bits_plus", t::BITS_PLUS),
        ("bits_shift", t::BITS_SHIFT),
        ("array_results", t::ARRAY_RESULTS),
        ("array_copy", t::ARRAY_COPY),
        ("array_parameters", t::ARRAY_PARAMETERS),
        ("for_each_and_restarts", t::FOR_EACH_AND_RESTARTS),
        ("constant_sizes", t::CONSTANT_SIZES),
        ("module_init_calls", t::MODULE_INIT_CALLS),
        ("leave_proves_present", t::LEAVE_PROVES_PRESENT),
        ("character_as_text", t::CHARACTER_AS_TEXT),
        ("pure_methods", t::PURE_METHODS),
        ("priority_queue", t::PRIORITY_QUEUE),
        ("last_and_guards", t::LAST_AND_GUARDS),
        ("choice_arrays", t::CHOICE_ARRAYS),
        ("keyed_fill", t::KEYED_FILL),
    ];
    let types = t::types();
    let formats = t::exact_format();
    let mut unchecked = Vec::new();
    let cases: Vec<Case> = programs
        .iter()
        .filter_map(|(name, src)| {
            let c = source_case(name, src, "main")
                .or_else(|| recipe_case(name, src, &types, &formats, "main"));
            if c.is_none() {
                unchecked.push(*name);
            }
            c
        })
        .collect();
    if !unchecked.is_empty() {
        eprintln!("wasm, shared programs: not checked alone, so left out: {unchecked:?}");
    }
    let mut tally = Tally::default();
    compare(cases, &mut tally);
    finish(tally, "wasm, shared programs");
}

/// The showcase programs of `projects/examples`, and the Advent of Code
/// days of `projects/advent-of-code` with their example inputs.
#[test]
fn showcases_and_advent_of_code_agree_with_the_vm() {
    let mut cases = Vec::new();
    for folder in [
        "ring-buffer-crc",
        "state-machine",
        "project-euler",
        "rosetta-code",
        "benchmarks-game",
        "pid-controller",
        "pid-controller-fixed",
        "can-decoding",
        "kalman-filter",
        "number-formats",
    ] {
        let Some(dir) = crate::test_projects::project_dir(&format!("examples/{folder}")) else {
            continue;
        };
        let program = folder.replace('-', "_");
        let entry = format!("{program}__{program}_status");
        let path = dir.join(format!("{program}.lane"));
        cases.extend(disk_case(&path, &program, &entry, Vec::new()));
    }
    let days = [
        ("01", "solve", "day01"),
        ("02", "solve", "day02"),
        ("03", "solve", "day03"),
        ("04", "check_md5", "day04"),
        ("05", "solve", "day05"),
        ("06", "solve", "day06"),
        ("07", "example", "day07"),
        ("08", "solve", "day08"),
        ("09", "solve", "day09"),
        ("10", "example", "day10"),
    ];
    if let Some(year) = crate::test_projects::project_dir("advent-of-code/2015") {
        for day in 11..=25 {
            let path = year.join(format!("day{day}.lane"));
            cases.extend(disk_case(
                &path,
                &format!("day{day}"),
                "example",
                Vec::new(),
            ));
        }
        for (day, entry, example) in days {
            let Some(input) = crate::test_projects::aoc_example(example) else {
                continue;
            };
            let files = vec![(format!("input_day{day}.txt"), input.into_bytes())];
            let path = year.join(format!("day{day}.lane"));
            cases.extend(disk_case(&path, &format!("day{day}"), entry, files));
        }
    }
    let mut tally = Tally::default();
    compare(cases, &mut tally);
    finish(tally, "wasm, showcases and Advent of Code");
}

/// A slice of the random-program generator's seeds, as the fuzz tests
/// check and run them (`LANE_WASM_FUZZ_SEEDS`, 300 by default, from
/// `LANE_WASM_FUZZ_START`, 0 by default).
#[test]
fn fuzz_seeds_agree_with_the_vm() {
    let count: u64 = std::env::var("LANE_WASM_FUZZ_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300);
    let start: u64 = std::env::var("LANE_WASM_FUZZ_START")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut cases = Vec::new();
    for seed in start..start + count {
        let Some((src, recipes, formats)) = crate::fuzz::sample(seed) else {
            continue;
        };
        crate::ranges::allow_constant_conditions_here(true);
        let (program, diags) = crate::front_end_formats(&src, &recipes, &formats);
        // `LANE_WASM_FUZZ_KEEP=<folder>` keeps each program, to look at
        // one that disagrees.
        if let Ok(keep) = std::env::var("LANE_WASM_FUZZ_KEEP") {
            let dir = Path::new(&keep).join(format!("seed{seed}"));
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("program.lane"), &src);
            for r in &recipes {
                let _ = std::fs::write(dir.join(&r.file), &r.source);
            }
            let _ = std::fs::write(dir.join("lane.bakery"), crate::fuzz::oracle::BAKERY);
        }
        let files = vec![("program.lane".to_string(), src.clone())];
        let render = |d: &Diagnostic| crate::render(d, "program.lane", &src, &recipes);
        cases.extend(case(
            &format!("seed{seed}"),
            program,
            diags,
            files,
            Vec::new(),
            "main",
            &render,
        ));
        crate::ranges::allow_constant_conditions_here(false);
    }
    let mut tally = Tally::default();
    compare(cases, &mut tally);
    finish(tally, "wasm, fuzz seeds");
}

/// Records, choices, nullable values, `on` and methods: the shared test
/// programs, with the test recipe of records (`tests::TYPES`).
#[test]
fn records_agree_with_the_vm() {
    use crate::tests as t;
    let mut programs: Vec<(String, String)> = t::record_programs()
        .into_iter()
        .enumerate()
        .map(|(k, (src, _))| (format!("records{k}"), src))
        .collect();
    programs.push(("methods".into(), t::methods_program().0));
    programs.push(("choices".into(), t::choices_program().0));
    programs.push(("nullables".into(), t::nullables_program().0));
    programs.push(("nullable_records".into(), NULLABLE_RECORDS.into()));
    let types = t::types();
    let formats = t::exact_format();
    let cases: Vec<Case> = programs
        .iter()
        .map(|(name, src)| recipe_case(name, src, &types, &formats, "main").expect("it checks"))
        .collect();
    let mut tally = Tally::default();
    compare(cases, &mut tally);
    finish(tally, "wasm, records");
}

/// Nullable records (LN-2038): made, returned, stored, kept while the
/// value they came from changes, and read where known present.
const NULLABLE_RECORDS: &str =
    "function faster__wheel_state_n(w__wheel_state, limit__count_i range 0 .. 100__count_i) {
    return null if w__wheel_state.speed__count_i > limit__count_i;
    return wheel_state {
        speed__count_i := w__wheel_state.speed__count_i + 1__count_i,
        slip__count_i := w__wheel_state.slip__count_i,
        brake__flag := not w__wheel_state.brake__flag,
    };
} end faster__wheel_state_n;

procedure show(w__wheel_state_n) {
    start context_show on w__wheel_state_n {
        null {
            write_output(\"none\\n\");
            leave context_show;
        }
        not null {
            write_output(\"{w__wheel_state_n.speed__count_i} {w__wheel_state_n.slip__count_i}\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show;

procedure main(void) {
    variable w__wheel_state := wheel_state {
        speed__count_i := 1__count_i,
        slip__count_i := 0,
        brake__flag := false,
    };
    variable kept__wheel_state_n := null;
    variable last__wheel_state_n := null;
    show(kept__wheel_state_n);
    kept__wheel_state_n := w__wheel_state;
    start loop_speed if loop_speed.restarts() < 6__count_i {
        last__wheel_state_n := faster__wheel_state_n(w__wheel_state, 3__count_i);
        show(last__wheel_state_n);
        w__wheel_state.speed__count_i := w__wheel_state.speed__count_i + 1__count_i;
        restart loop_speed;
    } end loop_speed;
    show(kept__wheel_state_n);
    show(faster__wheel_state_n(w__wheel_state, 100__count_i));
    show(faster__wheel_state_n(w__wheel_state, 0));
    return;
} end main;
";

/// Floats (R59, LN-620): the VM's own float tests, random values through
/// every operation at both widths, conversions, square roots, and each
/// check that stops a float, to the bit (each result shown exactly).
#[test]
fn floats_agree_with_the_vm() {
    use crate::tests_floats as f;
    let formats = crate::tests::exact_format();
    let single = vec![crate::Recipe {
        file: "units.recipe".into(),
        source: f::SINGLE_UNITS.into(),
    }];
    let mut programs: Vec<(String, Vec<crate::Recipe>, String)> = Vec::new();
    let (src, _) = f::random_float_program();
    programs.push(("random".into(), Vec::new(), src));
    let (recipes, src, _) = f::float_conversions();
    programs.push(("conversions".into(), recipes, src));
    let (recipes, src, _) = f::square_roots();
    programs.push(("square_roots".into(), recipes, src));
    let (recipes, src, _) = f::random_float32_program();
    programs.push(("random32".into(), recipes, src));
    let big = format!(
        "constant BIG__COUNT_F := 100{}.0__count_f;\n\n",
        "_000".repeat(102)
    );
    for (k, body) in [
        "    variable x__count_f := BIG__COUNT_F * BIG__COUNT_F;\n",
        "    variable x__count_f := BIG__COUNT_F / 0.0f;\n",
        "    variable n__count_i range -9_223_372_036_854_775_808__count_i .. 9_223_372_036_854_775_807__count_i := BIG__COUNT_F.round_nearest_even();\n",
    ]
    .into_iter()
    .enumerate()
    {
        let src = format!("{big}procedure main(void) {{\n{body}    return;\n}} end main;\n");
        programs.push((format!("stop{k}"), Vec::new(), src));
    }
    let large = "constant LARGE__VOLTS_F := 3.0e+38__volts_f;
constant TWO__VOLTS_F := 2.0__volts_f;
constant HUGE__METRES_F := 1.0e+39__metres_f;
constant MINUS__SQUARE_VOLTS_F := -2.0__square_volts_f;

";
    for (k, body) in [
        "    variable p__square_volts_f := LARGE__VOLTS_F * TWO__VOLTS_F;\n",
        "    variable v__volts_f := TWO__VOLTS_F / -0.0f;\n",
        "    variable f__feet_f := HUGE__METRES_F.round_nearest_even();\n",
        "    variable m__millivolts_f := LARGE__VOLTS_F;\n",
        "    variable v__volts_f := square_root(MINUS__SQUARE_VOLTS_F);\n",
    ]
    .into_iter()
    .enumerate()
    {
        let src = format!("{large}procedure main(void) {{\n{body}    return;\n}} end main;\n");
        programs.push((format!("stop32_{k}"), single.clone(), src));
    }
    let cases: Vec<Case> = programs
        .iter()
        .map(|(name, recipes, src)| {
            recipe_case(name, src, recipes, &formats, "main").expect("it checks")
        })
        .collect();
    let mut tally = Tally::default();
    compare(cases, &mut tally);
    assert!(tally.refused.is_empty(), "{:?}", tally.refused);
    finish(tally, "wasm, floats");
}

/// Bounded recursion (R5): WebAssembly's own call stack gives each call
/// its locals, and the development build's checks of depth and measures
/// stop as the VM does.
#[test]
fn recursion_agrees_with_the_vm() {
    use crate::tests_recursion as r;
    let deep_enough = r::factorial("20", 10);
    let too_deep = r::factorial("3", 10);
    let programs: Vec<(&str, &str)> = vec![
        ("factorial", &deep_enough),
        ("factorial_too_deep", &too_deep),
        ("even_odd", r::EVEN_ODD),
        ("hanoi", r::HANOI),
        ("over_an_array", r::OVER_AN_ARRAY),
    ];
    let cases: Vec<Case> = programs
        .iter()
        .map(|(name, src)| source_case(name, src, "main").expect("it checks"))
        .collect();
    let mut tally = Tally::default();
    compare(cases, &mut tally);
    assert!(tally.refused.is_empty(), "{:?}", tally.refused);
    finish(tally, "wasm, recursion");
}

/// What the back end doesn't compile is refused with L1320, naming it,
/// and both of its codes are explained.
#[test]
fn what_isnt_compiled_is_refused_and_explained() {
    let src = "procedure main(void) {
    variable seen__count_i_set[4__count_i] range 0 .. 9__count_i order (descending) := {};
    seen__count_i_set := seen__count_i_set.add(1__count_i);
    return;
} end main;
";
    let recipes: [crate::Recipe; 0] = [];
    let (program, diags) = crate::front_end_formats(src, &recipes, &crate::tests::exact_format());
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| crate::render(d, "program.lane", src, &recipes))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let files = vec![("program.lane".to_string(), src.to_string())];
    let d = super::build(&program, "main", files)
        .expect_err("sets with an order of their own are refused");
    assert_eq!(d.code, "L1320");
    assert!(
        d.message
            .starts_with("the WebAssembly back end doesn't compile "),
        "{}",
        d.message
    );
    for code in ["L1320", "L1321"] {
        let text = crate::diag::explain(code).unwrap_or_else(|| panic!("{code} is explained"));
        assert!(text.contains("WebAssembly"), "{text}");
    }
}

/// Text views, the text methods, files and named text types (LN-2039,
/// LN-2040): each agrees with the VM, its stops too.
#[test]
fn text_and_files_agree_with_the_vm() {
    let mut cases = Vec::new();
    for (name, src) in [("text_methods", TEXT_METHODS), ("text_views", TEXT_VIEWS)] {
        cases.extend(source_case(name, src, "main"));
    }
    for (k, body) in TEXT_VIEW_STOPS.iter().enumerate() {
        let src = format!(
            "function n__count_i(void) range 0 .. 99__count_i {{\n    return 30__count_i;\n}} end n__count_i;\n\nprocedure main(void) {{\n    variable line__text[40__count_i] := \"move 12 to 345, then 6\";\n    {body}\n    return;\n}} end main;\n"
        );
        cases.extend(source_case(&format!("text_view_stop{k}"), &src, "main"));
    }
    let words = vec![crate::Recipe {
        file: "words.recipe".into(),
        source: WORDS.into(),
    }];
    let formats = crate::tests::exact_format();
    let quiet = NAMED_TEXT.replace("room__count_i(\"q\")", "room__count_i(\"quiet\")");
    for (name, src) in [
        ("named_text", NAMED_TEXT.to_string()),
        ("named_text_stop", quiet),
    ] {
        cases.extend(recipe_case(name, &src, &words, &formats, "main"));
    }
    let input = b"first line\nsecond line\n".to_vec();
    let files = |extra: &[u8]| {
        let mut input = input.clone();
        input.extend_from_slice(extra);
        vec![
            ("input.txt".to_string(), input),
            ("other.txt".to_string(), b"other\n".to_vec()),
        ]
    };
    for (name, src, extra) in [
        ("files", FILES.to_string(), &b""[..]),
        (
            "files_too_long",
            FILES.replace("64__count_i", "8__count_i"),
            &b""[..],
        ),
        ("files_not_ascii", FILES.to_string(), &b"caf\xc3\xa9\n"[..]),
    ] {
        let (program, diags) = crate::front_end_formats(&src, &[], &formats);
        let render = |d: &Diagnostic| crate::diag::render_human(d, "program.lane", &src);
        let program_files = vec![("program.lane".to_string(), src.clone())];
        cases.extend(case(
            name,
            program,
            diags,
            program_files,
            files(extra),
            "main",
            &render,
        ));
    }
    assert_eq!(cases.len(), 11, "every program checks");
    let mut tally = Tally::default();
    compare(cases, &mut tally);
    assert!(tally.refused.is_empty(), "{:?}", tally.refused);
    finish(tally, "wasm, text and files");
}

/// Queues, sets and maps, of numbers, named text and records (LN-2041):
/// each agrees with the VM, and so do the full-collection stop, a key
/// too long for its named text type, and copies between capacities (the
/// target keeps its own).
#[test]
fn collections_agree_with_the_vm() {
    let tags = vec![crate::Recipe {
        file: "tags.recipe".into(),
        source: TAGS.into(),
    }];
    let formats = crate::tests::exact_format();
    let long_key = COLLECTIONS.replace("contains(\"appl\")", "contains(\"apple\")");
    let mut cases = Vec::new();
    for (name, src) in [
        ("collections", COLLECTIONS.to_string()),
        ("collections_long_key", long_key),
    ] {
        cases.extend(recipe_case(name, &src, &tags, &formats, "main"));
    }
    cases.extend(source_case("collection_copies", COLLECTION_COPIES, "main"));
    assert_eq!(cases.len(), 3, "every program checks");
    let mut tally = Tally::default();
    compare(cases, &mut tally);
    assert!(tally.refused.is_empty(), "{:?}", tally.refused);
    finish(tally, "wasm, collections");
}

const TAGS: &str = r#"type tag is text[4__count_i];

record point {
    x__count_i range -99__count_i .. 99__count_i;
    y__count_i range -99__count_i .. 99__count_i;
}
"#;

const COLLECTION_COPIES: &str = r#"procedure main(void) {
    variable q__count_i_queue[3__count_i] range ? := {};
    variable r__count_i_queue[5__count_i] range ? := {};
    variable small__count_i_queue[2__count_i] range ? := {};
    variable m__count_i_to_count_i_map[2__count_i] range ? := {};
    variable n__count_i_to_count_i_map[6__count_i] range ? := {};
    q__count_i_queue := q__count_i_queue.add(1__count_i);
    q__count_i_queue := q__count_i_queue.add(2__count_i);
    q__count_i_queue := q__count_i_queue.without_first();
    q__count_i_queue := q__count_i_queue.add(3__count_i);
    q__count_i_queue := q__count_i_queue.add(4__count_i);
    r__count_i_queue := q__count_i_queue;
    r__count_i_queue := r__count_i_queue.add(5__count_i);
    start loop_r for each__count_i in r__count_i_queue {
        write_output("{each__count_i} ");
        restart loop_r;
    } end loop_r;
    write_output("\n");
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(7__count_i, 70__count_i);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(3__count_i, 30__count_i);
    n__count_i_to_count_i_map := m__count_i_to_count_i_map;
    n__count_i_to_count_i_map := n__count_i_to_count_i_map.add(5__count_i, 50__count_i);
    start loop_n for key__count_i in n__count_i_to_count_i_map {
        write_output("{key__count_i}:{n__count_i_to_count_i_map[key__count_i]} ");
        restart loop_n;
    } end loop_n;
    write_output("\n");
    small__count_i_queue := r__count_i_queue;
    return;
} end main;
"#;

const COLLECTIONS: &str = r#"procedure show_count(n__count_i_n range -99__count_i .. 99__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output("none\n");
            leave context_show;
        }
        not null {
            write_output("{n__count_i_n}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_at(at__index_i_n range 0 .. 100__index_i) {
    start context_show on at__index_i_n {
        null {
            write_output("none\n");
            leave context_show;
        }
        not null {
            constant AT__COUNT_I := at__index_i_n - first;
            write_output("at {AT__COUNT_I}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_at;

procedure main(void) {
    variable q__count_i_queue[3__count_i] range -99__count_i .. 99__count_i := {};
    variable s__count_i_set[5__count_i] range -99__count_i .. 99__count_i := {};
    variable tags__tag_set[4__count_i] := {};
    variable m__tag_to_count_i_map[4__count_i] range -99__count_i .. 99__count_i := {};
    variable used__count_i range ?;
    variable room__count_i range ?;
    variable points__point_queue[4__count_i] := {};
    variable p__point_set[4__count_i] := {};
    variable total__count_i range ? := 0;
    q__count_i_queue := q__count_i_queue.add(5__count_i);
    q__count_i_queue := q__count_i_queue.add(7__count_i);
    q__count_i_queue := q__count_i_queue.without_first();
    q__count_i_queue := q__count_i_queue.add(9__count_i);
    q__count_i_queue := q__count_i_queue.add(11__count_i);
    show_count(q__count_i_queue.first());
    show_count(q__count_i_queue.last());
    start loop_q for each__count_i in q__count_i_queue {
        total__count_i := total__count_i + each__count_i;
        restart loop_q;
    } end loop_q;
    write_output("total {total__count_i}\n");
    s__count_i_set := s__count_i_set.add(30__count_i);
    s__count_i_set := s__count_i_set.add(-4__count_i);
    s__count_i_set := s__count_i_set.add(12__count_i);
    s__count_i_set := s__count_i_set.add(30__count_i);
    show_count(s__count_i_set.first());
    show_count(s__count_i_set.last());
    show_at(s__count_i_set.index_of(12__count_i));
    show_at(s__count_i_set.index_of(13__count_i));
    s__count_i_set := s__count_i_set.without_first();
    show_count(s__count_i_set.first());
    tags__tag_set := tags__tag_set.add("pear");
    tags__tag_set := tags__tag_set.add("ap");
    tags__tag_set := tags__tag_set.add("app");
    tags__tag_set := tags__tag_set.add("b");
    start loop_t for each__tag in tags__tag_set {
        write_output("{each__tag}\n");
        restart loop_t;
    } end loop_t;
    start context_has if tags__tag_set.contains("app") and (not tags__tag_set.contains("appl")) {
        write_output("has app\n");
        leave context_has;
    } end context_has;
    m__tag_to_count_i_map := m__tag_to_count_i_map.add("zz", 1__count_i);
    m__tag_to_count_i_map := m__tag_to_count_i_map.add("aa", 2__count_i);
    m__tag_to_count_i_map["zz"] := 3__count_i;
    m__tag_to_count_i_map["aa"] := 4__count_i;
    show_count(m__tag_to_count_i_map["zz"]);
    show_count(m__tag_to_count_i_map["qq"]);
    show_count(m__tag_to_count_i_map.first());
    start loop_m for key__tag in m__tag_to_count_i_map {
        write_output("key {key__tag}\n");
        restart loop_m;
    } end loop_m;
    points__point_queue := points__point_queue.add(point {
        x__count_i := 1__count_i,
        y__count_i := 2__count_i,
    });
    p__point_set := p__point_set.add(point {
        x__count_i := 3__count_i,
        y__count_i := 1__count_i,
    });
    p__point_set := p__point_set.add(point {
        x__count_i := 1__count_i,
        y__count_i := 5__count_i,
    });
    p__point_set := p__point_set.add(point {
        x__count_i := 1__count_i,
        y__count_i := 2__count_i,
    });
    start loop_p for each__point in p__point_set {
        write_output("{each__point.x__count_i},{each__point.y__count_i}\n");
        restart loop_p;
    } end loop_p;
    used__count_i := p__point_set.used();
    room__count_i := p__point_set.capacity();
    write_output("{used__count_i} of {room__count_i}\n");
    q__count_i_queue := q__count_i_queue.add(13__count_i);
    return;
} end main;
"#;

/// A file that isn't there stops the program as on the VM (L1008, exit
/// status 70); the words are WASI's, and the name is as written, since
/// the module sees only its own folder (LN-2039).
#[test]
fn a_missing_file_stops_the_program() {
    let src = FILES.replace("\"other.txt\"", "\"missing.txt\"");
    let (program, _) = crate::front_end_formats(&src, &[], &crate::tests::exact_format());
    let files = vec![("program.lane".to_string(), src.clone())];
    let module = super::build(&program, "main", files).expect("it builds");
    let job = Job {
        name: "program".into(),
        module,
        files: vec![("input.txt".to_string(), b"one\n".to_vec())],
        args: Vec::new(),
    };
    let Some(runs) = run_batch(&[job]) else {
        return;
    };
    assert_eq!(runs[0].exit, 70, "{:?}", runs[0]);
    assert_eq!(runs[0].stdout, "4 4\none\n");
    assert!(
        runs[0].stderr.contains(
            "error[L1008]: cannot read `missing.txt`: No such file or directory (WASI error 44)"
        ),
        "{}",
        runs[0].stderr
    );
}

const TEXT_METHODS: &str = r#"procedure show_at(at__index_i_n range 0 .. 100__index_i) {
    start context_show on at__index_i_n {
        null {
            write_output("none\n");
            leave context_show;
        }
        not null {
            constant AT__COUNT_I := at__index_i_n - first;
            write_output("at {AT__COUNT_I}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_at;

procedure show_number(n__count_i_n range -9_223_372_036_854_775_808__count_i .. 9_223_372_036_854_775_807__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output("no number\n");
            leave context_show;
        }
        not null {
            write_output("{n__count_i_n}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_number;

procedure main(void) {
    variable line__text[40__count_i] := "move 12 to 345, then 6";
    variable dash__text[1__count_i] := "-";
    variable c__character := ",";
    variable empty__text[4__count_i] := "";
    show_at(line__text.find("to"));
    show_at(line__text.find(" "));
    show_at(line__text.find_last(" "));
    show_at(line__text.find("x"));
    show_at(line__text.find(""));
    show_at(line__text.find_last(""));
    show_at(line__text.find("move 12 to 345, then 6!"));
    show_at(line__text.find(c__character));
    show_at(line__text.find_last("6"));
    show_at(empty__text.find(""));
    show_at(empty__text.find("a"));
    start context_starts if line__text.starts_with("move") {
        write_output("starts\n");
        leave context_starts;
    } end context_starts;
    start context_not if not line__text.starts_with("mover") {
        write_output("not mover\n");
        leave context_not;
    } end context_not;
    start context_empty if empty__text.starts_with("") {
        write_output("empty starts\n");
        leave context_empty;
    } end context_empty;
    show_number("12 to".parse_integer());
    show_number("-345".parse_integer());
    show_number("+7x".parse_integer());
    show_number(dash__text.parse_integer());
    show_number(empty__text.parse_integer());
    show_number("abc".parse_integer());
    show_number("9223372036854775807".parse_integer());
    show_number("-9223372036854775808".parse_integer());
    show_number("9223372036854775808".parse_integer());
    show_number("-9223372036854775809".parse_integer());
    show_number("123456789012345678901".parse_integer());
    show_number(line__text[first + 5__count_i .. last].parse_integer());
    return;
} end main;
"#;

const TEXT_VIEWS: &str = r#"procedure main(void) {
    variable line__text[40__count_i] := "move 12 to 345, then 6";
    constant WORD__TEXT := line__text[first + 5__count_i .. first + 6__count_i];
    write_output("{WORD__TEXT}|{line__text[first + 11__count_i .. last]}|\n");
    line__text[first .. first + 3__count_i] := "MOVE";
    write_output("{line__text}\n");
    return;
} end main;
"#;

const TEXT_VIEW_STOPS: &[&str] = &[
    r#"write_output("{line__text[first + n__count_i() .. last]}\n");"#,
    r#"line__text[first .. first + n__count_i()] := "MOVE";"#,
    r#"write_output("{line__text[first + 2__count_i .. first + n__count_i()]}\n");"#,
    r#"line__text[first .. first + 2__count_i] := "MOVE";"#,
];

const WORDS: &str = r#"type word is text[4__count_i];

record pair {
    left__word;
    right__word_n;
    count__count_i range 0 .. 99__count_i;
}
"#;

const NAMED_TEXT: &str = r#"function room__count_i(w__word) range 0 .. 99__count_i {
    return (w__word.capacity() * 10__count_i) + w__word.used();
} end room__count_i;

function pair_of__pair(text__text[]) {
    constant SPACE__INDEX_I_N := text__text.find(" ");
    start context_split on SPACE__INDEX_I_N {
        null {
            return pair {
                left__word := text__text,
                right__word_n := null,
                count__count_i := 1__count_i,
            };
        }
        not null {
            return pair {
                left__word := text__text[first .. SPACE__INDEX_I_N - 1__count_i],
                right__word_n := text__text[SPACE__INDEX_I_N + 1__count_i .. last],
                count__count_i := 2__count_i,
            };
        }
    } end context_split;
} end pair_of__pair;

procedure show(p__pair) {
    start context_show on p__pair.right__word_n {
        null {
            write_output("{p__pair.left__word} alone\n");
            leave context_show;
        }
        not null {
            write_output("{p__pair.left__word} and {p__pair.right__word_n}, {p__pair.count__count_i}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show;

procedure main(void) {
    variable p__pair := pair_of__pair("ab cd");
    variable short__text[2__count_i] := "xy";
    constant A__COUNT_I := room__count_i(short__text);
    constant B__COUNT_I := room__count_i("q");
    show(p__pair);
    show(pair_of__pair("solo"));
    write_output("{A__COUNT_I} {B__COUNT_I}\n");
    p__pair.right__word_n := null;
    show(p__pair);
    p__pair.right__word_n := "zz";
    show(p__pair);
    show(pair_of__pair("toolong word"));
    return;
} end main;
"#;

const FILES: &str = r#"procedure main(void) {
    variable input__text[64__count_i] := read_file("input.txt");
    constant LENGTH__COUNT_I := file_length("input.txt");
    constant USED__COUNT_I := input__text.used();
    write_output("{USED__COUNT_I} {LENGTH__COUNT_I}\n{input__text}");
    input__text := read_file("other.txt");
    write_output("{input__text}");
    return;
} end main;
"#;

/// One kept program (`LANE_WASM_FUZZ_KEEP`'s folder for a seed, named by
/// `LANE_WASM_ONE`), built and run as the fuzz seeds are: for looking at
/// one that disagrees. Without `LANE_WASM_ONE` it does nothing.
#[test]
fn one_kept_program_agrees_with_the_vm() {
    let Ok(dir) = std::env::var("LANE_WASM_ONE") else {
        return;
    };
    let dir = Path::new(&dir);
    let src = std::fs::read_to_string(dir.join("program.lane")).unwrap();
    let recipe =
        std::fs::read_to_string(dir.join(crate::fuzz::oracle::RECIPE_FILE)).unwrap_or_default();
    let recipes = crate::fuzz::oracle::recipes(&recipe);
    crate::ranges::allow_constant_conditions_here(true);
    let (program, diags) =
        crate::front_end_formats(&src, &recipes, &crate::fuzz::oracle::formats());
    crate::ranges::allow_constant_conditions_here(false);
    let render = |d: &Diagnostic| crate::render(d, "program.lane", &src, &recipes);
    for d in diags.iter().filter(|d| d.severity == Severity::Error) {
        eprintln!("{}", render(d));
    }
    let files = vec![("program.lane".to_string(), src.clone())];
    if let Ok(Ok(m)) = std::panic::catch_unwind(|| super::build(&program, "main", files.clone())) {
        let _ = std::fs::write(dir.join("program.wasm"), m);
    }
    let c = case("one", program, diags, files, Vec::new(), "main", &render)
        .expect("the program checks");
    let mut tally = Tally::default();
    compare(vec![c], &mut tally);
    finish(tally, "wasm, one kept program");
}

/// A folder holding `program.lane` and a bakery with `bakery`'s blocks.
fn project(name: &str, program: &str, bakery: &str) -> Dir {
    let dir = Dir::new(name);
    std::fs::write(dir.0.join("program.lane"), program).unwrap();
    std::fs::write(dir.0.join(crate::project::BAKERY), bakery).unwrap();
    dir
}

fn status(code: std::process::ExitCode) -> String {
    format!("{code:?}")
}

/// LN-2031: a bakery `target` block whose `system` is `wasi-wasm32` is
/// the WebAssembly target: `lane build --target web` writes a module, with
/// its stack bound in a `lane.stack` section (LN-2034), and `lane run
/// --target web` runs it.
#[test]
fn a_bakery_target_block_builds_and_runs_webassembly() {
    let dir = project(
        "target-block",
        &crate::tests_recursion::factorial("30", 5),
        "target web {\n    system: \"wasi-wasm32\",\n    stack__kibibytes: 256,\n}\n",
    );
    let file = dir.0.join("program.lane").display().to_string();
    let out = dir.0.join("web.wasm");
    assert!(super::is_target(&file, "web"));
    assert!(super::is_target(&file, "wasi-wasm32"));
    assert!(!super::is_target(&file, "pc"));
    let args: Vec<String> = [
        file.as_str(),
        "--main",
        "main",
        "--target",
        "web",
        "-o",
        &out.display().to_string(),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert!(super::wanted(&args));
    assert_eq!(
        status(super::build_command(&args)),
        status(std::process::ExitCode::SUCCESS)
    );
    let module = std::fs::read(&out).unwrap();
    let text = String::from_utf8_lossy(&module);
    assert!(text.contains("lane.stack"), "no stack section");
    assert!(text.contains("deepest call stack: "), "no stack bound");
    // The block's stack and memory are the target's.
    let source = std::fs::read_to_string(&file).unwrap();
    let options = crate::project::Options {
        target: Some("web".into()),
        proven: false,
    };
    let loaded = crate::project::load_with(Path::new(&file), &source, &options).unwrap();
    assert!(loaded.target.wasm);
    assert_eq!(loaded.target.stack_kibibytes, 256);
    if python().is_some() {
        // The engine (here Python's wasmtime, through the runner `lane`
        // carries) runs it with the program's folder as its own.
        let code = super::run::run_command(&file, Some("main"), "web", &[]);
        assert_eq!(status(code), status(std::process::ExitCode::SUCCESS));
    }
}

/// LN-2034: a recursion whose stated depth needs more call stack than the
/// target gives is refused (L1460), and builds for a target giving
/// enough.
#[test]
fn a_call_stack_larger_than_the_target_gives_is_refused() {
    let program = crate::tests_recursion::factorial("100_000", 5);
    let (checked, diags) = crate::front_end_formats(&program, &[], &[]);
    assert!(!diags.iter().any(|d| d.severity == Severity::Error));
    let built = super::build_full(&checked, "main", Vec::new()).unwrap();
    assert!(built.stack.calls > 100_000, "{:?}", built.stack);
    assert!(built.stack.bytes > 100_000 * super::stack::frame(1));
    let small = crate::project::Selected {
        name: "wasi-wasm32".into(),
        system: crate::native::target::Target::host(),
        memory_mebibytes: 1024,
        stack_kibibytes: super::DEFAULT_STACK_KIBIBYTES,
        at: None,
        wasm: true,
    };
    let d = super::fits(&built, &small).unwrap_err();
    assert_eq!(d.code, "L1460");
    assert!(d.message.contains("512 KiB"), "{}", d.message);
    let big = crate::project::Selected {
        stack_kibibytes: 1024 * 1024,
        ..small.clone()
    };
    assert!(super::fits(&built, &big).is_ok());
    let tight = crate::project::Selected {
        memory_mebibytes: 1,
        stack_kibibytes: 1024 * 1024,
        ..small
    };
    // The module's memory: the scratch words, the 64 KiB output buffer,
    // the data: more than nothing, less than 1 MiB here.
    assert!(super::fits(&built, &tight).is_ok());
    // Through the command, with no block: wasmtime's default stack.
    let dir = project("deep", &program, "");
    let file = dir.0.join("program.lane").display().to_string();
    let args: Vec<String> = [&file, "--main", "main", "--target", "wasi-wasm32"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        status(super::build_command(&args)),
        status(std::process::ExitCode::from(crate::diag::exit::COMPILE))
    );
}

/// The unproven checks of a trace, as `--checks none` lists them: each
/// one's code and position.
fn unproven_of(
    trace: &crate::native::listing::Trace,
) -> std::collections::BTreeSet<(&'static str, u32, u32)> {
    let (list, _) = crate::native::certify::unproven(trace, &[]);
    list.iter()
        .map(|u| (u.code, u.span.line, u.span.col))
        .collect()
}

/// LN-2403: a proven build of a module lists every check x86-64's lists,
/// for every program both build, at the same positions, since both
/// compile the IR's kept checks (R100): it never claims fewer. It may
/// list more: a store of text or an array whose lengths are known when
/// compiling keeps its fit check (L1011) in WebAssembly, where x86-64
/// leaves it out (LN-2404); those are counted, and must be L1011.
#[test]
fn a_proven_build_lists_the_checks_x86_64_lists() {
    use crate::tests as t;
    let mut programs: Vec<(&str, &str)> = OWN.to_vec();
    programs.extend([
        ("contexts_guards_and_calls", t::CONTEXTS_GUARDS_AND_CALLS),
        ("check_bounds", t::CHECK_BOUNDS),
        ("check_divide", t::CHECK_DIVIDE),
        ("check_zero", t::CHECK_ZERO),
        ("check_ordered", t::CHECK_ORDERED),
        ("if_and_while", t::IF_AND_WHILE),
        ("increments", t::INCREMENTS),
        ("compound_assignment", t::COMPOUND_ASSIGNMENT),
        ("bit_patterns", t::BIT_PATTERNS),
        ("bits_shift", t::BITS_SHIFT),
        ("array_results", t::ARRAY_RESULTS),
        ("array_copy", t::ARRAY_COPY),
        ("for_each_and_restarts", t::FOR_EACH_AND_RESTARTS),
        ("module_init_calls", t::MODULE_INIT_CALLS),
        ("pure_methods", t::PURE_METHODS),
        ("last_and_guards", t::LAST_AND_GUARDS),
    ]);
    let (mut compared, mut differ, mut extra) = (0, Vec::new(), 0);
    for (name, src) in programs {
        let (program, diags) = crate::front_end_formats(src, &[], &crate::tests::exact_format());
        if diags.iter().any(|d| d.severity == Severity::Error) {
            continue;
        }
        let files = vec![("program.lane".to_string(), src.to_string())];
        let Ok(w) = super::build_full(&program, "main", files.clone()) else {
            continue;
        };
        let Ok(x86) = crate::native::codegen::build_files_for(
            &program,
            "main",
            files,
            crate::native::target::Target::WindowsX64,
        ) else {
            continue;
        };
        compared += 1;
        let (a, b) = (unproven_of(&w.trace), unproven_of(&x86.listing.trace));
        let only_wasm: Vec<_> = a.difference(&b).collect();
        let only_x86: Vec<_> = b.difference(&a).collect();
        extra += only_wasm.len();
        if !only_x86.is_empty() || only_wasm.iter().any(|c| c.0 != "L1011") {
            differ.push(format!(
                "{name}: only in WebAssembly {only_wasm:?}; only on x86-64 {only_x86:?}"
            ));
        }
    }
    eprintln!("wasm: {compared} programs' unproven checks compared with x86-64's; {extra} fit checks (L1011) kept only in WebAssembly (LN-2404)");
    assert!(compared >= 10, "{compared}");
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// LN-2403: `lane build --target wasi-wasm32 --checks none` writes the
/// module only when no run-time check is left in its code.
#[test]
fn a_proven_module_is_written_only_when_no_check_is_left() {
    let dir = Dir::new("proven");
    let run = |name: &str, src: &str| -> (bool, bool) {
        let file = dir.0.join(format!("{name}.lane"));
        let out = dir.0.join(format!("{name}.wasm"));
        std::fs::write(&file, src).unwrap();
        let args: Vec<String> = [
            file.display().to_string(),
            "--target".into(),
            super::TARGET.into(),
            "--main".into(),
            "main".into(),
            "--checks".into(),
            "none".into(),
            "-o".into(),
            out.display().to_string(),
        ]
        .into();
        let code = super::build_command(&args);
        (
            status(code) == status(std::process::ExitCode::SUCCESS),
            out.exists(),
        )
    };
    let clean = "procedure main(void) {
    variable total__count_i range 0 .. 100__count_i := 0;
    start loop_sum if loop_sum.restarts() < 10__count_i {
        total__count_i := total__count_i + 1__count_i;
        restart loop_sum;
    } end loop_sum;
    write_output(\"{total__count_i}\\n\");
    return;
} end main;
";
    assert_eq!(run("clean", clean), (true, true));
    let unproven = "function square__count_i(n__count_i range 0 .. 1_000_000_000__count_i) range 0 .. 100__count_i {
    return n__count_i * n__count_i;
} end square__count_i;
procedure main(void) {
    write_output(\"{square__count_i(3__count_i)}\\n\");
    return;
} end main;
";
    assert_eq!(run("unproven", unproven), (false, false));
}

/// A 256-bit whole number (LN-1940) is refused with L1320, naming its
/// width, never built wrongly (LN-2453).
#[test]
fn a_256_bit_whole_number_is_refused() {
    let src = r#"procedure main(void) {
    variable big__count_i range 0 .. 1_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000__count_i := 1__count_i;
    big__count_i := big__count_i + 1__count_i;
    write_output("{big__count_i}\n");
    return;
} end main;
"#;
    let recipes: [crate::Recipe; 0] = [];
    let (program, diags) = crate::front_end_formats(src, &recipes, &crate::tests::exact_format());
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "{diags:#?}"
    );
    let files = vec![("program.lane".to_string(), src.to_string())];
    let d = super::build(&program, "main", files).expect_err("256 bits are refused");
    assert_eq!(d.code, "L1320");
    assert!(d.message.contains("256-bit"), "{}", d.message);
}
