//! Tests of numbers: R25's five rounding methods (on conversions), R104's
//! rounding on division, and R105's digit separators. Each program runs on
//! the VM and natively here (`tests::run_in`, which must agree), and on
//! Linux too in `native/differential.rs`.

use crate::tests::{main_with, run_in};
use crate::Recipe;

fn codes_with(recipes: &[Recipe], src: &str) -> Vec<&'static str> {
    crate::front_end_with(src, recipes)
        .1
        .iter()
        .map(|d| d.code)
        .collect()
}

fn codes(src: &str) -> Vec<&'static str> {
    codes_with(&[], src)
}

fn diags(src: &str) -> Vec<crate::diag::Diagnostic> {
    crate::front_end_with(src, &[]).1
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", ".".into())
}

/// The five methods, in R25's order.
const METHODS: [&str; 5] = [
    "round_toward_negative",
    "round_toward_positive",
    "round_toward_zero",
    "round_away_from_zero",
    "round_nearest_even",
];

/// Every division below by every method, with the dividend and the
/// divisor passed as parameters so nothing is folded when compiling: ties
/// (x.5) and other fractions, each sign of each side, and the extremes.
pub(crate) fn division_program() -> (String, String) {
    // (dividend, divisor, the five results as worked out by hand).
    let table: [(&str, &str, [&str; 5]); 17] = [
        ("7", "2", ["3", "4", "3", "4", "4"]),
        ("-7", "2", ["-4", "-3", "-3", "-4", "-4"]),
        ("5", "2", ["2", "3", "2", "3", "2"]),
        ("-5", "2", ["-3", "-2", "-2", "-3", "-2"]),
        ("7", "-2", ["-4", "-3", "-3", "-4", "-4"]),
        ("-7", "-2", ["3", "4", "3", "4", "4"]),
        ("6", "4", ["1", "2", "1", "2", "2"]),
        ("-6", "4", ["-2", "-1", "-1", "-2", "-2"]),
        ("7", "4", ["1", "2", "1", "2", "2"]),
        ("-7", "4", ["-2", "-1", "-1", "-2", "-2"]),
        ("5", "4", ["1", "2", "1", "2", "1"]),
        ("-5", "-4", ["1", "2", "1", "2", "1"]),
        ("8", "4", ["2", "2", "2", "2", "2"]),
        ("-8", "3", ["-3", "-2", "-2", "-3", "-3"]),
        (
            "9_223_372_036_854_775_807",
            "2",
            [
                "4611686018427387903",
                "4611686018427387904",
                "4611686018427387903",
                "4611686018427387904",
                "4611686018427387904",
            ],
        ),
        (
            "-9_223_372_036_854_775_807 - 1",
            "3",
            [
                "-3074457345618258603",
                "-3074457345618258602",
                "-3074457345618258602",
                "-3074457345618258603",
                "-3074457345618258603",
            ],
        ),
        (
            "-9_223_372_036_854_775_807 - 1",
            "-2",
            [
                "4611686018427387904",
                "4611686018427387904",
                "4611686018427387904",
                "4611686018427387904",
                "4611686018427387904",
            ],
        ),
    ];
    let mut dividends = String::new();
    let mut divisors = String::new();
    let mut out = String::new();
    // Each number carries its name (R108): `-7__count_i`.
    let named = |s: &str| {
        s.split(' ')
            .map(|w| {
                match w
                    .trim_start_matches('-')
                    .starts_with(|c: char| c.is_ascii_digit())
                {
                    true => format!("{w}__count_i"),
                    false => w.to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    for (p, d, want) in table {
        dividends.push_str(&format!("    {},\n", named(p)));
        divisors.push_str(&format!("    {},\n", named(d)));
        for w in want {
            out.push_str(w);
            out.push('\n');
        }
    }
    let mut src = format!(
        "constant DIVIDENDS__COUNT_I := {{\n{dividends}}};\nconstant DIVISORS__COUNT_I := {{\n{divisors}}};\n\nprocedure main(void) {{\n    start loop_each for dividend__count_i in DIVIDENDS__COUNT_I {{\n        show(dividend__count_i, DIVISORS__COUNT_I[first + loop_each.restarts()]);\n        restart loop_each;\n    }} end loop_each;\n"
    );
    src.push_str("    return;\n} end main;\n\nprocedure show(p__count_i range -9_223_372_036_854_775_808__count_i .. 9_223_372_036_854_775_807__count_i, d__count_i range -4__count_i .. 4__count_i) {\n");
    for m in METHODS {
        src.push_str(&format!(
            "    start context_{m} {{\n        constant ROUNDED__COUNT_I := (p__count_i / d__count_i).{m}();\n        write_output(\"{{ROUNDED__COUNT_I}}\\n\");\n        leave context_{m};\n    }} end context_{m};\n"
        ));
    }
    src.push_str("    return;\n} end show;\n");
    (src, out)
}

/// Conversions by every method (R25): half metres into metres (× 1/2)
/// gives ties both sides of zero, and feet into metres (× 381/1_250) other
/// fractions.
pub(crate) fn conversion_program() -> (String, String) {
    let table: [(&str, &str, [&str; 5]); 8] = [
        ("half", "5", ["2", "3", "2", "3", "2"]),
        ("half", "-5", ["-3", "-2", "-2", "-3", "-2"]),
        ("half", "7", ["3", "4", "3", "4", "4"]),
        ("half", "-7", ["-4", "-3", "-3", "-4", "-4"]),
        ("half", "3", ["1", "2", "1", "2", "2"]),
        ("half", "-1", ["-1", "0", "0", "-1", "0"]),
        ("feet", "10", ["3", "4", "3", "4", "3"]),
        ("feet", "-10", ["-4", "-3", "-3", "-4", "-3"]),
    ];
    let mut halves = String::new();
    let mut feet = String::new();
    let mut out = String::new();
    for (unit, v, want) in table {
        if unit == "half" {
            halves.push_str(&format!("    {v}__half_metres_i,\n"));
        } else {
            feet.push_str(&format!("    {v}__feet_i,\n"));
        }
        for w in want {
            out.push_str(w);
            out.push('\n');
        }
    }
    let mut src = format!(
        "constant HALF_LENGTHS__HALF_METRES_I := {{\n{halves}}};\nconstant FOOT_LENGTHS__FEET_I := {{\n{feet}}};\n\nprocedure main(void) {{\n    start loop_halves for h__half_metres_i in HALF_LENGTHS__HALF_METRES_I {{\n        from_half(h__half_metres_i);\n        restart loop_halves;\n    }} end loop_halves;\n    start loop_feet for f__feet_i in FOOT_LENGTHS__FEET_I {{\n        from_feet(f__feet_i);\n        restart loop_feet;\n    }} end loop_feet;\n"
    );
    src.push_str("    return;\n} end main;\n");
    for (unit, name) in [("half", "h__half_metres_i"), ("feet", "f__feet_i")] {
        let named = &name[1..];
        src.push_str(&format!(
            "\nprocedure from_{unit}({name} range -100{named} .. 100{named}) {{\n    variable m__metres_i range -100__metres_i .. 100__metres_i := 0;\n"
        ));
        for m in METHODS {
            src.push_str(&format!(
                "    m__metres_i := {name}.{m}();\n    write_output(\"{{m__metres_i}}\\n\");\n"
            ));
        }
        src.push_str(&format!("    return;\n}} end from_{unit};\n"));
    }
    (src, out)
}

#[test]
fn division_rounds_by_each_method_on_both_engines() {
    let (src, out) = division_program();
    assert_eq!(run(&src).unwrap(), out, "{src}");
}

#[test]
fn conversions_round_by_each_method_on_both_engines() {
    let (src, out) = conversion_program();
    let recipes = crate::units::tests::conversions();
    assert_eq!(
        run_in(&recipes, &src, "main", ".".into()).unwrap(),
        out,
        "{src}"
    );
}

#[test]
fn rounding_matches_the_reference() {
    use crate::ast::Rounding;
    // `Rounding::divide` against a reference written another way: floor
    // and ceiling through Euclidean division, nearest through doubling.
    let floor = |p: i128, d: i128| {
        let q = p.div_euclid(d);
        if d < 0 && p.rem_euclid(d) != 0 {
            q - 1
        } else {
            q
        }
    };
    let ceil = |p: i128, d: i128| -floor(-p, d);
    for p in -40i128..=40 {
        for d in (-7i128..=7).filter(|&d| d != 0) {
            let exact = p as f64 / d as f64;
            let nearest = {
                let lo = floor(p, d);
                let twice = 2 * p - 2 * lo * d; // 2 × (p/d - lo) × d
                match (twice * d.signum()).cmp(&d.abs()) {
                    std::cmp::Ordering::Less => lo,
                    std::cmp::Ordering::Greater => lo + 1,
                    std::cmp::Ordering::Equal => lo + (lo & 1),
                }
            };
            let want = [
                floor(p, d),
                ceil(p, d),
                if exact < 0.0 { ceil(p, d) } else { floor(p, d) },
                if exact < 0.0 { floor(p, d) } else { ceil(p, d) },
                nearest,
            ];
            for (r, w) in Rounding::METHODS.iter().zip(want) {
                assert_eq!(r.divide(p, d), w, "{p} / {d} {}", r.method());
            }
        }
    }
}

#[test]
fn a_division_says_how_it_rounds_unless_proved_exact() {
    let body = |line: &str| {
        main_with(&format!(
            "    constant TEN__COUNT_I := 10__count_i;\n    constant FIVE__COUNT_I := TEN__COUNT_I / 2__count_i;\n    constant GUESS__COUNT_I := 7__count_i;\n    constant PAIR__COUNT_I := 2__count_i;\n    constant ROWS__COUNT_I := 3__count_i;\n    constant SEATS__COUNT_I := 6__count_i;\n    variable x__count_i range 0 .. 9__count_i := GUESS__COUNT_I;\n    variable y__count_i range ? := 0;\n{line}"
        ))
    };
    // Proved exact: the divisor is the constant 1 (or -1), or both sides
    // are constants that divide evenly.
    for line in [
        "    y__count_i := x__count_i / 1__count_i;\n",
        "    y__count_i := x__count_i / -1__count_i;\n",
        "    y__count_i := TEN__COUNT_I / FIVE__COUNT_I;\n",
        "    constant SHARE__COUNT_I := 12__count_i / 4__count_i;\n    y__count_i := SHARE__COUNT_I;\n",
        "    y__count_i := (TEN__COUNT_I * ROWS__COUNT_I) / SEATS__COUNT_I;\n",
        "    y__count_i := (x__count_i / PAIR__COUNT_I).round_toward_zero();\n",
        "    y__count_i := (x__count_i / PAIR__COUNT_I).round_nearest_even() * ROWS__COUNT_I;\n",
        "    y__count_i := x__count_i rem PAIR__COUNT_I;\n",
        "    y__count_i := x__count_i mod PAIR__COUNT_I;\n",
    ] {
        assert!(
            codes(&body(line)).is_empty(),
            "{line}: {:?}",
            codes(&body(line))
        );
    }
    // Anything else needs a method.
    for line in [
        "    y__count_i := x__count_i / PAIR__COUNT_I;\n",
        "    y__count_i := TEN__COUNT_I / ROWS__COUNT_I;\n",
        "    constant SHARE__COUNT_I := 7__count_i / 2__count_i;\n    y__count_i := SHARE__COUNT_I;\n",
        "    y__count_i := x__count_i / x__count_i;\n",
        "    write_output(x__count_i / ROWS__COUNT_I);\n",
        "    y__count_i := (x__count_i / PAIR__COUNT_I) + 1__count_i;\n",
    ] {
        assert_eq!(codes(&body(line)), vec!["L0717"], "{line}");
    }
    // Sizes, capacities, and range bounds too.
    assert_eq!(
        codes("variable a__count_i[10__count_i / 3__count_i] range 0 .. 9__count_i := { all := 0 };\n"),
        vec!["L0717"]
    );
    assert!(codes(
        "variable a__count_i[10__count_i / 2__count_i] range 0 .. 9__count_i := { all := 0 };\n"
    )
    .is_empty());
    assert!(
        codes("variable a__count_i[(10__count_i / 3__count_i).round_toward_positive()] range 0 .. 9__count_i := { all := 0 };\nprocedure main(void) {\n    write_output(\"{a__count_i.capacity()}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n")
            .is_empty()
    );
    assert_eq!(
        codes("variable a__count_i range 0 .. 10__count_i / 3__count_i := 0;\n"),
        vec!["L0717"]
    );
    // The fix-it rounds toward zero, and names the others.
    let d = diags(&body(
        "    y__count_i := (x__count_i + 1__count_i) / PAIR__COUNT_I;\n",
    ));
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(
        d[0].message,
        "`(x__count_i + 1__count_i) / PAIR__COUNT_I` can leave a remainder, so it says how it rounds (R104)"
    );
    assert_eq!(
        d[0].help.as_deref(),
        Some(
            "write `((x__count_i + 1__count_i) / PAIR__COUNT_I).round_toward_zero()` to drop the remainder, or round another way with `.round_toward_negative()`, `.round_toward_positive()`, `.round_away_from_zero()`, or `.round_nearest_even()`; only a division the compiler proves exact needs none (its divisor is the constant 1, or both sides are constants that divide evenly)"
        )
    );
    // A constant rounded when compiling gives its value to sizes.
    let sizes = main_with(
        "    constant HALF__COUNT_I := (7__count_i / 2__count_i).round_toward_positive();\n    constant DEBT_HALF__COUNT_I := (-7__count_i / 2__count_i).round_away_from_zero();\n    variable a__count_i[HALF__COUNT_I] range ? := { all := 0 };\n    write_output(\"{a__count_i.capacity()}\");\n    write_output(\"\\n\");\n    write_output(\"{DEBT_HALF__COUNT_I}\\n\");\n",
    );
    assert_eq!(run(&sizes).unwrap(), "4\n-4\n");
}

#[test]
fn rounding_methods_have_their_new_names() {
    // The old names are errors that name the new one, after a conversion
    // or a division, and nothing else is reported.
    let d = diags(&main_with(
        "    constant GUESS__COUNT_I := 7__count_i;\n    constant PAIR__COUNT_I := 2__count_i;\n    variable x__count_i range 0 .. 9__count_i := GUESS__COUNT_I;\n    write_output((x__count_i / PAIR__COUNT_I).round_down());\n",
    ));
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0718");
    assert_eq!(d[0].message, "`round_down` is now `round_toward_negative`");
    let recipes = crate::units::tests::conversions();
    for (old, new) in [
        ("round_down", "round_toward_negative"),
        ("round_up", "round_toward_positive"),
        ("ROUND_NEAREST", "round_nearest_even"),
    ] {
        let src = main_with(&format!(
            "    constant PLANK__FEET_I := 10__feet_i;\n    variable f__feet_i range ? := PLANK__FEET_I;\n    variable m__metres_i range ? := f__feet_i.{old}();\n    write_output(\"{{m__metres_i}}\\n\");\n"
        ));
        let d = crate::front_end_with(&src, &recipes).1;
        assert_eq!(d.len(), 1, "{old}: {d:#?}");
        assert_eq!(d[0].code, "L0718");
        assert_eq!(d[0].message, format!("`{old}` is now `{new}`"));
    }
    // They are built-in names, which nothing may declare.
    assert!(
        codes("procedure round_toward_zero(void) {\n    return;\n} end round_toward_zero;\n")
            .contains(&"L0604")
    );
    assert!(crate::diag::explain("L0717").is_some());
    assert!(crate::diag::explain("L0718").is_some());
}

#[test]
fn ranges_and_units_follow_the_rounding() {
    // A rounded division's interval is rounded the same way: 9 / 2 toward
    // positive is 5, which a range of 0 .. 4 never holds (L0724); toward
    // zero it is 4, proved in range.
    let src = |m: &str| {
        main_with(&format!(
            "    constant LOAD__COUNT_I := 9__count_i;\n    constant PAIR__COUNT_I := 2__count_i;\n    variable x__count_i range 9__count_i .. 9__count_i := LOAD__COUNT_I;\n    variable h__count_i range 0 .. 4__count_i := (x__count_i / PAIR__COUNT_I).{m}();\n    write_output(\"{{h__count_i}}\\n\");\n"
        ))
    };
    assert!(codes(&src("round_toward_zero")).is_empty());
    assert!(codes(&src("round_toward_negative")).is_empty());
    assert_eq!(codes(&src("round_toward_positive")), vec!["L0724"]);
    assert_eq!(codes(&src("round_away_from_zero")), vec!["L0724"]);
    assert!(codes(&src("round_nearest_even")).is_empty());
    // A rounded division keeps its units: metres over seconds is metres
    // per second.
    let recipes = crate::units::tests::conversions();
    let body = |dest: &str| {
        main_with(&format!(
            "    constant SPRINT__METRES_I := 100__metres_i;\n    constant SPRINT__SECONDS_I := 7__seconds_i;\n    variable d__metres_i range ? := SPRINT__METRES_I;\n    variable t__seconds_i range 1__seconds_i .. 60__seconds_i := SPRINT__SECONDS_I;\n    variable {dest} range ? := (d__metres_i / t__seconds_i).round_nearest_even();\n    write_output(\"1\\n\");\n"
        ))
    };
    assert!(codes_with(&recipes, &body("v__metres_per_second_i")).is_empty());
    assert!(!codes_with(&recipes, &body("n__metres_i")).is_empty());
    // Stored where it converts and can round, the conversion says how
    // too: the division rounds first, then the conversion.
    let twice = main_with(
        "    constant ROPE__FEET_I := 1_000__feet_i;\n    constant PIECES__COUNT_I := 3__count_i;\n    variable f__feet_i range ? := ROPE__FEET_I;\n    variable n__count_i range 1__count_i .. 9__count_i := PIECES__COUNT_I;\n    variable m__metres_i range ? := (f__feet_i / n__count_i).round_toward_zero().round_nearest_even();\n    write_output(\"{m__metres_i}\\n\");\n",
    );
    // 1000 / 3 is 333 feet toward zero, which is 101.4984 metres.
    assert_eq!(
        run_in(&recipes, &twice, "main", ".".into()).unwrap(),
        "101\n"
    );
    let once = twice.replace(
        ".round_toward_zero().round_nearest_even()",
        ".round_toward_zero()",
    );
    assert_eq!(codes_with(&recipes, &once), vec!["L0715"]);
}

#[test]
fn digits_are_grouped_by_threes_and_fours() {
    let ok = [
        "999",
        "1_000",
        "2_015",
        "10_000",
        "4_294_967_295",
        "0xFF",
        "0xFFFF",
        "0x1_FFFF",
        "0xFFFF_FFFF",
        "0b1010",
        "0b1_0100",
    ];
    for n in ok {
        let src = if n.starts_with("0x") || n.starts_with("0b") {
            format!("constant N__BITS32 := {n};\n")
        } else {
            format!("constant N__COUNT_I := {n}__count_i;\n")
        };
        assert!(codes(&src).is_empty(), "{n}: {:?}", codes(&src));
    }
    let wrong = [
        ("10000", "10_000"),
        ("1000", "1_000"),
        ("2015", "2_015"),
        ("1_00", "100"),
        ("100_00", "10_000"),
        ("4294_967_295", "4_294_967_295"),
        ("0xFFFFF", "0xF_FFFF"),
        ("0xFF_FF", "0xFFFF"),
        ("0b10100", "0b1_0100"),
    ];
    for (n, want) in wrong {
        let src = if n.starts_with("0x") || n.starts_with("0b") {
            format!("constant N__BITS32 := {n};\n")
        } else {
            format!("constant N__COUNT_I := {n}__count_i;\n")
        };
        let d = diags(&src);
        assert_eq!(d.len(), 1, "{n}: {d:#?}");
        assert_eq!(d[0].code, "L0107", "{n}");
        assert_eq!(
            d[0].message,
            format!("`{n}` is grouped wrongly: write `{want}`")
        );
    }
    // A fraction's digits group from the point.
    let recipe = |factor: &str| {
        vec![Recipe {
            file: "u.recipe".into(),
            source: format!("unit metres;\nunit tiny equals {factor} * metres;\n"),
        }]
    };
    assert!(codes_with(&recipe("0.000_25"), "").is_empty());
    assert_eq!(codes_with(&recipe("0.00025"), ""), vec!["L0107"]);
    // From four places (LN-1402): `0.000_5`; three have no `_`.
    assert!(codes_with(&recipe("0.000_5"), "").is_empty());
    assert!(codes_with(&recipe("0.125"), "").is_empty());
    assert_eq!(codes_with(&recipe("0.0005"), ""), vec!["L0107"]);
    // `_` goes only between digits.
    assert!(codes("constant N__COUNT_I := 1_000___count_i;\n").contains(&"L0106"));
    assert!(codes("constant N__COUNT_I := 1__000__count_i;\n").contains(&"L0106"));
    // The value is the digits'.
    let src = format!(
        "{}{}",
        main_with(
            "    constant WORD_LIMIT__COUNT_I := 4_294_967_295__count_i;\n    constant LOWEST__COUNT_I := -9_223_372_036_854_775_807__count_i - 1__count_i;\n    constant ALL_SET__BITS32 := 0xFFFF_FFFF;\n    write_output(\"{WORD_LIMIT__COUNT_I}\\n\");\n    write_output(\"{LOWEST__COUNT_I}\\n\");\n    write_hex(to_bits64(to_count(ALL_SET__BITS32)), DIGITS32__COUNT_I);\n",
        ),
        crate::tests::hex_helper!()
    );
    assert_eq!(
        run(&src).unwrap(),
        "4294967295\n-9223372036854775808\n0xffffffff\n"
    );
    // Messages show numbers grouped, as they are written.
    let d = diags(&main_with(
        "    constant SHARE__COUNT_I := 12_345__count_i / 10_000__count_i;\n    write_output(\"{SHARE__COUNT_I}\\n\");\n",
    ));
    assert!(
        d[0].message.contains("`12_345__count_i / 10_000__count_i`"),
        "{d:#?}"
    );
    assert!(crate::diag::explain("L0107").is_some());
}

/// LN-994: a whole-number constant or variable may take a binary or hex
/// literal as its whole value, a raw code, compared with a whole number
/// as it is; anywhere else the literal is a bit pattern.
#[test]
fn a_whole_number_may_be_written_in_binary_or_hex_as_its_declared_value() {
    let src = r#"constant NOT_AVAILABLE__COUNT_I := 0b1111_1111_1111__count_i;
constant MASK__COUNT_I := 0xFF__count_i;
procedure main(void) {
    variable zero__count_i range 0 .. 4_095__count_i := 0x0;
    variable code__count_i range 0 .. 4_095__count_i := NOT_AVAILABLE__COUNT_I;
    write_output("{NOT_AVAILABLE__COUNT_I} {MASK__COUNT_I} {code__count_i} {zero__count_i}\n");
    start context_code if code__count_i == NOT_AVAILABLE__COUNT_I {
        write_output("not available\n");
        leave context_code;
    } end context_code;
    return;
} end main;
"#;
    assert_eq!(codes(src), Vec::<&str>::new(), "{:?}", diags(src));
    assert_eq!(run(src).unwrap(), "4095 255 4095 0\nnot available\n");
    // The largest whole number fits, 2^255 - 1 (LN-1576, LN-1940), held
    // in 256 bits as a decimal one beyond 128 bits is, on both engines;
    // one more doesn't (L0106).
    let largest = r#"constant TOP__COUNT_I := 0x7FFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF__count_i;
constant WORD__COUNT_I := 0xFFFF_FFFF_FFFF_FFFF__count_i;
constant BITS__COUNT_I := 0b1_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000__count_i;
procedure main(void) {
    write_output("{TOP__COUNT_I} {WORD__COUNT_I} {BITS__COUNT_I}\n");
    return;
} end main;
"#;
    assert_eq!(codes(largest), Vec::<&str>::new(), "{:?}", diags(largest));
    assert_eq!(
        run(largest).unwrap(),
        "57896044618658097711785492504343953926634992332820282019728792003956564819967 18446744073709551615 18446744073709551616\n"
    );
    let d = diags("constant TOP__COUNT_I := 0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000__count_i;\n");
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0106"]);
    assert!(
        d[0].message.contains(
            "`0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000__count_i` is beyond the largest whole number"
        ),
        "{}",
        d[0].message
    );
    // A bare one carries its name (LN-1144), named in the variable's
    // unit.
    let d = diags(
        "procedure main(void) {\n    variable code__count_i range ? := 0xFFF;\n    return;\n} end main;\n",
    );
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0311"]);
    assert!(d[0].message.starts_with("`0xFFF`"), "{}", d[0].message);
    assert!(
        d[0].help
            .as_deref()
            .unwrap_or_default()
            .contains("`0xFFF__count_i`"),
        "{:?}",
        d[0].help
    );
    // Not in an assignment: there it is a bit pattern (L0834), and the
    // help says where a whole number may take one.
    let d = diags(
        "procedure main(void) {\n    variable x__count_i range ? := 0;\n    x__count_i := 0x1;\n    write_output(\"{x__count_i}\\n\");\n    return;\n} end main;\n",
    );
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0834"]);
    assert!(
        d[0].help.as_deref().unwrap_or_default().contains("LN-994"),
        "{:?}",
        d[0].help
    );
    // A bit pattern is never decimal (L0315, LN-1344), and a fixed-point
    // or float value never takes binary or hex.
    assert_eq!(codes("constant M__BITS8 := 5;\n"), vec!["L0315"]);
    assert!(codes("constant M__COUNT_F := 0x1;\n").contains(&"L0834"));
}

/// LN-1343, LN-1403, LN-1940: a whole number written in decimal is at
/// most 256 bits (one beyond 64 bits is a 128-bit one, one beyond 128 a
/// 256-bit one), so one beyond 256 is L0106 when checking, never a stop
/// when the program runs (L1009). 2^255 is written only straight after a
/// unary `-`: the least whole number.
#[test]
fn a_decimal_beyond_a_whole_number_is_an_error_when_checking() {
    let program = |value: &str| {
        format!(
            r#"constant BIG__COUNT_I := {value}__count_i;
procedure main(void) {{
    write_output("{{BIG__COUNT_I}}");
    return;
}} end main;
"#
        )
    };
    assert_eq!(
        run(&program("9_223_372_036_854_775_807")).unwrap(),
        "9223372036854775807"
    );
    assert_eq!(
        run(&program("-9_223_372_036_854_775_808")).unwrap(),
        "-9223372036854775808"
    );
    // Beyond 64 bits: a 128-bit number (LN-1403); beyond 128, a 256-bit
    // one (LN-1940).
    assert_eq!(
        run(&program("9_223_372_036_854_775_808")).unwrap(),
        "9223372036854775808"
    );
    assert_eq!(
        run(&program(
            "-170_141_183_460_469_231_731_687_303_715_884_105_728"
        ))
        .unwrap(),
        "-170141183460469231731687303715884105728"
    );
    assert_eq!(
        run(&program(
            "999_999_999_999_999_999_999_999_999_999_999_999_999"
        ))
        .unwrap(),
        "999999999999999999999999999999999999999"
    );
    assert_eq!(
        run(&program(
            "-57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968"
        ))
        .unwrap(),
        "-57896044618658097711785492504343953926634992332820282019728792003956564819968"
    );
    for (value, shown) in [
        (
            "999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999",
            "999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999",
        ),
        (
            "57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968",
            "57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968",
        ),
        (
            "0 - 57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968",
            "57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968",
        ),
        (
            "-57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_969",
            "57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_969",
        ),
        (
            "-99_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999",
            "99_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999",
        ),
    ] {
        let d = diags(&program(value));
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0106"],
            "{value}: {d:#?}"
        );
        assert_eq!(
            d[0].message,
            format!("`{shown}` is beyond the largest whole number"),
            "{value}"
        );
    }
    // A range's bound too, reported once.
    let d = diags(
        "procedure main(void) {\n    variable n__count_i range 0 .. 999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999_999__count_i := 0;\n    return;\n} end main;\n",
    );
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0106"],
        "{d:#?}"
    );
}
