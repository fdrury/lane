//! The bakery (LN-520 to LN-528, LN-470), through the real `lane` binary:
//! programs and their starts, dependencies copied into the project by
//! `lane fetch` and imported with `use lib`, their versions and hashes,
//! one version of each package, targets, limits, and the Lane version.

use std::path::PathBuf;
use std::process::Command;

/// A fresh folder holding `files` (path, text), removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, files: &[(&str, &str)]) -> Folder {
        let dir = std::env::temp_dir().join(format!("lane-bakery-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = Folder(dir);
        for (path, text) in files {
            f.write(path, text);
        }
        f
    }

    fn write(&self, path: &str, text: &str) {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.0.join(path)).unwrap()
    }

    /// `lane <args>` in `folder`: (stdout, stderr, exit code).
    fn lane(&self, folder: &str, args: &[&str]) -> (String, String, i32) {
        let out = Command::new(env!("CARGO_BIN_EXE_lane"))
            .args(args)
            .current_dir(self.0.join(folder))
            .output()
            .expect("run lane");
        (
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
            out.status.code().unwrap_or(-1),
        )
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The system the tests run on, as a bakery names it.
fn host() -> &'static str {
    if cfg!(windows) {
        "windows-x86-64"
    } else {
        "linux-x86-64"
    }
}

const HELLO: &str = "procedure greet(void) {
    write_output(\"hello\\n\");
    return;
} end greet;

