//! `lane taste` (Taster, structural coverage) through the real binary:
//! instrumented runs behave exactly as `lane run`, and coverage from
//! several runs combines through `.taste` files.

use std::path::{Path, PathBuf};
use std::process::Command;

/// `lane <args>` in `dir`: (stdout, stderr, exit code).
fn lane(dir: &Path, args: &[&str]) -> (String, String, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run lane");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

// The project folders, each published as its own repository: absent
// from the published `lane` repository, so skipped there.
#[allow(dead_code)]
#[path = "../src/test_projects.rs"]
mod test_projects;

/// A fresh folder, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("lane-taste-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Every AoC day except those that use the MD5 module (2015 day 4, 2016
/// days 5 and 14: millions of hashes, too slow on the VM), with each of its `example` and
/// `solve` procedures: `lane taste` prints exactly what `lane run` prints,
/// on both streams, and exits with the same code. A day whose input is
/// missing (inputs are personal and not in the repository) fails the same
/// way under both.
#[test]
fn taste_runs_every_aoc_day_exactly_like_run() {
    let Some(root) = test_projects::project_dir("advent-of-code") else {
        return;
    };
    let reports = Folder::new("aoc");
    let mut jobs: Vec<(PathBuf, String, &str)> = Vec::new();
    for year in ["2015", "2016"] {
        let dir = root.join(year);
        let mut days: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                let name = p.file_name().unwrap().to_string_lossy();
                name.starts_with("day")
                    && name.ends_with(".lane")
                    && !std::fs::read_to_string(p)
                        .unwrap()
                        .contains("use local common::md5")
            })
            .collect();
        days.sort();
        for day in days {
            let source = std::fs::read_to_string(&day).unwrap();
            for entry in ["example", "solve"] {
                if source.contains(&format!("procedure {entry}(void)")) {
                    jobs.push((day.clone(), year.to_string(), entry));
                }
            }
        }
    }
    assert!(jobs.len() >= 50, "found only {} runs", jobs.len());
    let failures = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some((day, year, entry)) = jobs.get(k) else {
                    break;
                };
                let dir = day.parent().unwrap();
                let file = day.file_name().unwrap().to_str().unwrap();
                let name = format!("{year}-{file}-{entry}");
                let report = reports.0.join(format!("{name}.txt"));
                let report = report.to_str().unwrap();
                let run = lane(dir, &["run", file, "--main", entry]);
                let taste = lane(dir, &["taste", file, "--main", entry, "--output", report]);
                let text = std::fs::read_to_string(report).unwrap_or_default();
                let mut f = failures.lock().unwrap();
                if run != taste {
                    f.push(format!("{name}: lane run {run:?}\nlane taste {taste:?}"));
                } else if !text.contains("\nSummary\n") || !text.contains(file) {
                    f.push(format!("{name}: no report:\n{text}"));
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

const PROGRAM: &str = "constant LIMIT__COUNT_I := 160__count_i;
constant FAST__COUNT_I := 170__count_i;
constant SLOW__COUNT_I := 100__count_i;

function warn__flag(speed__count_i range 0 .. 400__count_i, flaps__flag, slats__flag) {
    return (speed__count_i > LIMIT__COUNT_I) and (flaps__flag or slats__flag);
} end warn__flag;

procedure t1(void) {
    show(warn__flag(FAST__COUNT_I, true, false));
    return;
} end t1;

procedure t2(void) {
    show(warn__flag(SLOW__COUNT_I, true, true));
    return;
} end t2;

procedure t3(void) {
    show(warn__flag(FAST__COUNT_I, false, false));
    return;
} end t3;

procedure t4(void) {
    show(warn__flag(FAST__COUNT_I, false, true));
    return;
} end t4;

// A flag has no default format in a hole (LN-253).
procedure show(shown__flag) {
    start context_show if shown__flag {
        write_output(\"true\\n\");
        leave context_show;
    } else {
        write_output(\"false\\n\");
        leave context_show;
    } end context_show;
    return;
} end show;
";

#[test]
fn coverage_accumulates_across_runs() {
    let dir = Folder::new("runs");
    let d = dir.0.as_path();
    std::fs::write(d.join("main.lane"), PROGRAM).unwrap();
    for (t, out) in [("t1", "true"), ("t2", "false"), ("t3", "false")] {
        let save = format!("{t}.taste");
        let (stdout, _, code) = lane(
            d,
            &[
                "taste",
                "main.lane",
                "--main",
                t,
                "--save",
                &save,
                "--report",
                "none",
            ],
        );
        assert_eq!((stdout.trim(), code), (out, 0));
    }
    // Three runs: C not shown yet, and the report says what would show it.
    let (_, report, code) = lane(
        d,
        &[
            "taste",
            "merge",
            "t1.taste",
            "t2.taste",
            "t3.taste",
            "--save",
            "all.taste",
        ],
    );
    assert_eq!(code, 0, "{report}");
    assert!(report.contains("program main.lane, 3 runs"), "{report}");
    assert!(report.contains("MC/DC 2 of 3"), "{report}");
    let c = report
        .lines()
        .find(|l| l.contains("C  slats__flag"))
        .unwrap_or_default();
    assert!(
        c.starts_with("                  !!")
            && c.ends_with("NOT SHOWN: add T F T -> T  (pairs with #3)"),
        "{report}"
    );
    // A fourth run added to the merged file, reported as JSON.
    let (stdout, _, code) = lane(
        d,
        &[
            "taste",
            "main.lane",
            "--main",
            "t4",
            "--load",
            "all.taste",
            "--report",
            "json",
            "--output",
            "r.json",
        ],
    );
    assert_eq!((stdout.trim(), code), ("true", 0));
    let json = std::fs::read_to_string(d.join("r.json")).unwrap();
    assert!(json.starts_with("{\"tool\":\"lane taste\""), "{json}");
    assert!(json.contains("\"runs\":4"), "{json}");
    assert!(
        json.contains("\"summary\":{\"statements\":{\"covered\":15,\"total\":15},\"decisions\":{\"covered\":16,\"total\":16},\"mcdc\":{\"covered\":4,\"total\":4}}"),
        "{json}"
    );
    // Report only, from saved runs, listing only the gaps.
    let (_, report, code) = lane(d, &["taste", "main.lane", "--load", "t1.taste", "--gaps"]);
    assert_eq!(code, 0);
    assert!(
        report.contains("#####      show(warn__flag(SLOW__COUNT_I, true, true));"),
        "{report}"
    );
    assert!(!report.contains("LIMIT__COUNT_I := 160"), "{report}");
    // A changed program can't take old coverage.
    std::fs::write(d.join("main.lane"), format!("{PROGRAM}\n")).unwrap();
    let (_, err, code) = lane(d, &["taste", "merge", "t1.taste", "t2.taste"]);
    assert_eq!(code, 66);
    assert!(err.contains("`main.lane` has changed"), "{err}");
    // Stage 0 programs take no arguments.
    let (_, _, code) = lane(d, &["taste", "main.lane", "--main", "t1", "--", "x"]);
    assert_eq!(code, 64);
}

#[test]
fn a_failing_run_keeps_its_exit_code_and_counts_the_failed_check() {
    let dir = Folder::new("fail");
    let d = dir.0.as_path();
    std::fs::write(
        d.join("main.lane"),
        "constant PAST_END__COUNT_I := 2__count_i;

procedure main(void) {
    variable a__count_i[2__count_i] range 0 .. 9__count_i := { all := 0 };
    variable k__count_i range 0 .. 9__count_i := PAST_END__COUNT_I;
    write_output(\"{a__count_i[first + k__count_i]}\");
    write_output(\"\\n\");
    return;
} end main;
",
    )
    .unwrap();
    let run = lane(d, &["run", "main.lane", "--main", "main"]);
    let taste = lane(
        d,
        &["taste", "main.lane", "--main", "main", "--output", "r.txt"],
    );
    assert_eq!(run, taste);
    assert_eq!(run.2, 70);
    let report = std::fs::read_to_string(d.join("r.txt")).unwrap();
    assert!(report.contains("failed: main.lane:6:"), "{report}");
    assert!(report.contains("#####      return;"), "{report}");
}

/// `lane taste --native` (LN-2390): the native executable, measured,
/// prints what `lane run` prints and exits the same; its `.taste` file is
/// the VM's for the same run, byte for byte, and loads and merges with
/// VM runs.
#[test]
fn native_runs_save_load_and_merge_with_vm_runs() {
    let dir = Folder::new("native");
    let d = dir.0.as_path();
    std::fs::write(d.join("main.lane"), PROGRAM).unwrap();
    for (t, out) in [("t1", "true"), ("t2", "false")] {
        let vm_save = format!("{t}.vm.taste");
        let native_save = format!("{t}.native.taste");
        let vm = lane(
            d,
            &[
                "taste",
                "main.lane",
                "--main",
                t,
                "--save",
                &vm_save,
                "--report",
                "none",
            ],
        );
        let native = lane(
            d,
            &[
                "taste",
                "main.lane",
                "--main",
                t,
                "--native",
                "--save",
                &native_save,
                "--report",
                "none",
            ],
        );
        assert_eq!(vm, native, "{t}");
        assert_eq!((native.0.trim(), native.2), (out, 0));
        assert_eq!(
            std::fs::read_to_string(d.join(&vm_save)).unwrap(),
            std::fs::read_to_string(d.join(&native_save)).unwrap(),
            "{t}"
        );
    }
    // A native run added to a VM run's file, and a VM run to a native's.
    let (stdout, report, code) = lane(
        d,
        &[
            "taste",
            "main.lane",
            "--main",
            "t3",
            "--native",
            "--load",
            "t1.vm.taste",
            "--load",
            "t2.native.taste",
            "--save",
            "three.taste",
        ],
    );
    assert_eq!((stdout.trim(), code), ("false", 0), "{report}");
    assert!(report.contains("program main.lane, 3 runs"), "{report}");
    assert!(report.contains("MC/DC 2 of 3"), "{report}");
    let (_, merged, code) = lane(
        d,
        &[
            "taste",
            "merge",
            "t1.native.taste",
            "t2.vm.taste",
            "three.taste",
        ],
    );
    assert_eq!(code, 0, "{merged}");
    assert!(merged.contains("program main.lane, 5 runs"), "{merged}");
    // `--native` runs the program, so it needs `--main`.
    let (_, err, code) = lane(
        d,
        &["taste", "main.lane", "--native", "--load", "t1.vm.taste"],
    );
    assert_eq!(code, 64, "{err}");
    // No executable is left beside the program.
    let left: Vec<_> = std::fs::read_dir(d)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".taste-"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// A native run a check stops: `lane run`'s output, error report and
/// exit status, and the failed check counted as on the VM.
#[test]
fn a_native_run_a_check_stops_counts_the_failed_check() {
    let dir = Folder::new("native-fail");
    let d = dir.0.as_path();
    std::fs::write(
        d.join("main.lane"),
        "constant PAST_END__COUNT_I := 2__count_i;

procedure main(void) {
    variable a__count_i[2__count_i] range 0 .. 9__count_i := { all := 0 };
    variable k__count_i range 0 .. 9__count_i := PAST_END__COUNT_I;
    write_output(\"{a__count_i[first + k__count_i]}\");
    write_output(\"\\n\");
    return;
} end main;
",
    )
    .unwrap();
    let run = lane(d, &["run", "main.lane", "--main", "main"]);
    let taste = lane(
        d,
        &[
            "taste",
            "main.lane",
            "--main",
            "main",
            "--native",
            "--output",
            "n.txt",
            "--save",
            "n.taste",
        ],
    );
    assert_eq!(run, taste);
    assert_eq!(run.2, 70);
    lane(
        d,
        &[
            "taste",
            "main.lane",
            "--main",
            "main",
            "--output",
            "v.txt",
            "--save",
            "v.taste",
        ],
    );
    let report = std::fs::read_to_string(d.join("n.txt")).unwrap();
    assert!(report.contains("failed: main.lane:6:"), "{report}");
    assert_eq!(report, std::fs::read_to_string(d.join("v.txt")).unwrap());
    assert_eq!(
        std::fs::read_to_string(d.join("n.taste")).unwrap(),
        std::fs::read_to_string(d.join("v.taste")).unwrap()
    );
}

/// `lane taste --native --object` (LN-2392): the report gains the
/// object-code section, and nothing else changes.
#[test]
fn native_object_coverage_reports_the_executables_branches() {
    let dir = Folder::new("object");
    let d = dir.0.as_path();
    std::fs::write(d.join("main.lane"), PROGRAM).unwrap();
    let vm = lane(
        d,
        &["taste", "main.lane", "--main", "t1", "--save", "v.taste"],
    );
    let object = lane(
        d,
        &[
            "taste",
            "main.lane",
            "--main",
            "t1",
            "--native",
            "--object",
            "--save",
            "o.taste",
        ],
    );
    assert_eq!((&vm.0, vm.2), (&object.0, object.2));
    assert!(object.1.starts_with(&vm.1), "{}", object.1);
    assert!(
        object
            .1
            .contains("Object code: the conditional jumps of the native executable"),
        "{}",
        object.1
    );
    assert!(object.1.contains("main.lane:6 "), "{}", object.1);
    assert!(
        object.1.contains("no source decision accounts for"),
        "{}",
        object.1
    );
    assert_eq!(
        std::fs::read_to_string(d.join("v.taste")).unwrap(),
        std::fs::read_to_string(d.join("o.taste")).unwrap()
    );
    let (_, err, code) = lane(d, &["taste", "main.lane", "--main", "t1", "--object"]);
    assert_eq!(code, 64, "{err}");
}

/// LN-361 under `lane taste --native`: a failed write to standard output
/// stops the executable with exit status 1, as `lane run`, and the counts
/// of the run so far are still written and read.
#[test]
fn a_native_run_whose_output_fails_keeps_its_counts() {
    let dir = Folder::new("native-pipe");
    let d = dir.0.as_path();
    std::fs::write(
        d.join("main.lane"),
        "constant TIMES__COUNT_I := 200_000__count_i;
procedure main(void) {
    start loop_write if loop_write.restarts() < TIMES__COUNT_I {
        write_output(\"a line of output\\n\");
        restart loop_write;
    } end loop_write;
    write_error(\"finished\\n\");
    return;
} end main;
",
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args([
            "taste",
            "main.lane",
            "--main",
            "main",
            "--native",
            "--report",
            "none",
            "--save",
            "n.taste",
        ])
        .current_dir(d)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("start");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("wait");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!((out.status.code(), err.as_ref()), (Some(1), ""));
    let (_, report, code) = lane(
        d,
        &[
            "taste",
            "main.lane",
            "--load",
            "n.taste",
            "--report",
            "text",
        ],
    );
    assert_eq!(code, 0, "{report}");
    assert!(report.contains("program main.lane, 1 run\n"), "{report}");
    // The loop ran, and the run stopped inside it.
    assert!(report.contains("#####"), "{report}");
}

/// `lane taste --native` (LN-2390) on every AoC day's `example` (those
/// that use the MD5 module aside, too slow on the VM): the same output,
/// errors and exit code as on the VM, and the same counts, byte for byte
/// in the `.taste` file.
#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
#[test]
fn native_taste_counts_every_aoc_example_as_the_vm() {
    let Some(root) = test_projects::project_dir("advent-of-code") else {
        return;
    };
    let saves = Folder::new("aoc-native");
    let mut jobs: Vec<(PathBuf, String)> = Vec::new();
    for year in ["2015", "2016"] {
        let mut days: Vec<PathBuf> = std::fs::read_dir(root.join(year))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                let name = p.file_name().unwrap().to_string_lossy();
                name.starts_with("day") && name.ends_with(".lane") && {
                    let source = std::fs::read_to_string(p).unwrap();
                    !source.contains("use local common::md5")
                        && source.contains("procedure example(void)")
                }
            })
            .collect();
        days.sort();
        jobs.extend(days.into_iter().map(|d| (d, year.to_string())));
    }
    assert!(jobs.len() >= 30, "found only {} days", jobs.len());
    let failures = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some((day, year)) = jobs.get(k) else {
                    break;
                };
                let dir = day.parent().unwrap();
                let file = day.file_name().unwrap().to_str().unwrap();
                let name = format!("{year}-{file}");
                let save = |engine: &str| saves.0.join(format!("{name}.{engine}.taste"));
                let (vm_save, native_save) = (save("vm"), save("native"));
                let args = |path: &Path| {
                    [
                        "taste",
                        file,
                        "--main",
                        "example",
                        "--report",
                        "none",
                        "--save",
                        path.to_str().unwrap(),
                    ]
                    .map(str::to_string)
                };
                let vm = lane(dir, &args(&vm_save).each_ref().map(String::as_str));
                let mut native_args = args(&native_save).to_vec();
                native_args.push("--native".into());
                let native_args: Vec<&str> = native_args.iter().map(String::as_str).collect();
                let native = lane(dir, &native_args);
                let mut f = failures.lock().unwrap();
                if vm != native {
                    f.push(format!("{name}: VM {vm:?}\nnative {native:?}"));
                } else if std::fs::read(&vm_save).ok() != std::fs::read(&native_save).ok() {
                    f.push(format!("{name}: the .taste files differ"));
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The units and choices of the coupling test's system.
const COUPLING_RECIPE: &str = "unit microseconds;
unit milliseconds equals 1_000 * microseconds;
unit release_microseconds is reading of microseconds;
unit rpm;

choice gear {
    LOW__GEAR,
    HIGH__GEAR,
}
";

/// A test program's coupling between tasks (LN-2380): `lane taste` on a
/// scenario runs it as `lane run` does, and counts that each connection
/// was written and then read by each reader, each task released, each
/// channel sent with room and when full, and `received` giving `null`; a
/// zero is a gap, marked as an MC/DC gap is, and the counts merge through
/// `.taste` files.
#[test]
fn taste_counts_a_test_programs_coupling() {
    let bakery = "program sys {
    clock: release_microseconds,
}

program test {
    tests: sys,
    main: scenario__check_status,
}

shared speed__rpm_i_shared {
    program: sys,
    initial: 0,
    outside: true,
}

shared gear__gear_shared {
    program: sys,
    initial: START__GEAR,
}

shared fast__flag_shared {
    program: sys,
    initial: false,
}

channel ticks__count_i_channel {
    program: sys,
    capacity: 3,
}

channel events__count_i_channel {
    program: sys,
    capacity: 2,
}

task shifter {
    program: sys,
    step: shifted__count_i,
    initial: 0,
    every: 2__milliseconds_i,
    deadline: 2__milliseconds_i,
    budget: 10__microseconds_i,
}

task counter {
    program: sys,
    step: counted,
    every: 3__milliseconds_i,
    offset: 1__milliseconds_i,
    deadline: 3__milliseconds_i,
    budget: 10__microseconds_i,
}

task listener {
    program: sys,
    step: heard__count_i,
    initial: 0,
    on: events__count_i_channel,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}
";
    let source = "constant LIMIT__RPM_I := 3_000__rpm_i;
constant START__GEAR := LOW__GEAR;
constant MOST__COUNT_I := 1_000__count_i;

procedure shifted__count_i(old__count_i range 0 .. 1_000__count_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i,
        gear__gear_shared,
        fast__flag_shared,
        ticks__count_i_channel range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    constant SPEED__RPM_I := latest(speed__rpm_i_shared);
    start context_gear if SPEED__RPM_I > LIMIT__RPM_I {
        publish(gear__gear_shared, HIGH__GEAR);
        publish(fast__flag_shared, true);
        leave context_gear;
    } else {
        publish(gear__gear_shared, LOW__GEAR);
        publish(fast__flag_shared, false);
        leave context_gear;
    } end context_gear;
    send(ticks__count_i_channel, old__count_i);
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end shifted__count_i;

procedure counted(ticks__count_i_channel range 0 .. 1_000__count_i,
        events__count_i_channel range 0 .. 1_000__count_i, gear__gear_shared) {
    constant NOW__GEAR := latest(gear__gear_shared);
    constant FIRST__COUNT_I_N := received(ticks__count_i_channel);
    constant SECOND__COUNT_I_N := received(ticks__count_i_channel);
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    start context_first if FIRST__COUNT_I_N is not null {
        write_output(\"{NOW__RELEASE_MICROSECONDS_I}: took {FIRST__COUNT_I_N}\\n\");
        send(events__count_i_channel, FIRST__COUNT_I_N);
        leave context_first;
    } end context_first;
    start context_high if NOW__GEAR == HIGH__GEAR {
        write_output(\"{NOW__RELEASE_MICROSECONDS_I}: high\\n\");
        leave context_high;
    } end context_high;
    start context_second if SECOND__COUNT_I_N is null {
        write_output(\"{NOW__RELEASE_MICROSECONDS_I}: nothing more\\n\");
        leave context_second;
    } end context_second;
    return;
} end counted;

procedure heard__count_i(old__count_i range 0 .. 1_000__count_i,
        tick__count_i range 0 .. 1_000__count_i,
        events__count_i_channel range 0 .. 1_000__count_i,
        fast__flag_shared) range 0 .. 1_000__count_i {
    constant FAST__FLAG := latest(fast__flag_shared);
    constant LOST__COUNT_I := events__count_i_channel.dropped();
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: heard {tick__count_i}, {LOST__COUNT_I} lost, {old__count_i} before\\n\");
    start context_fast if FAST__FLAG {
        write_output(\"fast\\n\");
        leave context_fast;
    } end context_fast;
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end heard__count_i;
";
    let test = "constant FAST__RPM_I := 4_000__rpm_i;
constant SLOW__RPM_I := 1_000__rpm_i;
constant SHIFT__RELEASE_MICROSECONDS_I := 5_000__release_microseconds_i;
constant BACK__RELEASE_MICROSECONDS_I := 9_000__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 14_000__release_microseconds_i;

procedure scenario__check_status(speed__rpm_i_shared range 0 .. 9_000__rpm_i,
        gear__gear_shared, fast__flag_shared,
        ticks__count_i_channel range 0 .. 1_000__count_i) {
    variable status__check_status := FAILED__CHECK_STATUS;
    watch(gear__gear_shared);
    watch(fast__flag_shared);
    watch(ticks__count_i_channel);
    run_until(SHIFT__RELEASE_MICROSECONDS_I);
    publish(speed__rpm_i_shared, FAST__RPM_I);
    run_until(BACK__RELEASE_MICROSECONDS_I);
    publish(speed__rpm_i_shared, SLOW__RPM_I);
    run_until(END__RELEASE_MICROSECONDS_I);
    start context_seen if latest(gear__gear_shared) == HIGH__GEAR {
        status__check_status := PASSED__CHECK_STATUS;
        leave context_seen;
    } end context_seen;
    return status__check_status;
} end scenario__check_status;
";
    let recipe = format!(
        "{COUPLING_RECIPE}\nchoice check_status {{\n    PASSED__CHECK_STATUS,\n    FAILED__CHECK_STATUS,\n}}\n\nencoding check_status exit_code {{\n    PASSED__CHECK_STATUS := 0,\n    FAILED__CHECK_STATUS := 3,\n}}\n"
    );
    let dir = Folder::new("coupling");
    std::fs::write(dir.0.join("lane.bakery"), bakery).unwrap();
    std::fs::write(dir.0.join("sys.recipe"), recipe).unwrap();
    std::fs::write(dir.0.join("sys.lane"), source).unwrap();
    std::fs::write(dir.0.join("test.lane"), test).unwrap();
    let run = lane(&dir.0, &["run", "test.lane"]);
    let (out, err, code) = lane(
        &dir.0,
        &[
            "taste",
            "test.lane",
            "--main",
            "scenario__check_status",
            "--save",
            "one.taste",
        ],
    );
    // As `lane run`: the same output and exit status.
    assert_eq!((out.as_str(), code), (run.0.as_str(), run.2), "{err}");
    assert!(err.contains("Coupling between tasks"), "{err}");
    if std::env::var_os("LANE_SHOW_COUPLING").is_some() {
        eprintln!("{err}");
    }
    for seen in [
        "`shifter` released (every 2000)",
        "`listener` released (on events__count_i_channel)",
        "`gear__gear_shared` read by `counter` after a write",
        "`ticks__count_i_channel` `received` by `counter` gave `null`",
        "`events__count_i_channel` item received by `listener`",
        "`ticks__count_i_channel` sent with room",
    ] {
        let line = err
            .lines()
            .find(|l| l.contains(seen))
            .unwrap_or_else(|| panic!("{seen}: {err}"));
        assert!(line.starts_with("   "), "{line}");
    }
    // The scenario writes the speed from outside, so it is seen; no
    // channel ever fills.
    let gap = err
        .lines()
        .find(|l| l.contains("`events__count_i_channel` sent when full"))
        .unwrap_or_else(|| panic!("{err}"));
    assert!(gap.starts_with("!!") && gap.ends_with("NOT SEEN"), "{gap}");
    assert!(err.contains("  coupling: "), "{err}");
    let saved = std::fs::read_to_string(dir.0.join("one.taste")).unwrap();
    assert!(saved.contains("coupling 0 released shifter 7\n"), "{saved}");
    // Two runs, merged: every count doubles.
    let (_, err2, _) = lane(
        &dir.0,
        &[
            "taste",
            "test.lane",
            "--load",
            "one.taste",
            "--load",
            "one.taste",
            "--save",
            "two.taste",
            "--report",
            "json",
        ],
    );
    assert!(err2.contains("\"coupling\":{\"covered\":"), "{err2}");
    let two = std::fs::read_to_string(dir.0.join("two.taste")).unwrap();
    assert!(two.contains("coupling 0 released shifter 14\n"), "{two}");
}
