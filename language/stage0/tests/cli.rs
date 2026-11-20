//! Runs the real `lane` binary: `lane run` and `lane check` report each
//! diagnostic exactly once, on both engines, for errors found when
//! checking, warnings beside a successful run, and errors found while
//! running.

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
            "constant DOUBLING__COUNT_I := 2;\nfunction twice__count_i(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return x__count_i * DOUBLING__COUNT_I;\n}\nconstant SIX__COUNT_I := twice__count_i(3);\nprocedure main(void) {\n    print(missing__count_i + SIX__COUNT_I);\n    return;\n}\n",
            "L0605",
        ),
        (
            "warning",
            "procedure main(void) {\n    variable Total__count_i range ? := 1;\n    print(Total__count_i);\n    return;\n}\n",
            "L0902",
        ),
        (
            "run_error",
            "constant SIZE__COUNT_I := 2;\nprocedure main(void) {\n    variable a__count_i[SIZE__COUNT_I] range ? := { all 0 };\n    variable k__count_i range ? := SIZE__COUNT_I;\n    print(a__count_i[first + k__count_i]);\n    return;\n}\n",
            "L1001",
        ),
    ];
    for (name, source, code) in cases {
        let p = Program::new(name, source);
        let file = p.file();
        for engine in ["vm", "tree"] {
            let run = stderr_of(&["run", &file, "--start", "main", "--engine", engine]);
            let headers: Vec<&str> = run
                .lines()
                .filter(|l| l.starts_with("error[") || l.starts_with("warning["))
                .collect();
            assert!(
                !headers.is_empty(),
                "{name} ({engine}): no diagnostic:\n{run}"
            );
            let mut seen = headers.clone();
            seen.sort();
            seen.dedup();
            assert_eq!(
                seen.len(),
                headers.len(),
                "{name} ({engine}): a diagnostic is repeated:\n{run}"
            );
            assert_eq!(count(&run, code), 1, "{name} ({engine}):\n{run}");
        }
        // Check reports what `run` reports before running.
        if name != "run_error" {
            let check = stderr_of(&["check", &file]);
            let run = stderr_of(&["run", &file, "--start", "main"]);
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
        "procedure main(void) {\n    variable d__metres_i range ? := 7;\n    print(to_count(d__metres_i));\n    variable far__metres_i range ? := d__metres_i * d__metres_i;\n    return;\n}\n",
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
        listing.contains(":3:11  to_count(d__metres_i)  strips metres (to count)"),
        "{listing}"
    );
    let check = stderr_of(&["check", &p.file()]);
    assert_eq!(count(&check, "L0713"), 1, "{check}");
    assert!(
        check.contains("is square_metres (metres × metres), but `far__metres_i` is metres"),
        "{check}"
    );
}
