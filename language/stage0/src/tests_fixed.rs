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
unit feet equals 381/1_250 * metres;
unit seconds;
unit metres_per_second is metres / seconds;
unit kelvin;
unit celsius is reading of kelvin offset 27_315/100;
unit absolute is reading of kelvin;

record probe {
    level__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.05;
    at__seconds_q range 0.0 .. 100.0__seconds_q delta 0.001;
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
        "constant LIMIT__METRES_Q delta 0.01 := 120.5__metres_q;
constant HALF__METRES_Q delta 0.5 := -0.5__metres_q;
constant EIGHTH__COUNT_Q delta 1/256 := 0.125__count_q;
constant STEP__COUNT_Q delta 0.05 := 1.1__count_q;
constant FIRST__PROBE := probe {
    level__metres_q := -2.35__metres_q,
    at__seconds_q := 1.25__seconds_q,
};",
        "    variable line__text[40__count_i] := \"\";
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
        "constant A__METRES_Q delta 0.01 := 1.25__metres_q;
constant B__METRES_Q delta 0.01 := -3.5__metres_q;",
        "    variable x__metres_q range ? delta 0.01 := A__METRES_Q + B__METRES_Q;
    write_output(\"{x__metres_q}\\n\");
    x__metres_q := (A__METRES_Q - B__METRES_Q) - 1__metres_q;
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
    } end context_order;
",
    ) + "
procedure leave_if_equal(p__metres_q range -9.0__metres_q .. 9.0__metres_q delta 0.01, q__metres_q range -9.0__metres_q .. 9.0__metres_q delta 0.01) {
    return if p__metres_q != q__metres_q;
    write_output(\"equal\\n\");
    return;
} end leave_if_equal;
";
    assert_eq!(
        run(&src).unwrap(),
        "-2.25\n3.75\n-3.75\n3.75\n-3.50\n1.25\nequal\nabove\n"
    );
}

#[test]
fn products_and_quotients_round_once_where_they_are_stored() {
    let src = program(
        "constant A__METRES_Q delta 0.01 := 2.55__metres_q;
constant B__SECONDS_Q delta 0.01 := -1.5__seconds_q;
constant SPEED__METRES_PER_SECOND_Q delta 0.001 := 0.125__metres_per_second_q;
constant THREE__COUNT_I := 3__count_i;",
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
        "constant D__METRES_Q delta 0.01 := 10.07__metres_q;
constant ROOM__CELSIUS_Q delta 0.01 := 21.5__celsius_q;
constant N__METRES_I := 7__metres_i;",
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
        source: "unit volts;\nunit kilovolts equals 1_000 * volts;\n".into(),
    }];
    let consts = "constant X__KILOVOLTS_Q delta 0.001 := -1.234__kilovolts_q;";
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
    let bump = "constant STEP__METRES_Q delta 0.01 := 0.75__metres_q;

