//! Tests of declaring with no value (R112, definite assignment), of
//! whole-array assignment in a declaration's forms (R113), of the escapes
//! for alert, backspace, escape, form feed and vertical tab (LN-211), and
//! of `--proven` (R115). The programs run on the VM and natively here
//! (`tests::run_in`), and on Linux too in `native/differential.rs`.

use crate::tests::run_in;
use crate::Recipe;

pub(crate) const ASSIGNMENT_TYPES: &str = "record plot {
    cells__count_i[3__count_i] range 0 .. 9__count_i;
    label__text[4__count_i];
}
choice shade {
    LIGHT__SHADE,
    DARK__SHADE,
}
type code is text[3__count_i];
";

pub(crate) fn assignment_types() -> Vec<Recipe> {
    vec![Recipe {
        file: "assignment.recipe".into(),
        source: ASSIGNMENT_TYPES.into(),
    }]
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(
        &assignment_types(),
        src,
        "main",
        std::path::PathBuf::from("."),
    )
}

fn diags(src: &str) -> Vec<crate::diag::Diagnostic> {
    crate::front_end_with(src, &assignment_types()).1
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

/// Variables declared with no value, of every kind (ranges, sizes,
/// records, choices, named text, nullable, bit patterns, an array indexed
/// by a choice), assigned after guards and in every arm; whole arrays
/// refilled with a fill and with lists (a variable, a row, a record's
/// array field, text); and the five new escapes.
pub(crate) const NO_VALUE_AND_REFILL: &str = concat!(
    r#"constant SIZE__COUNT_I := 3__count_i;
constant TWO__COUNT_I := 2__count_i;
constant FIVE__COUNT_I := 5__count_i;
constant NINE__COUNT_I := 9__count_i;
constant ALL_ONES__BITS8 := 0xFF;
constant CONTROLS__TEXT := "\a\b\e\f\v";

// -1, 0 or 1: every arm assigns the result.
function sign__count_i(x__count_i range -9__count_i .. 9__count_i) range -1__count_i .. 1__count_i {
    variable result__count_i range -1__count_i .. 1__count_i;
    start context_sign if x__count_i < 0 {
        result__count_i := -1__count_i;
        leave context_sign;
    } else if x__count_i > 0 {
        result__count_i := 1__count_i;
        leave context_sign;
    } else {
        // zero is its own sign
        result__count_i := 0;
        leave context_sign;
    }
    end context_sign;
    return result__count_i;
} end sign__count_i;

// The last even item of `xs`, or null: guards before the assignment.
function last_even__count_i_n(xs__count_i[] range 0 .. 9__count_i) range 0 .. 9__count_i {
    variable found__count_i_n range 0 .. 9__count_i;
    return null if xs__count_i.capacity() == 0;
    found__count_i_n := null;
    start loop_each for x__count_i in xs__count_i {
        restart loop_each if (x__count_i mod TWO__COUNT_I) != 0;
        found__count_i_n := x__count_i;
        restart loop_each;
    }
    end loop_each;
    return found__count_i_n;
} end last_even__count_i_n;

// The shade of a count, through `on` over a choice: both branches assign.
function flipped__shade(s__shade) {
    variable other__shade;
    start context_flip on s__shade {
        LIGHT__SHADE {
            other__shade := DARK__SHADE;
            leave context_flip;
        }
        DARK__SHADE {
            other__shade := LIGHT__SHADE;
            leave context_flip;
        }
    }
    end context_flip;
    return other__shade;
} end flipped__shade;

procedure main(void) {
    constant EVENS__COUNT_I[SIZE__COUNT_I] := {
        4__count_i,
        7__count_i,
        8__count_i,
    };
    variable total__count_i range 0 .. 100__count_i;
    variable grid__count_i[x: SIZE__COUNT_I, y: SIZE__COUNT_I] range 0 .. 9__count_i;
    variable plot__plot;
    variable shade__shade;
    variable word__code;
    variable maybe__count_i_n range 0 .. 9__count_i;
    variable line__text[8__count_i];
    variable row__character[8__count_i];
    variable masks__bits8[SIZE__COUNT_I];
    variable by_shade__count_i[shade] range 0 .. 9__count_i;
    total__count_i := FIVE__COUNT_I;
    grid__count_i := { all := 0 };
    grid__count_i[x: last, y: all] := {
        1__count_i,
        FIVE__COUNT_I,
        NINE__COUNT_I,
    };
    plot__plot := plot {
        cells__count_i := { all := 1__count_i },
        label__text := "ab",
    };
    plot__plot.cells__count_i := {
        NINE__COUNT_I,
        0,
        grid__count_i[x: last, y: first + 1__count_i],
    };
    plot__plot.label__text := "zzzz";
    shade__shade := flipped__shade(LIGHT__SHADE);
    word__code := "xy";
    maybe__count_i_n := last_even__count_i_n(EVENS__COUNT_I);
    line__text := "hi";
    masks__bits8 := { all := ALL_ONES__BITS8 };
    by_shade__count_i := {
        LIGHT__SHADE := 1__count_i,
        DARK__SHADE := NINE__COUNT_I,
    };
    write_output("{total__count_i}\n");
    write_output("{grid__count_i[x: first, y: first]}");
    write_output("\n");
    write_output("{grid__count_i[x: last, y: first + 1__count_i]}");
    write_output("\n");
    write_output("{plot__plot.cells__count_i[last]}");
    write_output("\n");
    write_output("{plot__plot.label__text}\n");
    start context_shown_29 on shade__shade {
        LIGHT__SHADE {
            write_output("LIGHT__SHADE");
            leave context_shown_29;
        }
        DARK__SHADE {
            write_output("DARK__SHADE");
            leave context_shown_29;
        }
    } end context_shown_29;
    write_output("\n");
    write_output("{word__code}\n");
    start context_shown_34 if maybe__count_i_n is null {
        write_output("true\n");
        leave context_shown_34;
    } else {
        write_output("false\n");
        leave context_shown_34;
    } end context_shown_34;
    write_output("{line__text}\n");
    write_hex(to_bits64(to_count(masks__bits8[last])), DIGITS8__COUNT_I);
    write_output("{by_shade__count_i[DARK__SHADE]}");
    write_output("\n");
    write_output("{sign__count_i(-NINE__COUNT_I)}");
    write_output("\n");
    write_output("{sign__count_i(0)}");
    write_output("\n");
    row__character := { all := "-" };
    write_output("{row__character}\n");
    row__character := {
        "a",
        "b",
        "c",
        "d",
        "e",
        "f",
        "g",
        "h",
    };
    write_output("{row__character}\n");
    write_output("{character_code(CONTROLS__TEXT[first])}");
    write_output("\n");
    write_output("{character_code(CONTROLS__TEXT[first + 1__count_i])}");
    write_output("\n");
    write_output("{character_code(CONTROLS__TEXT[first + TWO__COUNT_I])}");
    write_output("\n");
    write_output("{character_code(CONTROLS__TEXT[last - 1__count_i])}");
    write_output("\n");
    write_output("{character_code(CONTROLS__TEXT[last])}");
    write_output("\n");
    return;
} end main;
"#,
    crate::tests::hex_helper!()
);

pub(crate) const NO_VALUE_AND_REFILL_OUTPUT: &str = "5
0
5
5
zzzz
DARK__SHADE
xy
false
hi
0xff
9
-1
0
--------
abcdefgh
7
8
27
12
11
";

#[test]
fn no_value_and_refill_run_the_same_on_both_engines() {
    assert_eq!(
        run(NO_VALUE_AND_REFILL).unwrap(),
        NO_VALUE_AND_REFILL_OUTPUT
    );
}

/// LN-902: floats declared with no value (alone, an array of them, and
/// nullable) are assigned later and read, on both engines. Their starting
/// value, never read, is the float `0.0`, not the whole number `0`, which
/// a float can't be stored over (L1010).
#[test]
fn floats_declared_with_no_value_run_on_both_engines() {
    let src = "constant SIZE__COUNT_I := 2__count_i;
constant HALF__COUNT_F := 0.5__count_f;
procedure main(void) {
    variable measured__count_f;
    variable levels__count_f[SIZE__COUNT_I];
    variable maybe__count_f_n;
    variable last__count_f;
    measured__count_f := HALF__COUNT_F;
    levels__count_f := { all := HALF__COUNT_F };
    levels__count_f[last] := measured__count_f + HALF__COUNT_F;
    maybe__count_f_n := null;
    last__count_f := levels__count_f[last];
    write_output(\"{measured__count_f:exact} {last__count_f:exact}\\n\");
    return;
} end main;
";
    let formats = crate::tests::exact_format();
    assert_eq!(
        crate::tests::run_in_formats(&[], &formats, src).unwrap(),
        "0.5 1.0\n"
    );
}

/// A function body with `body`, declaring `x__count_i` with no value.
fn with_x(body: &str) -> String {
    format!(
        "constant LIMIT__COUNT_I := 5__count_i;
function f__count_i(a__count_i range 0 .. 9__count_i, items__count_i[] range 0 .. 9__count_i) range 0 .. 9__count_i {{
    variable x__count_i range 0 .. 9__count_i;
{body}}} end f__count_i;
procedure main(void) {{
    return;
}} end main;
"
    )
}

#[test]
fn a_variable_assigned_on_every_path_may_be_read() {
    let fine = [
        // Assigned straight away, and after a guard.
        "    return 0 if a__count_i > LIMIT__COUNT_I;\n    x__count_i := a__count_i;\n    return x__count_i;\n",
        // Every arm, with an `else`.
        "    start context_c if a__count_i > LIMIT__COUNT_I {\n        x__count_i := 1__count_i;\n        leave context_c;\n    } else {\n        // the rest\n        x__count_i := 0;\n        leave context_c;\n    }\n    end context_c;\n    return x__count_i;\n",
        // An arm that doesn't assign it returns instead.
        "    start context_c if a__count_i > LIMIT__COUNT_I {\n        return 0;\n    }\n    end context_c;\n    x__count_i := a__count_i;\n    return x__count_i;\n",
        // A loop that assigns it before it reads it, on every pass.
        "    start context_l {\n        x__count_i := a__count_i;\n        leave context_l if x__count_i > 0;\n        leave context_l;\n    }\n    end context_l;\n    return x__count_i;\n",
        // A for-each that reads it only after assigning it in the pass.
        "    start loop_e for item__count_i in items__count_i {\n        x__count_i := item__count_i;\n        restart loop_e if x__count_i > 0;\n        restart loop_e;\n    }\n    end loop_e;\n    return 0;\n",
        // A guard context that always returns, then the assignment.
        "    start context_g if a__count_i == 0 {\n        return 0;\n    }\n    end context_g;\n    x__count_i := a__count_i;\n    return x__count_i;\n",
    ];
    for body in fine {
        assert!(
            codes(&with_x(body)).is_empty(),
            "{body}\n{:?}",
            codes(&with_x(body))
        );
    }
}

#[test]
fn a_read_that_may_come_first_names_the_read_and_the_path() {
    let cases = [
        // Read before anything assigns it.
        (
            "    return x__count_i;\n",
            "nothing assigns it between its declaration (line 3) and here",
        ),
        // In a condition.
        (
            "    start context_c if x__count_i > 0 {\n        return 1__count_i;\n    }\n    end context_c;\n    return 0;\n",
            "between its declaration",
        ),
        // One arm and no `else`.
        (
            "    start context_c if a__count_i > LIMIT__COUNT_I {\n        x__count_i := 1__count_i;\n        leave context_c;\n    }\n    end context_c;\n    return x__count_i;\n",
            "when no arm of `context_c` (line 4) is taken, nothing assigns it",
        ),
        // Left before the assignment.
        (
            "    start context_l {\n        leave context_l if a__count_i == 0;\n        x__count_i := a__count_i;\n        leave context_l;\n    }\n    end context_l;\n    return x__count_i;\n",
            "on the path that leaves `context_l` at line 5, nothing has assigned it",
        ),
        // A for-each with no items.
        (
            "    start loop_e for item__count_i in items__count_i {\n        x__count_i := item__count_i;\n        restart loop_e;\n    }\n    end loop_e;\n    return x__count_i;\n",
            "when `loop_e` (line 4) has no items",
        ),
        // Assigned later in the loop's body than it is read: the first
        // pass reads it unassigned.
        (
            "    start loop_l {\n        leave loop_l if x__count_i > 0;\n        x__count_i := a__count_i;\n        restart loop_l;\n    }\n    end loop_l;\n    return 0;\n",
            "between its declaration",
        ),
        // Its own right side.
        (
            "    x__count_i := x__count_i + 1__count_i;\n    return x__count_i;\n",
            "between its declaration",
        ),
    ];
    for (body, path) in cases {
        let ds = diags(&with_x(body));
        let codes: Vec<&str> = ds.iter().map(|d| d.code).collect();
        assert_eq!(codes, vec!["L0628"], "{body}");
        assert!(
            ds[0]
                .message
                .contains("`x__count_i` may be read here before it is assigned"),
            "{}",
            ds[0].message
        );
        assert!(ds[0].message.contains(path), "{}", ds[0].message);
        assert!(ds[0].help.as_deref().unwrap_or("").contains("(line 3)"));
    }
    // Writing an element needs the whole array assigned first; the help
    // says how (R113).
    let src = "constant SIZE__COUNT_I := 3__count_i;
procedure main(void) {
    variable xs__count_i[SIZE__COUNT_I] range 0 .. 9__count_i;
    xs__count_i[first] := 1__count_i;
    xs__count_i := { all := 0 };
    return;
} end main;
";
    let ds = diags(src);
    assert_eq!(ds.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0628"]);
    assert!(ds[0]
        .message
        .contains("writing an element or a field needs the whole variable assigned"));
    assert!(ds[0]
        .help
        .as_deref()
        .unwrap()
        .contains("`xs__count_i := { all := ... };`"));
    // Reported once per variable.
    let twice = with_x("    return x__count_i + x__count_i;\n");
    assert_eq!(codes(&twice), vec!["L0628"]);
}

#[test]
fn constants_and_module_level_variables_need_their_value() {
    let src = "variable shared__count_i range 0 .. 9__count_i;
procedure main(void) {
    constant LIMIT__COUNT_I;
    return;
} end main;
";
    let ds = diags(src);
    let codes: Vec<&str> = ds.iter().map(|d| d.code).collect();
    assert_eq!(codes, vec!["L0629", "L0629"]);
    assert!(ds[0]
        .message
        .contains("file-level variable `shared__count_i` needs its value"));
    assert!(ds[1]
        .message
        .contains("constant `LIMIT__COUNT_I` needs its value"));
    for code in ["L0628", "L0629"] {
        assert!(crate::diag::explain(code).is_some(), "{code}");
    }
}

#[test]
fn refills_are_checked_as_declarations_are() {
    let main = |decls: &str, body: &str| {
        format!(
            "constant SIZE__COUNT_I := 3__count_i;\nprocedure main(void) {{\n{decls}{body}    return;\n}} end main;\n"
        )
    };
    let grid = "    variable grid__count_i[SIZE__COUNT_I] range 0 .. 9__count_i := { all := 0 };\n";
    // Too few items (L0601), one per line (L0603), a single value (L0616).
    assert_eq!(
        codes(&main(
            grid,
            "    grid__count_i := {\n        1__count_i,\n        0,\n    };\n"
        )),
        vec!["L0601"]
    );
    assert_eq!(
        codes(&main(
            grid,
            "    grid__count_i := { 1__count_i, 0, 1__count_i, };\n"
        )),
        // A list on one line is one error (LN-1494).
        vec!["L0603"]
    );
    assert_eq!(
        codes(&main(
            "    variable n__count_i range 0 .. 9__count_i := 0;\n",
            "    n__count_i := { all := 0 };\n"
        )),
        vec!["L0616"]
    );
    // A fill value always outside the range is caught as a store (L0724).
    let codes_out = codes(&main(
        grid,
        "    grid__count_i := { all := -1__count_i };\n",
    ));
    assert_eq!(codes_out, vec!["L0724"]);
    // Numbers in a list follow R108: named, and only `0` bare.
    assert_eq!(
        codes(&main(
            grid,
            "    grid__count_i := {\n        1__count_i,\n        7__count_i,\n        0,\n    };\n"
        )),
        Vec::<&str>::new()
    );
    assert_eq!(
        codes(&main(
            grid,
            "    grid__count_i := {\n        1__count_i,\n        7,\n        0,\n    };\n"
        )),
        vec!["L0311"]
    );
    // A constant can't be refilled; a collection isn't an array.
    assert_eq!(
        codes(&main(
            "    constant FIXED__COUNT_I[SIZE__COUNT_I] := { all := 0 };\n",
            "    FIXED__COUNT_I := { all := 1__count_i };\n"
        )),
        vec!["L0606"]
    );
    // A collection is emptied with `{}` (R121), the one form it takes
    // after its declaration; a fill or a list is refused.
    let queue = |body: &str| {
        main(
            "    variable q__count_i_queue[SIZE__COUNT_I] range 0 .. 9__count_i := {};\n",
            body,
        )
    };
    assert_eq!(
        codes(&queue("    q__count_i_queue := {};\n")),
        Vec::<&str>::new()
    );
    assert_eq!(
        codes(&queue("    q__count_i_queue := { all := 1__count_i };\n")),
        vec!["L0616"]
    );
    assert_eq!(
        codes(&queue(
            "    q__count_i_queue := {\n        1__count_i,\n    };\n"
        )),
        vec!["L0616"]
    );
    let d = diags(&queue("    q__count_i_queue := { all := 1__count_i };\n"));
    assert_eq!(
        d[0].message,
        "`q__count_i_queue` is a collection: `{}` empties it, and nothing else in braces is assigned to it"
    );
    // A set and a map too, and nowhere but a whole collection.
    let set = main(
        "    variable s__count_i_set[SIZE__COUNT_I] range 0 .. 9__count_i := {};\n    variable m__count_i_to_count_i_map[SIZE__COUNT_I] range 0 .. 9__count_i := {};\n",
        "    s__count_i_set := {};\n    m__count_i_to_count_i_map := {};\n",
    );
    assert_eq!(codes(&set), Vec::<&str>::new());
}

#[test]
fn the_control_escapes_are_one_character_each() {
    let src = "procedure main(void) {
    start context_written_1 {
        constant SHOWN_1__COUNT_I := character_code(\"\\a\");
        write_output(\"{SHOWN_1__COUNT_I}\");
        leave context_written_1;
    } end context_written_1;
    write_output(\"\\n\");
    start context_written_2 {
        constant SHOWN_2__COUNT_I := character_code(\"\\b\");
        write_output(\"{SHOWN_2__COUNT_I}\");
        leave context_written_2;
    } end context_written_2;
    write_output(\"\\n\");
    start context_written_3 {
        constant SHOWN_3__COUNT_I := character_code(\"\\e\");
        write_output(\"{SHOWN_3__COUNT_I}\");
        leave context_written_3;
    } end context_written_3;
    write_output(\"\\n\");
    start context_written_4 {
        constant SHOWN_4__COUNT_I := character_code(\"\\f\");
        write_output(\"{SHOWN_4__COUNT_I}\");
        leave context_written_4;
    } end context_written_4;
    write_output(\"\\n\");
    start context_written_5 {
        constant SHOWN_5__COUNT_I := character_code(\"\\v\");
        write_output(\"{SHOWN_5__COUNT_I}\");
        leave context_written_5;
    } end context_written_5;
    write_output(\"\\n\");
    return;
} end main;
";
    assert_eq!(run(src).unwrap(), "7\n8\n27\n12\n11\n");
    // `\x` is not an escape (the recommendation in LN-211).
    let bad = "procedure main(void) {\n    write_output(\"\\x1b\\n\");\n    return;\n} end main;\n";
    assert_eq!(codes(bad), vec!["L0103"]);
    let help = crate::diag::explain("L0103").unwrap();
    assert!(help.contains("`\\e` (escape, 27)"), "{help}");
}
