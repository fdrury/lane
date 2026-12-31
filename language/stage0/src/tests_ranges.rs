//! Tests of ranges (R22, R98): where they are required, `range ?`, the
//! run-time checks (identical on the VM and natively, `tests::run_in`; on
//! Linux too in `native/differential.rs`), and `lane ranges`.

use crate::tests::{main_with, run_in};
use crate::Recipe;

fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end_with(src, &types())
        .1
        .iter()
        .map(|d| d.code)
        .collect()
}

fn messages(src: &str) -> Vec<String> {
    crate::front_end_with(src, &types())
        .1
        .iter()
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect()
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&types(), src, "main", ".".into())
}

pub(crate) const RANGE_TYPES: &str = "unit metres;
unit centimetres equals 1/100 * metres;
record car {
    speed__count_i range 0 .. 300__count_i;
    gears__count_i[2__count_i] range 1__count_i .. 6__count_i;
    best__count_i_n range 0 .. 9__count_i;
}
";

pub(crate) fn types() -> Vec<Recipe> {
    vec![Recipe {
        file: "ranges.recipe".into(),
        source: RANGE_TYPES.into(),
    }]
}

/// The listing for a program checked with the test recipe.
fn listing(src: &str) -> String {
    let (program, _) = crate::front_end_with(src, &types());
    crate::ranges::listing(&program.ranges, &|_| "main.lane".to_string())
}

#[test]
fn whole_numbers_declare_where_ranges_are_required() {
    // Parameters, results, fields, and module-level variables: explicit.
    assert_eq!(
        codes(
            "function f__count_i(x__count_i) range 0 .. 9__count_i {\n    return 1__count_i;\n} end f__count_i;\n"
        ),
        vec!["L0720"]
    );
    assert_eq!(
        codes(
            "function f__count_i(x__count_i range 0 .. 9__count_i) {\n    return 1__count_i;\n} end f__count_i;\n"
        ),
        vec!["L0720"]
    );
    assert_eq!(codes("variable g__count_i := 0;\n"), vec!["L0720"]);
    let field = "record box {\n    size__count_i;\n}\n";
    let d = crate::front_end_with(
        "",
        &[Recipe {
            file: "box.recipe".into(),
            source: field.into(),
        }],
    )
    .1;
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0720"]);
    assert_eq!(d[0].file.as_deref(), Some("box.recipe"));
    // Locals: explicit or `?`, and the fix-it says so.
    let local =
        main_with("    variable n__count_i := 0;\n    write_output(\"{n__count_i}\\n\");\n");
    assert_eq!(
        messages(&local),
        vec!["L0720: `n__count_i` is a whole number, so it declares a range, or `range ?` for one the compiler calculates"]
    );
    let help = crate::front_end_with(&local, &types()).1[0]
        .help
        .clone()
        .unwrap();
    assert!(
        help.contains("variable n__count_i range ? := ...;"),
        "{help}"
    );
    // Arrays, collections, and nullable whole numbers need one too.
    for decl in [
        "    variable a__count_i[3__count_i] := { all := 0 };\n",
        "    variable q__count_i_queue[4__count_i] := {};\n",
        "    variable m__count_i_to_count_i_map[4__count_i] := {};\n",
        "    variable b__count_i_n := null;\n",
    ] {
        assert_eq!(codes(&main_with(decl)), vec!["L0720"], "{decl}");
    }
    // Constants and things that aren't whole numbers need none.
    let fine = "constant LIMIT__COUNT_I := 9__count_i;\nprocedure main(void) {\n    constant SIZE__COUNT_I := LIMIT__COUNT_I + 1__count_i;\n    variable on__flag := true;\n    variable b__bits8 := 0x01;\n    variable q__car_queue[2__count_i] := {};\n    write_output(\"{SIZE__COUNT_I}\\n\");\n    return;\n} end main;\n";
    assert!(codes(fine).is_empty(), "{:?}", messages(fine));
}