function bumped__metres_q(v__metres_q range -2.0__metres_q .. 2.0__metres_q delta 0.01) range -2.0__metres_q .. 2.0__metres_q delta 0.01 {
    return v__metres_q + STEP__METRES_Q;
} end bumped__metres_q;
";
    let src = program(
        bump,
        "    variable x__metres_q range -2.0__metres_q .. 2.0__metres_q delta 0.01 := 0;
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
        "constant A__METRES_Q delta 0.01 := 1.0__metres_q;",
        "    variable b__seconds_q range 0.0 .. 9.0__seconds_q delta 0.01 := 0;
    variable v__metres_per_second_q range ? delta 0.01 := (A__METRES_Q / b__seconds_q).round_toward_zero();
    write_output(\"{v__metres_per_second_q}\\n\");
",
    );
    assert_eq!(run(&zero).unwrap_err(), vec!["L1002"]);
    // The product of the steps (2^50 each) doesn't fit 64 bits, but the
    // rounded result does: a product converted is one operation, exact
    // inside, so only the result must fit (LN-1746).
    let big = program(
        "constant BIG__COUNT_Q delta 1/1_048_576 := 1_000_000_000.0__count_q;",
        "    variable x__count_q range ? delta 1/1_048_576 := 0;
    variable square__count_q range ? delta 0.5 := 0;
    x__count_q := BIG__COUNT_Q;
    square__count_q := (x__count_q * x__count_q).round_toward_zero();
    write_output(\"{square__count_q}\\n\");
",
    );
    assert_eq!(run(&big), Ok("1000000000000000000.0\n".to_string()));
}

#[test]
fn every_rule_has_its_error() {
    let cases: &[(&str, &str, &str)] = &[
        ("", "    variable x__metres_q range 0.0 .. 1.0__metres_q := 0;\n", "L0303"),
        ("", "    variable n__count_i range 0 .. 1__count_i delta 0.01 := 0;\n", "L0303"),
        ("", "    variable x__metres_q range 0.0 .. 1.0__metres_q delta 0.3 := 0;\n", "L0304"),
        ("", "    variable x__metres_q range 0.0 .. 1.0__metres_q delta 1/3 := 0;\n", "L0304"),
        ("constant A__METRES_Q delta 0.01 := 0.125__metres_q;", "", "L0305"),
        ("", "    variable x__metres_q range 0.0 .. 0.125__metres_q delta 0.01 := 0;\n", "L0305"),
        ("constant A__COUNT_I := 1.5__count_q;", "", "L0305"),
        (
            "constant A__METRES_Q delta 0.01 := 1.0__metres_q;\nconstant B__METRES_Q delta 0.001 := 1.0__metres_q;",
            "    variable x__metres_q range ? delta 0.01 := A__METRES_Q + B__METRES_Q;\n",
            "L0306",
        ),
        (
            "constant A__METRES_Q delta 0.01 := 1.0__metres_q;\nconstant B__METRES_I := 1__metres_i;",
            "    variable x__metres_q range ? delta 0.01 := A__METRES_Q + B__METRES_I;\n",
            "L0306",
        ),
        (
            "constant B__METRES_I := 1__metres_i;",
            "    variable x__metres_q range ? delta 0.01 := B__METRES_I;\n",
            "L0308",
        ),
        (
            "constant A__COUNT_Q delta 0.01 := 1.0__count_q;",
            "    variable n__count_i range ? := to_count(A__COUNT_Q);\n",
            "L0308",
        ),
        (
            "constant A__METRES_Q delta 0.01 := 1.0__metres_q;\nconstant T__SECONDS_Q delta 0.01 := 1.0__seconds_q;\nconstant C__METRES_PER_SECOND_Q delta 0.01 := 1.0__metres_per_second_q;",
            "    variable v__metres_per_second_q range ? delta 0.01 := (A__METRES_Q / T__SECONDS_Q).round_toward_zero() + C__METRES_PER_SECOND_Q;\n",
            "L0309",
        ),
        ("", "    variable q__metres_q_queue[4__count_i] range 0 .. 9__metres_q := {};\n", "L0310"),
        (
            "constant A__METRES_Q delta 0.001 := 1.0__metres_q;",
            "    variable x__metres_q range ? delta 0.01 := A__METRES_Q;\n",
            "L0715",
        ),
        (
            "constant A__METRES_Q delta 0.01 := 1.0__metres_q;\nconstant T__SECONDS_Q delta 0.01 := 1.0__seconds_q;",
            "    variable d__metres_q range ? delta 0.01 := (A__METRES_Q * T__SECONDS_Q).round_toward_zero();\n",
            "L0713",
        ),
        (
            "constant A__METRES_Q delta 0.01 := 1.0__metres_q;\nconstant B__METRES_Q delta 0.01 := 1.0__metres_q;",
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
        "constant A__COUNT_Q delta 0.1 := 1.5__count_q;\nconstant B__COUNT_Q delta 0.1 := 2.5__count_q;",
        "    variable x__count_q range ? delta 0.01 := A__COUNT_Q * B__COUNT_Q;\n    write_output(\"{x__count_q}\\n\");\n",
    );
    assert_eq!(run(&exact).unwrap(), "3.75\n");
    let rounds = exact.replace("delta 0.01 :=", "delta 0.1 :=");
    assert_eq!(codes(&rounds), vec!["L0715"]);
}

/// The stored whole number of a value at delta 1/`den`, as the program
/// writes it: its exact decimal.
fn literal(k: i64, den: u64) -> String {
    crate::fixed::show(i128::from(k), den)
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
        .map(|&k| format!("    {}__count_q,\n", literal(k, 100)))
        .collect::<String>();
    let mut src = format!(
        "constant XS__COUNT_Q[{}__count_i] delta 0.01 := {{\n{list}}};\n\n",
        xs.len()
    );
    src.push_str(
        "procedure main(void) {
    start loop_each for a__count_q in XS__COUNT_Q {
        show(a__count_q, XS__COUNT_Q[last - loop_each.restarts()]);
        restart loop_each;
    } end loop_each;
    return;
} end main;

procedure show(a__count_q range -100.0__count_q .. 100.0__count_q delta 0.01, b__count_q range -100.0__count_q .. 100.0__count_q delta 0.01) {
    variable x__count_q range ? delta 0.01 := a__count_q + b__count_q;
    variable q__count_q range -1_000_000.0__count_q .. 1_000_000.0__count_q delta 0.001 := 0;
    variable e__count_q range -1_000.0__count_q .. 1_000.0__count_q delta 1/8 := 0;
    variable n__count_i range -1_000__count_i .. 1_000__count_i := 0;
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
    } end context_order;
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
    }} end context_{r};
"
        ));
    }
    src.push_str("    return;\n} end show;\n");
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

