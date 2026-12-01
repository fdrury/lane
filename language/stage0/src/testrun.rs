//! `lane test` (LN-1107): run a project's tests and say which pass.
//!
//! A test is a start the bakery names as one, `test_check:
//! check__verdict,` in a program's block, or the scenario of a test
//! program (`tests: idle_speed,` with `main: idled,`, LN-1265) and each of
//! its `test_<name>` starts. A test passes when it ends normally with exit
//! code 0: a start that gives a status passes when its status's exit code
//! is 0 (R122), and one that gives none passes unless it stops (a run-time
//! check, L10xx). Each runs on the VM, as `lane run` runs it, in its own
//! file's folder, with no arguments and nothing on standard input; what it
//! writes is shown only when it fails.
//!
//! `lane test` runs every test of the project whose bakery is at or above
//! the current folder; `lane test 2026` the tests of the programs in that
//! folder, and `lane test 2026/day07.lane` that program's. A path that
//! holds no test is an error, not a pass, so a misspelt path never passes.
//!
//! How others do it: `cargo test` runs a package's `#[test]` functions and
//! its `tests/` programs, `go test` the `TestXxx` functions of a package's
//! `_test.go` files, both found by their names; npm runs the one command
//! its `scripts.test` names; GNAT's project files list mains, and its
//! tests are a separate harness (`gnattest`). Lane finds no test by its
//! name: the bakery names each, as it names each program's main (R45).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::bakery;
use crate::diag::{self, Severity};
use crate::project;

/// What `lane test` exits with when a test fails, as `go test` does: the
/// tests ran, and one didn't pass.
pub const FAILED: u8 = 1;

/// One test to run: its program's block and the start.
struct Test {
    program: bakery::Program,
    /// The start's short name (`main` for a test program's scenario).
    name: String,
    procedure: String,
}

/// `lane test [<file.lane> | <folder>]...`.
pub fn command(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a.starts_with('-')) {
        eprintln!("usage: lane test [<file.lane> | <folder>]...");
        return ExitCode::from(diag::exit::USAGE);
    }
    let given: Vec<PathBuf> = args.iter().map(PathBuf::from).collect();
    for g in &given {
        if !g.exists() {
            eprintln!("lane test: there is no `{}`", g.display());
            return ExitCode::from(diag::exit::NO_INPUT);
        }
    }
    // The project: the bakery at or above the first path, or the current
    // folder.
    let from = match given.first() {
        Some(g) if g.is_file() => match g.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        },
        Some(g) => g.clone(),
        None => PathBuf::from("."),
    };
    let Some(root) = find_root(&from) else {
        eprintln!(
            "lane test: no `{}` at or above `{}`: the tests are the ones a project's bakery names, `test_check: check__verdict,` in a `program` block (LN-1107)",
            project::BAKERY,
            from.display()
        );
        return ExitCode::from(diag::exit::USAGE);
    };
    let bakery_file = shown(&root, project::BAKERY).display().to_string();
    let text = match std::fs::read_to_string(root.join(project::BAKERY)) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot read `{bakery_file}`: {e}");
            return ExitCode::from(diag::exit::NO_INPUT);
        }
    };
    let (b, diags) = bakery::parse(&text);
    if diags.iter().any(|d| d.severity == Severity::Error) {
        for d in &diags {
            eprint!("{}", diag::render_human(d, &bakery_file, &text));
        }
        return ExitCode::from(diag::exit::COMPILE);
    }
    // The paths, as the bakery's programs' files are compared with them.
    let wanted: Vec<PathBuf> = given
        .iter()
        .filter_map(|g| std::fs::canonicalize(g).ok())
        .collect();
    let mut tests = Vec::new();
    let mut covered = vec![false; wanted.len()];
    for p in &b.programs {
        let file = std::fs::canonicalize(root.join(p.file())).ok();
        let inside = |w: &PathBuf| file.as_ref().is_some_and(|f| f.starts_with(w));
        if !wanted.is_empty() && !wanted.iter().any(inside) {
            continue;
        }
        let named = p.tests();
        for (k, w) in wanted.iter().enumerate() {
            if inside(w) && !named.is_empty() {
                covered[k] = true;
            }
        }
        for (name, procedure) in named {
            tests.push(Test {
                program: p.clone(),
                name,
                procedure,
            });
        }
    }
    if let Some(k) = covered.iter().position(|c| !c) {
        eprintln!(
            "lane test: `{}` holds no test: name one in the program's bakery block, `test_check: check__verdict,` (LN-1107)",
            given[k].display()
        );
        return ExitCode::from(diag::exit::USAGE);
    }
    if tests.is_empty() {
        eprintln!(
            "lane test: `{bakery_file}` names no test: name one in a program's block, `test_check: check__verdict,` (LN-1107)"
        );
        return ExitCode::from(diag::exit::USAGE);
    }
    let mut failed = 0usize;
    let mut loaded: Option<(String, Result<project::Loaded, String>)> = None;
    for t in &tests {
        let shown = shown(&root, &t.program.file());
        let path = root.join(t.program.file());
        let id = t.program.shown();
        if loaded.as_ref().is_none_or(|(at, _)| *at != id) {
            loaded = Some((id.clone(), load(&path, &shown)));
        }
        let Some((_, program)) = &loaded else {
            unreachable!("loaded above")
        };
        let command = format!("{} --main {}", shown.display(), t.name);
        match program {
            Err(why) => {
                failed += 1;
                println!("FAILED  {command}: it doesn't compile");
                print!("{}", indented(why));
            }
            Ok(l) => match run(l, &t.procedure, &path) {
                Ok(()) => println!("ok      {command}"),
                Err(why) => {
                    failed += 1;
                    println!("FAILED  {command}");
                    print!("{}", indented(&why));
                }
            },
        }
    }
    let passed = tests.len() - failed;
    let noun = if tests.len() == 1 { "test" } else { "tests" };
    println!("{} {noun}: {passed} passed, {failed} failed", tests.len());
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(FAILED)
    }
}

