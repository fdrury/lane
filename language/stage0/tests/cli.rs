//! Runs the real `lane` binary: `lane run` and `lane check` report each
//! diagnostic exactly once, for errors found when checking, warnings
//! beside a successful run, and errors found while running.

use std::path::PathBuf;
use std::process::Command;

/// A fresh folder holding `main.lane` with `source`, removed when dropped.
struct Program(PathBuf);

impl Program {
    fn new(name: &str, source: &str) -> Program {
        let dir = std::env::temp_dir().join(format!("lane-cli-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.lane"), source).unwrap();
        Program(dir)
    }

    fn file(&self) -> String {
        self.0.join("main.lane").display().to_string()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Standard error of `lane <args>`.
fn stderr_of(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(args)
        .output()
        .expect("run lane");
    String::from_utf8(out.stderr).unwrap()
}

fn count(text: &str, code: &str) -> usize {
    text.matches(&format!("[{code}]")).count()
}

#[test]
fn each_diagnostic_is_reported_once() {
    let cases = [
        (
            "check_error",
            "constant DOUBLING__COUNT_I := 2__count_i;\nfunction twice__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return x__count_i * DOUBLING__COUNT_I;\n} end twice__count_i;\nconstant SIX__COUNT_I := twice__count_i(3__count_i);\nprocedure main(void) {\n    write_output(missing__count_i + SIX__COUNT_I);\n    return;\n} end main;\n",
            "L0605",
        ),
        (
            "warning",
            "procedure main(void) {\n    variable Total__count_i range ? := 1__count_i;\n    write_output(\"{Total__count_i}\\n\");\n    return;\n} end main;\n",
            "L0902",
        ),
        (
            "run_error",
            "constant SIZE__COUNT_I := 2__count_i;\nprocedure main(void) {\n    variable a__count_i[SIZE__COUNT_I] range ? := { all := 0 };\n    variable k__count_i range 0 .. 9__count_i := SIZE__COUNT_I;\n    write_output(\"{a__count_i[first + k__count_i]}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n",
            "L1001",
        ),
    ];
    for (name, source, code) in cases {
        let p = Program::new(name, source);
        let file = p.file();
        let run = stderr_of(&["run", &file, "--main", "main"]);
        let headers: Vec<&str> = run
            .lines()
            .filter(|l| l.starts_with("error[") || l.starts_with("warning["))
            .collect();
        assert!(!headers.is_empty(), "{name}: no diagnostic:\n{run}");
        let mut seen = headers.clone();
        seen.sort();
        seen.dedup();
        assert_eq!(
            seen.len(),
            headers.len(),
            "{name}: a diagnostic is repeated:\n{run}"
        );
        assert_eq!(count(&run, code), 1, "{name}:\n{run}");
        // Check reports what `run` reports before running.
        if name != "run_error" {
            let check = stderr_of(&["check", &file]);
            let run = stderr_of(&["run", &file, "--main", "main"]);
            let headers = |t: &str| -> Vec<String> {
                t.lines()
                    .filter(|l| l.starts_with("error[") || l.starts_with("warning["))
                    .map(String::from)
                    .collect()
            };
            assert_eq!(headers(&run), headers(&check), "{name}");
        }
    }
}

/// `lane units` lists the recipes' units and every deliberate conversion
/// (`to_count`), and `lane check` reports a unit error once (R96).
#[test]
fn units_are_listed_and_checked() {
    let p = Program::new(
        "units",
        "procedure main(void) {\n    variable d__metres_i range ? := 7__metres_i;\n    write_output(to_count(d__metres_i));\n    variable far__metres_i range ? := d__metres_i * d__metres_i;\n    return;\n} end main;\n",
    );
    std::fs::write(
        p.0.join("units.recipe"),
        "unit metres;\nunit square_metres is metres * metres;\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(["units", &p.file()])
        .output()
        .expect("run lane");
    let listing = String::from_utf8(out.stdout).unwrap();
    assert!(
        listing.contains("square_metres  metres * metres"),
        "{listing}"
    );
    assert!(
        listing.contains(":3:18  to_count(d__metres_i)  strips metres (to count)"),
        "{listing}"
    );
    let check = stderr_of(&["check", &p.file()]);
    assert_eq!(count(&check, "L0713"), 1, "{check}");
    assert!(
        check.contains("is square_metres (metres × metres), but `far__metres_i` is metres"),
        "{check}"
    );
}

/// `--checks none` (R115, LN-1334): `lane check` and `lane build` list each
/// unproven run-time check (L0853) for a person or as JSON, and a build
/// that has one writes no executable; a development build is unchanged.
#[test]
fn proven_builds_refuse_unproven_checks() {
    let p = Program::new(
        "proven",
        "procedure main(void) {\n    variable n__count_i range 0 .. 9__count_i;\n    n__count_i := argument_count();\n    write_output(\"{n__count_i}\\n\");\n    return;\n} end main;\n",
    );
    let check = stderr_of(&["check", &p.file(), "--checks", "none", "--main", "main"]);
    assert!(
        check.contains("[L0853]: unproven range check (L1020)"),
        "{check}"
    );
    assert!(check.contains("proven build refused: "), "{check}");
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args([
            "check",
            &p.file(),
            "--checks",
            "none",
            "--main",
            "main",
            "--format",
            "json",
        ])
        .output()
        .expect("run lane");
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(json.contains("\"code\":\"L0853\""), "{json}");
    assert!(json.contains("\"line\":3"), "{json}");
    assert_eq!(out.status.code(), Some(65));
    let exe = p.0.join("proven.exe");
    let exe_arg = exe.display().to_string();
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args([
            "build",
            &p.file(),
            "--main",
            "main",
            "--checks",
            "none",
            "-o",
            &exe_arg,
        ])
        .output()
        .expect("run lane");
    let err = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(65), "{err}");
    assert!(err.contains("[L0853]"), "{err}");
    assert!(!exe.exists(), "a refused build writes nothing");
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(["build", &p.file(), "--main", "main", "-o", &exe_arg])
        .output()
        .expect("run lane");
    assert_eq!(out.status.code(), Some(0));
    assert!(exe.exists());
    // Without `--main` there is nothing to certify.
    let missing = stderr_of(&["check", &p.file(), "--checks", "none"]);
    assert!(missing.contains("write `--main <procedure>`"), "{missing}");
    // The options `--checks` replaced say what to write now; a value
    // that isn't one of the three is refused, and `lane run` builds no
    // proven program (LN-1334).
    for (old, new) in [
        ("--proven", "--checks none"),
        ("--keep-checks", "--checks all"),
        ("--audit-checks", "--checks all"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_lane"))
            .args(["build", &p.file(), old])
            .output()
            .expect("run lane");
        let err = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(64), "{err}");
        assert!(err.contains(&format!("`{old}` is now `{new}`")), "{err}");
    }
    let some = stderr_of(&["check", &p.file(), "--checks", "some"]);
    assert!(some.contains("the values are `needed`"), "{some}");
    let run_none = stderr_of(&["run", &p.file(), "--checks", "none"]);
    assert!(run_none.contains("`lane run --checks none`"), "{run_none}");
}

/// Exit status of `lane <args>`.
fn status_of(args: &[&str]) -> Option<i32> {
    Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(args)
        .output()
        .expect("run lane")
        .status
        .code()
}

/// LN-351: 1,000 nested parentheses are one diagnostic (L0120), not a
/// crash of the compiler's stack.
#[test]
fn deep_nesting_is_reported_not_a_crash() {
    let parens = format!("{}1{}", "(".repeat(1000), ")".repeat(1000));
    let p = Program::new(
        "deep",
        &format!("procedure main(void) {{\n    variable x__count_i range ? := {parens};\n    write_output(\"{{x__count_i}}\");\n    return;\n}} end main;\n"),
    );
    let file = p.file();
    let check = stderr_of(&["check", &file]);
    assert_eq!(count(&check, "L0120"), 1, "{check}");
    assert!(check.contains("1 error(s)"), "{check}");
    assert_eq!(status_of(&["check", &file]), Some(65));
    let run = stderr_of(&["run", &file, "--main", "main"]);
    assert_eq!(count(&run, "L0120"), 1, "{run}");
}

/// LN-358: `lane` exits with 64 for a wrong command line, 65 for compile
/// errors, 66 for a file it can't read, 70 when a run-time check fails,
/// and otherwise with the status the program set.
#[test]
fn exit_statuses_tell_what_happened() {
    let compile = Program::new(
        "status_compile",
        "procedure main(void) {\n    write_output(missing__count_i);\n    return;\n} end main;\n",
    );
    let run = Program::new(
        "status_run",
        "constant SIZE__COUNT_I := 2__count_i;\nprocedure main(void) {\n    variable a__count_i[SIZE__COUNT_I] range ? := { all := 0 };\n    variable k__count_i range 0 .. 9__count_i := SIZE__COUNT_I;\n    write_output(\"{a__count_i[first + k__count_i]}\");\n    return;\n} end main;\n",
    );
    let fine = Program::new(
        "status_fine",
        "procedure main(void) {\n    write_output(\"1\\n\");\n    return;\n} end main;\n",
    );
    assert_eq!(status_of(&["check", &compile.file()]), Some(65));
    assert_eq!(status_of(&["check", &run.file()]), Some(0));
    let go = |p: &Program| {
        let file = p.file();
        status_of(&["run", &file, "--main", "main"])
    };
    assert_eq!(go(&compile), Some(65));
    assert_eq!(go(&run), Some(70));
    assert_eq!(go(&fine), Some(0));
    // Natively, the same statuses: 65 from `lane build`, then 70 and 0
    // from the executables.
    let build = |p: &Program| {
        let exe = p.0.join("main.exe").display().to_string();
        let status = status_of(&["build", &p.file(), "--main", "main", "-o", &exe]);
        (status, exe)
    };
    assert_eq!(build(&compile).0, Some(65));
    if cfg!(windows) {
        for (p, want) in [(&run, 70), (&fine, 0)] {
            let (status, exe) = build(p);
            assert_eq!(status, Some(0));
            let ran = Command::new(exe).output().expect("run the executable");
            assert_eq!(ran.status.code(), Some(want));
        }
    }
    assert_eq!(status_of(&["run", &fine.file()]), Some(64));
    assert_eq!(status_of(&["frobnicate"]), Some(64));
    assert_eq!(status_of(&["check", "no-such-file.lane"]), Some(66));
    assert_eq!(status_of(&["explain", "L9999"]), Some(64));
}

/// `lane ir` writes the Lane IR: every instruction with its value, its
/// operands, its static type, its template, and its checks.
#[test]
fn ir_prints_the_lowered_program() {
    let p = Program::new(
        "ir",
        "procedure main(void) {\n    variable total__count_i range ? := 1__count_i;\n    total__count_i := total__count_i + 1__count_i;\n    write_output(\"{total__count_i}\\n\");\n    return;\n} end main;\n",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(["ir", &p.file(), "--main", "main"])
        .output()
        .expect("run lane");
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap();
    for want in [
        "procedure main  (start)",
        "[add/i64]",
        "{L1009 overflow",
        "; 3:5 assignment",
        "holes",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    assert_eq!(status_of(&["ir", &p.file()]), Some(64));
    assert_eq!(status_of(&["ir", &p.file(), "--main", "nowhere"]), Some(65));
}

/// `lane ir -o` writes IR text that `lane run --ir` runs and `lane build
/// --ir` builds as the source runs (LN-1129); text that isn't IR as
/// `lane ir` writes it is refused with its code.
#[test]
fn ir_text_runs_and_builds_like_its_source() {
    let p = Program::new(
        "ir_back",
        "constant LIMIT__COUNT_I := 4__count_i;\nprocedure main(void) {\n    variable total__count_i range 0 .. 100__count_i := 1__count_i;\n    start loop_more if total__count_i < LIMIT__COUNT_I {\n        total__count_i := total__count_i + 1__count_i;\n        restart loop_more;\n    } end loop_more;\n    write_output(\"total {total__count_i}\\n\");\n    return;\n} end main;\n",
    );
    let lane = env!("CARGO_BIN_EXE_lane");
    let ir = p.0.join("main.ir");
    let ir_path = ir.to_string_lossy().to_string();
    let out = Command::new(lane)
        .args(["ir", &p.file(), "--main", "main", "-o", &ir_path])
        .output()
        .expect("run lane");
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let source = Command::new(lane)
        .args(["run", &p.file(), "--main", "main"])
        .output()
        .unwrap();
    let back = Command::new(lane)
        .args(["run", "--ir", &ir_path])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&back.stdout), "total 4\n");
    assert_eq!(back.stdout, source.stdout);
    assert_eq!(back.status.code(), source.status.code());
    let exe = p.0.join(if cfg!(windows) { "back.exe" } else { "back" });
    let built = Command::new(lane)
        .args(["build", "--ir", &ir_path, "-o", &exe.to_string_lossy()])
        .output()
        .unwrap();
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    let ran = Command::new(&exe).output().unwrap();
    assert_eq!(ran.stdout, source.stdout);
    assert_eq!(ran.status.code(), Some(0));
    // `--checks all` writes the IR with every check kept; it runs alike.
    let kept = p.0.join("kept.ir");
    let out = Command::new(lane)
        .args([
            "ir",
            &p.file(),
            "--main",
            "main",
            "--checks",
            "all",
            "-o",
            &kept.to_string_lossy(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = std::fs::read_to_string(&kept).unwrap();
    assert!(!text.contains(" omitted \""), "{text}");
    let back = Command::new(lane)
        .args(["run", "--ir", &kept.to_string_lossy()])
        .output()
        .unwrap();
    assert_eq!(back.stdout, source.stdout);
    // Damaged text: refused before anything runs, with a code (65).
    let text = std::fs::read_to_string(&ir).unwrap();
    for (damage, code) in [
        (text.replacen("ir 1", "ir 9", 1), "L0270"),
        (text.replacen("start main", "start nowhere", 1), "L0271"),
        (text.replacen("[add/i64]", "[add/f64]", 1), "L0272"),
    ] {
        let bad = p.0.join("bad.ir");
        std::fs::write(&bad, damage).unwrap();
        for cmd in [&["run", "--ir"][..], &["build", "--ir"][..]] {
            let out = Command::new(lane).args(cmd).arg(&bad).output().unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(65), "{err}");
            assert!(err.contains(&format!("[{code}]")), "{err}");
        }
    }
    // `--main` belongs to the source: the IR names its own.
    assert_eq!(
        status_of(&["run", "--ir", &ir_path, "--main", "main"]),
        Some(64)
    );
}

/// Run `cmd` with its standard output a pipe whose reader has gone, and
/// give its exit status and standard error.
fn into_closed_pipe(cmd: &mut Command) -> (Option<i32>, String) {
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("start");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("wait");
    (out.status.code(), String::from_utf8(out.stderr).unwrap())
}

/// Whether Linux executables can be run here (in WSL).
fn wsl() -> bool {
    Command::new("wsl.exe")
        .args(["-e", "true"])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// LN-361 (LN-166): a failed write to standard output is the outside
/// world's failure: every engine stops there and exits 1, writing
/// nothing, as GNU tools do. The program writes far more than a pipe
/// holds, then would say it finished on standard error.
#[test]
fn a_failed_write_exits_1_quietly_on_every_engine() {
    let p = Program::new(
        "closed_pipe",
        "constant TIMES__COUNT_I := 200_000__count_i;\nprocedure main(void) {\n    start loop_write if loop_write.restarts() < TIMES__COUNT_I {\n        write_output(\"a line of output\\n\");\n        restart loop_write;\n    } end loop_write;\n    write_error(\"finished\\n\");\n    return;\n} end main;\n",
    );
    let file = p.file();
    let vm = into_closed_pipe(
        Command::new(env!("CARGO_BIN_EXE_lane")).args(["run", &file, "--main", "main"]),
    );
    assert_eq!(vm, (Some(1), String::new()), "lane run");
    let exe = p.0.join("closed_pipe.exe").display().to_string();
    assert_eq!(
        status_of(&["build", &file, "--main", "main", "-o", &exe]),
        Some(0)
    );
    let native = into_closed_pipe(&mut Command::new(&exe));
    assert_eq!(native, (Some(1), String::new()), "Windows");
    if wsl() {
        let elf = p.0.join("closed_pipe_linux").display().to_string();
        assert_eq!(
            status_of(&[
                "build",
                &file,
                "--main",
                "main",
                "--target",
                "linux-x86-64",
                "-o",
                &elf
            ]),
            Some(0)
        );
        let at = elf.replace('\\', "/");
        let drive = at[..1].to_ascii_lowercase();
        let path = format!("/mnt/{drive}{}", &at[2..]);
        // `SIGPIPE` ignored: the write fails and the program exits 1,
        // quietly; at its default action the signal ends it, as it ends
        // GNU's tools.
        let script = format!(
            "chmod +x '{path}'; trap '' PIPE; '{path}' 2>/tmp/lane-closed-pipe.err | true; s=${{PIPESTATUS[0]}}; echo \"$s $(wc -c < /tmp/lane-closed-pipe.err)\"; trap - PIPE; '{path}' | true; echo ${{PIPESTATUS[0]}}"
        );
        let out = Command::new("wsl.exe")
            .args(["-e", "bash", "-c", &script])
            .output()
            .expect("wsl");
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(text, "1 0\n141\n", "Linux");
    }
}

/// `lane floats` lists each float literal that isn't exact in binary, with
/// the float it names (LN-624); a program with errors lists nothing.
#[test]
fn inexact_float_literals_are_listed() {
    let p = Program::new(
        "floats",
        "constant TENTH__COUNT_F := 0.1__count_f;\nconstant HALF__COUNT_F := 0.5__count_f;\n\nprocedure main(void) {\n    return;\n} end main;\n",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(["floats", &p.file()])
        .output()
        .expect("run lane");
    let listing = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{listing}");
    assert!(
        listing.contains(":1:28  `0.1__count_f` (binary64) names 0.1000000000000000055511151231257827021181583404541015625\n"),
        "{listing}"
    );
    assert!(listing.contains("1 of 2 float literals round"), "{listing}");
    let bad = Program::new("floats_bad", "constant TENTH__COUNT_F := 0.1;\n");
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(["floats", &bad.file()])
        .output()
        .expect("run lane");
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
}