#[test]
fn ranges_only_where_they_belong() {
    for (src, says) in [
        (
            "constant LIMIT__COUNT_I range 0 .. 9__count_i := 9__count_i;\n",
            "the constant `LIMIT__COUNT_I` needs no range: its value is its range",
        ),
        (
            "procedure main(void) {\n    variable on__flag range 0 .. 1__count_i := true;\n    return;\n} end main;\n",
            "`on__flag` isn't a whole number, so it takes no range",
        ),
        (
            "function f__count_i(x__count_i range ?) range 0 .. 9__count_i {\n    return 1__count_i;\n} end f__count_i;\n",
            "`range ?` is only for local variables; a parameter declares its range",
        ),
        (
            "variable g__count_i range ? := 0;\n",
            "`range ?` is only for local variables; a file-level variable declares its range",
        ),
        (
            "procedure p(void) range 0 .. 9__count_i {\n    return;\n} end p;\n",
            "the procedure `p` has no result, so it takes no range",
        ),
    ] {
        let m = messages(src);
        assert_eq!(m, vec![format!("L0721: {says}")], "{src}");
    }
}

#[test]
fn range_bounds_are_constant_and_ordered() {
    let src = |range: &str| {
        main_with(&format!(
            "    variable n__count_i {range} := 0;\n    write_output(\"{{n__count_i}}\\n\");\n"
        ))
    };
    assert_eq!(codes(&src("range 9__count_i .. 0")), vec!["L0722"]);
    // A bound beyond any whole number is one when it is read (LN-1343).
    assert_eq!(
        codes(&src(
            "range 0 .. 999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999__count_i"
        )),
        vec!["L0106"]
    );
    let not_constant = "procedure main(void) {\n    constant GUESS__COUNT_I := 3__count_i;\n    variable k__count_i range 0 .. 9__count_i := GUESS__COUNT_I;\n    variable n__count_i range 0 .. k__count_i := 0;\n    write_output(\"{n__count_i}\\n\");\n    return;\n} end main;\n";
    assert_eq!(codes(not_constant), vec!["L0722"]);
    // Constants and arithmetic fold; bounds may be negative.
    let folded = "constant SIZE__COUNT_I := 10__count_i;\nprocedure main(void) {\n    variable n__count_i range -SIZE__COUNT_I .. (SIZE__COUNT_I * 2__count_i) - 1__count_i := -SIZE__COUNT_I;\n    variable g__count_i[SIZE__COUNT_I] range 0 .. SIZE__COUNT_I - 1__count_i := { all := SIZE__COUNT_I - 1__count_i };\n    write_output(\"{n__count_i}\\n\");\n    write_output(\"{g__count_i[last]}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n";
    assert!(codes(folded).is_empty(), "{:?}", messages(folded));
    assert_eq!(run(folded).unwrap(), "-10\n9\n");
    // Sizes come before the range.
    let order = "procedure main(void) {\n    variable g__count_i range 0 .. 9__count_i [3__count_i] := { all := 0 };\n    return;\n} end main;\n";
    assert!(codes(order).contains(&"L0722"));
}

/// Calculated ranges: loops bounded by `restarts()`, for-each, counters,
/// guards, clamps, and stores that only select.
pub(crate) const CALCULATED: &str = "constant ROWS__COUNT_I := 4__count_i;
constant PASSES__COUNT_I := 5__count_i;
constant STEP__COUNT_I := 2__count_i;
constant CAP__COUNT_I := 50__count_i;
constant COUNTDOWN__COUNT_I := 20__count_i;
constant SAMPLE_CELLS__COUNT_I := {
    3__count_i,
    4__count_i,
};

function score__count_i(cells__count_i[] range 0 .. 9__count_i) range 0 .. 1_000__count_i {
    variable best__count_i range ? := 0;
    variable steps__count_i range ? := 0;
    variable lit__count_i range ? := 0;
    variable row__count_i range ? := 0;
    variable capped__count_i range ? := 0;
    variable down__count_i range ? := COUNTDOWN__COUNT_I;
    variable grid__count_i[x: ROWS__COUNT_I][y: 3__count_i] range ? := { all := 1__count_i };
    start loop_passes if loop_passes.restarts() < PASSES__COUNT_I {
        steps__count_i := steps__count_i + STEP__COUNT_I;
        restart loop_passes;
    } end loop_passes;
    start loop_rows if row__count_i < ROWS__COUNT_I {
        start loop_cells for cell__count_i in grid__count_i[x: first + row__count_i] {
            lit__count_i := lit__count_i + cell__count_i;
            restart loop_cells;
        } end loop_cells;
        row__count_i := row__count_i + 1__count_i;
        restart loop_rows;
    } end loop_rows;
    start loop_cap {
        leave loop_cap if capped__count_i >= CAP__COUNT_I;
        capped__count_i := minimum(capped__count_i + cells__count_i[first], CAP__COUNT_I);
        restart loop_cap;
    } end loop_cap;
    start loop_down if down__count_i > 0 {
        down__count_i := down__count_i - 1__count_i;
        best__count_i := maximum(best__count_i, down__count_i);
        restart loop_down;
    } end loop_down;
    return steps__count_i + lit__count_i + capped__count_i + best__count_i;
} end score__count_i;

