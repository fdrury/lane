//! Tests of the float profile (R59, R60, R116; LN-025, LN-202): binary64
//! literals, arithmetic checked for division by zero and overflow,
//! `compare` with its three outcomes, the conversions, and the exact
//! decimal a hole shows. Each program runs on the VM and natively here
//! (`tests::run_in`, which must agree to the byte).

use crate::tests::{exact_format, main_with, run_in_formats};

fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end_formats(src, &[], &exact_format())
        .1
        .iter()
        .map(|d| d.code)
        .collect()
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in_formats(&[], &exact_format(), src)
}

/// A decimal number with its digits grouped as R105 requires.
fn grouped(plain: &str) -> String {
    crate::lexer::show_int(plain)
}

/// A program of `consts` and a `main` with `body`.
fn program(consts: &str, body: &str) -> String {
    format!("{consts}\n{}", main_with(body))
}

#[test]
fn arithmetic_rounds_to_nearest_even_and_shows_exactly() {
    let src = program(
        &format!(
            "constant TENTH__COUNT_F := 0.1__count_f;
constant FIFTH__COUNT_F := 0.2__count_f;
constant THREE__COUNT_F := 3.0__count_f;
constant HUGE__COUNT_F := 123_456_789_012_345_680_000.0__count_f;
constant TINY__COUNT_F := {}__count_f;",
            grouped(&format!("0.{}1", "0".repeat(299)))
        ),
        "    variable x__count_f := TENTH__COUNT_F + FIFTH__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := 1.0__count_f / THREE__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := THREE__COUNT_F * THREE__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := 0.0f - THREE__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := -x__count_f;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := -0.0f;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := HUGE__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := TINY__COUNT_F / THREE__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
",
    );
    let want = [
        "0.3000000000000000444089209850062616169452667236328125",
        "0.333333333333333314829616256247390992939472198486328125",
        "9.0",
        "-3.0",
        "3.0",
        "0.0",
        "123456789012345683968.0",
        &crate::floats::show(1e-300 / 3.0),
    ];
    assert_eq!(run(&src).unwrap(), want.join("\n") + "\n", "{src}");
}

#[test]
fn subnormal_results_are_kept_and_shown_exactly() {
    // The smallest float above zero (2^-1074): a subnormal, never flushed.
    let src = program(
        &format!(
            "constant SMALL__COUNT_F := {}__count_f;
constant TWO__COUNT_F := 2.0__count_f;",
            grouped(&format!("0.{}22250738585072014", "0".repeat(307)))
        ),
        "    variable x__count_f := SMALL__COUNT_F;
    x__count_f := x__count_f / TWO__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
",
    );
    let half = 2.225_073_858_507_201_4e-308_f64 / 2.0;
    assert!(half.is_subnormal());
    assert_eq!(
        run(&src).unwrap(),
        format!("{}\n", crate::floats::show(half))
    );
}

#[test]
fn overflow_and_division_by_zero_stop_the_program() {
    let big = &format!(
        "constant BIG__COUNT_F := {}__count_f;",
        grouped(&format!("1{}.0", "0".repeat(308)))
    );
    for (body, code) in [
        ("    variable x__count_f := BIG__COUNT_F * BIG__COUNT_F;\n", "L1009"),
        ("    variable x__count_f := BIG__COUNT_F + BIG__COUNT_F;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n", "L1009"),
        ("    variable x__count_f := BIG__COUNT_F / 0.0f;\n", "L1002"),
        ("    variable x__count_f := 0.0f / 0.0f;\n", "L1002"),
        ("    variable x__count_f := 1.0__count_f / -0.0f;\n", "L1002"),
        ("    variable n__count_i range -9_223_372_036_854_775_808__count_i .. 9_223_372_036_854_775_807__count_i := BIG__COUNT_F.round_toward_zero();\n", "L1009"),
    ] {
        let src = program(big, body);
        assert_eq!(run(&src).unwrap_err(), vec![code], "{src}");
    }
}

#[test]
fn floats_round_to_whole_numbers_by_each_method() {
    // (value, the five methods' results), in R25's order.
    let table: [(&str, [&str; 5]); 9] = [
        ("2.5", ["2", "3", "2", "3", "2"]),
        ("-2.5", ["-3", "-2", "-2", "-3", "-2"]),
        ("3.5", ["3", "4", "3", "4", "4"]),
        ("-3.5", ["-4", "-3", "-3", "-4", "-4"]),
        ("1.75", ["1", "2", "1", "2", "2"]),
        ("-1.25", ["-2", "-1", "-1", "-2", "-1"]),
        ("7.0", ["7", "7", "7", "7", "7"]),
        ("0.4", ["0", "1", "0", "1", "0"]),
        (
            "9_223_372_036_854_774_784.0",
            [
                "9223372036854774784",
                "9223372036854774784",
                "9223372036854774784",
                "9223372036854774784",
                "9223372036854774784",
            ],
        ),
    ];
    let mut values = String::new();
    let mut out = String::new();
    for (v, want) in table {
        values.push_str(&format!("    {v}__count_f,\n"));
        for w in want {
            out.push_str(w);
            out.push('\n');
        }
    }
    let mut src = format!(
        "constant VALUES__COUNT_F := {{\n{values}}};\n\nprocedure main(void) {{\n    start loop_each for value__count_f in VALUES__COUNT_F {{\n        show(value__count_f);\n        restart loop_each;\n    }} end loop_each;\n    return;\n}} end main;\n\nprocedure show(x__count_f) {{\n    variable n__count_i range -9_223_372_036_854_775_808__count_i .. 9_223_372_036_854_775_807__count_i := 0;\n"
    );
    for m in crate::ast::Rounding::METHODS {
        src.push_str(&format!(
            "    n__count_i := x__count_f.{}();\n    write_output(\"{{n__count_i}}\\n\");\n",
            m.method()
        ));
    }
    src.push_str("    return;\n} end show;\n");
    assert_eq!(run(&src).unwrap(), out, "{src}");
}