// ----- fixed point and floats (LN-923) ----------------------------------

fn float_units() -> Vec<crate::Recipe> {
    vec![crate::Recipe {
        file: "units.recipe".into(),
        source: "unit volts;
unit kilovolts equals 1_000 * volts;
unit amperes float 32;
"
        .into(),
    }]
}

fn float_codes(src: &str) -> Vec<&'static str> {
    crate::front_end_formats(src, &float_units(), &crate::tests::exact_format())
        .1
        .iter()
        .map(|d| d.code)
        .collect()
}

fn float_diags(src: &str) -> Vec<crate::diag::Diagnostic> {
    crate::front_end_formats(src, &float_units(), &crate::tests::exact_format()).1
}

fn float_run(src: &str) -> Result<String, Vec<&'static str>> {
    crate::tests::run_in_formats(&float_units(), &crate::tests::exact_format(), src)
}

/// A fixed-point literal of `k` steps at delta 1/`den`, as a program
/// writes it (grouped, R105), named in `unit` (LN-1144).
fn grouped_literal(k: i64, den: u64, unit: &str) -> String {
    let shown = crate::fixed::show(i128::from(k), den);
    match shown.strip_prefix('-') {
        Some(rest) => format!("-{}__{unit}_q", crate::lexer::show_int(rest)),
        None => format!("{}__{unit}_q", crate::lexer::show_int(&shown)),
    }
}

/// The deltas the programs below convert at: decimal, binary, mixed, and
/// the finest, 10^-18.
const DELTAS: [(&str, u64); 5] = [
    ("0.01", 100),
    ("1/256", 256),
    ("0.05", 20),
    ("0.000_001", 1_000_000),
    ("0.000_000_000_000_000_001", 1_000_000_000_000_000_000),
];

/// The five methods' names, in R25's order.
const METHODS: [&str; 5] = [
    "round_toward_negative",
    "round_toward_positive",
    "round_toward_zero",
    "round_away_from_zero",
    "round_nearest_even",
];