procedure main(void) {
    variable cells__count_i[2__count_i] range 0 .. 9__count_i := SAMPLE_CELLS__COUNT_I;
    write_output(\"{score__count_i(cells__count_i)}\");
    write_output(\"\\n\");
    return;
} end main;
";

#[test]
fn ranges_are_calculated_from_every_store() {
    // The for-each that totals a row is one reduction (L0928, LN-598), and
    // `loop_cap` has no bound and no measure (L0955, LN-548).
    assert_eq!(
        codes(CALCULATED),
        vec!["L0928", "L0955"],
        "{:?}",
        messages(CALCULATED)
    );
    assert_eq!(run(CALCULATED).unwrap(), "91\n");
    let l = listing(CALCULATED);
    for (name, range) in [
        ("steps__count_i", "0 to 10"),
        ("lit__count_i", "0 to 12"),
        ("row__count_i", "0 to 4"),
        ("capped__count_i", "0 to 50"),
        ("down__count_i", "0 to 20"),
        ("best__count_i", "0 to 20"),
        ("grid__count_i", "1 to 1"),
    ] {
        let line = l
            .lines()
            .find(|x| x.trim_start().starts_with(name))
            .unwrap_or_else(|| panic!("{name}\n{l}"));
        assert!(line.contains(&format!(" {range} ")), "{name}: {line}\n{l}");
    }
    // Where each `?` came from, and the width it implies.
    assert!(
        l.contains("from `steps__count_i + STEP__COUNT_I` (line 20): a step of 2 to 2, at most 5 times (passes of loop_passes)"),
        "{l}"
    );
    assert!(l.contains("unsigned 8"), "{l}");
    // Every store into the result is proved in range: no check is kept.
    assert!(l.contains("Run-time range checks: 0 kept"), "{l}");
}

#[test]
fn a_range_that_cant_be_calculated_names_the_store_and_the_fix() {
    let unbounded = "function total__count_i(values__count_i[] range 0 .. 9__count_i) range 0 .. 1_000__count_i {\n    variable sum__count_i range ? := 0;\n    start loop_each for v__count_i in values__count_i {\n        sum__count_i := sum__count_i + v__count_i;\n        restart loop_each;\n    } end loop_each;\n    return sum__count_i;\n} end total__count_i;\n";
    // The loop is a sum (L0928, LN-598), whose range is calculated.
    let d: Vec<_> = crate::front_end_with(unbounded, &types())
        .1
        .into_iter()
        .filter(|d| d.code != "L0928")
        .collect();
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0723");
    assert_eq!(
        d[0].message,
        "the range of `sum__count_i` can't be calculated: `sum__count_i + v__count_i` (line 4) moves it on every pass of `loop_each`, and nothing bounds how many passes there are"
    );
    let help = d[0].help.clone().unwrap();
    assert!(
        help.contains("variable sum__count_i range LOW .. HIGH"),
        "{help}"
    );
    assert!(help.contains("loop_each.restarts() < N"), "{help}");
    let growth = main_with("    constant ROUNDS__COUNT_I := 3__count_i;\n    constant GROWTH__COUNT_I := 10__count_i;\n    variable n__count_i range ? := 1__count_i;\n    start loop_grow if loop_grow.restarts() < ROUNDS__COUNT_I {\n        n__count_i := n__count_i * GROWTH__COUNT_I;\n        restart loop_grow;\n    } end loop_grow;\n    write_output(\"{n__count_i}\\n\");\n");
    let m = messages(&growth);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(
        m[0].starts_with("L0723: the range of `n__count_i` can't be calculated: `n__count_i * GROWTH__COUNT_I` (line 6) can make it grow"),
        "{m:?}"
    );
    // A value from outside may be any 64-bit number until it is
    // validated: the square of one passes 64 bits, so the local holds 128
    // (LN-1753), the cube of one passes 128 bits, so it holds 256
    // (LN-1940), and the fifth power of one passes 256 bits, which is
    // L0723.
    let outside = main_with("    variable n__count_i_n range ? := \"12\".parse_integer();\n    variable m__count_i range ? := 0;\n    start context_m on n__count_i_n {\n        null {\n            leave context_m;\n        }\n        not null {\n            m__count_i := n__count_i_n * n__count_i_n;\n            leave context_m;\n        }\n    } end context_m;\n    write_output(\"{m__count_i}\\n\");\n");
    assert_eq!(messages(&outside), Vec::<String>::new());
    assert_eq!(run(&outside), Ok("144\n".to_string()));
    let cube = outside.replace(
        "m__count_i := n__count_i_n * n__count_i_n;",
        "m__count_i := (n__count_i_n * n__count_i_n) * n__count_i_n;",
    );
    assert_eq!(messages(&cube), Vec::<String>::new());
    assert_eq!(run(&cube), Ok("1728\n".to_string()));
    let fifth = outside.replace(
        "m__count_i := n__count_i_n * n__count_i_n;",
        "m__count_i := ((n__count_i_n * n__count_i_n) * n__count_i_n) * (n__count_i_n * n__count_i_n);",
    );
    let m = messages(&fifth);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(
        m[0].starts_with("L0723: the calculated range of `m__count_i`, -")
            && m[0].contains("is wider than 256 bits"),
        "{m:?}"
    );
}

/// Stores the checker can't prove in range: checked while running, the
/// same on the VM and natively. The input picks which store fails.
pub(crate) fn failing_store(input: i64) -> String {
    format!(
        "constant HALVES__COUNT_I := 2__count_i;
constant CRUISING__COUNT_I := 10__count_i;
constant MARGIN__COUNT_I := 2__count_i;
constant SPEED_SCALE__COUNT_I := 100__count_i;

function clamp__count_i(x__count_i range 0 .. 100__count_i) range 0 .. 50__count_i {{
    return x__count_i;
}} end clamp__count_i;

function half__count_i_n(x__count_i range 0 .. 100__count_i) range 0 .. 20__count_i {{
    return null if x__count_i == 0;
    return (x__count_i / HALVES__COUNT_I).round_toward_zero();
}} end half__count_i_n;

procedure main(void) {{
    variable digits__text[8__count_i] := \"{input}\";
    variable input__count_i_n range ? := digits__text.parse_integer();
    variable length__metres_i_n range ? := digits__text.parse_integer();
    variable n__count_i range 0 .. 100__count_i := 0;
    variable h__count_i_n range 0 .. 20__count_i := null;
    variable g__count_i[3__count_i] range 1__count_i .. 6__count_i := {{ all := 1__count_i }};
    variable m__metres_i range 0 .. 99__metres_i := 0;
    variable cm__centimetres_i range 0 .. 250__centimetres_i := 0;
    variable fast__car := car {{
        speed__count_i := CRUISING__COUNT_I,
        gears__count_i := {{ all := 1__count_i }},
        best__count_i_n := null,
    }};
    return if input__count_i_n is null;
    return if length__metres_i_n is null;
    write_output(\"1\\n\");
    n__count_i := input__count_i_n;
    write_output(\"{{n__count_i}}\\n\");
    write_output(\"{{clamp__count_i(n__count_i)}}\");
    write_output(\"\\n\");
    h__count_i_n := half__count_i_n(n__count_i - MARGIN__COUNT_I);
    start context_shown_119 if h__count_i_n is null {{
        write_output(\"true\");
        leave context_shown_119;
    }} else {{
        write_output(\"false\");
        leave context_shown_119;
    }} end context_shown_119;
    write_output(\"\\n\");
    g__count_i[first] := n__count_i;
    fast__car.speed__count_i := n__count_i * SPEED_SCALE__COUNT_I;
    m__metres_i := length__metres_i_n;
    cm__centimetres_i := m__metres_i;
    write_output(\"{{cm__centimetres_i}}\\n\");
    return;
}} end main;
"
    )
}

/// Each input of `failing_store` that fails, and the message.
pub(crate) const FAILURES: &[(i64, &str)] = &[
    (200, "200 is outside the range 0 to 100 of `n__count_i`"),
    (
        60,
        "60 is outside the range 0 to 50 of the result of `clamp__count_i`",
    ),
    (
        1,
        "-1 is outside the range 0 to 100 of the parameter `x__count_i` of `half__count_i_n`",
    ),
    (
        45,
        "21 is outside the range 0 to 20 of the result of `half__count_i_n`",
    ),
    (7, "7 is outside the range 1 to 6 of `g__count_i`"),
    (
        4,
        "400 is outside the range 0 to 300 of the field `speed__count_i`",
    ),
    (
        3,
        "300 is outside the range 0 to 250 of `cm__centimetres_i`",
    ),
];

#[test]
fn stores_out_of_range_stop_with_the_value_the_range_and_where() {
    // Null passes a range check; 2 passes them all.
    assert_eq!(run(&failing_store(2)).unwrap(), "1\n2\n2\ntrue\n200\n");
    for (input, says) in FAILURES {
        let src = failing_store(*input);
        assert_eq!(run(&src), Err(vec!["L1020"]), "{input}");
        let mut out = Vec::new();
        let d =
            crate::run_program(&src, &types(), "main", ".".into(), &mut out).expect_err("fails");
        assert_eq!(d[0].message, *says, "{input}");
        assert!(String::from_utf8(out).unwrap().starts_with("1\n"));
    }
    // Every store here has a run-time check, except the constants'.
    let l = listing(&failing_store(2));
    assert!(l.contains("Run-time range checks: 8 kept"), "{l}");
}

#[test]
fn checks_are_omitted_where_the_range_is_proved() {
    let src = main_with("    constant START__COUNT_I := 3__count_i;\n    constant PASSES__COUNT_I := 5__count_i;\n    variable n__count_i range 0 .. 10__count_i := START__COUNT_I;\n    variable m__count_i range 0 .. 20__count_i := 0;\n    start loop_add if loop_add.restarts() < PASSES__COUNT_I {\n        m__count_i := n__count_i + loop_add.restarts();\n        restart loop_add;\n    } end loop_add;\n    n__count_i := m__count_i;\n    write_output(\"{n__count_i}\\n\");\n");
    let l = listing(&src);
    assert!(
        l.contains("omitted  main.lane:4:51  `START__COUNT_I` into `n__count_i` (0 to 10): 3 to 3"),
        "{l}"
    );
    assert!(l.contains("omitted  main.lane:7:23  `n__count_i + loop_add.restarts()` into `m__count_i` (0 to 20): 0 to 14"), "{l}");
    assert!(
        l.contains("kept     main.lane:10:19  `m__count_i` into `n__count_i` (0 to 10): 0 to 20"),
        "{l}"
    );
    assert!(
        l.contains("Run-time range checks: 1 kept, 3 omitted"),
        "{l}"
    );
    // A store always outside its range is an error when compiling.
    let always =
        main_with("    constant OVER_LIMIT__COUNT_I := 11__count_i;\n    variable n__count_i range 0 .. 10__count_i := OVER_LIMIT__COUNT_I;\n    write_output(\"{n__count_i}\\n\");\n");
    assert_eq!(
        messages(&always),
        vec!["L0724: `OVER_LIMIT__COUNT_I` is always outside the range of `n__count_i`: it is 11 to 11, and the range is 0 to 10"]
    );
    // An array stored whole must fit inside the destination's range.
    let whole = "function double__count_i(values__count_i[] range 0 .. 9__count_i) range 0 .. 9__count_i {\n    variable out__count_i[2__count_i] range ? := { all := 0 };\n    out__count_i[first] := values__count_i[first] * FACTOR__COUNT_I;\n    return out__count_i;\n} end double__count_i;\nconstant FACTOR__COUNT_I := 2__count_i;\n";
    let m = messages(whole);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(
        m[0].starts_with(
            "L0725: `out__count_i` holds 0 to 18, but the result of `double__count_i` takes 0 to 9"
        ),
        "{m:?}"
    );
}

#[test]
fn the_listing_shows_declared_and_calculated_ranges() {
    let l = listing(CALCULATED);
    assert!(l.contains("function score__count_i (main.lane:11)"), "{l}");
    assert!(l.contains("  result "), "{l}");
    let cells = l
        .lines()
        .find(|x| x.trim_start().starts_with("cells__count_i"))
        .unwrap();
    assert!(
        cells.contains("parameter") && cells.contains("0 to 9"),
        "{l}"
    );
    assert!(
        l.contains("Locals: 1 declared, 7 calculated (`range ?`), 0 not calculable."),
        "{l}"
    );
}

/// LN-1342: every built-in has an entry for the range checker, so a new
/// one can't be stored unchecked because no one gave it an interval; and
/// one the operators type as a whole number isn't marked as giving none.
#[test]
fn every_builtin_has_a_range_entry() {
    use crate::ranges::{builtin_range, BuiltinRange};
    use crate::types::Operand;
    let bits = Operand::Bits {
        width: 8,
        literal: None,
    };
    let tries: [&[Operand]; 7] = [
        &[],
        &[Operand::Whole],
        &[Operand::Whole, Operand::Whole],
        &[Operand::Float],
        &[Operand::Float, Operand::Whole],
        &[Operand::Character],
        &[bits],
    ];
    for b in crate::builtins::ALL {
        let entry = builtin_range(b.name);
        assert!(
            entry.is_some(),
            "`{}` has no entry in `ranges::builtin_range`: say how the ranges see its result (LN-1342)",
            b.name
        );
        let whole = tries.iter().any(|args| {
            matches!(
                crate::types::builtin(b.name, args),
                Some(Ok(Operand::Whole))
            )
        });
        assert!(
            !(whole && entry == Some(BuiltinRange::NotWhole)),
            "`{}` gives a whole number, but `ranges::builtin_range` says it gives none",
            b.name
        );
    }
}

/// LN-1342: a stored value whose interval the ranges don't know is
/// checked where it is stored, never left out as proved; a built-in's
/// result out of its destination's range stops the program (L1020) on
/// both engines, and one always outside it is an error when compiling.
#[test]
fn a_value_with_no_known_range_is_checked_where_it_is_stored() {
    // `absolute_value` of -5 .. 5 is proved inside 0 .. 5 ...
    let src = main_with(
        "    variable x__count_i range -5__count_i .. 5__count_i := 0;\n    variable n__count_i range 0 .. 5__count_i := 0;\n    n__count_i := absolute_value(x__count_i);\n    write_output(\"{n__count_i}\");\n",
    );
    let (mut program, d) = crate::front_end_with(&src, &types());
    assert!(d.is_empty(), "{d:#?}");
    let stored = |r: &crate::ranges::Report| {
        r.checks
            .iter()
            .find(|c| c.value.contains("absolute_value"))
            .map(|c| (c.kept, c.interval))
            .unwrap()
    };
    assert_eq!(
        stored(&program.ranges),
        (false, Some(crate::ranges::Iv::new(0, 5)))
    );
    // ... but a call the ranges know nothing of may give any whole number.
    struct Rename;
    impl crate::walk::VisitMut for Rename {
        fn expr(&mut self, e: &mut crate::ast::Expr) {
            crate::walk::walk_expr(self, e);
            if let crate::ast::ExprKind::Call { callee, .. } = &mut e.kind {
                if callee.norm == "absolute_value" {
                    callee.norm = "absolute_value_unlisted".into();
                    callee.text = "absolute_value_unlisted".into();
                }
            }
        }
    }
    crate::walk::walk_items(&mut Rename, &mut program.items);
    let (d, report, _) = crate::ranges::check(&program, false);
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(stored(&report), (true, Some(crate::ranges::Iv::full())));
    // A built-in's result out of range stops where it is stored: no
    // arguments are given, so `argument_count()` is 0.
    let count = main_with(
        "    variable n__count_i range 1__count_i .. 9__count_i := argument_count();\n    write_output(\"{n__count_i}\");\n",
    );
    assert_eq!(run(&count).unwrap_err(), vec!["L1020"]);
    // One always outside the range is an error when compiling.
    let byte = "constant MASK__BITS8 := 0xFF;\n\nprocedure main(void) {\n    variable n__count_i range 300__count_i .. 400__count_i := to_count(MASK__BITS8);\n    write_output(\"{n__count_i}\");\n    return;\n} end main;\n";
    assert_eq!(codes(byte), vec!["L0724"]);
}

/// LN-1370: a `range ?` stored from a value the ranges know nothing of
/// can't be worked out, so it is L0723; one stored from a value that never
/// exists (an empty queue's item, a quotient by a `?` that is only 0) adds
/// nothing to the range, as before.
#[test]
fn a_calculated_range_stored_from_an_unknown_value_is_an_error() {
    let src = main_with(
        "    variable x__count_i range -5__count_i .. 5__count_i := 0;\n    variable n__count_i range ? := 0;\n    n__count_i := absolute_value(x__count_i);\n    write_output(\"{n__count_i}\");\n",
    );
    let (mut program, d) = crate::front_end_with(&src, &types());
    assert!(d.is_empty(), "{d:#?}");
    struct Rename;
    impl crate::walk::VisitMut for Rename {
        fn expr(&mut self, e: &mut crate::ast::Expr) {
            crate::walk::walk_expr(self, e);
            if let crate::ast::ExprKind::Call { callee, .. } = &mut e.kind {
                if callee.norm == "absolute_value" {
                    callee.norm = "absolute_value_unlisted".into();
                    callee.text = "absolute_value_unlisted".into();
                }
            }
        }
    }
    crate::walk::walk_items(&mut Rename, &mut program.items);
    let (d, _, _) = crate::ranges::check(&program, false);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0723"],
        "{d:#?}"
    );
    assert!(d[0].message.contains("n__count_i"), "{}", d[0].message);
    // No value ever exists: an empty queue's item, and a quotient whose
    // divisor is a `?` that is only 0. That division always stops the
    // program, L0727 (LN-1487), but its store is no unknown value: no
    // L0723.
    let empty = main_with(
        "    variable q__count_i_queue[2__count_i] range ? := {};\n    variable zero__count_i range ? := 0;\n    variable six__count_i range ? := 6__count_i;\n    variable item__count_i range ? := 0;\n    variable quotient__count_i range ? := 0;\n    start context_some if q__count_i_queue.used() > 0 {\n        constant FIRST__COUNT_I_N := q__count_i_queue.first();\n        start context_present if FIRST__COUNT_I_N is not null {\n            item__count_i := FIRST__COUNT_I_N;\n            leave context_present;\n        } end context_present;\n        leave context_some;\n    } end context_some;\n    quotient__count_i := (six__count_i / zero__count_i).round_toward_zero();\n    write_output(\"{item__count_i} {quotient__count_i}\");\n",
    );
    let (program, d) = crate::front_end_with(&empty, &types());
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0727"],
        "{d:#?}"
    );
    let (d, report, _) = crate::ranges::check(&program, false);
    assert!(d.iter().all(|d| d.code != "L0723"), "{d:#?}");
    let range_of = |name: &str| {
        report
            .sections
            .iter()
            .flat_map(|s| s.vars.iter())
            .find(|v| v.name == name)
            .map(|v| v.range)
    };
    assert_eq!(
        range_of("item__count_i"),
        Some(Some(crate::ranges::Iv::point(0)))
    );
    assert_eq!(
        range_of("quotient__count_i"),
        Some(Some(crate::ranges::Iv::point(0)))
    );
}

/// L0728 (LN-1488, R100): a condition, or a part of one, the checker
/// proves always true or always false where it is tested.
#[test]
fn a_condition_always_true_or_false_is_an_error() {
    let l0728 = |src: &str| -> Vec<String> {
        messages(src)
            .into_iter()
            .filter(|m| m.starts_with("L0728"))
            .collect()
    };
    // AoC 2026 day 3: a remainder is always below its divisor, so the
    // second part of the start line is always true, whatever the divisor.
    let day3 = "procedure main(void) {
    variable line__text[40__count_i] := \"#.#.\\n#..#\\n\";
    constant AT__INDEX_I_N := line__text.find(\"\\n\");
    start context_valid if AT__INDEX_I_N is not null {
        constant COLUMNS__COUNT_I := (AT__INDEX_I_N - first) + 1__count_i;
        variable squares__count_i range 0 .. 99__count_i := 0;
        start loop_walk for symbol__character in line__text {
            start context_square if (symbol__character == \"#\") and ((loop_walk.restarts() rem COLUMNS__COUNT_I) != COLUMNS__COUNT_I) {
                squares__count_i := minimum(squares__count_i + 1__count_i, 99__count_i);
                leave context_square;
            } end context_square;
            restart loop_walk;
        } end loop_walk;
        write_output(\"{squares__count_i}\\n\");
        leave context_valid;
    } end context_valid;
    return;
} end main;
";
    let found = l0728(day3);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains(
            "`(loop_walk.restarts() rem COLUMNS__COUNT_I) != COLUMNS__COUNT_I` is always true"
        ) && found[0].contains("always below `COLUMNS__COUNT_I`"),
        "{found:?}"
    );
    // A comparison its ranges settle, with the range in the message; an
    // `else if` read with the arms above it false; a part of an `and`
    // read with the parts before it true; both sides the same; a literal.
    let settled = "procedure main(void) {
    variable i__count_i range 0 .. 9__count_i := 3__count_i;
    variable n__count_i range 0 .. 99__count_i := 5__count_i;
    start context_a if i__count_i > 20__count_i {
        write_output(\"big\\n\");
        leave context_a;
    } else if n__count_i < 50__count_i {
        write_output(\"small\\n\");
        leave context_a;
    } else if n__count_i >= 50__count_i {
        write_output(\"large\\n\");
        leave context_a;
    } else {
        // nothing else
        leave context_a;
    } end context_a;
    start context_b if (n__count_i > 10__count_i) and (n__count_i > 5__count_i) {
        write_output(\"more\\n\");
        leave context_b;
    } end context_b;
    start loop_c {
        leave loop_c if n__count_i == n__count_i;
        restart loop_c if true;
        leave loop_c;
    } end loop_c;
    return;
} end main;
";
    let found = l0728(settled);
    assert_eq!(found.len(), 5, "{found:?}");
    assert!(
        found[0]
            .contains("`i__count_i > 20__count_i` is always false here: `i__count_i` is 0 to 9"),
        "{found:?}"
    );
    assert!(
        found[1].contains("`n__count_i >= 50__count_i` is always true"),
        "{found:?}"
    );
    assert!(
        found[2].contains("`n__count_i > 5__count_i` is always true"),
        "{found:?}"
    );
    assert!(
        found[3].contains("both sides are `n__count_i`"),
        "{found:?}"
    );
    assert!(found[4].contains("the literal `true`"), "{found:?}");
    // A loop's pass count reaches its bound on the pass that ends it, so
    // a bound on the start line or at a `restart` is never constant.
    let passes = "procedure main(void) {
    variable total__count_i range 0 .. 99__count_i := 0;
    start loop_a if loop_a.restarts() < 5__count_i {
        total__count_i := total__count_i + 1__count_i;
        restart loop_a;
    } end loop_a;
    start loop_b {
        total__count_i := minimum(total__count_i + 1__count_i, 99__count_i);
        restart loop_b if loop_b.restarts() < 3__count_i;
        leave loop_b;
    } end loop_b;
    write_output(\"{total__count_i}\\n\");
    return;
} end main;
";
    assert_eq!(l0728(passes), Vec::<String>::new());
    // A choice of configuration: only named constants and literals.
    let configured = "constant WIDTH__COUNT_I := 100__count_i;
procedure main(void) {
    start context_wide if WIDTH__COUNT_I > 80__count_i {
        write_output(\"wide\\n\");
        leave context_wide;
    } end context_wide;
    return;
} end main;
";
    assert_eq!(l0728(configured), Vec::<String>::new());
    // A routine is read on its own: its callers pass only short arrays,
    // but it states no such thing, so its test is live.
    let own =
        "function at_most__count_i(xs__count_i[] range 0 .. 9__count_i) range 0 .. 9__count_i {
    constant SIZE__COUNT_I := xs__count_i.capacity();
    return 0 if SIZE__COUNT_I > 50__count_i;
    return 1__count_i;
} end at_most__count_i;

procedure main(void) {
    variable xs__count_i[3__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    write_output(\"{at_most__count_i(xs__count_i)}\\n\");
    return;
} end main;
";
    assert_eq!(l0728(own), Vec::<String>::new());
    // A value from outside enters with its raw range: its test is live.
    let outside = "procedure main(void) {
    constant N__COUNT_I_N := \"12\".parse_integer();
    start context_n if N__COUNT_I_N is not null {
        start context_big if N__COUNT_I_N > 1_000__count_i {
            write_output(\"big\\n\");
            leave context_big;
        } end context_big;
        leave context_n;
    } end context_n;
    return;
} end main;
";
    assert_eq!(l0728(outside), Vec::<String>::new());
}