#[test]
fn a_division_of_floats_then_rounds_to_a_whole_number() {
    let src = program(
        "constant SEVEN__COUNT_F := 7.0__count_f;\nconstant TWO__COUNT_F := 2.0__count_f;",
        "    variable n__count_i range -10__count_i .. 10__count_i := (SEVEN__COUNT_F / TWO__COUNT_F).round_nearest_even();
    write_output(\"{n__count_i}\\n\");
    n__count_i := (SEVEN__COUNT_F / TWO__COUNT_F).round_toward_zero();
    write_output(\"{n__count_i}\\n\");
",
    );
    assert_eq!(run(&src).unwrap(), "4\n3\n");
}

#[test]
fn whole_numbers_become_floats_rounded_to_nearest_even() {
    let src = program(
        "constant BIG__COUNT_I := 9_007_199_254_740_993__count_i;\nconstant ODD__COUNT_I := 9_007_199_254_740_995__count_i;\nconstant MOST__COUNT_I := 9_223_372_036_854_775_807__count_i;",
        "    variable x__count_f := to_float(BIG__COUNT_I);
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := to_float(ODD__COUNT_I);
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := to_float(MOST__COUNT_I);
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := to_float(-1__count_i);
    write_output(\"{x__count_f:exact}\\n\");
",
    );
    assert_eq!(
        run(&src).unwrap(),
        "9007199254740992.0\n9007199254740996.0\n9223372036854775808.0\n-1.0\n"
    );
}

/// `on compare(a, b)` with each pair: its three arms, two of them shared.
fn compare_program(a: &str, b: &str, unit: &str) -> String {
    // Each number named in the constants' unit (LN-1144); 0 bare.
    let named = |n: &str| {
        let digits = n.trim_end_matches('f');
        if digits
            .trim_start_matches('-')
            .trim_matches(['0', '.'])
            .is_empty()
        {
            n.to_string()
        } else {
            format!("{digits}__{}", unit.to_ascii_lowercase())
        }
    };
    let (a, b) = (named(a), named(b));
    format!(
        "constant A__{u} := {a};\nconstant B__{u} := {b};\n\n{}",
        main_with(&format!(
            "    start context_order on compare(A__{u}, B__{u}) {{
        above {{
            write_output(\"above\\n\");
            leave context_order;
        }}
        overlap {{
            write_output(\"overlap\\n\");
            leave context_order;
        }}
        below {{
            write_output(\"below\\n\");
            leave context_order;
        }}
    }} end context_order;
    start context_shared on compare(A__{u}, B__{u}) {{
        above, overlap {{
            write_output(\"warn\\n\");
            leave context_shared;
        }}
        below {{
            write_output(\"fine\\n\");
            leave context_shared;
        }}
    }} end context_shared;
",
            u = unit
        )),
        u = unit
    )
}

#[test]
fn compare_has_three_outcomes() {
    for (a, b, want) in [
        ("2.5f", "1.0f", "above\nwarn\n"),
        ("1.0f", "1.0f", "overlap\nwarn\n"),
        ("-0.0f", "0.0f", "overlap\nwarn\n"),
        ("-2.5f", "1.0f", "below\nfine\n"),
        ("3", "2", "above\nwarn\n"),
        ("2", "2", "overlap\nwarn\n"),
        ("-7", "2", "below\nfine\n"),
    ] {
        let unit = if a.ends_with('f') {
            "COUNT_F"
        } else {
            "COUNT_I"
        };
        let src = compare_program(a, b, unit);
        assert_eq!(run(&src).unwrap(), want, "{src}");
    }
}

#[test]
fn compare_needs_each_arm_once() {
    let arms = |labels: &[&str]| {
        let mut body = String::from(
            "    variable x__count_f := 1.0__count_f;\n    start context_order on compare(x__count_f, 0.0f) {\n",
        );
        for l in labels {
            body.push_str(&format!(
                "        {l} {{\n            leave context_order;\n        }}\n"
            ));
        }
        body.push_str("    } end context_order;\n");
        main_with(&body)
    };
    assert_eq!(
        codes(&arms(&["above", "overlap", "below"])),
        Vec::<&str>::new()
    );
    assert_eq!(
        codes(&arms(&["above, overlap", "below"])),
        Vec::<&str>::new()
    );
    assert_eq!(codes(&arms(&["above", "below"])), vec!["L0880"]);
    assert_eq!(
        codes(&arms(&["above", "overlap", "below", "above"])),
        vec!["L0880"]
    );
    assert_eq!(
        codes(&arms(&["above", "overlap", "below", "sideways"])),
        vec!["L0880"]
    );
    assert_eq!(
        codes(&arms(&["above", "overlap", "below", "null"])),
        vec!["L0880"]
    );
}

#[test]
fn floats_are_compared_only_with_compare() {
    for op in ["==", "!=", "<", "<=", ">", ">="] {
        let src = main_with(&format!(
            "    variable x__count_f := 1.0__count_f;\n    variable b__flag := x__count_f {op} 0.0f;\n"
        ));
        assert_eq!(codes(&src), vec!["L0881"], "{op}");
    }
    let src = main_with(
        "    variable x__count_f := 1.0__count_f;\n    variable y__count_f := minimum(x__count_f, 0.0f);\n",
    );
    assert_eq!(codes(&src), vec!["L0881"]);
}

#[test]
fn floats_and_whole_numbers_never_mix() {
    for body in [
        "    variable x__count_f := 1.0__count_f;\n    variable y__count_f := x__count_f + 1__count_i;\n",
        "    variable n__count_i range ? := 1.0__count_f;\n",
        "    variable x__count_f := 1__count_i;\n",
        "    variable x__count_f := 1.0__count_f;\n    variable n__count_i range ? := x__count_f;\n",
        "    variable x__count_f := 1.0__count_f;\n    variable y__count_f := x__count_f rem 1.0__count_f;\n",
        "    variable x__count_f := to_float(1.0__count_f);\n",
    ] {
        assert_eq!(codes(&main_with(body)), vec!["L0834"], "{body}");
    }
    let src = main_with(
        "    variable x__count_f := 1.0__count_f;\n    start context_order on compare(x__count_f, 1__count_i) {\n        above, overlap, below {\n            leave context_order;\n        }\n    } end context_order;\n",
    );
    assert_eq!(codes(&src), vec!["L0834"]);
}

#[test]
fn float_literals_show_a_fraction_and_are_named() {
    assert_eq!(codes("constant A__COUNT_F := 1__count_f;\n"), vec!["L0312"]);
    assert_eq!(codes("constant A__COUNT_F := 1.f;\n"), vec!["L0106"]);
    assert_eq!(
        codes("constant A__COUNT_F := 1.5__count_f;\n"),
        Vec::<&str>::new()
    );
    assert_eq!(
        codes("constant A__COUNT_F := 1.000_5__count_f;\n"),
        Vec::<&str>::new()
    );
    assert_eq!(
        codes("constant A__COUNT_F := 1.000_25__count_f;\n"),
        Vec::<&str>::new()
    );
    assert_eq!(
        codes("constant A__COUNT_F := 1.0005__count_f;\n"),
        vec!["L0107"]
    );
    let huge = format!(
        "constant A__COUNT_F := 1{}.0__count_f;\n",
        "_000".repeat(103)
    );
    assert_eq!(codes(&huge), vec!["L0106"]);
    // R108: a named float stands in an expression; only zero is bare.
    let src = main_with(
        "    variable x__count_f := 1.0__count_f;\n    x__count_f := x__count_f * 2.5__count_f;\n",
    );
    assert_eq!(codes(&src), Vec::<&str>::new());
    let src = main_with(
        "    variable x__count_f := 1.0__count_f;\n    x__count_f := x__count_f * 2.5f;\n",
    );
    assert_eq!(codes(&src), vec!["L0311"]);
    let src = main_with(
        "    variable x__count_f := -1.0__count_f;\n    x__count_f := x__count_f * 0.0f;\n",
    );
    assert_eq!(codes(&src), Vec::<&str>::new());
}

/// The messages of a program's diagnostics, with their help.
fn messages(src: &str) -> Vec<String> {
    crate::front_end_formats(src, &[], &exact_format())
        .1
        .iter()
        .map(|d| {
            format!(
                "{}: {} | {}",
                d.code,
                d.message,
                d.help.clone().unwrap_or_default()
            )
        })
        .collect()
}

#[test]
fn float_literals_take_a_signed_exponent() {
    // LN-621: the sign is always written.
    for ok in [
        "6.022e+23f",
        "1.0e-300f",
        "1.0e+0f",
        "0.0e+5f",
        "10_000.5e+3f",
        "4.940_656_458_412_465_44e-324f",
        "1.797_693_134_862_315_7e+308f",
    ] {
        assert_eq!(
            codes(&format!(
                "constant A__COUNT_F := {}__count_f;\n",
                ok.trim_end_matches('f')
            )),
            Vec::<&str>::new(),
            "{ok}"
        );
    }
    let m = messages("constant A__COUNT_F := 1.0e300__count_f;\n");
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(
        m[0].starts_with("L0106: an exponent always shows its sign: `1.0e+300__count_f`"),
        "{m:?}"
    );
    assert!(m[0].contains("`1.0e-300__count_f`"), "{m:?}");
    // Only a float has one, and a float still shows its fraction.
    let m = messages("constant A__COUNT_F := 1.0e+3;\n");
    assert!(
        m.iter().any(
            |m| m.starts_with("L0106: only a float literal has an exponent: `1.0e+3__count_f`")
        ),
        "{m:?}"
    );
    let m = messages("constant A__COUNT_Q := 1.0e+3__count_q;\n");
    assert!(
        m.iter()
            .any(|m| m.starts_with("L0312: ") && m.contains("no exponent")),
        "{m:?}"
    );
    let m = messages("constant A__COUNT_F := 6e+23__count_f;\n");
    assert!(m[0].contains("`6.0e+23__count_f`"), "{m:?}");
    // The digits group as R105 says; the exponent's are few.
    assert_eq!(
        codes("constant A__COUNT_F := 1000.5e+3__count_f;\n"),
        vec!["L0107"]
    );
    assert_eq!(
        codes("constant A__COUNT_F := 1.0e+1_000__count_f;\n"),
        vec!["L0107", "L0106"]
    );
    // Too large, or so small it would vanish.
    assert_eq!(
        codes("constant A__COUNT_F := 1.0e+309__count_f;\n"),
        vec!["L0106"]
    );
    assert_eq!(
        codes("constant A__COUNT_F := 1.0e-400__count_f;\n"),
        vec!["L0106"]
    );
}

#[test]
fn exponent_literals_are_correctly_rounded() {
    // Each is the binary64 nearest its exact decimal, ties to even, as the
    // same digits written out in full.
    let src = program(
        &format!(
            "constant AVOGADRO__COUNT_F := 6.022_140_76e+23__count_f;
constant TINY__COUNT_F := 4.940_656_458_412_465_44e-324__count_f;
constant LARGEST__COUNT_F := 1.797_693_134_862_315_7e+308__count_f;
constant TENTH__COUNT_F := 1.0e-1__count_f;
constant SPELLED__COUNT_F := {}__count_f;
constant HALFWAY__COUNT_F := 9.007_199_254_740_993e+15__count_f;",
            grouped("602214076000000000000000.0")
        ),
        "    variable x__count_f := AVOGADRO__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := SPELLED__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := TINY__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := LARGEST__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := TENTH__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := HALFWAY__COUNT_F;
    write_output(\"{x__count_f:exact}\\n\");
",
    );
    let want = [
        crate::floats::show(6.022_140_76e23),
        crate::floats::show(6.022_140_76e23),
        crate::floats::show(f64::from_bits(1)),
        crate::floats::show(f64::MAX),
        crate::floats::show(0.1),
        // 2^53 + 1 is halfway between 2^53 and 2^53 + 2: to the even one.
        "9007199254740992.0".to_string(),
    ];
    assert_eq!(run(&src).unwrap(), want.join("\n") + "\n", "{src}");
}

#[test]
fn floats_take_units() {
    let recipes = vec![crate::Recipe {
        file: "units.recipe".into(),
        source: "unit metres;\nunit seconds;\nunit metres_per_second is metres / seconds;\nunit feet equals 381/1_250 * metres;\n".into(),
    }];
    let codes_in = |src: &str| -> Vec<&'static str> {
        crate::front_end_formats(src, &recipes, &exact_format())
            .1
            .iter()
            .map(|d| d.code)
            .collect()
    };
    let ok = program(
        "constant SPEED__METRES_PER_SECOND_F := 2.5__metres_per_second_f;\nconstant TIME__SECONDS_F := 4.0__seconds_f;",
        "    variable d__metres_f := SPEED__METRES_PER_SECOND_F * TIME__SECONDS_F;\n    variable n__metres_i range -100__metres_i .. 100__metres_i := d__metres_f.round_toward_zero();\n    write_output(\"{d__metres_f:exact} {n__metres_i}\\n\");\n",
    );
    assert_eq!(codes_in(&ok), Vec::<&str>::new());
    assert_eq!(
        run_in_formats(&recipes, &exact_format(), &ok).unwrap(),
        "10.0 10\n"
    );
    let wrong = main_with(
        "    variable d__metres_f := 1.0__metres_f;\n    variable t__seconds_f := d__metres_f;\n",
    );
    assert_eq!(codes_in(&wrong), vec!["L0713"]);
    // A float converts between scales of its unit (LN-900); a whole array
    // and a key still never do.
    let scaled = main_with(
        "    variable d__metres_f := 1.0__metres_f;\n    variable f__feet_f := d__metres_f;\n",
    );
    assert_eq!(codes_in(&scaled), Vec::<&str>::new());
    let array = main_with(
        "    variable d__metres_f[2__count_i] := { all := 1.0__metres_f };\n    variable f__feet_f[2__count_i] := d__metres_f;\n",
    );
    assert_eq!(codes_in(&array), vec!["L0713"]);
}

/// LN-900: a float stored at another scale of its unit is multiplied by
/// the binary64 nearest the exact factor, one constant, and the product
/// rounded to nearest even; a reading then adds the nearest binary64 of
/// its change of zero. Both engines give the same bits, and those bits are
/// the host's own `x * factor` with the factor rounded once.
#[test]
fn floats_convert_between_scales_of_a_unit() {
    let (recipes, src, want) = float_conversions();
    assert_eq!(
        run_in_formats(&recipes, &exact_format(), &src).unwrap(),
        want
    );
    // Too large for binary64: L1009 on both engines.
    let huge = program(
        &format!(
            "constant BIG__METRES_F := {}__metres_f;",
            grouped(&format!("1{}.0", "0".repeat(307)))
        ),
        "    variable c__centimetres_f := BIG__METRES_F;\n    write_output(\"{c__centimetres_f:exact}\\n\");\n",
    );
    assert_eq!(
        run_in_formats(&recipes, &exact_format(), &huge).unwrap_err(),
        vec!["L1009"]
    );
}

/// Float conversions: their recipe, program, and output.
pub(crate) fn float_conversions() -> (Vec<crate::Recipe>, String, String) {
    let recipes = vec![crate::Recipe {
        file: "units.recipe".into(),
        source: "unit metres;
unit centimetres equals 1/100 * metres;
unit feet equals 381/1_250 * metres;
unit kelvin;
unit celsius is reading of kelvin offset 27_315/100;
unit rankine equals 5/9 * kelvin;
unit fahrenheit is reading of rankine offset 45_967/100;
"
        .into(),
    }];
    let src = program(
        "constant LENGTH__METRES_F := 3.55__metres_f;\nconstant WARM__CELSIUS_F := 21.5__celsius_f;",
        "    variable c__centimetres_f := LENGTH__METRES_F;
    variable f__feet_f := LENGTH__METRES_F;
    variable back__metres_f := f__feet_f;
    variable t__fahrenheit_f := WARM__CELSIUS_F;
    write_output(\"{c__centimetres_f:exact}\\n{f__feet_f:exact}\\n{back__metres_f:exact}\\n{t__fahrenheit_f:exact}\\n\");
",
    );
    let f = 3.55_f64 * (1250.0 / 381.0);
    let want = [3.55_f64 * 100.0, f, f * 0.3048, 21.5 * 1.8 + 32.0]
        .map(crate::floats::show)
        .join("\n")
        + "\n";
    (recipes, src, want)
}

/// LN-901: a plain number is named in `count`, which scales any unit, on
/// either side of `*` and on the right of `/`, for floats and for whole
/// numbers; the quotient of two values of one unit is `count`, and scales
/// in turn. `count + metres` stays an error.
#[test]
fn count_scales_floats_and_whole_numbers() {
    let recipes = vec![crate::Recipe {
        file: "units.recipe".into(),
        source: "unit metres;\n".into(),
    }];
    let src = program(
        "constant HALF__COUNT_F := 0.5__count_f;
constant LENGTH__METRES_F := 3.0__metres_f;
constant THREE__COUNT_I := 3__count_i;
constant WIDTH__METRES_I := 4__metres_i;",
        "    variable a__metres_f := HALF__COUNT_F * LENGTH__METRES_F;
    variable b__metres_f := LENGTH__METRES_F * HALF__COUNT_F;
    variable c__metres_f := LENGTH__METRES_F / HALF__COUNT_F;
    variable gain__count_f := a__metres_f / LENGTH__METRES_F;
    variable d__metres_f := gain__count_f * LENGTH__METRES_F;
    variable e__metres_i range ? := THREE__COUNT_I * WIDTH__METRES_I;
    variable f__metres_i range ? := WIDTH__METRES_I * THREE__COUNT_I;
    write_output(\"{a__metres_f:exact} {b__metres_f:exact} {c__metres_f:exact} {d__metres_f:exact} {e__metres_i} {f__metres_i}\\n\");
",
    );
    let codes_in = |src: &str| -> Vec<&'static str> {
        crate::front_end_formats(src, &recipes, &exact_format())
            .1
            .iter()
            .map(|d| d.code)
            .collect()
    };
    assert_eq!(codes_in(&src), Vec::<&str>::new());
    assert_eq!(
        run_in_formats(&recipes, &exact_format(), &src).unwrap(),
        "1.5 1.5 6.0 1.5 12 12\n"
    );
    let added = program(
        "constant HALF__COUNT_F := 0.5__count_f;\nconstant LENGTH__METRES_F := 3.0__metres_f;",
        "    variable a__metres_f := HALF__COUNT_F + LENGTH__METRES_F;\n",
    );
    assert_eq!(codes_in(&added), vec!["L0712"]);
    // A ratio unit nobody declared points to `count`.
    let ratio = program("constant HALF__RATIO_F := 0.5__ratio_f;", "");
    let diags = crate::front_end_formats(&ratio, &recipes, &exact_format()).1;
    assert_eq!(diags.len(), 1, "{diags:#?}");
    assert_eq!(diags[0].code, "L0710");
    assert!(diags[0]
        .help
        .as_deref()
        .is_some_and(|h| h.contains("`HALF__COUNT_F`")));
}

pub(crate) const ROOT_UNITS: &str = "unit metres;
unit square_metres is metres * metres;
unit hectares equals 10_000 * square_metres;
unit acres equals 316_160_658/78_125 * square_metres;
unit kelvin;
unit celsius is reading of kelvin offset 27_315/100;
";

/// Square roots: their recipe, program, and output (LN-906).
pub(crate) fn square_roots() -> (Vec<crate::Recipe>, String, String) {
    let recipes = vec![crate::Recipe {
        file: "units.recipe".into(),
        source: ROOT_UNITS.into(),
    }];
    let src = program(
        &format!("constant AREA__SQUARE_METRES_F := 2.0__square_metres_f;
constant FIELD__HECTARES_F := 4.0__hectares_f;
constant TINY__COUNT_F := {}__count_f;
constant DX__METRES_F := 3.0__metres_f;
constant DY__METRES_F := 4.0__metres_f;", grouped(&format!("0.{}1", "0".repeat(320)))),
        "    variable side__metres_f := square_root(AREA__SQUARE_METRES_F);
    variable edge__metres_f := square_root(FIELD__HECTARES_F);
    variable small__count_f := square_root(TINY__COUNT_F);
    variable d__metres_f := square_root((DX__METRES_F * DX__METRES_F) + (DY__METRES_F * DY__METRES_F));
    variable zero__count_f := square_root(-0.0f);
    write_output(\"{side__metres_f:exact}\\n{edge__metres_f:exact}\\n{small__count_f:exact}\\n{d__metres_f:exact}\\n{zero__count_f:exact}\\n\");
",
    );
    let tiny = crate::floats::literal(&format!("0.{}1", "0".repeat(320))).unwrap();
    let want = [2.0_f64.sqrt(), 200.0, tiny.sqrt(), 5.0, 0.0]
        .map(crate::floats::show)
        .join("\n")
        + "\n";
    (recipes, src, want)
}

/// LN-906: `square_root` is IEEE 754's correctly rounded root on both
/// engines, in the square root of its operand's unit; below zero stops
/// with L1110 unless the operand's form shows it never is.
#[test]
fn square_root_is_correctly_rounded_in_the_root_of_its_unit() {
    let (recipes, src, want) = square_roots();
    assert_eq!(
        run_in_formats(&recipes, &exact_format(), &src).unwrap(),
        want
    );
    let below = program(
        "constant TWO__COUNT_F := 2.0__count_f;",
        "    variable x__count_f := 0.0f - TWO__COUNT_F;\n    x__count_f := square_root(x__count_f);\n",
    );
    assert_eq!(
        run_in_formats(&recipes, &exact_format(), &below).unwrap_err(),
        vec!["L1110"]
    );
    let codes_in = |body: &str| -> Vec<&'static str> {
        let src = program(
            "constant D__METRES_F := 2.0__metres_f;\nconstant A__ACRES_F := 2.0__acres_f;\nconstant T__CELSIUS_F := 2.0__celsius_f;\nconstant N__COUNT_I := 2__count_i;",
            body,
        );
        crate::front_end_formats(&src, &recipes, &exact_format())
            .1
            .iter()
            .map(|d| d.code)
            .collect()
    };
    for (body, code) in [
        (
            "    variable x__metres_f := square_root(D__METRES_F);\n",
            "L0320",
        ),
        (
            "    variable x__metres_f := square_root(A__ACRES_F);\n",
            "L0320",
        ),
        (
            "    variable x__count_f := square_root(T__CELSIUS_F);\n",
            "L0716",
        ),
        (
            "    variable x__count_f := square_root(N__COUNT_I);\n",
            "L0834",
        ),
        (
            "    variable x__square_metres_f := square_root(D__METRES_F * D__METRES_F);\n",
            "L0713",
        ),
    ] {
        assert_eq!(codes_in(body), vec![code], "{body}");
    }
    assert_eq!(
        codes_in("    variable x__metres_f := square_root(D__METRES_F * D__METRES_F);\n"),
        Vec::<&str>::new()
    );
}

#[test]
fn a_float_takes_no_range() {
    let src = main_with("    variable x__count_f range 0 .. 1__count_i := 1.0__count_f;\n");
    assert_eq!(codes(&src), vec!["L0721"]);
    let src = "procedure main(void) {\n    show(1.0__count_f);\n    return;\n} end main;\n\nprocedure show(x__count_f) {\n    write_output(\"{x__count_f:exact}\\n\");\n    return;\n} end show;\n";
    assert_eq!(run(src).unwrap(), "1.0\n");
}

/// A float as a Lane literal that names it exactly: its exact decimal,
/// grouped (R105), named in `count` (LN-1144), and a `-` before it if
/// negative.
fn literal_of(x: f64) -> String {
    let shown = crate::floats::show(x.abs());
    let sign = if x.is_sign_negative() && x != 0.0 {
        "-"
    } else {
        ""
    };
    format!("{sign}{}__count_f", grouped(&shown))
}

/// Random floats through every operation, with each result worked out by
/// Rust's own binary64 arithmetic: sums, differences, products and
/// quotients of values whose exponents keep them finite, the five
/// roundings of each, `compare`, and the exact decimal of floats of every
/// size, subnormals among them. Gives the program and its output.
pub(crate) fn random_float_program() -> (String, String) {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    // Exponents within 2^-150..2^150, so no result overflows, and each
    // rounds into a whole number.
    let mut tame = Vec::new();
    while tame.len() < 40 {
        let bits = next();
        let exp = 1023 - 150 + (bits >> 52) % 210;
        tame.push(f64::from_bits((bits & 0x800F_FFFF_FFFF_FFFF) | (exp << 52)));
    }
    tame.extend([0.5, -2.5, 3.0, -0.0]);
    let mut wild: Vec<f64> = (0..30)
        .map(|_| f64::from_bits(next()))
        .filter(|x| x.is_finite())
        .collect();
    wild.extend([
        f64::from_bits(1),
        -f64::from_bits(0x000F_FFFF_FFFF_FFFF),
        f64::MAX,
    ]);
    let list = |xs: &[f64]| {
        xs.iter()
            .map(|x| format!("    {},\n", literal_of(*x)))
            .collect::<String>()
    };
    let mut src = format!(
        "constant TAME__COUNT_F := {{\n{}}};\nconstant WILD__COUNT_F := {{\n{}}};\n\n",
        list(&tame),
        list(&wild)
    );
    src.push_str(
        "procedure main(void) {
    start loop_wild for w__count_f in WILD__COUNT_F {
        write_output(\"{w__count_f:exact}\\n\");
        restart loop_wild;
    } end loop_wild;
    start loop_each for a__count_f in TAME__COUNT_F {
        show(a__count_f, TAME__COUNT_F[last - loop_each.restarts()]);
        restart loop_each;
    } end loop_each;
    return;
} end main;

procedure show(a__count_f, b__count_f) {
    variable x__count_f := a__count_f + b__count_f;
    variable n__count_i range -9_223_372_036_854_775_808__count_i .. 9_223_372_036_854_775_807__count_i := 0;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := a__count_f - b__count_f;
    write_output(\"{x__count_f:exact}\\n\");
    x__count_f := a__count_f * b__count_f;
    write_output(\"{x__count_f:exact}\\n\");
    start context_divide on compare(b__count_f, 0.0f) {
        above, below {
            x__count_f := a__count_f / b__count_f;
            write_output(\"{x__count_f:exact}\\n\");
            leave context_divide;
        }
        overlap {
            leave context_divide;
        }
    } end context_divide;
    start context_order on compare(a__count_f, b__count_f) {
        above {
            write_output(\"above\\n\");
            leave context_order;
        }
        overlap {
            write_output(\"overlap\\n\");
            leave context_order;
        }
        below {
            write_output(\"below\\n\");
            leave context_order;
        }
    } end context_order;
",
    );
    for m in crate::ast::Rounding::METHODS {
        src.push_str(&format!(
            "    n__count_i := a__count_f.{}();\n    write_output(\"{{n__count_i}}\\n\");\n",
            m.method()
        ));
    }
    src.push_str("    return;\n} end show;\n");
    let mut want = String::new();
    for w in &wild {
        want.push_str(&crate::floats::show(*w));
        want.push('\n');
    }
    for (k, &a) in tame.iter().enumerate() {
        let b = tame[tame.len() - 1 - k];
        let mut results = vec![a + b, a - b, a * b];
        if b != 0.0 {
            results.push(a / b);
        }
        for r in results {
            want.push_str(&crate::floats::show(r));
            want.push('\n');
        }
        want.push_str(if a > b {
            "above\n"
        } else if a < b {
            "below\n"
        } else {
            "overlap\n"
        });
        let away = if a < 0.0 { a.floor() } else { a.ceil() };
        for r in [a.floor(), a.ceil(), a.trunc(), away, a.round_ties_even()] {
            want.push_str(&format!("{}\n", r as i64));
        }
    }
    (src, want)
}

/// The random floats on the VM and natively, which must agree to the
/// byte (and so to the bit: each result's exact decimal is shown).
#[test]
fn random_floats_agree_to_the_bit_on_every_engine() {
    let (src, want) = random_float_program();
    assert_eq!(run(&src).unwrap(), want);
}

/// Floats in an array, a queue, and a nullable name, read by `for`, `on`
/// and holes, and written directly, on every engine.
#[test]
fn floats_are_held_in_arrays_queues_and_nullable_names() {
    let src = r#"constant HALF__COUNT_F := 0.5__count_f;

procedure main(void) {
    variable q__count_f_queue[4__count_i] := {};
    variable xs__count_f[3__count_i] := { all := HALF__COUNT_F };
    variable m__count_f_n := null;
    q__count_f_queue := q__count_f_queue.add(HALF__COUNT_F);
    xs__count_f[first + 1__count_i] := 1.0__count_f;
    m__count_f_n := xs__count_f[first + 1__count_i];
    start loop_each for x__count_f in xs__count_f {
        write_output("{x__count_f:exact}\n");
        restart loop_each;
    } end loop_each;
    start context_m on m__count_f_n {
        null {
            leave context_m;
        }
        not null {
            write_output("m {m__count_f_n:exact}\n");
            leave context_m;
        }
    } end context_m;
    m__count_f_n := q__count_f_queue.first();
    start context_q on m__count_f_n {
        null {
            leave context_q;
        }
        not null {
            write_output("q {m__count_f_n:exact}\n");
            leave context_q;
        }
    } end context_q;
    write_output("{HALF__COUNT_F:exact}");
    return;
} end main;
"#;
    assert_eq!(run(src).unwrap(), "0.5\n1.0\n0.5\nm 1.0\nq 0.5\n0.5");
}

// ----- binary32 (LN-620) ---------------------------------------------------

/// A recipe with binary32 units, and binary64 ones of the same dimensions.
pub(crate) const SINGLE_UNITS: &str = "unit volts float 32;
unit millivolts equals 1/1_000 * volts float 32;
unit square_volts is volts * volts float 32;
unit ohms float 32;
unit amps is volts / ohms float 32;
unit metres;
unit feet equals 381/1_250 * metres float 32;
unit wide_volts equals 1_000 * millivolts;
";

fn single_recipes() -> Vec<crate::Recipe> {
    vec![crate::Recipe {
        file: "units.recipe".into(),
        source: SINGLE_UNITS.into(),
    }]
}

fn single_codes(src: &str) -> Vec<&'static str> {
    crate::front_end_formats(src, &single_recipes(), &exact_format())
        .1
        .iter()
        .map(|d| d.code)
        .collect()
}

fn single_run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in_formats(&single_recipes(), &exact_format(), src)
}

/// A binary32 value as a Lane literal that names it exactly, in `unit`.
fn literal32_of(x: f32, unit: &str) -> String {
    literal_of(f64::from(x)).replace("__count_f", &format!("__{unit}_f"))
}

/// Random binary32 floats through every operation, each result worked out
/// by Rust's own `f32` arithmetic (IEEE 754 binary32, one rounding to
/// nearest even): sums, differences, products and quotients, square
/// roots, `compare`, the five roundings, and the exact decimal of binary32
/// values of every size, subnormals among them. Gives the recipes, the
/// program, and its output.
pub(crate) fn random_float32_program() -> (Vec<crate::Recipe>, String, String) {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    // Exponents within 2^-30..2^30, so no result overflows.
    let mut tame: Vec<f32> = Vec::new();
    while tame.len() < 40 {
        let bits = next() as u32;
        let exp = 127 - 30 + (bits >> 23) % 60;
        tame.push(f32::from_bits((bits & 0x807F_FFFF) | (exp << 23)));
    }
    tame.extend([0.5, -2.5, 3.0, -0.0]);
    let mut wild: Vec<f32> = (0..30)
        .map(|_| f32::from_bits(next() as u32))
        .filter(|x| x.is_finite())
        .collect();
    wild.extend([f32::from_bits(1), -f32::from_bits(0x007F_FFFF), f32::MAX]);
    let list = |xs: &[f32], unit: &str| {
        xs.iter()
            .map(|x| format!("    {},\n", literal32_of(*x, unit)))
            .collect::<String>()
    };
    let mut src = format!(
        "constant TAME__VOLTS_F := {{\n{}}};\nconstant WILD__VOLTS_F := {{\n{}}};\nconstant LOAD__OHMS_F := {{\n{}}};\n\n",
        list(&tame, "volts"),
        list(&wild, "volts"),
        list(&tame.iter().rev().copied().collect::<Vec<_>>(), "ohms"),
    );
    src.push_str(
        "procedure main(void) {
    start loop_wild for w__volts_f in WILD__VOLTS_F {
        write_output(\"{w__volts_f:exact}\\n\");
        restart loop_wild;
    } end loop_wild;
    start loop_each for a__volts_f in TAME__VOLTS_F {
        show(a__volts_f, TAME__VOLTS_F[last - loop_each.restarts()], LOAD__OHMS_F[first + loop_each.restarts()]);
        restart loop_each;
    } end loop_each;
    return;
} end main;

procedure show(a__volts_f, b__volts_f, r__ohms_f) {
    variable x__volts_f := a__volts_f + b__volts_f;
    variable p__square_volts_f := a__volts_f * b__volts_f;
    variable i__amps_f := 0.0f;
    variable n__volts_i range -9_223_372_036_854_775_808__volts_i .. 9_223_372_036_854_775_807__volts_i := 0;
    write_output(\"{x__volts_f:exact}\\n\");
    x__volts_f := a__volts_f - b__volts_f;
    write_output(\"{x__volts_f:exact}\\n{p__square_volts_f:exact}\\n\");
    start context_divide on compare(r__ohms_f, 0.0f) {
        above, below {
            i__amps_f := a__volts_f / r__ohms_f;
            write_output(\"{i__amps_f:exact}\\n\");
            leave context_divide;
        }
        overlap {
            leave context_divide;
        }
    } end context_divide;
    p__square_volts_f := a__volts_f * a__volts_f;
    x__volts_f := square_root(p__square_volts_f);
    write_output(\"{x__volts_f:exact}\\n\");
    start context_order on compare(a__volts_f, b__volts_f) {
        above {
            write_output(\"above\\n\");
            leave context_order;
        }
        overlap {
            write_output(\"overlap\\n\");
            leave context_order;
        }
        below {
            write_output(\"below\\n\");
            leave context_order;
        }
    } end context_order;
",
    );
    for m in crate::ast::Rounding::METHODS {
        src.push_str(&format!(
            "    n__volts_i := a__volts_f.{}();\n    write_output(\"{{n__volts_i}}\\n\");\n",
            m.method()
        ));
    }
    src.push_str("    return;\n} end show;\n");
    let show = |x: f32| crate::floats::show(f64::from(x));
    let mut want = String::new();
    for w in &wild {
        want.push_str(&show(*w));
        want.push('\n');
    }
    for (k, &a) in tame.iter().enumerate() {
        let b = tame[tame.len() - 1 - k];
        let r = b;
        let mut results = vec![a + b, a - b, a * b];
        if r != 0.0 {
            results.push(a / r);
        }
        results.push((a * a).sqrt());
        for x in results {
            want.push_str(&show(x));
            want.push('\n');
        }
        want.push_str(if a > b {
            "above\n"
        } else if a < b {
            "below\n"
        } else {
            "overlap\n"
        });
        let away = if a < 0.0 { a.floor() } else { a.ceil() };
        for x in [a.floor(), a.ceil(), a.trunc(), away, a.round_ties_even()] {
            want.push_str(&format!("{}\n", x as i64));
        }
    }
    (single_recipes(), src, want)
}

#[test]
fn binary32_arithmetic_rounds_at_24_bits() {
    let (recipes, src, want) = random_float32_program();
    assert_eq!(
        run_in_formats(&recipes, &exact_format(), &src).unwrap(),
        want
    );
}

/// Literals and `to_float(n)` round once, straight to binary32: through
/// binary64 first, each of these would round twice and land elsewhere.
#[test]
fn binary32_literals_and_conversions_round_once() {
    // 1 + 2^-24 + a little: binary64 rounds it to 1 + 2^-24, a binary32
    // halfway point, which would then round to 1; read at binary32 it is
    // above halfway, so 1 + 2^-23.
    let src = program(
        "constant JUST_ABOVE__VOLTS_F := 1.000_000_059_604_644_775_4__volts_f;
constant JUST_ABOVE__METRES_F := 1.000_000_059_604_644_775_4__metres_f;
constant ODD__VOLTS_I := 9_007_199_791_611_905__volts_i;
constant LARGE__VOLTS_F := 3.0e+38__volts_f;",
        "    variable v__volts_f := JUST_ABOVE__VOLTS_F;
    variable d__metres_f := JUST_ABOVE__METRES_F;
    write_output(\"{v__volts_f:exact}\\n{d__metres_f:exact}\\n\");
    v__volts_f := to_float(ODD__VOLTS_I);
    write_output(\"{v__volts_f:exact}\\n{LARGE__VOLTS_F:exact}\\n\");
    v__volts_f := v__volts_f * 1.0__count_f;
    write_output(\"{v__volts_f:exact}\\n\");
",
    );
    let want = [
        "1.00000011920928955078125",
        "1.000000059604644775390625",
        // 2^53 + 2^29 + 1: through binary64 (2^53 + 2^29) it would be a
        // binary32 halfway point, then 2^53.
        "9007200328482816.0",
        &crate::floats::show(f64::from(3.0e38_f32)),
        "9007200328482816.0",
    ];
    assert_eq!(single_run(&src).unwrap(), want.join("\n") + "\n", "{src}");
}

/// A store changes width only visibly: binary32 to binary64 exactly (and a
/// conversion of units then runs at binary64), binary64 to binary32 by
/// `.round_nearest_even()` (then the factor is binary32's).
#[test]
fn binary32_and_binary64_meet_only_where_stored() {
    let src = program(
        "constant THIRD__METRES_F := 0.333_333_333_333_333_3__metres_f;
constant TENTH__VOLTS_F := 0.1__volts_f;",
        "    variable f__feet_f := THIRD__METRES_F.round_nearest_even();
    variable back__metres_f := f__feet_f;
    variable m__millivolts_f := TENTH__VOLTS_F;
    variable w__wide_volts_f := m__millivolts_f;
    variable v__volts_f := w__wide_volts_f.round_nearest_even();
    write_output(\"{f__feet_f:exact}\\n{back__metres_f:exact}\\n{m__millivolts_f:exact}\\n{w__wide_volts_f:exact}\\n{v__volts_f:exact}\\n\");
",
    );
    let third = 0.333_333_333_333_333_3_f64;
    let feet = (third as f32) * crate::floats::ratio32(1250, 381);
    let back = f64::from(feet) * crate::floats::ratio(381, 1250);
    let milli = 0.1_f32 * 1000.0_f32;
    let wide = f64::from(milli) * crate::floats::ratio(1, 1000);
    let want = [
        crate::floats::show(f64::from(feet)),
        crate::floats::show(back),
        crate::floats::show(f64::from(milli)),
        crate::floats::show(wide),
        crate::floats::show(f64::from(wide as f32)),
    ];
    assert_eq!(single_codes(&src), Vec::<&str>::new(), "{src}");
    assert_eq!(single_run(&src).unwrap(), want.join("\n") + "\n", "{src}");
    // `lane units` lists each change of width.
    let (program, _) = crate::front_end_formats(&src, &single_recipes(), &exact_format());
    let listed = crate::units::listing(&program, "main.lane");
    assert!(
        listed.contains("volts         a base unit; its floats are binary32"),
        "{listed}"
    );
    assert!(listed.contains("metres (binary64) -> feet (binary32), × 1_250/381 (a float: narrowed to binary32 first, rounded to nearest even as written, then times the factor's nearest binary32"), "{listed}");
    assert!(
        listed.contains(
            "feet (binary32) -> metres (binary64), × 381/1_250 (a float: widened to binary64 first (exact)"
        ),
        "{listed}"
    );
}

#[test]
fn binary32_checks_stop_at_its_own_limits() {
    let consts = "constant LARGE__VOLTS_F := 3.0e+38__volts_f;
constant LARGE__METRES_F := 1.0e+39__metres_f;
constant TWO__VOLTS_F := 2.0__volts_f;
constant NEGATIVE__SQUARE_VOLTS_F := -2.0__square_volts_f;";
    for (body, code) in [
        // Finite at binary64, beyond binary32's largest.
        (
            "    variable p__square_volts_f := LARGE__VOLTS_F * TWO__VOLTS_F;\n",
            "L1009",
        ),
        (
            "    variable v__volts_f := LARGE__VOLTS_F + LARGE__VOLTS_F;\n",
            "L1009",
        ),
        ("    variable v__volts_f := TWO__VOLTS_F / 0.0f;\n", "L1002"),
        (
            "    variable f__feet_f := LARGE__METRES_F.round_nearest_even();\n",
            "L1009",
        ),
        ("    variable m__millivolts_f := LARGE__VOLTS_F;\n", "L1009"),
        (
            "    variable v__volts_f := square_root(NEGATIVE__SQUARE_VOLTS_F);\n",
            "L1110",
        ),
    ] {
        let src = program(consts, body);
        assert_eq!(single_run(&src).unwrap_err(), vec![code], "{src}");
    }
}

#[test]
fn binary32_and_binary64_never_mix_in_an_operation() {
    let consts = "constant ONE__VOLTS_F := 1.0__volts_f;
constant ONE__METRES_F := 1.0__metres_f;
constant ONE__FEET_F := 1.0__feet_f;
constant HALF__COUNT_F := 0.5__count_f;";
    for (body, want) in [
        // One operation, two widths.
        ("    variable x__feet_f := ONE__FEET_F * HALF__COUNT_F;\n", vec!["L0899"]),
        ("    variable x__volts_f := ONE__VOLTS_F * HALF__COUNT_F;\n", vec!["L0899"]),
        // Units that don't match say so first.
        ("    start context_c on compare(ONE__FEET_F, ONE__METRES_F) {\n        above, overlap, below {\n            leave context_c;\n        }\n    } end context_c;\n", vec!["L0712"]),
        // Computed at binary32, then widened.
        ("    variable d__metres_f := ONE__FEET_F + ONE__FEET_F;\n", vec!["L0899"]),
        // binary64 into binary32 names its rounding, and only nearest even.
        ("    variable f__feet_f := ONE__METRES_F;\n", vec!["L0898"]),
        ("    variable f__feet_f := ONE__METRES_F.round_toward_zero();\n", vec!["L0898"]),
        // A literal or `to_float` takes the width it meets.
        ("    variable v__volts_f := (ONE__VOLTS_F + 1.0__volts_f) * 1.0__count_f;\n", vec![]),
        // A stored binary32 value widens exactly.
        ("    variable f__feet_f := ONE__FEET_F;\n    variable d__metres_f := f__feet_f;\n", vec![]),
    ] {
        let src = program(consts, body);
        assert_eq!(single_codes(&src), want, "{src}");
    }
    let m = crate::front_end_formats(
        &program(consts, "    variable f__feet_f := ONE__METRES_F;\n"),
        &single_recipes(),
        &exact_format(),
    )
    .1;
    assert!(
        m[0].help
            .as_deref()
            .is_some_and(|h| h.contains("`ONE__METRES_F.round_nearest_even()`")),
        "{m:?}"
    );
    // A literal binary32 can't hold.
    assert_eq!(
        single_codes("constant BIG__VOLTS_F := 1.0e+39__volts_f;\n"),
        vec!["L0106"]
    );
    assert_eq!(
        single_codes("constant TINY__VOLTS_F := 1.0e-50__volts_f;\n"),
        vec!["L0106"]
    );
    assert_eq!(
        single_codes("constant TINY__METRES_F := 1.0e-50__metres_f;\n"),
        Vec::<&str>::new()
    );
    // Only 32 and 64 bits.
    let bad = vec![crate::Recipe {
        file: "units.recipe".into(),
        source: "unit volts float 16;\n".into(),
    }];
    let d = crate::front_end_formats(
        "constant A__VOLTS_F := 1.0__volts_f;\n",
        &bad,
        &exact_format(),
    )
    .1;
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0711"]);
}

/// LN-624: every float literal that isn't exact in binary is listed with
/// the float it names, at its width; exact ones aren't.
#[test]
fn inexact_literals_are_listed_for_review() {
    assert_eq!(
        crate::floats::exact_decimal("6.022e+23"),
        "602200000000000000000000.0"
    );
    assert_eq!(crate::floats::exact_decimal("1.50e-2"), "0.015");
    assert_eq!(crate::floats::exact_decimal("0.5"), "0.5");
    assert_eq!(crate::floats::exact_decimal("100.0"), "100.0");
    assert_eq!(crate::floats::exact_decimal("0.0e+5"), "0.0");
    let src = program(
        "constant TENTH__METRES_F := 0.1__metres_f;
constant TENTH__VOLTS_F := 0.1__volts_f;
constant HALF__METRES_F := 0.5__metres_f;
constant BIG__METRES_F := 1.0e+300__metres_f;
constant QUARTER__VOLTS_F := 2.5e-1__volts_f;",
        "    variable d__metres_f := TENTH__METRES_F * 1.0__count_f;\n",
    );
    let (checked, diags) = crate::front_end_formats(&src, &single_recipes(), &exact_format());
    assert!(diags.is_empty(), "{diags:#?}");
    let listed = crate::floats::listing(&checked, "main.lane");
    assert_eq!(
        listed,
        format!(
            "Float literals that aren't exact in binary (LN-624), each naming the float nearest it, rounded once to nearest even at its width:
  main.lane:1:29  `0.1__metres_f` (binary64) names 0.1000000000000000055511151231257827021181583404541015625
  main.lane:2:28  `0.1__volts_f` (binary32) names 0.100000001490116119384765625
  main.lane:4:27  `1.0e+300__metres_f` (binary64) names {}
3 of 6 float literals round; the others are exact.
",
            crate::floats::show(1e300)
        )
    );
    let exact = program("constant HALF__METRES_F := 0.5__metres_f;", "");
    let (checked, _) = crate::front_end_formats(&exact, &single_recipes(), &exact_format());
    assert_eq!(
        crate::floats::listing(&checked, "main.lane"),
        "No float literal rounds: each of the 1 is exact in binary.\n"
    );
}
