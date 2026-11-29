//! Tests of fixed point (`_q`, LN-108): deltas, literals, arithmetic at
//! one delta, products and quotients rounded once where they are stored,
//! conversions between deltas and units, the exact decimal a hole shows,
//! and the errors. Each program runs on the VM and natively here
//! (`tests::run_in`, which must agree to the byte, `native/agree.rs`).

use crate::ast::Rounding;
use crate::tests::{main_with, run_in};

fn units() -> Vec<crate::Recipe> {
    vec![crate::Recipe {
        file: "units.recipe".into(),
        source: "unit metres;
unit feet equals 381/1250 * metres;
unit seconds;
unit metres_per_second is metres / seconds;
unit kelvin;
unit celsius is reading of kelvin offset 27_315/100;
unit absolute is reading of kelvin;

record Probe {
    level__metres_q range -10.0 .. 10.0 delta 0.05;
    at__seconds_q range 0.0 .. 100.0 delta 0.001;
}
"
        .into(),
    }]
}

fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end_with(src, &units())
        .1
        .iter()
        .map(|d| d.code)
        .collect()
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&units(), src, "main", ".".into())
}

/// A program of `consts` and a `main` with `body`.
fn program(consts: &str, body: &str) -> String {
    format!("{consts}\n{}", main_with(body))
}