/// LN-923: `to_fixed(y).round_x()` of a float, passed in so nothing is
/// folded, at five deltas by every method, on the VM and natively (to
/// the byte, `native/agree.rs`), each the stored whole number nearest
/// `y * N` in the method's direction (`floats::to_fixed`, whose own test
/// checks it against `y`'s exact decimal); and `to_float(x)` of each
/// result back, rounded once.
#[test]
fn floats_and_fixed_point_convert_on_every_engine() {
    let floats: [(&str, f64); 12] = [
        ("2.345f", 2.345),
        ("-2.345f", -2.345),
        ("0.005f", 0.005),
        ("-0.015f", -0.015),
        ("0.1f", 0.1),
        ("0.0f", 0.0),
        ("-0.0f", -0.0),
        ("0.003_906_25f", 0.003_906_25),
        ("1.0e-300f", 1.0e-300),
        ("5.0e-324f", 5.0e-324),
        ("9.123_456_789f", 9.123_456_789),
        ("1.5e-18f", 1.5e-18),
    ];
    let mut consts = String::new();
    let mut calls = String::new();
    for (k, (lit, _)) in floats.iter().enumerate() {
        let lit = match lit.strip_suffix('f') {
            Some(n) if n.trim_start_matches('-') != "0.0" => format!("{n}__volts_f"),
            _ => lit.to_string(),
        };
        consts.push_str(&format!("constant Y{k}__VOLTS_F := {lit};\n"));
        calls.push_str(&format!("    show(Y{k}__VOLTS_F);\n"));
    }
    let mut body = String::new();
    let mut decls = String::new();
    for (d, (delta, den)) in DELTAS.iter().enumerate() {
        decls.push_str(&format!(
            "    variable v{d}__volts_q range {} .. {} delta {delta} := 0;\n",
            grouped_literal(i64::MIN, *den, "volts"),
            grouped_literal(i64::MAX, *den, "volts")
        ));
        for m in METHODS {
            body.push_str(&format!(
                "    v{d}__volts_q := to_fixed(y__volts_f).{m}();\n    write_output(\"{{v{d}__volts_q}} {{to_float(v{d}__volts_q):exact}}\\n\");\n"
            ));
        }
    }
    let src = format!(
        "{consts}\nprocedure show(y__volts_f) {{\n{decls}{body}    return;\n}} end show;\n\nprocedure main(void) {{\n{calls}    return;\n}} end main;\n"
    );
    let mut want = String::new();
    for (_, y) in floats {
        for (_, den) in DELTAS {
            for r in Rounding::METHODS {
                let k = crate::floats::to_fixed(y, den as i64, r).unwrap();
                let back = crate::floats::fixed_to_float(i128::from(k), den as i64);
                want.push_str(&format!(
                    "{} {}\n",
                    crate::fixed::show(i128::from(k), den),
                    crate::floats::show(back)
                ));
            }
        }
    }
    assert_eq!(float_codes(&src), Vec::<&str>::new());
    assert_eq!(float_run(&src).unwrap(), want);
}