procedure other(void) {
    write_output(\"other\\n\");
    return;
} end other;
";

#[test]
fn a_program_block_gives_the_main_procedure() {
    let f = Folder::new(
        "start",
        &[
            (
                "lane.bakery",
                "// A project of one program.\n\nproject hello {\n    version: \"1.0.0\",\n}\n\nprogram tools::hello {\n    main: greet,\n}\n",
            ),
            ("tools/hello.lane", HELLO),
        ],
    );
    let (out, err, code) = f.lane("tools", &["run", "hello.lane"]);
    assert_eq!((out.as_str(), code), ("hello\n", 0), "{err}");
    // `--main` still chooses another.
    let (out, _, _) = f.lane("tools", &["run", "hello.lane", "--main", "other"]);
    assert_eq!(out, "other\n");
    // A program with no block and no `--main` has none.
    f.write("tools/plain.lane", HELLO);
    let (_, err, code) = f.lane("tools", &["run", "plain.lane"]);
    assert_eq!(code, 64);
    assert!(err.contains("needs a main procedure"), "{err}");
    // K10: `--start` was the flag's name before; it is refused with the
    // new one.
    let (_, err, code) = f.lane("tools", &["run", "hello.lane", "--start", "other"]);
    assert_eq!(code, 64);
    assert!(err.contains("`--start` is now `--main`"), "{err}");
    // A block names a file that exists (LN-527).
    f.write(
        "lane.bakery",
        "program tools::missing {\n    main: greet,\n}\n",
    );
    let (_, err, code) = f.lane("tools", &["check", "plain.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0889]") && err.contains("no file") && err.contains("missing.lane"),
        "{err}"
    );
}

const DAY: &str = "procedure solve(void) {
    write_output(\"solve\\n\");
    return;
} end solve;

procedure example(void) {
    write_output(\"example\\n\");
    return;
} end example;

procedure check__verdict(void) {
    write_output(\"checked\\n\");
    return PASSED__VERDICT;
} end check__verdict;
";

const VERDICT: &str = "choice verdict {
    PASSED__VERDICT,
    FAILED__VERDICT,
}

encoding verdict exit_code {
    PASSED__VERDICT := 0,
    FAILED__VERDICT := 1,
}
";

const DAY_BLOCK: &str = "program 2026::day07 {
    main: solve,
    main_example: example,
    test_check: check__verdict,
}
";

#[test]
fn a_program_names_its_starts_and_lane_test_runs_its_tests() {
    // LN-1107: the bakery names a program's starts, each by a short name,
    // and `lane test` runs the ones that are tests; LN-666: a folder named
    // `2026` is part of a program's path.
    let f = Folder::new(
        "starts",
        &[
            ("lane.bakery", DAY_BLOCK),
            ("days.recipe", VERDICT),
            ("2026/day07.lane", DAY),
        ],
    );
    let (out, err, code) = f.lane("2026", &["run", "day07.lane"]);
    assert_eq!((out.as_str(), code), ("solve\n", 0), "{err}");
    let (out, _, _) = f.lane("2026", &["run", "day07.lane", "--main", "example"]);
    assert_eq!(out, "example\n");
    // `--main check` is the start `check`, `check__verdict`; the
    // procedure's own name still works.
    let (out, err, code) = f.lane("2026", &["run", "day07.lane", "--main", "check"]);
    assert_eq!((out.as_str(), code), ("checked\n", 0), "{err}");
    let (out, _, _) = f.lane("2026", &["run", "day07.lane", "--main", "check__verdict"]);
    assert_eq!(out, "checked\n");
    // `lane test`, from anywhere in the project, runs each test and shows
    // what it wrote only when it fails.
    let (out, err, code) = f.lane("2026", &["test"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("ok      day07.lane --main check"), "{out}");
    assert!(out.contains("1 test: 1 passed, 0 failed"), "{out}");
    assert!(!out.contains("checked"), "{out}");
    let (out, _, code) = f.lane(".", &["test", "2026/day07.lane"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("ok      2026/day07.lane --main check"),
        "{out}"
    );
    f.write(
        "2026/day07.lane",
        &DAY.replace("return PASSED__VERDICT;", "return FAILED__VERDICT;"),
    );
    let (out, _, code) = f.lane(".", &["test"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("FAILED  2026/day07.lane --main check"),
        "{out}"
    );
    assert!(out.contains("    checked\n    (exit code 1)"), "{out}");
    assert!(out.contains("1 test: 0 passed, 1 failed"), "{out}");
    // A path with no test is an error, so a misspelt one never passes.
    f.write("2026/notes.lane", DAY);
    let (_, err, code) = f.lane(".", &["test", "2026/notes.lane"]);
    assert_eq!(code, 64);
    assert!(err.contains("holds no test"), "{err}");
    // L0895: each start names a procedure where a program may start, and
    // its short name is no other routine's.
    f.write("2026/day07.lane", DAY);
    f.write(
        "lane.bakery",
        &DAY_BLOCK.replace("main_example: example,", "main_example: exampel,"),
    );
    let (_, err, code) = f.lane("2026", &["check", "day07.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0895]") && err.contains("the start `example`") && err.contains("exampel"),
        "{err}"
    );
    f.write(
        "lane.bakery",
        &DAY_BLOCK.replace("main_example: example,", "main_example: solve,"),
    );
    let (_, err, code) = f.lane("2026", &["check", "day07.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0895]") && err.contains("`--main example` would name both"),
        "{err}"
    );
}

const GEODESY_SPEC: &str =
    "function doubled__count_i(x__count_i range 0 .. 1_000__count_i) range 0 .. 2_000__count_i;\n";
const GEODESY_BODY: &str =
    "function doubled__count_i(x__count_i range 0 .. 1_000__count_i) range 0 .. 2_000__count_i {
    return x__count_i + x__count_i;
} end doubled__count_i;
";

const APP: &str = "use lib geodesy::distance { doubled__count_i };

constant LEG__COUNT_I := 21__count_i;

procedure main(void) {
    write_output(\"{doubled__count_i(LEG__COUNT_I)}\\n\");
    return;
} end main;
";

fn geodesy(version: &str) -> Vec<(String, String)> {
    vec![
        (
            "lane.bakery".to_string(),
            format!("project geodesy {{\n    version: \"{version}\",\n}}\n"),
        ),
        ("distance.liner".to_string(), GEODESY_SPEC.to_string()),
        ("distance.lane".to_string(), GEODESY_BODY.to_string()),
    ]
}

#[test]
fn dependencies_are_fetched_hashed_and_imported() {
    let f = Folder::new("fetch", &[]);
    for (p, t) in geodesy("2.1.0") {
        f.write(&format!("geodesy_source/{p}"), &t);
    }
    f.write(
        "app/lane.bakery",
        "project app {\n    version: \"0.1.0\",\n}\n\n// Distances.\ndependency geodesy {\n    version: \"2.1.0\",\n    url: \"file:../geodesy_source\",\n}\n\nprogram main {\n    main: main,\n}\n",
    );
    f.write("app/main.lane", APP);
    // Not fetched yet: the build never fetches (LN-521).
    let (_, err, code) = f.lane("app", &["check", "main.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0885]") && err.contains("run `lane fetch`"),
        "{err}"
    );
    let (out, err, code) = f.lane("app", &["fetch"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("copied `geodesy`"), "{out}");
    let bakery = f.read("app/lane.bakery");
    assert!(bakery.contains("    sha256: \""), "{bakery}");
    assert!(f.0.join("app/dependencies/geodesy/distance.lane").is_file());
    let (out, err, code) = f.lane("app", &["run", "main.lane"]);
    assert_eq!((out.as_str(), code), ("42\n", 0), "{err}");
    // Fetching again rewrites the same hash in place.
    let (_, _, code) = f.lane("app", &["fetch"]);
    assert_eq!(code, 0);
    assert_eq!(f.read("app/lane.bakery"), bakery);
    // A changed file is caught on every build (LN-522).
    f.write(
        "app/dependencies/geodesy/distance.lane",
        &GEODESY_BODY.replace("x__count_i + x__count_i", "x__count_i + x__count_i + 0"),
    );
    let (_, err, code) = f.lane("app", &["run", "main.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0886]") && err.contains("don't match this hash"),
        "{err}"
    );
    // So is a copy of another version.
    let (_, _, code) = f.lane("app", &["fetch"]);
    assert_eq!(code, 0);
    f.write(
        "app/lane.bakery",
        &f.read("app/lane.bakery")
            .replace("version: \"2.1.0\"", "version: \"2.2.0\""),
    );
    let (_, err, code) = f.lane("app", &["check", "main.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0885]") && err.contains("pinned at 2.2.0") && err.contains("version 2.1.0"),
        "{err}"
    );
    // A dependency the bakery doesn't pin.
    f.write("app/other.lane", &APP.replace("geodesy", "geodesic"));
    let (_, err, _) = f.lane("app", &["check", "other.lane"]);
    assert!(
        err.contains("[L0842]") && err.contains("no dependency `geodesic` is pinned"),
        "{err}"
    );
}

/// A package whose `.liner` declares the unit and the record its
/// signatures use (LN-664).
const NAUTICAL_SPEC: &str = "unit nautical_miles;

record fix {
    north__nautical_miles_q range 0.0 .. 1_000.0__nautical_miles_q delta 0.1;
    east__nautical_miles_q range 0.0 .. 1_000.0__nautical_miles_q delta 0.1;
}

function north_of__nautical_miles_q(at__fix) range 0.0 .. 1_000.0__nautical_miles_q delta 0.1;
function doubled__nautical_miles_q(d__nautical_miles_q range 0.0 .. 1_000.0__nautical_miles_q delta 0.1)
        range 0.0 .. 2_000.0__nautical_miles_q delta 0.1;
";
const NAUTICAL_BODY: &str =
    "function north_of__nautical_miles_q(at__fix) range 0.0 .. 1_000.0__nautical_miles_q delta 0.1 {
    return at__fix.north__nautical_miles_q;
} end north_of__nautical_miles_q;

function doubled__nautical_miles_q(d__nautical_miles_q range 0.0 .. 1_000.0__nautical_miles_q delta 0.1)
        range 0.0 .. 2_000.0__nautical_miles_q delta 0.1 {
    return d__nautical_miles_q + d__nautical_miles_q;
} end doubled__nautical_miles_q;
";
const NAUTICAL_APP: &str = "use lib geodesy::distance { fix, nautical_miles, north_of__nautical_miles_q, doubled__nautical_miles_q };

constant NORTH__NAUTICAL_MILES_Q delta 0.1 := 12.5__nautical_miles_q;
constant EAST__NAUTICAL_MILES_Q delta 0.1 := 3.0__nautical_miles_q;

procedure main(void) {
    constant HOME__FIX := fix {
        north__nautical_miles_q := NORTH__NAUTICAL_MILES_Q,
        east__nautical_miles_q := EAST__NAUTICAL_MILES_Q,
    };
    constant LEG__NAUTICAL_MILES_Q delta 0.1 := doubled__nautical_miles_q(north_of__nautical_miles_q(HOME__FIX));
    write_output(\"{LEG__NAUTICAL_MILES_Q}\\n\");
    return;
} end main;
";

#[test]
fn a_packages_liner_declares_the_types_it_exports() {
    let f = Folder::new("types", &[]);
    f.write(
        "geodesy_source/lane.bakery",
        "project geodesy {\n    version: \"3.0.0\",\n}\n",
    );
    f.write("geodesy_source/distance.liner", NAUTICAL_SPEC);
    f.write("geodesy_source/distance.lane", NAUTICAL_BODY);
    f.write(
        "app/lane.bakery",
        "project app {\n    version: \"0.1.0\",\n}\n\ndependency geodesy {\n    version: \"3.0.0\",\n    url: \"file:../geodesy_source\",\n}\n\nprogram main {\n    main: main,\n}\n",
    );
    f.write("app/main.lane", NAUTICAL_APP);
    let (out, err, code) = f.lane("app", &["fetch"]);
    assert_eq!(code, 0, "{out}{err}");
    // The importer reads none of the package's recipes (it has none).
    let (out, err, code) = f.lane("app", &["run", "main.lane"]);
    assert_eq!((out.as_str(), code), ("25.0\n", 0), "{err}");
    let name = if cfg!(windows) {
        "main_native.exe"
    } else {
        "main_native"
    };
    let (out, err, code) = f.lane("app", &["build", "main.lane", "-o", name]);
    assert_eq!(code, 0, "{out}{err}");
    let native = Command::new(f.0.join("app").join(name))
        .output()
        .expect("run the build");
    assert_eq!(String::from_utf8(native.stdout).unwrap(), "25.0\n");
    // A type an imported signature names is listed (L0849).
    f.write(
        "app/unlisted.lane",
        &NAUTICAL_APP.replace("fix, nautical_miles, ", "fix, "),
    );
    let (_, err, code) = f.lane("app", &["check", "unlisted.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0849]")
            && err.contains("which `geodesy::distance` declares in its `.liner`")
            && err.contains("use lib geodesy::distance { ..., nautical_miles }"),
        "{err}"
    );
    assert!(!err.contains("[L0710]"), "reported once: {err}");
    // A listed type the importer's recipes declare too is a clash (L0846).
    f.write("app/units.recipe", "unit nautical_miles;\n");
    let (_, err, code) = f.lane("app", &["check", "main.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0846]")
            && err.contains("`nautical_miles` is imported from `geodesy::distance`, and")
            && err.contains("units.recipe` declares its own"),
        "{err}"
    );
    std::fs::remove_file(f.0.join("app/units.recipe")).unwrap();
    // A listed type nothing uses is an unused import (L0845).
    f.write(
        "app/unused.lane",
        "use lib geodesy::distance { fix, nautical_miles, doubled__nautical_miles_q };\n\nconstant NORTH__NAUTICAL_MILES_Q delta 0.1 := 12.5__nautical_miles_q;\n\nprocedure main(void) {\n    write_output(\"{doubled__nautical_miles_q(NORTH__NAUTICAL_MILES_Q)}\n\");\n    return;\n} end main;\n",
    );
    let (_, err, code) = f.lane("app", &["check", "unused.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0845]")
            && err.contains("`fix` is imported")
            && !err.contains("`nautical_miles` is imported"),
        "{err}"
    );
}

/// A dependency that shows a number with its own bakery's `wide` format.
const SHOWN_SPEC: &str = "procedure show(x__count_i range 0 .. 1_000__count_i);\n";
const SHOWN_BODY: &str = "procedure show(x__count_i range 0 .. 1_000__count_i) {
    write_output(\"[{x__count_i:wide}]\\n\");
    return;
} end show;
";

#[test]
fn formats_belong_to_their_project() {
    // LN-526: each package's holes use its own bakery's formats, even
    // where the importer declares a format of the same name.
    let f = Folder::new("formats", &[]);
    f.write(
        "shown_source/lane.bakery",
        "project shown {\n    version: \"1.0.0\",\n}\n\nformat wide {\n    width: 6,\n}\n\nformat only_theirs {\n    width: 2,\n}\n",
    );
    f.write("shown_source/shown.liner", SHOWN_SPEC);
    f.write("shown_source/shown.lane", SHOWN_BODY);
    f.write(
        "app/lane.bakery",
        "project app {\n    version: \"0.1.0\",\n}\n\ndependency shown {\n    version: \"1.0.0\",\n    url: \"file:../shown_source\",\n}\n\nformat wide {\n    width: 4,\n    align: left,\n}\n\nprogram main {\n    main: main,\n}\n",
    );
    f.write(
        "app/main.lane",
        "use lib shown::shown { show };\n\nconstant LEG__COUNT_I := 21__count_i;\n\nprocedure main(void) {\n    show(LEG__COUNT_I);\n    write_output(\"[{LEG__COUNT_I:wide}]\\n\");\n    return;\n} end main;\n",
    );
    let (out, err, code) = f.lane("app", &["fetch"]);
    assert_eq!(code, 0, "{out}{err}");
    let (out, err, code) = f.lane("app", &["run", "main.lane"]);
    assert_eq!((out.as_str(), code), ("[    21]\n[21  ]\n", 0), "{err}");
    let name = if cfg!(windows) {
        "main_native.exe"
    } else {
        "main_native"
    };
    let (out, err, code) = f.lane("app", &["build", "main.lane", "-o", name]);
    assert_eq!(code, 0, "{out}{err}");
    let exe = f.0.join("app").join(name);
    let native = Command::new(&exe).output().expect("run the build");
    assert_eq!(
        String::from_utf8(native.stdout).unwrap(),
        "[    21]\n[21  ]\n"
    );
    // The importer can't name the dependency's formats.
    f.write(
        "app/other.lane",
        "constant LEG__COUNT_I := 21__count_i;\n\nprocedure main(void) {\n    write_output(\"[{LEG__COUNT_I:only_theirs}]\\n\");\n    return;\n} end main;\n",
    );
    let (_, err, code) = f.lane("app", &["check", "other.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0340]") && err.contains("no format `only_theirs`"),
        "{err}"
    );
}

#[test]
fn fetching_over_the_network_is_deferred() {
    let f = Folder::new(
        "network",
        &[(
            "lane.bakery",
            "dependency geodesy {\n    version: \"2.1.0\",\n    url: \"https://example.org/geodesy-2.1.0.tar\",\n}\n",
        )],
    );
    let (_, err, code) = f.lane(".", &["fetch"]);
    assert_ne!(code, 0);
    assert!(err.contains("LN-661"), "{err}");
    // A copy made by hand is hashed.
    for (p, t) in geodesy("2.1.0") {
        f.write(&format!("dependencies/geodesy/{p}"), &t);
    }
    let (out, err, code) = f.lane(".", &["fetch"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("not downloaded"), "{out}");
    assert!(f.read("lane.bakery").contains("sha256"));
}

#[test]
fn one_version_of_each_package() {
    let f = Folder::new("versions", &[]);
    for (p, t) in geodesy("2.1.0") {
        f.write(&format!("dependencies/geodesy/{p}"), &t);
    }
    for (p, t) in geodesy("1.9.3") {
        f.write(&format!("dependencies/atmosphere_needs/{p}"), &t);
    }
    // `atmosphere` pins geodesy 1.9.3; the root pins 2.1.0.
    f.write(
        "dependencies/atmosphere/lane.bakery",
        "project atmosphere {\n    version: \"1.2.0\",\n}\n\ndependency geodesy {\n    version: \"1.9.3\",\n}\n",
    );
    f.write(
        "lane.bakery",
        "dependency geodesy {\n    version: \"2.1.0\",\n}\n\ndependency atmosphere {\n    version: \"1.2.0\",\n}\n",
    );
    f.write("main.lane", APP);
    let (_, err, code) = f.lane(".", &["fetch"]);
    assert_eq!(code, 0, "{err}");
    let (_, err, code) = f.lane(".", &["check", "main.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0847]")
            && err.contains(
                "two versions of `geodesy`: this bakery pins 2.1.0, and `atmosphere` needs 1.9.3"
            ),
        "{err}"
    );
    // A second copy, under its own name, is how two versions meet; each
    // is imported by its own name, and its types are its own.
    f.write(
        "lane.bakery",
        "dependency geodesy {\n    version: \"2.1.0\",\n}\n\n// Kept to compare with results certified on 1.9.3 (LN-470).\ndependency geodesy_1_9 {\n    copy_of: geodesy,\n    version: \"1.9.3\",\n    directory: \"vendor/geodesy_1_9\",\n}\n",
    );
    for (p, t) in geodesy("1.9.3") {
        f.write(&format!("vendor/geodesy_1_9/{p}"), &t);
    }
    // A copy may be edited: its hash is its own.
    f.write(
        "vendor/geodesy_1_9/distance.liner",
        "function doubled_old__count_i(x__count_i range 0 .. 1_000__count_i) range 0 .. 2_000__count_i;\n",
    );
    f.write(
        "vendor/geodesy_1_9/distance.lane",
        &GEODESY_BODY.replace("doubled__count_i", "doubled_old__count_i"),
    );
    f.write(
        "compare.lane",
        "use lib geodesy::distance { doubled__count_i };\nuse lib geodesy_1_9::distance { doubled_old__count_i };\n\nconstant LEG__COUNT_I := 21__count_i;\n\nprocedure main(void) {\n    write_output(doubled__count_i(LEG__COUNT_I) - doubled_old__count_i(LEG__COUNT_I));\n    write_output(\"\\n\");\n    return;\n} end main;\n",
    );
    let (_, err, code) = f.lane(".", &["fetch"]);
    assert_eq!(code, 0, "{err}");
    let (out, err, code) = f.lane(".", &["run", "compare.lane", "--main", "main"]);
    assert_eq!((out.as_str(), code), ("0\n", 0), "{err}");
    // A copy whose bakery names another package is refused.
    f.write(
        "vendor/geodesy_1_9/lane.bakery",
        "project geodesic {\n    version: \"1.9.3\",\n}\n",
    );
    let (_, err, _) = f.lane(".", &["check", "compare.lane"]);
    assert!(
        err.contains("[L0885]") && err.contains("names the package `geodesic`"),
        "{err}"
    );
}

const BIG: &str = "constant N__COUNT_I := 200_000__count_i;

procedure main(void) {
    variable g__count_i[N__COUNT_I] range ? := { all := 0 };
    write_output(\"{g__count_i.capacity()}\\n\");
    return;
} end main;
";

#[test]
fn targets_give_the_memory() {
    let f = Folder::new(
        "targets",
        &[
            (
                "lane.bakery",
                &format!(
                    "// A small board, and this machine.\ntarget small {{\n    system: \"{}\",\n    memory__mebibytes: 1,\n}}\n\ntarget tiny_stack {{\n    system: \"{}\",\n    stack__kibibytes: 64,\n}}\n",
                    host(),
                    host()
                ),
            ),
            ("main.lane", BIG),
        ],
    );
    // 200,000 elements of 8 bytes don't fit in 1 MiB. Without `--target`,
    // the first target for this system is chosen.
    for args in [
        &["check", "main.lane"][..],
        &["check", "main.lane", "--target", "small"][..],
    ] {
        let (_, err, code) = f.lane(".", args);
        assert_eq!(code, 65, "{args:?}");
        assert!(
            err.contains("[L0871]") && err.contains("at most 131072") && err.contains("1 MiB"),
            "{err}"
        );
    }
    // A system's own name gives its defaults.
    let (out, err, code) = f.lane(
        ".",
        &["run", "main.lane", "--main", "main", "--target", host()],
    );
    assert_eq!((out.as_str(), code), ("200000\n", 0), "{err}");
    let (_, err, code) = f.lane(".", &["check", "main.lane", "--target", "large"]);
    assert_eq!(code, 64);
    assert!(
        err.contains("unknown target `large`") && err.contains("`small`"),
        "{err}"
    );
    // The computed stack must fit in the target's.
    let out = f.0.join("main_built");
    let (_, err, code) = f.lane(
        ".",
        &[
            "build",
            "main.lane",
            "--main",
            "main",
            "--target",
            "tiny_stack",
            "-o",
            &out.display().to_string(),
        ],
    );
    assert_eq!(code, 65, "{err}");
    assert!(
        err.contains("[L0888]") && err.contains("target `tiny_stack` has 64 KiB"),
        "{err}"
    );
}

#[test]
fn limits_come_from_the_bakery() {
    let f = Folder::new(
        "limits",
        &[(
            "lane.bakery",
            "// Tighter than the defaults.\nlimits {\n    nesting: 4,\n    operators: 8,\n    dimensions: 2,\n}\n",
        )],
    );
    let program = |value: &str| {
        format!("procedure main(void) {{\n    variable x__count_i range ? := 1__count_i;\n    variable y__count_i range ? := {value};\n    write_output(\"{{y__count_i}}\");\n    return;\n}} end main;\n")
    };
    f.write("deep.lane", &program("((((x__count_i))))"));
    let (_, err, _) = f.lane(".", &["check", "deep.lane"]);
    assert!(
        err.contains("[L0120]") && err.contains("more than 4 levels"),
        "{err}"
    );
    f.write("long.lane", &program(&vec!["x__count_i"; 10].join(" + ")));
    let (_, err, _) = f.lane(".", &["check", "long.lane"]);
    assert!(
        err.contains("[L0121]") && err.contains("more than 8 operators"),
        "{err}"
    );
    f.write(
        "cube.lane",
        "procedure main(void) {\n    variable g__count_i[a: 2__count_i][b: 2__count_i][c: 2__count_i] range ? := { all := 0 };\n    write_output(\"{g__count_i.a.capacity()}\");\n    return;\n} end main;\n",
    );
    let (_, err, _) = f.lane(".", &["check", "cube.lane"]);
    assert!(
        err.contains("[L0870]") && err.contains("at most 2 (the bakery's `limits` block)"),
        "{err}"
    );
    // Within the limits, all is well.
    f.write("fine.lane", &program("((x__count_i))"));
    let (_, err, code) = f.lane(".", &["check", "fine.lane"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn the_lane_version_warns_then_refuses() {
    let f = Folder::new(
        "version",
        &[
            (
                "lane.bakery",
                "project old {\n    lane: \"9.9.9\",\n}\n\nprogram hello {\n    main: greet,\n}\n",
            ),
            ("hello.lane", HELLO),
        ],
    );
    let (out, err, code) = f.lane(".", &["run", "hello.lane"]);
    assert_eq!((out.as_str(), code), ("hello\n", 0), "{err}");
    assert!(
        err.contains("warning[L0887]") && err.contains("built with Lane 9.9.9"),
        "{err}"
    );
    let (_, err, code) = f.lane(".", &["check", "hello.lane", "--checks", "none"]);
    assert_eq!(code, 65);
    assert!(err.contains("error[L0887]"), "{err}");
}

#[test]
fn bakery_errors_are_in_the_bakery() {
    let f = Folder::new(
        "errors",
        &[
            ("lane.bakery", "format money {\n    plcaes: 2,\n}\n"),
            ("hello.lane", HELLO),
        ],
    );
    let (_, err, code) = f.lane(".", &["check", "hello.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0883]")
            && err.contains("lane.bakery:2:5")
            && err.contains("did you mean `places`?"),
        "{err}"
    );
    // K10: a program's key was `start:` before; its help names `main:`.
    f.write("lane.bakery", "program hello {\n    start: greet,\n}\n");
    let (_, err, code) = f.lane(".", &["check", "hello.lane"]);
    assert_eq!(code, 65);
    assert!(
        err.contains("[L0883]")
            && err.contains("has no key `start`")
            && err.contains("the key is `main:` now (K10)"),
        "{err}"
    );
}

/// The bakery may raise the limits for generated code up to the
/// ceilings, which the compiler's own stack holds (`limits.rs`).
#[test]
fn limits_up_to_the_ceilings_hold() {
    let f = Folder::new(
        "ceilings",
        &[(
            "lane.bakery",
            "// Generated code.\nlimits {\n    nesting: 4_096,\n    operators: 100_000,\n}\n",
        )],
    );
    let parens = format!("{}x__count_i{}", "(".repeat(4090), ")".repeat(4090));
    let chain = vec!["x__count_i"; 99_990].join(" + ");
    f.write(
        "deep.lane",
        &format!("procedure main(void) {{\n    variable x__count_i range ? := 1__count_i;\n    variable y__count_i range ? := {parens};\n    write_output(\"{{y__count_i}}\");\n    write_output(\"\\n\");\n    start context_sum {{\n        constant SUM__COUNT_I := {chain};\n        write_output(\"{{SUM__COUNT_I}}\\n\");\n        leave context_sum;\n    }} end context_sum;\n    return;\n}} end main;\n"),
    );
    let (out, err, code) = f.lane(".", &["run", "deep.lane", "--main", "main"]);
    assert_eq!((out.as_str(), code), ("1\n99990\n", 0), "{err}");
    f.write(
        "lane.bakery",
        "limits {\n    nesting: 4_097,\n    operators: 100_001,\n}\n",
    );
    let (_, err, _) = f.lane(".", &["check", "deep.lane"]);
    assert!(
        err.contains("`nesting` is 4097, outside 1 to 4096")
            && err.contains("`operators` is 100001, outside 1 to 100000"),
        "{err}"
    );
}
