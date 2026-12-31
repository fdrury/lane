//! The README's debugger checks under LLDB (LN-1613, LN-1629), on
//! Windows: `values` and `fails` built with `--debug-info` (a PDB, which
//! LLDB reads with its native PDB reader, and the unwind tables) and with
//! `--debug-info=embedded` (DWARF), driven by `lldb -b`, and what LLDB
//! prints checked.
//!
//! Optional: skipped, with a note, where LLDB or the Python it needs isn't
//! here. LLVM's `lldb.exe` for Windows stops as it starts without
//! `python311.dll`, which it finds through PATH, and Python's standard
//! library, through PYTHONHOME. `LANE_LLDB` names `lldb.exe` (otherwise
//! LLVM's usual folder, then PATH); `LANE_LLDB_PYTHONHOME` names a Python
//! 3.11 folder (otherwise the newest 3.11 that `uv` installed, if any).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::codegen::DebugPlace;
use super::dwarf_tests::{build_placed_in, PROGRAMS};
use super::target::Target;

/// A Python 3.11 folder for LLDB: `LANE_LLDB_PYTHONHOME`, or the newest
/// `uv python install 3.11` put in `%APPDATA%\uv\python`.
fn python_home() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LANE_LLDB_PYTHONHOME") {
        return Some(PathBuf::from(p));
    }
    let root = PathBuf::from(std::env::var_os("APPDATA")?)
        .join("uv")
        .join("python");
    let mut found: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("cpython-3.11.") && n.contains("windows-x86_64"))
                && p.join("python311.dll").exists()
        })
        .collect();
    found.sort();
    found.pop()
}

/// `lldb.exe`, with PATH and PYTHONHOME set for it.
fn lldb() -> Command {
    let exe = std::env::var_os("LANE_LLDB")
        .map(PathBuf::from)
        .or_else(|| {
            let p = PathBuf::from(r"C:\Program Files\LLVM\bin\lldb.exe");
            p.exists().then_some(p)
        })
        .unwrap_or_else(|| PathBuf::from("lldb.exe"));
    let mut c = Command::new(exe);
    if let Some(home) = python_home() {
        let mut path = std::ffi::OsString::from(home.as_os_str());
        if let Some(old) = std::env::var_os("PATH") {
            path.push(";");
            path.push(old);
        }
        c.env("PATH", path).env("PYTHONHOME", &home);
    }
    c
}

/// LLDB's output (both streams) for `commands` on `exe`, run in batch
/// mode, going on past a command that fails; `None` if LLDB doesn't
/// start. A session the backstop stops (`attempt`) is run again, up to
/// three times in all: on a loaded machine LLDB has been seen to print
/// `(lldb) run` and then nothing until stopped, though the same session
/// passes alone (LN-2063, LN-2171, LN-2307).
fn session(exe: &Path, commands: &[&str]) -> Option<String> {
    let mut last = None;
    for _ in 0..3 {
        match attempt(exe, commands)? {
            (text, true) => return Some(text),
            (text, false) => last = Some(text),
        }
    }
    last
}