/// LN-923: `to_float(x)` of fixed-point values whose steps pass 2^53,
/// where a float of the steps over a float of N would round twice, at
/// binary64 and, in a binary32 unit, at binary32 directly.
#[test]
fn fixed_point_to_a_float_rounds_once_on_every_engine() {
    let steps: [i64; 8] = [
        (1 << 53) + 1,
        (1 << 53) + 3,
        i64::MAX,
        i64::MIN,
        -1,
        1,
        1234,
        -987_654_321_987_654_321,
    ];
    let mut src = String::new();
    let mut want = String::new();
    for (d, (delta, den)) in DELTAS.iter().enumerate() {
        src.push_str(&format!(
            "procedure show{d}(x__volts_q range {} .. {} delta {delta}, a__amperes_q range {} .. {} delta {delta}) {{\n    constant F__VOLTS_F := to_float(x__volts_q);\n    constant G__AMPERES_F := to_float(a__amperes_q);\n    write_output(\"{{F__VOLTS_F:exact}} {{G__AMPERES_F:exact}}\\n\");\n    return;\n}} end show{d};\n\n",
            grouped_literal(i64::MIN, *den, "volts"),
            grouped_literal(i64::MAX, *den, "volts"),
            grouped_literal(i64::MIN, *den, "amperes"),
            grouped_literal(i64::MAX, *den, "amperes")
        ));
    }
    let mut consts = String::new();
    let mut calls = String::new();
    for (d, (delta, den)) in DELTAS.iter().enumerate() {
        for (k, s) in steps.iter().enumerate() {
            consts.push_str(&format!(
                "constant X{d}_{k}__VOLTS_Q delta {delta} := {};\nconstant A{d}_{k}__AMPERES_Q delta {delta} := {};\n",
                grouped_literal(*s, *den, "volts"),
                grouped_literal(*s, *den, "amperes")
            ));
            calls.push_str(&format!(
                "    show{d}(X{d}_{k}__VOLTS_Q, A{d}_{k}__AMPERES_Q);\n"
            ));
            want.push_str(&format!(
                "{} {}\n",
                crate::floats::show(crate::floats::fixed_to_float(i128::from(*s), *den as i64)),
                crate::floats::show(f64::from(crate::floats::fixed_to_float32(
                    i128::from(*s),
                    *den as i64
                )))
            ));
        }
    }
    let src = format!("{consts}\n{src}procedure main(void) {{\n{calls}    return;\n}} end main;\n");
    assert_eq!(float_codes(&src), Vec::<&str>::new());
    assert_eq!(float_run(&src).unwrap(), want);
}

/// LN-923: a float made fixed point past a whole number stops with
/// L1009 on every engine, as a float rounded to a whole number does; one
/// past the destination's range is its range check (L1020).
#[test]
fn a_float_too_large_for_fixed_point_stops() {
    let program = |y: &str, delta: &str, range: &str| {
        format!(
            "constant INPUT__VOLTS_F := {}__volts_f;\n\nprocedure store_it(y__volts_f) {{\n    variable v__volts_q range {range} delta {delta} := 0;\n    v__volts_q := to_fixed(y__volts_f).round_toward_zero();\n    write_output(\"{{v__volts_q}}\\n\");\n    return;\n}} end store_it;\n\nprocedure main(void) {{\n    store_it(INPUT__VOLTS_F);\n    return;\n}} end main;\n",
            y.trim_end_matches('f')
        )
    };
    let full = |den: u64| {
        format!(
            "{} .. {}",
            grouped_literal(i64::MIN, den, "volts"),
            grouped_literal(i64::MAX, den, "volts")
        )
    };
    for y in [
        "1.0e+17f",
        "-1.0e+300f",
        "92_233_720_368_547_758.0f",
        "-92_233_720_368_547_758.08f",
    ] {
        assert_eq!(
            float_run(&program(y, "0.01", &full(100))),
            Err(vec!["L1009"]),
            "{y}"
        );
    }
    // -2^55 at delta 1/256 is -2^63 steps, the least whole number; 2^55
    // is one step past the greatest.
    assert_eq!(
        float_run(&program("-36_028_797_018_963_968.0f", "1/256", &full(256))).unwrap(),
        "-36028797018963968.000000000000000000000000000000000000000000000000000000000\n".replace(
            "-36028797018963968.000000000000000000000000000000000000000000000000000000000",
            &crate::fixed::show(i64::MIN.into(), 256)
        )
    );
    assert_eq!(
        float_run(&program("36_028_797_018_963_968.0f", "1/256", &full(256))),
        Err(vec!["L1009"])
    );
    assert_eq!(
        float_run(&program("51.0f", "0.01", "-50.0__volts_q .. 50.0__volts_q")).unwrap_err(),
        vec!["L1020"]
    );
}