#[test]
fn values_show_their_exact_decimal_at_their_delta() {
    let src = program(
        "constant LIMIT__METRES_Q delta 0.01 := 120.5;
constant HALF__METRES_Q delta 0.5 := -0.5;
constant EIGHTH__COUNT_Q delta 1/256 := 0.125;
constant STEP__COUNT_Q delta 0.05 := 1.1;
constant FIRST__PROBE := Probe {
    level__metres_q := -2.35,
    at__seconds_q := 1.25,
};",
        "    variable line__text[40] := \"\";
    write_output(\"{LIMIT__METRES_Q} {HALF__METRES_Q} {EIGHTH__COUNT_Q} {STEP__COUNT_Q}\\n\");
    write_output(\"{FIRST__PROBE.level__metres_q} {FIRST__PROBE.at__seconds_q}\\n\");
    write_output(LIMIT__METRES_Q);
    line__text := \"[{EIGHTH__COUNT_Q}]\";
    write_output(\"\\n{line__text}|\\n\");
",
    );
    assert_eq!(
        run(&src).unwrap(),
        "120.50 -0.5 0.12500000 1.10\n-2.35 1.250\n120.50\n[0.12500000]|\n"
    );
}

#[test]
fn sums_differences_and_comparisons_are_exact_at_one_delta() {
    let src = program(
        "constant A__METRES_Q delta 0.01 := 1.25;
constant B__METRES_Q delta 0.01 := -3.5;",
        "    variable x__metres_q range ? delta 0.01 := A__METRES_Q + B__METRES_Q;
    write_output(\"{x__metres_q}\\n\");
    x__metres_q := (A__METRES_Q - B__METRES_Q) - 1;
    write_output(\"{x__metres_q}\\n\");
    x__metres_q := -x__metres_q;
    write_output(\"{x__metres_q}\\n\");
    x__metres_q := absolute_value(x__metres_q);
    write_output(\"{x__metres_q}\\n\");
    x__metres_q := minimum(A__METRES_Q, B__METRES_Q);
    write_output(\"{x__metres_q}\\n\");
    x__metres_q := maximum(A__METRES_Q, 0);
    write_output(\"{x__metres_q}\\n\");
    leave_if_equal(A__METRES_Q, A__METRES_Q);
    start context_order on compare(A__METRES_Q, B__METRES_Q) {
        above {
            write_output(\"above\\n\");
            leave context_order;
        }
        overlap, below {
            write_output(\"not above\\n\");
            leave context_order;
        }
    } end context_order
",
    ) + "
procedure leave_if_equal(p__metres_q range -9.0 .. 9.0 delta 0.01, q__metres_q range -9.0 .. 9.0 delta 0.01) {
    return if p__metres_q != q__metres_q;
    write_output(\"equal\\n\");
    return;
}
";
    assert_eq!(
        run(&src).unwrap(),
        "-2.25\n3.75\n-3.75\n3.75\n-3.50\n1.25\nequal\nabove\n"
    );
}

#[test]
fn products_and_quotients_round_once_where_they_are_stored() {
    let src = program(
        "constant A__METRES_Q delta 0.01 := 2.55;
constant B__SECONDS_Q delta 0.01 := -1.5;
constant SPEED__METRES_PER_SECOND_Q delta 0.001 := 0.125;
constant THREE__COUNT_I := 3;",
        "    variable p__metres_q range ? delta 0.01 := 0;
    variable v__metres_per_second_q range ? delta 0.001 := 0;
    variable t__seconds_q range ? delta 0.01 := 0;
    p__metres_q := (SPEED__METRES_PER_SECOND_Q * B__SECONDS_Q).round_toward_zero();
    write_output(\"{p__metres_q}\\n\");
    p__metres_q := (SPEED__METRES_PER_SECOND_Q * B__SECONDS_Q).round_away_from_zero();
    write_output(\"{p__metres_q}\\n\");
    v__metres_per_second_q := (A__METRES_Q / B__SECONDS_Q).round_nearest_even();
    write_output(\"{v__metres_per_second_q}\\n\");
    v__metres_per_second_q := (A__METRES_Q / B__SECONDS_Q).round_toward_positive();
    write_output(\"{v__metres_per_second_q}\\n\");
    p__metres_q := THREE__COUNT_I * A__METRES_Q;
    write_output(\"{p__metres_q}\\n\");
    p__metres_q := (A__METRES_Q / THREE__COUNT_I).round_toward_negative();
    write_output(\"{p__metres_q}\\n\");
    t__seconds_q := (A__METRES_Q / SPEED__METRES_PER_SECOND_Q).round_nearest_even();
    write_output(\"{t__seconds_q}\\n\");
",
    );
    // 0.125 × -1.5 = -0.1875; 2.55 / -1.5 = -1.7; 2.55 / 0.125 = 20.4.
    assert_eq!(
        run(&src).unwrap(),
        "-0.18\n-0.19\n-1.700\n-1.700\n7.65\n0.85\n20.40\n"
    );
}

#[test]
fn deltas_and_units_convert_where_a_value_is_stored() {
    let src = program(
        "constant D__METRES_Q delta 0.01 := 10.07;
constant ROOM__CELSIUS_Q delta 0.01 := 21.5;
constant N__METRES_I := 7;",
        "    variable fine__metres_q range ? delta 0.001 := D__METRES_Q;
    variable coarse__metres_q range ? delta 0.1 := D__METRES_Q.round_nearest_even();
    variable binary__metres_q range ? delta 1/8 := D__METRES_Q.round_toward_zero();
    variable f__feet_q range ? delta 0.01 := D__METRES_Q.round_nearest_even();
    variable k__absolute_q range ? delta 0.01 := ROOM__CELSIUS_Q;
    variable whole__metres_i range ? := D__METRES_Q.round_toward_positive();
    variable back__metres_q range ? delta 0.01 := to_fixed(N__METRES_I);
    write_output(\"{fine__metres_q} {coarse__metres_q} {binary__metres_q} {f__feet_q}\\n\");
    write_output(\"{k__absolute_q} {whole__metres_i} {back__metres_q}\\n\");
",
    );
    // 10.07 m is 33.0380... ft; 21.5 °C is 294.65 above absolute zero.
    assert_eq!(
        run(&src).unwrap(),
        "10.070 10.1 10.000 33.04\n294.65 11 7.00\n"
    );
}

/// LN-929: leaving fixed point for a whole number names a rounding method
/// even when the conversion is exact (kilovolts at delta 0.001 are whole
/// volts), and every method gives the same value there, on every engine.
#[test]
fn leaving_fixed_point_always_names_a_rounding() {
    let recipes = vec![crate::Recipe {
        file: "volts.recipe".into(),
        source: "unit volts;\nunit kilovolts equals 1000 * volts;\n".into(),
    }];
    let consts = "constant X__KILOVOLTS_Q delta 0.001 := -1.234;";
    let implicit = program(
        consts,
        "    variable n__volts_i range ? := X__KILOVOLTS_Q;\n",
    );
    let d = crate::front_end_with(&implicit, &recipes).1;
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0715");
    assert!(
        d[0].message.contains("leaves fixed point"),
        "{}",
        d[0].message
    );
    assert!(
        d[0].help
            .as_deref()
            .is_some_and(|h| h.contains("`X__KILOVOLTS_Q.round_toward_zero()`")),
        "{:?}",
        d[0].help
    );
    let named = program(
        consts,
        "    variable a__volts_i range ? := X__KILOVOLTS_Q.round_toward_negative();
    variable b__volts_i range ? := X__KILOVOLTS_Q.round_toward_positive();
    variable c__volts_i range ? := X__KILOVOLTS_Q.round_toward_zero();
    variable d__volts_i range ? := X__KILOVOLTS_Q.round_away_from_zero();
    variable e__volts_i range ? := X__KILOVOLTS_Q.round_nearest_even();
    write_output(\"{a__volts_i} {b__volts_i} {c__volts_i} {d__volts_i} {e__volts_i}\\n\");
",
    );
    assert_eq!(
        run_in(&recipes, &named, "main", ".".into()).unwrap(),
        "-1234 -1234 -1234 -1234 -1234\n"
    );
    // Within fixed point an exact change of delta stays implicit, and a
    // method there still has nothing to round.
    let within = program(
        consts,
        "    variable v__volts_q range ? delta 0.1 := X__KILOVOLTS_Q;\n",
    );
    assert!(crate::front_end_with(&within, &recipes).1.is_empty());
    let needless = program(
        consts,
        "    variable v__volts_q range ? delta 0.1 := X__KILOVOLTS_Q.round_toward_zero();\n",
    );
    let d = crate::front_end_with(&needless, &recipes).1;
    assert!(
        d.iter()
            .any(|d| d.code == "L0715" && d.message.contains("nothing to round")),
        "{d:#?}"
    );
}

#[test]
fn checks_fail_with_decimals_on_every_engine() {
    let bump = "constant STEP__METRES_Q delta 0.01 := 0.75;

function bumped__metres_q(v__metres_q range -2.0 .. 2.0 delta 0.01) range -2.0 .. 2.0 delta 0.01 {
    return v__metres_q + STEP__METRES_Q;
}
";
    let src = program(
        bump,
        "    variable x__metres_q range -2.0 .. 2.0 delta 0.01 := 0;
    x__metres_q := bumped__metres_q(x__metres_q);
    x__metres_q := bumped__metres_q(x__metres_q);
    x__metres_q := bumped__metres_q(x__metres_q);
",
    );
    let (out, r) = crate::tests::run_shown(&units(), &src, "main", ".".into());
    assert_eq!(out, "");
    let errors = r.unwrap_err();
    assert_eq!(errors[0].code, "L1020");
    assert_eq!(
        errors[0].message,
        "2.25 is outside the range -2.00 to 2.00 of the result of `bumped__metres_q`"
    );
    let zero = program(
        "constant A__METRES_Q delta 0.01 := 1.0;",
        "    variable b__seconds_q range ? delta 0.01 := 0;
    variable v__metres_per_second_q range ? delta 0.01 := (A__METRES_Q / b__seconds_q).round_toward_zero();
    write_output(\"{v__metres_per_second_q}\\n\");
",
    );
    assert_eq!(run(&zero).unwrap_err(), vec!["L1002"]);
    // The product of the steps (2^50 each) doesn't fit 64 bits, though the
    // rounded result would: every intermediate fits 64 bits (R86).
    let big = program(
        "constant BIG__COUNT_Q delta 1/1_048_576 := 1_000_000_000.0;",
        "    variable x__count_q range ? delta 1/1_048_576 := 0;
    variable square__count_q range ? delta 0.5 := 0;
    x__count_q := BIG__COUNT_Q;
    square__count_q := (x__count_q * x__count_q).round_toward_zero();
    write_output(\"{square__count_q}\\n\");
",
    );
    assert_eq!(run(&big).unwrap_err(), vec!["L1009"]);
}

#[test]
fn every_rule_has_its_error() {
    let cases: &[(&str, &str, &str)] = &[
        ("", "    variable x__metres_q range 0.0 .. 1.0 := 0;\n", "L0303"),
        ("", "    variable n__count_i range 0 .. 1 delta 0.01 := 0;\n", "L0303"),
        ("", "    variable x__metres_q range 0.0 .. 1.0 delta 0.3 := 0;\n", "L0304"),
        ("", "    variable x__metres_q range 0.0 .. 1.0 delta 1/3 := 0;\n", "L0304"),
        ("constant A__METRES_Q delta 0.01 := 0.125;", "", "L0305"),
        ("", "    variable x__metres_q range 0.0 .. 0.125 delta 0.01 := 0;\n", "L0305"),
        ("constant A__COUNT_I := 1.5;", "", "L0305"),
        (
            "constant A__METRES_Q delta 0.01 := 1.0;\nconstant B__METRES_Q delta 0.001 := 1.0;",
            "    variable x__metres_q range ? delta 0.01 := A__METRES_Q + B__METRES_Q;\n",
            "L0306",
        ),
        (
            "constant A__METRES_Q delta 0.01 := 1.0;\nconstant B__METRES_I := 1;",
            "    variable x__metres_q range ? delta 0.01 := A__METRES_Q + B__METRES_I;\n",
            "L0306",
        ),
        (
            "constant B__METRES_I := 1;",
            "    variable x__metres_q range ? delta 0.01 := B__METRES_I;\n",
            "L0308",
        ),
        (
            "constant A__COUNT_Q delta 0.01 := 1.0;",
            "    variable n__count_i range ? := to_count(A__COUNT_Q);\n",
            "L0308",
        ),
        (
            "constant A__METRES_Q delta 0.01 := 1.0;\nconstant T__SECONDS_Q delta 0.01 := 1.0;\nconstant C__METRES_PER_SECOND_Q delta 0.01 := 1.0;",
            "    variable v__metres_per_second_q range ? delta 0.01 := (A__METRES_Q / T__SECONDS_Q).round_toward_zero() + C__METRES_PER_SECOND_Q;\n",
            "L0309",
        ),
        ("", "    variable q__metres_q_queue[4] range 0 .. 9 := {};\n", "L0310"),
        (
            "constant A__METRES_Q delta 0.001 := 1.0;",
            "    variable x__metres_q range ? delta 0.01 := A__METRES_Q;\n",
            "L0715",
        ),
        (
            "constant A__METRES_Q delta 0.01 := 1.0;\nconstant T__SECONDS_Q delta 0.01 := 1.0;",
            "    variable d__metres_q range ? delta 0.01 := (A__METRES_Q * T__SECONDS_Q).round_toward_zero();\n",
            "L0713",
        ),
        (
            "constant A__METRES_Q delta 0.01 := 1.0;\nconstant B__METRES_Q delta 0.01 := 1.0;",
            "    variable x__count_q range ? delta 0.01 := A__METRES_Q * B__METRES_Q;\n",
            "L0713",
        ),
    ];
    for (consts, body, code) in cases {
        let src = program(consts, body);
        let got = codes(&src);
        assert!(got.contains(code), "{code} for:\n{src}\ngot {got:?}");
    }
    // A product rounds only where it is stored, and only if it can.
    let exact = program(
        "constant A__COUNT_Q delta 0.1 := 1.5;\nconstant B__COUNT_Q delta 0.1 := 2.5;",
        "    variable x__count_q range ? delta 0.01 := A__COUNT_Q * B__COUNT_Q;\n    write_output(\"{x__count_q}\\n\");\n",
    );
    assert_eq!(run(&exact).unwrap(), "3.75\n");
    let rounds = exact.replace("delta 0.01 :=", "delta 0.1 :=");
    assert_eq!(codes(&rounds), vec!["L0715"]);
}

/// The stored whole number of a value at delta 1/`den`, as the program
/// writes it: its exact decimal.
fn literal(k: i64, den: u64) -> String {
    crate::fixed::show(k, den)
}

/// Random fixed-point values through every operation, each result worked
/// out here with exact whole-number arithmetic: sums and differences at
/// one delta, products and quotients rounded once to a destination's delta
/// by each method, conversions to a binary delta and to whole numbers by
/// each method, and comparisons. Gives the program and its output.
pub(crate) fn random_fixed_program() -> (String, String) {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    // Hundredths within -99.99 to 99.99, with some zeros and ties.
    let mut xs: Vec<i64> = (0..24).map(|_| (next() % 19_999) as i64 - 9_999).collect();
    xs.extend([0, 50, -50, 150, -250, 1]);
    let list = xs
        .iter()
        .map(|&k| format!("    {},\n", literal(k, 100)))
        .collect::<String>();
    let mut src = format!(
        "constant XS__COUNT_Q[{}] delta 0.01 := {{\n{list}}};\n\n",
        xs.len()
    );
    src.push_str(
        "procedure main(void) {
    start context_each for a__count_q in XS__COUNT_Q {
        show(a__count_q, XS__COUNT_Q[last - context_each.restarts()]);
        restart context_each;
    } end context_each
    return;
}

procedure show(a__count_q range -100.0 .. 100.0 delta 0.01, b__count_q range -100.0 .. 100.0 delta 0.01) {
    variable x__count_q range ? delta 0.01 := a__count_q + b__count_q;
    variable q__count_q range -1_000_000.0 .. 1_000_000.0 delta 0.001 := 0;
    variable e__count_q range -1000.0 .. 1000.0 delta 1/8 := 0;
    variable n__count_i range -1000 .. 1000 := 0;
    write_output(\"{x__count_q}\\n\");
    x__count_q := a__count_q - b__count_q;
    write_output(\"{x__count_q}\\n\");
    start context_order on compare(a__count_q, b__count_q) {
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
    } end context_order
",
    );
    for m in Rounding::METHODS {
        let r = m.method();
        src.push_str(&format!(
            "    x__count_q := (a__count_q * b__count_q).{r}();
    e__count_q := a__count_q.{r}();
    n__count_i := a__count_q.{r}();
    write_output(\"{{x__count_q}} {{e__count_q}} {{n__count_i}}\\n\");
    start context_{r} if b__count_q != 0 {{
        q__count_q := (a__count_q / b__count_q).{r}();
        write_output(\"{{q__count_q}}\\n\");
        leave context_{r};
    }} else {{
        // nothing to divide by
        leave context_{r};
    }} end context_{r}
"
        ));
    }
    src.push_str("    return;\n}\n");
    let mut want = String::new();
    let round = |m: Rounding, p: i64, d: i64| m.divide(i128::from(p), i128::from(d)) as i64;
    for (k, &a) in xs.iter().enumerate() {
        let b = xs[xs.len() - 1 - k];
        want.push_str(&format!(
            "{}\n{}\n",
            literal(a + b, 100),
            literal(a - b, 100)
        ));
        want.push_str(if a > b {
            "above\n"
        } else if a < b {
            "below\n"
        } else {
            "overlap\n"
        });
        for m in Rounding::METHODS {
            want.push_str(&format!(
                "{} {} {}\n",
                literal(round(m, a * b, 100), 100),
                literal(round(m, a * 8, 100), 8),
                round(m, a, 100)
            ));
            if b != 0 {
                want.push_str(&format!("{}\n", literal(round(m, a * 1000, b), 1000)));
            }
        }
    }
    (src, want)
}

/// The random fixed-point values on the VM and natively, which must agree
/// to the byte.
#[test]
fn random_fixed_point_agrees_on_every_engine() {
    let (src, want) = random_fixed_program();
    assert_eq!(run(&src).unwrap(), want);
}