/// One LLDB session: its output, and whether it ended by itself before
/// the backstop, five minutes, far above the time a session takes (well
/// under a minute alone).
fn attempt(exe: &Path, commands: &[&str]) -> Option<(String, bool)> {
    let mut c = lldb();
    c.arg("-b")
        .arg("-O")
        .arg("settings set interpreter.stop-command-source-on-error false");
    for k in commands {
        c.arg("-o").arg(k);
    }
    c.arg(exe)
        .current_dir(exe.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().ok()?;
    let start = Instant::now();
    let mut ended = true;
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > Duration::from_secs(300) {
            let _ = child.kill();
            ended = false;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let o = child.wait_with_output().ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    // LLDB that can't load Python says so and stops before reading a
    // command.
    if !text.contains("(lldb) target create") {
        return None;
    }
    Some((text, ended))
}

/// `program` built both ways into `dir`: `pdb/NAME.exe` with `NAME.pdb`
/// beside it, and `embedded/NAME.exe`, each with its source beside it.
fn write_builds(dir: &Path, program: usize) -> (PathBuf, PathBuf) {
    let p = &PROGRAMS[program];
    let name = p.name;
    let mut exes = Vec::new();
    for (sub, place) in [
        (
            "pdb",
            DebugPlace::Separate {
                name: format!("{name}.pdb"),
            },
        ),
        ("embedded", DebugPlace::Embedded),
    ] {
        let d = dir.join(sub);
        std::fs::create_dir_all(&d).unwrap();
        // Built in that folder, as `lane build` names it: a path LLDB
        // reads as a Windows one (`/lane/build\values.lane`, the other
        // tests' folder, it reads as a POSIX path ending in
        // `build\values.lane`, and no breakpoint by file resolves).
        let (_, out) = build_placed_in(p, Target::WindowsX64, place, &d.to_string_lossy());
        let exe = d.join(format!("{name}.exe"));
        std::fs::write(&exe, &out.exe).unwrap();
        if let Some(pdb) = &out.debug_file {
            std::fs::write(d.join(format!("{name}.pdb")), pdb).unwrap();
        }
        std::fs::write(d.join(format!("{name}.lane")), p.src).unwrap();
        exes.push(exe);
    }
    let embedded = exes.pop().unwrap();
    (exes.pop().unwrap(), embedded)
}

fn expect(out: &str, what: &str, wanted: &[&str]) {
    for w in wanted {
        assert!(out.contains(w), "{what}: LLDB didn't show `{w}`:\n{out}");
    }
}

/// A breakpoint by file and line, by routine, the stack from there to the
/// entry point (through the PDB build's unwind tables, LN-1628, LN-1730),
/// the values, and stepping out; then a failed check's stack from
/// `fail`.
#[test]
fn lldb_runs_the_debugger_checks() {
    let dir = std::env::temp_dir().join(format!("lane-lldb-{}", std::process::id()));
    let (values_pdb, values_dwarf) = write_builds(&dir, 0);
    let (fails_pdb, fails_dwarf) = write_builds(&dir, 1);
    let probe = session(&values_pdb, &["version"]);
    let Some(_) = probe else {
        eprintln!(
            "note: LLDB or the Python 3.11 it needs is not here, so the LLDB checks are skipped \
             (LANE_LLDB, LANE_LLDB_PYTHONHOME)"
        );
        let _ = std::fs::remove_dir_all(&dir);
        return;
    };
    let in_twice = [
        "b values.lane:5",
        "run",
        "bt",
        "frame variable",
        "thread step-out",
        "kill",
    ];
    for (what, exe) in [
        ("values, PDB", &values_pdb),
        ("values, DWARF", &values_dwarf),
    ] {
        let out = session(exe, &in_twice).unwrap();
        expect(
            &out,
            what,
            &[
                "twice__metres_i(distance__metres_i=150) at values.lane:5",
                "`main at values.lane:35",
                "`start",
                "(long long) distance__metres_i = 150",
                "(long long) doubled__metres_i = 300",
                "stop reason = step out",
            ],
        );
    }
    // By routine: the first statement, not the first statement written
    // over several lines (LN-1731).
    let out = session(&values_dwarf, &["b main", "run", "kill"]).unwrap();
    expect(&out, "values, DWARF, b main", &["`main at values.lane:18"]);
    let out = session(
        &values_pdb,
        &[
            "b main",
            "b values.lane:34",
            "run",
            "continue",
            "frame variable",
            "kill",
        ],
    )
    .unwrap();
    expect(
        &out,
        "values, PDB, b main",
        &[
            "`main at values.lane:18",
            "(fixed_delta_0_05) level__metres_q = (stored = 47)",
        ],
    );
    // Each routine's code is one stretch, `main`'s too, though the
    // routines it calls are compiled at its calls (LN-1732): so in the PDB
    // build, which describes a routine's code from one start, `b main`
    // sets one location (LN-1631), `step` goes into a call, and anywhere
    // in `main` it has its values and a backtrace of the frames there
    // are (no frame at a small address, as LLDB made up for a stretch it
    // read as a routine's entry).
    let one_stretch = [
        (
            "values, PDB, all of main",
            &values_pdb,
            &[
                "b main",
                "b values.lane:36",
                "b values.lane:37",
                "run",
                "continue",
                "step",
                "bt",
                "continue",
                "frame variable",
                "bt",
                "kill",
            ][..],
            &[
                "Breakpoint 1: where = values.exe`main + ",
                "Breakpoint 2: where = values.exe`main + ",
                "Breakpoint 3: where = values.exe`main + ",
                "values.exe`total__count_i(counts__count_i=0x",
                "values.exe`main at values.lane:36",
                "(long long) distance__metres_i = 150",
            ][..],
        ),
        (
            "fails, PDB, all of main",
            &fails_pdb,
            &[
                "b main",
                "b fails.lane:9",
                "b fails.lane:10",
                "run",
                "continue",
                "step",
                "bt",
                "continue",
                "frame variable",
                "bt",
                "kill",
            ][..],
            &[
                "Breakpoint 1: where = fails.exe`main + ",
                "Breakpoint 2: where = fails.exe`main + ",
                "fails.exe`bumped__count_i(start__count_i=5, step__count_i=2) at fails.lane:2",
                "fails.exe`main at fails.lane:9",
                "(long long) small__count_i = 7",
            ][..],
        ),
    ];
    for (what, exe, commands, wanted) in one_stretch {
        let out = session(exe, commands).unwrap();
        expect(&out, what, wanted);
        assert!(
            !out.contains("locations."),
            "{what}: a breakpoint in two places:\n{out}"
        );
        assert!(
            !out.contains(": 0x000000000000"),
            "{what}: a frame that isn't there:\n{out}"
        );
    }
    let from_fail = ["b fail", "run", "bt", "kill"];
    for (what, exe) in [("fails, PDB", &fails_pdb), ("fails, DWARF", &fails_dwarf)] {
        let out = session(exe, &from_fail).unwrap();
        expect(
            &out,
            what,
            &[
                "`fail",
                "bumped__count_i(start__count_i=9, step__count_i=2) at fails.lane:2",
                "`main at fails.lane:9",
                "`start",
            ],
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What LN-1713, LN-1734, LN-1735 and LN-1703 changed, as LLDB shows it:
/// an array's length known only when running, read through the
/// artificial variable its count names (DWARF); the compile unit's
/// source file (PDB); a local not listed before its declaration where
/// its scope is several stretches (PDB); and an outcome, by its members
/// in the PDB's union, and by its member alone in DWARF, whose variant
/// part LLDB reads only in a Rust compile unit (LN-1761).
#[test]
fn lldb_shows_lengths_scopes_outcomes_and_the_compile_unit() {
    let dir = std::env::temp_dir().join(format!("lane-lldb2-{}", std::process::id()));
    let (values_pdb, values_dwarf) = write_builds(&dir, 0);
    let (outcomes_pdb, outcomes_dwarf) = write_builds(&dir, 3);
    if session(&values_pdb, &["version"]).is_none() {
        eprintln!(
            "note: LLDB or the Python 3.11 it needs is not here, so the LLDB checks are skipped"
        );
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let out = session(
        &values_dwarf,
        &[
            "b total__count_i",
            "b values.lane:38",
            "run",
            "frame variable counts__count_i",
            "continue",
            "frame variable -g greeting__text",
            "kill",
        ],
    )
    .unwrap();
    expect(
        &out,
        "values, DWARF, lengths",
        &[
            "(long long[]) counts__count_i = ([0] = 4, [1] = 5, [2] = 6)",
            "(unsigned char[]) greeting__text = \"hello\"",
        ],
    );
    let out = session(&values_pdb, &["image dump line-table values.lane"]).unwrap();
    expect(
        &out,
        "values, PDB, line table",
        &["Line table for", "values.lane:5"],
    );
    let stops = [
        "b outcomes.lane:2",
        "b outcomes.lane:14",
        "run",
        "frame variable",
        "continue",
        "frame variable",
        "kill",
    ];
    let out = session(&outcomes_pdb, &stops).unwrap();
    assert!(
        !out.contains("not available"),
        "outcomes, PDB: a local listed before its declaration:\n{out}"
    );
    expect(
        &out,
        "outcomes, PDB",
        &[
            "(long long) result__count_i = 5",
            "member = PAIR__PROBE_READ",
            "PAIR__PROBE_READ = (low__count_i = 3, high__count_i = 4)",
        ],
    );
    let out = session(&outcomes_dwarf, &stops).unwrap();
    expect(
        &out,
        "outcomes, DWARF",
        &["(probe_read) span__probe_read = (member = PAIR__PROBE_READ)"],
    );
    let _ = std::fs::remove_dir_all(&dir);
}