/// LN-923's rules: the rounding is named (L0715), the call is the whole
/// value stored in a fixed-point name (L0261), the unit is the same on
/// both sides (L0262), and a literal is written as fixed point.
#[test]
fn converting_between_fixed_point_and_floats_is_deliberate() {
    let program = |body: &str| {
        format!(
            "constant Y__VOLTS_F := 2.5__volts_f;\nconstant HIGH__KILOVOLTS_F := 2.5__kilovolts_f;\nconstant START__VOLTS_Q delta 0.01 := 1.25__volts_q;\n\n{}",
            main_with(body)
        )
    };
    let fixed = "    variable v__volts_q range -50.0__volts_q .. 50.0__volts_q delta 0.01 := 0;\n";
    // No rounding named: the help says what each method gives.
    let d = float_diags(&program(&format!(
        "{fixed}    v__volts_q := to_fixed(Y__VOLTS_F);\n    write_output(\"{{v__volts_q}}\\n\");\n"
    )));
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0715"]);
    assert!(
        d[0].message
            .contains("rounds a float at `v__volts_q`'s delta, 0.01; say how"),
        "{}",
        d[0].message
    );
    assert!(
        d[0].help
            .as_deref()
            .unwrap_or_default()
            .contains("12.345 is 12.34 toward zero"),
        "{:?}",
        d[0].help
    );
    // Not the whole value stored.
    assert_eq!(
        float_codes(&program(&format!(
            "{fixed}    v__volts_q := to_fixed(Y__VOLTS_F).round_toward_zero() + START__VOLTS_Q;\n    write_output(\"{{v__volts_q}}\\n\");\n"
        ))),
        vec!["L0261"]
    );
    // Stored in a whole number.
    assert_eq!(
        float_codes(&program(
            "    variable n__volts_i range -50__volts_i .. 50__volts_i := 0;\n    n__volts_i := to_fixed(Y__VOLTS_F).round_toward_zero();\n    write_output(\"{n__volts_i}\\n\");\n"
        )),
        vec!["L0261"]
    );
    // Another unit in the same step, either way.
    assert_eq!(
        float_codes(&program(&format!(
            "{fixed}    v__volts_q := to_fixed(HIGH__KILOVOLTS_F).round_toward_zero();\n    write_output(\"{{v__volts_q}}\\n\");\n"
        ))),
        vec!["L0262"]
    );
    assert_eq!(
        float_codes(&program(
            "    variable k__kilovolts_f := 0.0f;\n    k__kilovolts_f := to_float(START__VOLTS_Q);\n    write_output(\"{k__kilovolts_f:exact}\\n\");\n"
        )),
        vec!["L0262"]
    );
    // A literal is written as the fixed-point value it is.
    assert!(float_codes(&program(&format!(
        "{fixed}    v__volts_q := to_fixed(2.5f).round_toward_zero();\n    write_output(\"{{v__volts_q}}\\n\");\n"
    )))
    .contains(&"L0308"));
    // In range, both directions run and agree on every engine.
    assert_eq!(
        float_run(&program(&format!(
            "{fixed}    variable model__volts_f := to_float(START__VOLTS_Q);\n    v__volts_q := to_fixed(Y__VOLTS_F).round_nearest_even();\n    write_output(\"{{v__volts_q}} {{model__volts_f:exact}}\\n\");\n"
        )))
        .unwrap(),
        "2.50 1.25\n"
    );
}