/// The nearest folder at or above `from` with a bakery.
fn find_root(from: &Path) -> Option<PathBuf> {
    let mut at = std::fs::canonicalize(from).ok()?;
    loop {
        if at.join(project::BAKERY).is_file() {
            return Some(at);
        }
        at = at.parent()?.to_path_buf();
    }
}

/// `file`, a path from the project's `root` with `/` between its parts, as
/// seen from the current folder: `2026/day07.lane` from the root,
/// `day07.lane` from `2026`, `../2026/day07.lane` from `2015`, so each
/// line `lane test` prints can be run as it is written.
fn shown(root: &Path, file: &str) -> PathBuf {
    let Ok(here) = std::fs::canonicalize(".") else {
        return root.join(file);
    };
    let slashed = |p: &Path| -> String {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    };
    if let Ok(down) = root.join(file).strip_prefix(&here) {
        return PathBuf::from(slashed(down));
    }
    match here.strip_prefix(root) {
        Ok(up) => PathBuf::from(format!("{}{file}", "../".repeat(up.components().count()))),
        Err(_) => root.join(file),
    }
}

/// A program loaded and checked, or its errors, rendered.
fn load(path: &Path, shown: &Path) -> Result<project::Loaded, String> {
    let source = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read `{}`: {e}\n", shown.display()))?;
    let loaded = project::load_with(shown, &source, &project::Options::default())
        .map_err(|e| format!("{e}\n"))?;
    if loaded.diags.iter().any(|d| d.severity == Severity::Error) {
        return Err(loaded
            .diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| loaded.sources.render(d))
            .collect());
    }
    Ok(loaded)
}

/// Run one test on the VM: Ok when it ends normally with exit code 0,
/// else what it wrote and why it failed.
fn run(loaded: &project::Loaded, procedure: &str, path: &Path) -> Result<(), String> {
    let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let result = {
        let process = crate::process::Process::new(
            Vec::new(),
            Box::new(std::io::empty()),
            Box::new(&mut err),
        );
        match (&loaded.tests, &loaded.system) {
            (Some(_), Some(system)) => crate::tasks::run::run_scenario(
                &loaded.program,
                system,
                procedure,
                base,
                &mut out,
                process,
            )
            .map_err(|e| vec![e.at_run_time()]),
            _ => crate::run_process(
                loaded.program.clone(),
                Vec::new(),
                procedure,
                base,
                &mut out,
                process,
            )
            .map(|(_, status)| status),
        }
    };
    let mut why = String::from_utf8_lossy(&out).into_owned();
    why.push_str(&String::from_utf8_lossy(&err));
    match result {
        Ok(0) => Ok(()),
        Ok(status) => {
            why.push_str(&format!("(exit code {status})\n"));
            Err(why)
        }
        Err(diags) => {
            for d in &diags {
                why.push_str(&loaded.sources.render(d));
            }
            Err(why)
        }
    }
}

/// `text` with each line indented, as a failed test's output is shown.
fn indented(text: &str) -> String {
    text.lines().map(|l| format!("    {l}\n")).collect()
}
