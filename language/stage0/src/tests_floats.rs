//! Tests of the float profile (R59, R60, R116; LN-025, LN-202): binary64
//! literals, arithmetic checked for division by zero and overflow,
//! `compare` with its three outcomes, the conversions, and the exact
//! decimal a hole shows. Each program runs on the VM and natively here
//! (`tests::run_in`, which must agree to the byte).

use crate::tests::{main_with, run_in};

fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end_with(src, &[])
        .1
        .iter()
        .map(|d| d.code)
        .collect()
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", ".".into())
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
            "constant TENTH__COUNT_F := 0.1f;
constant FIFTH__COUNT_F := 0.2f;
constant THREE__COUNT_F := 3.0f;
constant HUGE__COUNT_F := 123_456_789_012_345_680_000.0f;
constant TINY__COUNT_F := {}f;",
            grouped(&format!("0.{}1", "0".repeat(299)))
        ),
        "    variable x__count_f := TENTH__COUNT_F + FIFTH__COUNT_F;
    write_output(\"{x__count_f}\\n\");
    x__count_f := 1.0f / THREE__COUNT_F;
    write_output(\"{x__count_f}\\n\");
    x__count_f := THREE__COUNT_F * THREE__COUNT_F;
    write_output(\"{x__count_f}\\n\");
    x__count_f := 0.0f - THREE__COUNT_F;
    write_output(\"{x__count_f}\\n\");
    x__count_f := -x__count_f;
    write_output(\"{x__count_f}\\n\");
    x__count_f := -0.0f;
    write_output(\"{x__count_f}\\n\");
    x__count_f := HUGE__COUNT_F;
    write_output(\"{x__count_f}\\n\");
    x__count_f := TINY__COUNT_F / THREE__COUNT_F;
    write_output(\"{x__count_f}\\n\");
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
            "constant SMALL__COUNT_F := {}f;
constant TWO__COUNT_F := 2.0f;",
            grouped(&format!("0.{}22250738585072014", "0".repeat(307)))
        ),
        "    variable x__count_f := SMALL__COUNT_F;
    x__count_f := x__count_f / TWO__COUNT_F;
    write_output(\"{x__count_f}\\n\");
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
        "constant BIG__COUNT_F := {}f;",
        grouped(&format!("1{}.0", "0".repeat(308)))
    );
    for (body, code) in [
        ("    variable x__count_f := BIG__COUNT_F * BIG__COUNT_F;\n", "L1009"),
        ("    variable x__count_f := BIG__COUNT_F + BIG__COUNT_F;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n    x__count_f := x__count_f + x__count_f;\n", "L1009"),
        ("    variable x__count_f := BIG__COUNT_F / 0.0f;\n", "L1002"),
        ("    variable x__count_f := 0.0f / 0.0f;\n", "L1002"),
        ("    variable x__count_f := 1.0f / -0.0f;\n", "L1002"),
        ("    variable n__count_i range -9_223_372_036_854_775_808 to 9_223_372_036_854_775_807 := BIG__COUNT_F.round_toward_zero();\n", "L1009"),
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
        values.push_str(&format!("    {v}f,\n"));
        for w in want {
            out.push_str(w);
            out.push('\n');
        }
    }
    let mut src = format!(
        "constant VALUES__COUNT_F := {{\n{values}}};\n\nprocedure main(void) {{\n    start context_each for value__count_f in VALUES__COUNT_F {{\n        show(value__count_f);\n        restart context_each;\n    }} end context_each\n    return;\n}}\n\nprocedure show(x__count_f) {{\n    variable n__count_i range -9_223_372_036_854_775_808 to 9_223_372_036_854_775_807 := 0;\n"
    );
    for m in crate::ast::Rounding::METHODS {
        src.push_str(&format!(
            "    n__count_i := x__count_f.{}();\n    write_output(\"{{n__count_i}}\\n\");\n",
            m.method()
        ));
    }
    src.push_str("    return;\n}\n");
    assert_eq!(run(&src).unwrap(), out, "{src}");
}

#[test]
fn a_division_of_floats_then_rounds_to_a_whole_number() {
    let src = program(
        "constant SEVEN__COUNT_F := 7.0f;\nconstant TWO__COUNT_F := 2.0f;",
        "    variable n__count_i range -10 to 10 := (SEVEN__COUNT_F / TWO__COUNT_F).round_nearest_even();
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
        "constant BIG__COUNT_I := 9_007_199_254_740_993;\nconstant ODD__COUNT_I := 9_007_199_254_740_995;\nconstant MOST__COUNT_I := 9_223_372_036_854_775_807;",
        "    variable x__count_f := to_float(BIG__COUNT_I);
    write_output(\"{x__count_f}\\n\");
    x__count_f := to_float(ODD__COUNT_I);
    write_output(\"{x__count_f}\\n\");
    x__count_f := to_float(MOST__COUNT_I);
    write_output(\"{x__count_f}\\n\");
    x__count_f := to_float(-1);
    write_output(\"{x__count_f}\\n\");
",
    );
    assert_eq!(
        run(&src).unwrap(),
        "9007199254740992.0\n9007199254740996.0\n9223372036854775808.0\n-1.0\n"
    );
}

/// `on compare(a, b)` with each pair: its three arms, two of them shared.
fn compare_program(a: &str, b: &str, unit: &str) -> String {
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
    }} end context_order
    start context_shared on compare(A__{u}, B__{u}) {{
        above, overlap {{
            write_output(\"warn\\n\");
            leave context_shared;
        }}
        below {{
            write_output(\"fine\\n\");
            leave context_shared;
        }}
    }} end context_shared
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
            "    variable x__count_f := 1.0f;\n    start context_order on compare(x__count_f, 0.0f) {\n",
        );
        for l in labels {
            body.push_str(&format!(
                "        {l} {{\n            leave context_order;\n        }}\n"
            ));
        }
        body.push_str("    } end context_order\n");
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
            "    variable x__count_f := 1.0f;\n    variable b__flag := x__count_f {op} 0.0f;\n"
        ));
        assert_eq!(codes(&src), vec!["L0881"], "{op}");
    }
    let src = main_with(
        "    variable x__count_f := 1.0f;\n    variable y__count_f := minimum(x__count_f, 0.0f);\n",
    );
    assert_eq!(codes(&src), vec!["L0881"]);
}

#[test]
fn floats_and_whole_numbers_never_mix() {
    for body in [
        "    variable x__count_f := 1.0f;\n    variable y__count_f := x__count_f + 1;\n",
        "    variable n__count_i range ? := 1.0f;\n",
        "    variable x__count_f := 1;\n",
        "    variable x__count_f := 1.0f;\n    variable n__count_i range ? := x__count_f;\n",
        "    variable x__count_f := 1.0f;\n    variable y__count_f := x__count_f rem 1.0f;\n",
        "    variable x__count_f := to_float(1.0f);\n",
    ] {
        assert_eq!(codes(&main_with(body)), vec!["L0834"], "{body}");
    }
    let src = main_with(
        "    variable x__count_f := 1.0f;\n    start context_order on compare(x__count_f, 1) {\n        above, overlap, below {\n            leave context_order;\n        }\n    } end context_order\n",
    );
    assert_eq!(codes(&src), vec!["L0834"]);
}

#[test]
fn float_literals_show_a_fraction_and_are_named() {
    assert_eq!(codes("constant A__COUNT_F := 1f;\n"), vec!["L0106"]);
    assert_eq!(codes("constant A__COUNT_F := 1.f;\n"), vec!["L0106"]);
    assert_eq!(codes("constant A__COUNT_F := 1.5f;\n"), Vec::<&str>::new());
    assert_eq!(
        codes("constant A__COUNT_F := 1.0005f;\n"),
        Vec::<&str>::new()
    );
    assert_eq!(
        codes("constant A__COUNT_F := 1.000_25f;\n"),
        Vec::<&str>::new()
    );
    assert_eq!(codes("constant A__COUNT_F := 1.000_5f;\n"), vec!["L0107"]);
    let huge = format!("constant A__COUNT_F := 1{}.0f;\n", "_000".repeat(103));
    assert_eq!(codes(&huge), vec!["L0106"]);
    // R108: only 0.0f and 1.0f are written in an expression.
    let src = main_with("    variable x__count_f := 1.0f;\n    x__count_f := x__count_f * 2.5f;\n");
    assert_eq!(codes(&src), vec!["L0851"]);
    let src =
        main_with("    variable x__count_f := -1.0f;\n    x__count_f := x__count_f * 0.0f;\n");
    assert_eq!(codes(&src), Vec::<&str>::new());
}

#[test]
fn floats_take_units() {
    let recipes = vec![crate::Recipe {
        file: "units.recipe".into(),
        source: "unit metres;\nunit seconds;\nunit metres_per_second is metres / seconds;\nunit feet equals 381/1250 * metres;\n".into(),
    }];
    let codes_in = |src: &str| -> Vec<&'static str> {
        crate::front_end_with(src, &recipes)
            .1
            .iter()
            .map(|d| d.code)
            .collect()
    };
    let ok = program(
        "constant SPEED__METRES_PER_SECOND_F := 2.5f;\nconstant TIME__SECONDS_F := 4.0f;",
        "    variable d__metres_f := SPEED__METRES_PER_SECOND_F * TIME__SECONDS_F;\n    variable n__metres_i range -100 to 100 := d__metres_f.round_toward_zero();\n    write_output(\"{d__metres_f} {n__metres_i}\\n\");\n",
    );
    assert_eq!(codes_in(&ok), Vec::<&str>::new());
    assert_eq!(
        run_in(&recipes, &ok, "main", ".".into()).unwrap(),
        "10.0 10\n"
    );
    let wrong =
        main_with("    variable d__metres_f := 1.0f;\n    variable t__seconds_f := d__metres_f;\n");
    assert_eq!(codes_in(&wrong), vec!["L0713"]);
    let scaled =
        main_with("    variable d__metres_f := 1.0f;\n    variable f__feet_f := d__metres_f;\n");
    assert_eq!(codes_in(&scaled), vec!["L0882"]);
}

#[test]
fn a_float_takes_no_range() {
    let src = main_with("    variable x__count_f range 0 to 1 := 1.0f;\n");
    assert_eq!(codes(&src), vec!["L0721"]);
    let src = "procedure main(void) {\n    show(1.0f);\n    return;\n}\n\nprocedure show(x__count_f) {\n    write_output(\"{x__count_f}\\n\");\n    return;\n}\n";
    assert_eq!(run(src).unwrap(), "1.0\n");
}
