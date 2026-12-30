//! Imports and modules (R26, R43), through the real `lane` binary: a
//! project on disk with a bakery, a module (`.lane` body and `.liner`
//! spec), recipes in folders above, and each import rule's error.

use std::path::PathBuf;
use std::process::Command;

/// A fresh project folder holding `files` (path, text), removed when
/// dropped.
struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Project {
        let dir = std::env::temp_dir().join(format!("lane-mod-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        Project(dir)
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

    /// The errors `lane check` reports for `folder/main.lane`.
    fn check(&self, folder: &str) -> String {
        self.lane(folder, &["check", "main.lane"]).1
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BAKERY: (&str, &str) = ("lane.bakery", "// The project root.\n");

const TYPES: (&str, &str) = (
    "types.recipe",
    "record point {
    x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    y__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
}
outcome parsed_point {
    POINT__PARSED_POINT gives point__point,
    EMPTY__PARSED_POINT,
    BAD__PARSED_POINT gives column__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i,
}
",
);

const SPEC: (&str, &str) = (
    "common/parsing.liner",
    "constant DIGIT_LIMIT__COUNT_I := 10__count_i;
constant ZERO_CODE__COUNT_I := 48__count_i;
function digit_value__count_i(symbol__character) range -1_000_000_000__count_i .. 1_000_000_000__count_i
-- requires character_code(symbol__character) >= ZERO_CODE__COUNT_I;
procedure greet(void);
function point_of__parsed_point(line__text[]);
",
);

const BODY: (&str, &str) = (
    "common/parsing.lane",
    "// Private: the program has its own `helper__count_i`.
function helper__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return x__count_i - ZERO_CODE__COUNT_I;
} end helper__count_i;

function digit_value__count_i(symbol__character) range -1_000_000_000__count_i .. 1_000_000_000__count_i
-- requires character_code(symbol__character) >= ZERO_CODE__COUNT_I;
{
    return helper__count_i(character_code(symbol__character));
} end digit_value__count_i;

procedure greet(void) {
    write_output(\"{DIGIT_LIMIT__COUNT_I}\\n\");
    return;
} end greet;

function point_of__parsed_point(line__text[]) {
    constant COMMA__INDEX_I_N := line__text.find(\",\");
    return EMPTY__PARSED_POINT if line__text.used() == 0;
    return BAD__PARSED_POINT(0) if COMMA__INDEX_I_N is null;
    return BAD__PARSED_POINT(0) if character_code(line__text[first]) < ZERO_CODE__COUNT_I;
    return BAD__PARSED_POINT((COMMA__INDEX_I_N - first) + 1__count_i)
            if character_code(line__text[COMMA__INDEX_I_N + 1__count_i]) < ZERO_CODE__COUNT_I;
    return POINT__PARSED_POINT(point {
        x__count_i := digit_value__count_i(line__text[first]),
        y__count_i := digit_value__count_i(line__text[COMMA__INDEX_I_N + 1__count_i]),
    });
} end point_of__parsed_point;
",
);

const MAIN: &str = "use local common::parsing { digit_value__count_i, greet, DIGIT_LIMIT__COUNT_I, point_of__parsed_point };

constant PROGRAM_OFFSET__COUNT_I := 1_000__count_i;

function helper__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return x__count_i + PROGRAM_OFFSET__COUNT_I;
} end helper__count_i;

procedure show(line__text[]) {
    constant LINE__PARSED_POINT := point_of__parsed_point(line__text);
    start context_show on LINE__PARSED_POINT {
        POINT__PARSED_POINT {
            constant SUM__COUNT_I := LINE__PARSED_POINT.point__point.x__count_i + LINE__PARSED_POINT.point__point.y__count_i;
            write_output(\"{SUM__COUNT_I}\\n\");
            leave context_show;
        }
        EMPTY__PARSED_POINT {
            write_output(\"empty\\n\");
            leave context_show;
        }
        BAD__PARSED_POINT {
            write_output(\"{LINE__PARSED_POINT.column__count_i}\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show;

procedure main(void) {
    variable limit__count_i[DIGIT_LIMIT__COUNT_I] range ? := { all := 0 };
    constant DIGIT__COUNT_I := digit_value__count_i(\"7\");
    greet();
    write_output(\"{DIGIT__COUNT_I}\\n\");
    write_output(\"{helper__count_i(1__count_i)}\\n\");
    write_output(\"{limit__count_i.capacity()}\\n\");
    show(\"3,4\");
    show(\"\");
    show(\"34\");
    show(\"3,\");
    return;
} end main;
";

fn project(name: &str, main: &str) -> Project {
    Project::new(name, &[BAKERY, TYPES, SPEC, BODY, ("app/main.lane", main)])
}

/// The same output, the same error (in the module's file), and the same
/// exit code on the VM and natively.
#[test]
fn a_program_with_a_module_runs_on_every_engine() {
    let p = project("engines", MAIN);
    let vm = p.lane("app", &["run", "main.lane", "--main", "main"]);
    assert_eq!(vm.0, "10\n7\n1001\n10\n7\nempty\n0\n");
    assert_eq!(vm.2, 70);
    // `show("3,")` reads past the text, in the module's code.
    assert!(vm.1.contains("[L1001]"), "{}", vm.1);
    let module = format!("common{}parsing.lane:23:31", std::path::MAIN_SEPARATOR);
    assert!(vm.1.contains(&module), "{}", vm.1);
    if cfg!(windows) {
        let built = p.lane(
            "app",
            &["build", "main.lane", "--main", "main", "-o", "main.exe"],
        );
        assert_eq!(built.2, 0, "{}", built.1);
        let out = Command::new(p.0.join("app").join("main.exe"))
            .output()
            .unwrap();
        let native = (
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
            out.status.code().unwrap_or(-1),
        );
        assert_eq!(native, vm);
    }
}

#[test]
fn a_problem_in_a_module_names_the_module() {
    let body = BODY.1.replace(
        "return x__count_i - ZERO_CODE__COUNT_I;",
        "return x__count_i - missing__count_i;",
    );
    let p = Project::new(
        "module_error",
        &[
            BAKERY,
            TYPES,
            SPEC,
            ("common/parsing.lane", &body),
            ("app/main.lane", MAIN),
        ],
    );
    let err = p.check("app");
    assert!(err.contains("[L0605]"), "{err}");
    assert!(err.contains("parsing.lane:3:"), "{err}");
}

#[test]
fn use_needs_a_bakery() {
    let p = Project::new("no_bakery", &[TYPES, SPEC, BODY, ("app/main.lane", MAIN)]);
    assert!(p.check("app").contains("[L0841]"));
    // A bakery that isn't blocks of `key: value` pairs is refused, in its
    // own file.
    let p = Project::new(
        "bad_bakery",
        &[
            ("lane.bakery", "target windows;\n"),
            TYPES,
            SPEC,
            BODY,
            ("app/main.lane", MAIN),
        ],
    );
    let err = p.check("app");
    assert!(
        err.contains("[L0883]") && err.contains("lane.bakery:1:"),
        "{err}"
    );
}

#[test]
fn use_lines_are_written_one_way() {
    let wildcard = MAIN.replace(
        "{ digit_value__count_i, greet, DIGIT_LIMIT__COUNT_I, point_of__parsed_point }",
        "{ * }",
    );
    assert!(project("wildcard", &wildcard)
        .check("app")
        .contains("[L0840]"));
    let late = format!("constant X__COUNT_I := 1__count_i;\n{MAIN}");
    assert!(project("late", &late).check("app").contains("[L0840]"));
    // `use lib` names a dependency the bakery pins (LN-521).
    let lib = MAIN.replace("use local", "use lib");
    let err = project("lib", &lib).check("app");
    assert!(
        err.contains("[L0842]") && err.contains("no dependency `common` is pinned"),
        "{err}"
    );
    // The word is package (LN-473); `lane explain` walks through two
    // versions of one package (LN-470).
    let explained = std::process::Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(["explain", "L0847"])
        .output()
        .expect("run lane");
    let text = String::from_utf8(explained.stdout).unwrap();
    for step in [
        "one version of each package",
        "find versions of the two whose dependencies agree",
        "change the version it asks for",
        "vendor a second copy",
        "import that copy by its own name",
    ] {
        assert!(text.contains(step), "{step}:\n{text}");
    }
}

#[test]
fn modules_must_exist_and_items_must_be_public() {
    let missing = MAIN.replace("common::parsing", "common::missing");
    let err = project("missing", &missing).check("app");
    assert!(
        err.contains("[L0842]") && err.contains("`common::missing`"),
        "{err}"
    );
    let private = MAIN.replace("greet,", "greet, helper__count_i,");
    let err = project("private", &private).check("app");
    assert!(err.contains("[L0843]") && err.contains("private"), "{err}");
    let twice = MAIN.replace("greet,", "greet, greet,");
    assert!(project("twice", &twice).check("app").contains("[L0843]"));
}

/// R26, LN-006: a module path joins its names with `::`; the earlier `.`,
/// and `::` written with a space, are L0300, whose help gives the path.
#[test]
fn a_module_path_is_joined_with_two_colons() {
    let help = "write `use local common::parsing { ... };`";
    for (name, written) in [("dotted", "common.parsing"), ("spaced", "common: :parsing")] {
        let err = project(name, &MAIN.replace("common::parsing", written)).check("app");
        assert!(err.contains("[L0300]") && err.contains(help), "{err}");
    }
    let err = project(
        "path_shown",
        &MAIN.replace("greet,", "greet, helper__count_i,"),
    )
    .check("app");
    assert!(err.contains("private to `common::parsing`"), "{err}");
}

#[test]
fn unused_imports_and_clashes_are_errors() {
    let unused = MAIN
        .replace(
            "constant DIGIT__COUNT_I := digit_value__count_i(\"7\");",
            "",
        )
        .replace("write_output(\"{DIGIT__COUNT_I}\\n\");", "");
    let unused = unused.replace("write_output(digit_value__count_i(\" \"));", "");
    let err = project("unused", &unused).check("app");
    assert!(
        err.contains("[L0845]") && err.contains("digit_value__count_i"),
        "{err}"
    );
    let clash = MAIN.replace(
        "function helper__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {",
        "constant DIGIT_limit__count_i := 3__count_i;\nfunction helper__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {",
    );
    assert!(project("clash", &clash).check("app").contains("[L0846]"));
}

#[test]
fn import_cycles_are_named() {
    let a = (
        "a/one.lane",
        "use local a::two { two__count_i };\nfunction one__count_i(void) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return two__count_i();\n} end one__count_i;\n",
    );
    let a_spec = (
        "a/one.liner",
        "function one__count_i(void) range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n",
    );
    let b = (
        "a/two.lane",
        "use local a::one { one__count_i };\nfunction two__count_i(void) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return one__count_i();\n} end two__count_i;\n",
    );
    let b_spec = (
        "a/two.liner",
        "function two__count_i(void) range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n",
    );
    let main = (
        "main.lane",
        "use local a::one { one__count_i };\nprocedure main(void) {\n    write_output(one__count_i());\n    write_output(\"\\n\");\n    return;\n} end main;\n",
    );
    let p = Project::new("cycle", &[BAKERY, a, a_spec, b, b_spec, main]);
    let err = p.check("");
    assert!(
        err.contains("[L0844]") && err.contains("a::one -> a::two -> a::one"),
        "{err}"
    );
}

/// A `.liner`'s constants are shared (LN-340), a constant array keeps
/// its dimensions' names, and a parameter's names cross the boundary
/// (R56): the importer's argument must name them, and the body repeats
/// them exactly (L0848).
#[test]
fn shared_constants_and_named_dimensions_cross_a_boundary() {
    let spec = "constant SIDE__COUNT_I := 2__count_i;
constant SQUARE__COUNT_I[x: 2__count_i][y: 2__count_i] := {
    {
        1__count_i,
        2__count_i,
    },
    {
        3__count_i,
        4__count_i,
    },
};
function corner__count_i(grid__count_i[x:][y:] range 0 .. 9__count_i) range 0 .. 9__count_i;
";
    let body = "function corner__count_i(grid__count_i[x:][y:] range 0 .. 9__count_i) range 0 .. 9__count_i {
    return grid__count_i[x: last][y: first];
} end corner__count_i;
";
    let main = "use local common::grids { SIDE__COUNT_I, SQUARE__COUNT_I, corner__count_i };

procedure main(void) {
    variable grid__count_i[x: SIDE__COUNT_I][y: SIDE__COUNT_I] range 0 .. 9__count_i := SQUARE__COUNT_I;
    write_output(\"{SIDE__COUNT_I} \");
    write_output(\"{corner__count_i(grid__count_i)}\");
    write_output(\" \");
    write_output(\"{SQUARE__COUNT_I[x: first][y: last]}\");
    write_output(\"\\n\");
    return;
} end main;
";
    let files = |name, spec: &str, body: &str, main: &str| {
        Project::new(
            name,
            &[
                BAKERY,
                ("common/grids.liner", spec),
                ("common/grids.lane", body),
                ("app/main.lane", main),
            ],
        )
    };
    let p = files("shared_named", spec, body, main);
    let vm = p.lane("app", &["run", "main.lane", "--main", "main"]);
    assert_eq!(vm.0, "2 3 2\n", "{}", vm.1);
    // The importer's array names other dimensions.
    let turned = main
        .replace("grid__count_i[x: SIDE", "grid__count_i[y: SIDE")
        .replace("][y: SIDE__COUNT_I] range", "][x: SIDE__COUNT_I] range");
    let p = files("shared_turned", spec, body, &turned);
    let err = p.check("app");
    assert!(err.contains("[L0637]"), "{err}");
    // The body names its parameter's dimensions differently.
    let other = body.replace("grid__count_i[x:][y:]", "grid__count_i[a:][b:]");
    let other = other.replace("[x: last][y: first]", "[a: last][b: first]");
    let p = files("shared_spec_names", spec, &other, main);
    let err = p.check("app");
    assert!(
        err.contains("[L0848]") && err.contains("parameters differ"),
        "{err}"
    );
}

#[test]
fn the_body_matches_its_spec() {
    let spec = SPEC.1.replace(
        "procedure greet(void);",
        "procedure greet(void);\nprocedure wave(void);",
    );
    let p = Project::new(
        "spec_missing",
        &[
            BAKERY,
            TYPES,
            ("common/parsing.liner", &spec),
            BODY,
            ("app/main.lane", MAIN),
        ],
    );
    let err = p.check("app");
    assert!(err.contains("[L0848]") && err.contains("wave"), "{err}");
    let spec = SPEC
        .1
        .replace(">= ZERO_CODE__COUNT_I;", ">= DIGIT_LIMIT__COUNT_I;");
    let p = Project::new(
        "spec_differs",
        &[
            BAKERY,
            TYPES,
            ("common/parsing.liner", &spec),
            BODY,
            ("app/main.lane", MAIN),
        ],
    );
    let err = p.check("app");
    assert!(err.contains("[L0848]") && err.contains("requires"), "{err}");
    // The spec repeats each range exactly (R22).
    let ranged = SPEC
        .1
        .replace("range -1_000_000_000__count_i ..", "range 0 ..");
    let p2 = Project::new(
        "spec_ranges_differ",
        &[
            BAKERY,
            TYPES,
            ("common/parsing.liner", &ranged),
            BODY,
            ("app/main.lane", MAIN),
        ],
    );
    let err = p2.check("app");
    assert!(
        err.contains("[L0848]") && err.contains("ranges differ"),
        "{err}"
    );
    // Checking the body on its own reads its spec too.
    let (_, err, code) = p.lane("common", &["check", "parsing.lane"]);
    assert!(code == 65 && err.contains("[L0848]"), "{err}");
    let p = project("body_alone", MAIN);
    let (_, err, code) = p.lane("common", &["check", "parsing.lane"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn types_crossing_a_boundary_are_seen_by_both_sides() {
    // The recipe sits in the module's folder, so the program doesn't read it.
    let p = Project::new(
        "boundary",
        &[
            BAKERY,
            ("common/types.recipe", TYPES.1),
            SPEC,
            BODY,
            ("app/main.lane", MAIN),
        ],
    );
    let err = p.check("app");
    assert!(
        err.contains("[L0849]") && err.contains("parsed_point"),
        "{err}"
    );
}

#[test]
fn recipes_apply_to_the_folders_below() {
    let main = "constant HEIGHT__COUNT_I := 2__count_i;

procedure main(void) {
    variable p__point := point {
        x__count_i := 1__count_i,
        y__count_i := HEIGHT__COUNT_I,
    };
    write_output(\"{p__point.y__count_i}\\n\");
    return;
} end main;
";
    let p = Project::new("below", &[BAKERY, TYPES, ("deep/er/main.lane", main)]);
    let (out, err, code) = p.lane("deep/er", &["run", "main.lane", "--main", "main"]);
    assert_eq!((out.as_str(), code), ("2\n", 0), "{err}");
}

/// A set's order is part of its type (R103), across a module too: the
/// `.liner` repeats it, and an importer passes a set with the same order.
#[test]
fn set_orders_cross_a_module_boundary() {
    let spec =
        "procedure show_largest(values__count_i_set range 0 .. 9__count_i order (descending));\n";
    let body =
        "procedure show_largest(values__count_i_set range 0 .. 9__count_i order (descending)) {
    constant LARGEST__COUNT_I_N := values__count_i_set.first();
    return if LARGEST__COUNT_I_N is null;
    write_output(\"{LARGEST__COUNT_I_N}\\n\");
    return;
} end show_largest;
";
    let main = "use local common::sets { show_largest };

constant SMALL__COUNT_I := 3__count_i;
constant LARGE__COUNT_I := 7__count_i;

procedure main(void) {
    variable values__count_i_set[4__count_i] range 0 .. 9__count_i order (descending) := {
        SMALL__COUNT_I,
        LARGE__COUNT_I,
    };
    show_largest(values__count_i_set);
    return;
} end main;
";
    let p = Project::new(
        "set_orders",
        &[
            BAKERY,
            ("common/sets.liner", spec),
            ("common/sets.lane", body),
            ("app/main.lane", main),
        ],
    );
    let (out, err, code) = p.lane("app", &["run", "main.lane", "--main", "main"]);
    assert_eq!((out.as_str(), code), ("7\n", 0), "{err}");
    // Passing a set in another order is an error at the call.
    let unordered = main.replace(" order (descending) := {", " := {");
    let p = Project::new(
        "set_orders_call",
        &[
            BAKERY,
            ("common/sets.liner", spec),
            ("common/sets.lane", body),
            ("app/main.lane", &unordered),
        ],
    );
    let err = p.check("app");
    assert!(err.contains("[L0833]"), "{err}");
    // The `.liner` writes the order as the body does.
    let p = Project::new(
        "set_orders_spec",
        &[
            BAKERY,
            (
                "common/sets.liner",
                "procedure show_largest(values__count_i_set range 0 .. 9__count_i);\n",
            ),
            ("common/sets.lane", body),
            ("app/main.lane", main),
        ],
    );
    let err = p.check("app");
    assert!(
        err.contains("[L0848]") && err.contains("set orders differ"),
        "{err}"
    );
}

/// A constant indexed by a choice keeps its choice index across the
/// boundary (LN-1101): the importer indexes it by a member or a value of
/// the choice, on the VM and natively, and must import the choice.
#[test]
fn a_choice_indexed_constant_crosses_a_boundary() {
    let spec = "choice heading {
    NORTH__HEADING,
    EAST__HEADING,
    SOUTH__HEADING,
    WEST__HEADING,
}

constant STEP_X__COUNT_I[heading] := {
    NORTH__HEADING := 0,
    EAST__HEADING := 1__count_i,
    SOUTH__HEADING := 0,
    WEST__HEADING := -1__count_i,
};

function turned_right__heading(facing__heading);
";
    let body = "constant RIGHT_OF__HEADING[heading] := {
    NORTH__HEADING := EAST__HEADING,
    EAST__HEADING := SOUTH__HEADING,
    SOUTH__HEADING := WEST__HEADING,
    WEST__HEADING := NORTH__HEADING,
};

function turned_right__heading(facing__heading) {
    return RIGHT_OF__HEADING[facing__heading];
} end turned_right__heading;
";
    let main = "use local common::turns { heading, STEP_X__COUNT_I, turned_right__heading };

procedure main(void) {
    write_output(\"{STEP_X__COUNT_I[WEST__HEADING]}\");
    write_output(\" \");
    write_output(\"{STEP_X__COUNT_I[turned_right__heading(NORTH__HEADING)]}\");
    write_output(\"\\n\");
    return;
} end main;
";
    let files = |name, main: &str| {
        Project::new(
            name,
            &[
                BAKERY,
                ("common/turns.liner", spec),
                ("common/turns.lane", body),
                ("app/main.lane", main),
            ],
        )
    };
    let p = files("choice_table", main);
    let vm = p.lane("app", &["run", "main.lane", "--main", "main"]);
    assert_eq!(vm.0, "-1 1\n", "{}", vm.1);
    let built = p.lane(
        "app",
        &["build", "main.lane", "--main", "main", "-o", "main.exe"],
    );
    assert_eq!(built.2, 0, "{}", built.1);
    let native = Command::new(p.0.join("app").join("main.exe"))
        .output()
        .expect("run the build");
    assert_eq!(String::from_utf8(native.stdout).unwrap(), "-1 1\n");
    // A position is no index for it, in the importer as in the module.
    let p = files(
        "choice_table_position",
        &main.replace("[WEST__HEADING]", "[first]"),
    );
    let err = p.check("app");
    assert!(err.contains("[L0828]"), "{err}");
    // The importer must see the choice.
    let p = files(
        "choice_table_unseen",
        &main.replace("{ heading, ", "{ ").replace(
            "STEP_X__COUNT_I[WEST__HEADING]",
            "STEP_X__COUNT_I.capacity()",
        ),
    );
    let err = p.check("app");
    assert!(err.contains("[L0849]") && err.contains("heading"), "{err}");
}

/// R119, LN-668: an imported routine or constant renamed with `as` on its
/// `use` line is known by its new name alone in the importing file, on
/// the VM and natively; a module may rename what it imports too.
#[test]
fn an_imported_item_may_be_renamed_with_as() {
    let main = MAIN
        .replace(
            "use local common::parsing { digit_value__count_i, greet, DIGIT_LIMIT__COUNT_I, point_of__parsed_point };",
            "use local common::parsing { digit_value__count_i as value_of__count_i, greet as hello, DIGIT_LIMIT__COUNT_I as MAX_DIGITS__COUNT_I, point_of__parsed_point };\nuse local common::twice { twice__count_i };",
        )
        .replace("digit_value__count_i(\"7\")", "value_of__count_i(\"7\")")
        .replace(
            "greet();",
            "hello();\n    write_output(\"{twice__count_i(4__count_i)}\\n\");",
        )
        .replace("[DIGIT_LIMIT__COUNT_I]", "[MAX_DIGITS__COUNT_I]");
    let twice = [
        (
            "common/twice.liner",
            "function twice__count_i(x__count_i range 0 .. 9__count_i) range 0 .. 99__count_i;\n",
        ),
        (
            "common/twice.lane",
            "use local common::parsing { DIGIT_LIMIT__COUNT_I as TEN__COUNT_I };\n\nfunction twice__count_i(x__count_i range 0 .. 9__count_i) range 0 .. 99__count_i {\n    return x__count_i * TEN__COUNT_I;\n} end twice__count_i;\n",
        ),
    ];
    let files = |main: &str, name: &str| {
        Project::new(
            name,
            &[
                BAKERY,
                TYPES,
                SPEC,
                BODY,
                twice[0],
                twice[1],
                ("app/main.lane", main),
            ],
        )
    };
    let p = files(&main, "renamed");
    let vm = p.lane("app", &["run", "main.lane", "--main", "main"]);
    assert_eq!(vm.0, "10\n40\n7\n1001\n10\n7\nempty\n0\n", "{}", vm.1);
    if cfg!(windows) {
        let built = p.lane(
            "app",
            &["build", "main.lane", "--main", "main", "-o", "main.exe"],
        );
        assert_eq!(built.2, 0, "{}", built.1);
        let out = Command::new(p.0.join("app").join("main.exe"))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), vm.0);
    }
    // The old name is no name in the file, so the file may declare its own.
    let own = main
        .replace(
            "constant PROGRAM_OFFSET__COUNT_I := 1_000__count_i;",
            "constant PROGRAM_OFFSET__COUNT_I := 1_000__count_i;\nconstant DIGIT_LIMIT__COUNT_I := 3__count_i;",
        )
        .replace(
            "write_output(\"{limit__count_i.capacity()}\\n\");",
            "write_output(\"{limit__count_i.capacity()} {DIGIT_LIMIT__COUNT_I}\\n\");",
        );
    let vm = files(&own, "renamed_own").lane("app", &["run", "main.lane", "--main", "main"]);
    assert!(vm.0.contains("\n10 3\n"), "{}{}", vm.0, vm.1);
    // ... and using it is an unknown name.
    let old = main.replace("value_of__count_i(\"7\")", "digit_value__count_i(\"7\")");
    let err = files(&old, "renamed_old").check("app");
    assert!(
        err.contains("`digit_value__count_i` is imported as `value_of__count_i`"),
        "{err}"
    );
    // A new name keeps the unit and the kind of name, and renames
    // something (L0260).
    for (list, says) in [
        (
            "digit_value__count_i as value_of__metres_i, greet, DIGIT_LIMIT__COUNT_I",
            "name different units",
        ),
        (
            "digit_value__count_i as VALUE__COUNT_I, greet, DIGIT_LIMIT__COUNT_I",
            "in lower case",
        ),
        (
            "digit_value__count_i as digit_value__count_i, greet, DIGIT_LIMIT__COUNT_I",
            "renames nothing",
        ),
        (
            "digit_value__count_i, greet as hello__count_i, DIGIT_LIMIT__COUNT_I",
            "name different units",
        ),
        (
            "digit_value__count_i, greet, DIGIT_LIMIT__COUNT_I as limit__count_i",
            "in capitals",
        ),
    ] {
        let bad = MAIN.replace("digit_value__count_i, greet, DIGIT_LIMIT__COUNT_I", list);
        let err = project("bad_alias", &bad).check("app");
        assert!(
            err.contains("[L0260]") && err.contains(says),
            "{list}: {err}"
        );
    }
    // A unit is not renamed (L0260); a type is (LN-1340, below).
    let typed = MAIN.replace(
        "point_of__parsed_point };",
        "point_of__parsed_point };\nuse local common::shapes { sides as edges };",
    );
    let p = Project::new(
        "renamed_unit",
        &[
            BAKERY,
            TYPES,
            SPEC,
            BODY,
            ("common/shapes.liner", "unit sides;\n"),
            ("common/shapes.lane", "// Only the unit.\n"),
            ("app/main.lane", &typed),
        ],
    );
    let err = p.check("app");
    assert!(
        err.contains("[L0260]") && err.contains("a unit can't be renamed"),
        "{err}"
    );
}

const SHAPES_LINER: (&str, &str) = (
    "common/shapes.liner",
    "record shape {
    sides__count_i range 0 .. 9__count_i;
}
choice gear_state {
    PARK__GEAR_STATE,
    DRIVE__GEAR_STATE,
}
function make__shape(n__count_i range 0 .. 9__count_i);
function next__gear_state(g__gear_state);
",
);

const SHAPES_BODY: (&str, &str) = (
    "common/shapes.lane",
    "function make__shape(n__count_i range 0 .. 9__count_i) {
    return shape {
        sides__count_i := n__count_i,
    };
} end make__shape;

function next__gear_state(g__gear_state) {
    return DRIVE__GEAR_STATE if g__gear_state == PARK__GEAR_STATE;
    return PARK__GEAR_STATE;
} end next__gear_state;
",
);

/// LN-1340: a type renamed with `as` on its `use` line, and with it every
/// name in the importing file whose unit is the type (values, routines,
/// choice members), mapped back to the type's own name before the file is
/// checked and merged; on the VM and natively.
#[test]
fn a_type_may_be_renamed_with_as() {
    let main = "use local common::shapes { shape as form, gear_state as gear, make__shape as make__form, next__gear_state };

procedure main(void) {
    constant ONE__FORM := make__form(3__count_i);
    variable other__form := form {
        sides__count_i := 5__count_i,
    };
    variable g__gear := PARK__GEAR;
    g__gear := next__gear(g__gear);
    other__form := ONE__FORM;
    write_output(\"{other__form.sides__count_i}\\n\");
    start context_drive if g__gear == DRIVE__GEAR {
        write_output(\"drive\\n\");
        leave context_drive;
    } end context_drive;
    return;
} end main;
";
    let p = Project::new(
        "renamed_types",
        &[BAKERY, SHAPES_LINER, SHAPES_BODY, ("app/main.lane", main)],
    );
    let vm = p.lane("app", &["run", "main.lane", "--main", "main"]);
    assert_eq!(vm.0, "3\ndrive\n", "{}", vm.1);
    if cfg!(windows) {
        let built = p.lane(
            "app",
            &["build", "main.lane", "--main", "main", "-o", "main.exe"],
        );
        assert_eq!(built.2, 0, "{}", built.1);
        let out = Command::new(p.0.join("app").join("main.exe"))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), vm.0);
    }
    // A new name with `__`, the same name, or a type the file's recipes
    // declare is L1384.
    for (from, to, says) in [
        ("shape as form", "shape as x__form", "with no `__`"),
        ("shape as form", "shape as shape", "renames nothing"),
        (
            "gear_state as gear",
            "gear_state as form",
            "the new name of two types",
        ),
    ] {
        let bad = main.replace(from, to);
        let p = Project::new(
            "renamed_types_bad",
            &[BAKERY, SHAPES_LINER, SHAPES_BODY, ("app/main.lane", &bad)],
        );
        let err = p.check("app");
        assert!(err.contains("[L1384]") && err.contains(says), "{to}: {err}");
    }
    let p = Project::new(
        "renamed_types_own",
        &[
            BAKERY,
            SHAPES_LINER,
            SHAPES_BODY,
            (
                "app/types.recipe",
                "record form {\n    x__count_i range 0 .. 9__count_i;\n}\n",
            ),
            ("app/main.lane", main),
        ],
    );
    let err = p.check("app");
    assert!(
        err.contains("[L1384]") && err.contains("declares too"),
        "{err}"
    );
}

/// LN-1161: a `.liner` holds the encoding of a choice it declares, which
/// comes with the choice to every importer: the program's status takes
/// its exit codes from it, on the VM and natively. No other file encodes
/// that choice, and a `.liner` encodes only its own choices (L0280).
#[test]
fn a_choices_encoding_in_its_liner_comes_with_it() {
    let spec = "choice verdict {
    PASSED__VERDICT,
    FAILED__VERDICT,
}

encoding verdict exit_code {
    PASSED__VERDICT := 0,
    FAILED__VERDICT := 3,
}

procedure verdict__verdict(passed__flag);
";
    let body = "procedure verdict__verdict(passed__flag) {
    return PASSED__VERDICT if passed__flag;
    write_output(\"FAILED\\n\");
    return FAILED__VERDICT;
} end verdict__verdict;
";
    let main = "use local common::answers { verdict__verdict, verdict };

procedure check__verdict(void) {
    variable v__verdict := verdict__verdict(false);
    return v__verdict;
} end check__verdict;
"
    .to_string();
    let files = |main: &str, spec: &str| -> Vec<(String, String)> {
        vec![
            (BAKERY.0.to_string(), BAKERY.1.to_string()),
            ("common/answers.liner".to_string(), spec.to_string()),
            ("common/answers.lane".to_string(), body.to_string()),
            ("app/main.lane".to_string(), main.to_string()),
        ]
    };
    let owned = files(&main, spec);
    let refs: Vec<(&str, &str)> = owned
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let p = Project::new("liner_encoding", &refs);
    let (out, err, code) = p.lane("app", &["run", "main.lane", "--main", "check__verdict"]);
    assert_eq!((out.as_str(), code), ("FAILED\n", 3), "{err}");
    let exe = p.0.join("app").join("check.exe");
    let exe_arg = exe.display().to_string();
    let (_, err, code) = p.lane(
        "app",
        &[
            "build",
            "main.lane",
            "--main",
            "check__verdict",
            "-o",
            &exe_arg,
        ],
    );
    assert_eq!(code, 0, "{err}");
    let ran = Command::new(&exe).output().expect("run the build");
    assert_eq!(
        (
            String::from_utf8_lossy(&ran.stdout).to_string(),
            ran.status.code()
        ),
        ("FAILED\n".to_string(), Some(3))
    );
    // An importer's recipe may not encode the module's choice.
    let mut owned = files(&main, spec);
    owned.push((
        "app/status.recipe".to_string(),
        "encoding verdict exit_code {\n    PASSED__VERDICT := 0,\n    FAILED__VERDICT := 1,\n}\n"
            .to_string(),
    ));
    let refs: Vec<(&str, &str)> = owned
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let p = Project::new("liner_encoding_elsewhere", &refs);
    let err = p.check("app");
    assert!(
        err.contains("[L0280]") && err.contains("only its module encodes it"),
        "{err}"
    );
    // A `.liner` encodes only a choice it declares.
    let mut owned = files(&main, spec);
    owned.push((
        "common/kinds.recipe".to_string(),
        "choice kind {\n    A__KIND,\n    B__KIND,\n}\n".to_string(),
    ));
    owned[1]
        .1
        .push_str("\nencoding kind exit_code {\n    A__KIND := 0,\n    B__KIND := 1,\n}\n");
    let refs: Vec<(&str, &str)> = owned
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let p = Project::new("liner_encoding_foreign", &refs);
    let err = p.lane("common", &["check", "answers.lane"]).1;
    assert!(
        err.contains("[L0280]") && err.contains("encodes only the choices it declares"),
        "{err}"
    );
}

/// LN-1105: an outcome with a collection payload, declared in a `.liner`,
/// crosses a module boundary: the module builds it, the importer reads
/// the collection in its member's branch.
#[test]
fn a_collection_payload_crosses_a_module_boundary() {
    let spec = "outcome parsed_numbers {
    NUMBERS__PARSED_NUMBERS gives numbers__count_i_set[8__count_i] range 0 .. 9__count_i,
    MALFORMED__PARSED_NUMBERS,
}

function numbers_of__parsed_numbers(line__text[]);
";
    let body = "constant ZERO_CODE__COUNT_I := 48__count_i;
constant NINE_CODE__COUNT_I := 57__count_i;

function numbers_of__parsed_numbers(line__text[]) {
    variable found__count_i_set[16__count_i] range 0 .. 9__count_i := {};
    start loop_each for c__character in line__text {
        start context_digit if character_code(c__character) < ZERO_CODE__COUNT_I {
            return MALFORMED__PARSED_NUMBERS;
        } end context_digit;
        start context_high if character_code(c__character) > NINE_CODE__COUNT_I {
            return MALFORMED__PARSED_NUMBERS;
        } end context_high;
        found__count_i_set := found__count_i_set.add(character_code(c__character) - ZERO_CODE__COUNT_I);
        restart loop_each;
    } end loop_each;
    return NUMBERS__PARSED_NUMBERS(found__count_i_set);
} end numbers_of__parsed_numbers;
";
    let main = "use local common::numbers { numbers_of__parsed_numbers, parsed_numbers };

procedure show(line__text[]) {
    variable parsed__parsed_numbers := numbers_of__parsed_numbers(line__text);
    start context_show on parsed__parsed_numbers {
        NUMBERS__PARSED_NUMBERS {
            write_output(\"{parsed__parsed_numbers.numbers__count_i_set.used()} different\\n\");
            leave context_show;
        }
        MALFORMED__PARSED_NUMBERS {
            write_output(\"malformed\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show;

procedure main(void) {
    show(\"31415\");
    show(\"3x\");
    return;
} end main;
";
    let p = Project::new(
        "payload_module",
        &[
            BAKERY,
            ("common/numbers.liner", spec),
            ("common/numbers.lane", body),
            ("app/main.lane", main),
        ],
    );
    let (out, err, code) = p.lane("app", &["run", "main.lane", "--main", "main"]);
    assert_eq!(
        (out.as_str(), code),
        ("4 different\nmalformed\n", 0),
        "{err}"
    );
}

/// LN-006: a name qualified by its module in an expression,
/// `parsing::digit_value__count_i(x)`, means the name alone: the path is
/// the end of an imported module's path, and the item is on its `use`
/// line, by its name in this file. A call, a procedure call and a
/// constant take it, on the VM and natively.
#[test]
fn a_name_may_be_qualified_by_its_module() {
    let main = MAIN
        .replace(
            "constant DIGIT__COUNT_I := digit_value__count_i(\"7\");",
            "constant DIGIT__COUNT_I := parsing::digit_value__count_i(\"7\") + common::parsing::digit_value__count_i(\"0\");",
        )
        .replace("    greet();", "    parsing::greet();")
        .replace(
            "[DIGIT_LIMIT__COUNT_I]",
            "[parsing::DIGIT_LIMIT__COUNT_I]",
        )
;
    let p = project("qualified", &main);
    let vm = p.lane("app", &["run", "main.lane", "--main", "main"]);
    assert_eq!(vm.0, "10\n7\n1001\n10\n7\nempty\n0\n", "{}", vm.1);
    if cfg!(windows) {
        let built = p.lane(
            "app",
            &["build", "main.lane", "--main", "main", "-o", "main.exe"],
        );
        assert_eq!(built.2, 0, "{}", built.1);
        let out = Command::new(p.0.join("app").join("main.exe"))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), vm.0);
    }
    // A renamed item is qualified by its new name, its only one here.
    let renamed = MAIN
        .replace(
            "{ digit_value__count_i, greet,",
            "{ digit_value__count_i as value_of__count_i, greet,",
        )
        .replace(
            "digit_value__count_i(\"7\")",
            "parsing::value_of__count_i(\"7\")",
        );
    let vm =
        project("qualified_renamed", &renamed).lane("app", &["run", "main.lane", "--main", "main"]);
    assert!(vm.0.starts_with("10\n7\n"), "{}{}", vm.0, vm.1);
    for (from, to, code, says) in [
        (
            "digit_value__count_i(\"7\")",
            "shapes::digit_value__count_i(\"7\")",
            "L1381",
            "imports no module `shapes`",
        ),
        (
            "    greet();",
            "    parsing::helper();",
            "L1383",
            "doesn't list `helper`",
        ),
        (
            "{ digit_value__count_i, greet,",
            "{ digit_value__count_i as value_of__count_i, greet,",
            "L1383",
            "is imported as `value_of__count_i`",
        ),
    ] {
        let mut bad = MAIN.replace(from, to);
        if code == "L1383" && says.contains("imported as") {
            bad = bad.replace(
                "digit_value__count_i(\"7\")",
                "parsing::digit_value__count_i(\"7\")",
            );
        }
        let err = project("qualified_bad", &bad).check("app");
        assert!(
            err.contains(&format!("[{code}]")) && err.contains(says),
            "{to}: {err}"
        );
    }
    // A space inside `::` is two colons (L0300 in a `use` path).
    let split = MAIN.replace("common::parsing", "common: :parsing");
    let err = project("qualified_split", &split).check("app");
    assert!(err.contains("[L0300]"), "{err}");
}