/// LN-1346: `lane units` lists each conversion between fixed point and
/// floats, `to_float` with whether it can round, and `to_fixed` with its
/// method and the destination's delta.
#[test]
fn lane_units_lists_conversions_between_fixed_point_and_floats() {
    let src = "procedure show(y__volts_f, a__amperes_f) {
    variable v__volts_q range -10.0__volts_q .. 10.0__volts_q delta 0.01 := 0;
    variable b__amperes_q range -10.0__amperes_q .. 10.0__amperes_q delta 1/256 := 0;
    variable back__volts_f := 0.0f;
    variable single__amperes_f := 0.0f;
    v__volts_q := to_fixed(y__volts_f).round_toward_zero();
    b__amperes_q := to_fixed(a__amperes_f).round_nearest_even();
    back__volts_f := to_float(v__volts_q);
    single__amperes_f := to_float(b__amperes_q);
    write_output(\"{back__volts_f:exact} {single__amperes_f:exact}\\n\");
    return;
} end show;

procedure main(void) {
    show(1.5__volts_f, 2.5__amperes_f);
    return;
} end main;
";
    assert_eq!(float_codes(src), Vec::<&str>::new());
    let (program, _) = crate::front_end_formats(src, &float_units(), &crate::tests::exact_format());
    let listed = crate::units::listing(&program, "main.lane");
    for want in [
        "Conversions between fixed point and floats (LN-923)",
        "main.lane:6:19  to_fixed(y__volts_f).round_toward_zero()  volts, a float -> fixed point at delta 0.01 into `v__volts_q`: rounds toward zero, once",
        "to_fixed(a__amperes_f).round_nearest_even()  amperes, a float -> fixed point at delta 1/256 into `b__amperes_q`: rounds to nearest, ties to even, once",
        "to_float(v__volts_q)  volts, fixed point at delta 0.01 -> a binary64 float: rounded once to the nearest binary64, ties to even (a decimal delta)",
        "to_float(b__amperes_q)  amperes, fixed point at delta 1/256 -> a binary32 float: exact while its steps fit 24 bits, else rounded to the nearest binary32, ties to even",
    ] {
        assert!(listed.contains(want), "{want}\n{listed}");
    }
    // A program with none says so.
    let none = crate::front_end_formats(
        &crate::tests::main_with("    return;\n"),
        &float_units(),
        &crate::tests::exact_format(),
    )
    .0;
    assert!(crate::units::listing(&none, "main.lane")
        .contains("No conversions between fixed point and floats.\n"));
}

/// LN-1400: a named fixed-point number in a product or a quotient keeps
/// its unit, with the delta its digits give (`2.5__metres_per_second_q`
/// is at delta 0.1), as a constant of its value would, on the VM and
/// natively; it was L0313 (a `count` there).
#[test]
fn a_named_fixed_point_number_in_a_product_keeps_its_unit() {
    let src = program(
        "constant T__SECONDS_Q delta 0.001 := 2.345__seconds_q;",
        "    variable d__metres_q range -100.0__metres_q .. 100.0__metres_q delta 0.01 := 0;
    variable back__metres_q range -100.0__metres_q .. 100.0__metres_q delta 0.01 := 0;
    variable v__metres_per_second_q range -100.0__metres_per_second_q .. 100.0__metres_per_second_q delta 0.01 := 0;
    d__metres_q := (2.5__metres_per_second_q * T__SECONDS_Q).round_nearest_even();
    back__metres_q := (-1.5__metres_per_second_q * T__SECONDS_Q).round_toward_zero();
    v__metres_per_second_q := (d__metres_q / 0.5__seconds_q).round_toward_zero();
    write_output(\"{d__metres_q} {back__metres_q} {v__metres_per_second_q}\\n\");
",
    );
    assert_eq!(codes(&src), Vec::<&str>::new(), "{src}");
    // 2.5 × 2.345 = 5.8625, to the nearest 0.01 (ties to even) 5.86;
    // -1.5 × 2.345 = -3.5175, toward zero -3.51; 5.86 / 0.5 = 11.72.
    assert_eq!(run(&src).unwrap(), "5.86 -3.51 11.72\n");
    // Its unit is checked as a constant's would be: metres per second
    // times seconds is metres, not seconds.
    let wrong = program(
        "constant T__SECONDS_Q delta 0.001 := 2.345__seconds_q;",
        "    variable t__seconds_q range -100.0__seconds_q .. 100.0__seconds_q delta 0.01 := 0;
    t__seconds_q := (2.5__metres_per_second_q * T__SECONDS_Q).round_nearest_even();
",
    );
    assert!(!codes(&wrong).is_empty(), "{wrong}");
}
