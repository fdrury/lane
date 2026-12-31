//! Tests of 128-bit whole numbers (LN-1403): a whole number whose range
//! goes beyond 64 bits is held in 128 on every engine. Every program runs
//! on the VM and natively here (`tests::run_in`, which must agree, the
//! IR read back from its text too), and the expected numbers are worked
//! out independently of both: by Rust's own `i128` and by hand.

use crate::tests::run_in;
use crate::Recipe;

fn diags(src: &str) -> Vec<crate::diag::Diagnostic> {
    crate::front_end_with(src, &[]).1
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", ".".into())
}

/// The largest and smallest 128-bit numbers, as constants a program
/// declares.
const LIMITS: &str =
    "constant MAX__COUNT_I := 170_141_183_460_469_231_731_687_303_715_884_105_727__count_i;
constant MIN__COUNT_I := -170_141_183_460_469_231_731_687_303_715_884_105_728__count_i;
";

/// `n` written as a named number, grouped by R105.
fn named(n: i128) -> String {
    let digits = crate::lexer::grouped(&n.unsigned_abs().to_string(), 3);
    if n < 0 {
        format!("-{digits}__count_i")
    } else {
        format!("{digits}__count_i")
    }
}

/// `a / b` by each rounding, then `rem` and `mod`, as `i128` gives them
/// (Rust's `/` truncates and `%` takes the dividend's sign; the others
/// are worked out from them).
fn expected(a: i128, b: i128) -> [i128; 7] {
    let (q, r) = (a / b, a % b);
    let negative = (r < 0) != (b < 0);
    let step = if negative { -1 } else { 1 };
    let floor = if r != 0 && negative { q - 1 } else { q };
    let ceil = if r != 0 && !negative { q + 1 } else { q };
    let away = if r != 0 { q + step } else { q };
    let nearest = if r == 0 {
        q
    } else {
        let (r2, d2) = (r.unsigned_abs(), b.unsigned_abs() - r.unsigned_abs());
        if r2 > d2 || (r2 == d2 && q % 2 != 0) {
            q + step
        } else {
            q
        }
    };
    let m = if r != 0 && ((r < 0) != (b < 0)) {
        r + b
    } else {
        r
    };
    [floor, ceil, q, away, nearest, r, m]
}

#[test]
fn every_division_and_rounding_in_128_bits() {
    let max = i128::MAX;
    let min = i128::MIN;
    let pairs: [(i128, i128); 14] = [
        (max, 2),
        (max, -2),
        (min, 3),
        (min, -2),
        (min + 1, -1),
        (max, max),
        (min, max),
        (100_000_000_000_000_000_000_000, 7),
        (-100_000_000_000_000_000_000_005, 10),
        (100_000_000_000_000_000_000_005, -10),
        (-7, 2),
        (7, 1 << 80),
        (-(1 << 100) - 3, 1 << 99),
        (1 << 120, -(1 << 64) - 1),
    ];
    let mut dividends = String::new();
    let mut divisors = String::new();
    let mut out = String::new();
    for (a, b) in pairs {
        dividends.push_str(&format!("    {},\n", named(a)));
        divisors.push_str(&format!("    {},\n", named(b)));
        let e = expected(a, b);
        out.push_str(&format!(
            "{} {} {} {} {} {} {}\n",
            e[0], e[1], e[2], e[3], e[4], e[5], e[6]
        ));
    }
    let src = format!(
        "{LIMITS}constant DIVIDENDS__COUNT_I := {{\n{dividends}}};
constant DIVISORS__COUNT_I := {{\n{divisors}}};

procedure show(a__count_i range MIN__COUNT_I .. MAX__COUNT_I, b__count_i range MIN__COUNT_I .. MAX__COUNT_I) {{
    constant FLOOR__COUNT_I := (a__count_i / b__count_i).round_toward_negative();
    constant CEILING__COUNT_I := (a__count_i / b__count_i).round_toward_positive();
    constant TRUNCATED__COUNT_I := (a__count_i / b__count_i).round_toward_zero();
    constant AWAY__COUNT_I := (a__count_i / b__count_i).round_away_from_zero();
    constant NEAREST__COUNT_I := (a__count_i / b__count_i).round_nearest_even();
    constant REMAINDER__COUNT_I := a__count_i rem b__count_i;
    constant MODULO__COUNT_I := a__count_i mod b__count_i;
    write_output(\"{{FLOOR__COUNT_I}} {{CEILING__COUNT_I}} {{TRUNCATED__COUNT_I}} {{AWAY__COUNT_I}} {{NEAREST__COUNT_I}} {{REMAINDER__COUNT_I}} {{MODULO__COUNT_I}}\\n\");
    return;
}} end show;

procedure main(void) {{
    start loop_each for dividend__count_i in DIVIDENDS__COUNT_I {{
        show(dividend__count_i, DIVISORS__COUNT_I[first + loop_each.restarts()]);
        restart loop_each;
    }} end loop_each;
    return;
}} end main;
"
    );
    assert!(diags(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(run(&src), Ok(out));
}

/// A program whose `main` stops with this code, on both engines.
fn stops(body: &str) -> Vec<&'static str> {
    let src = format!(
        "{LIMITS}procedure work(a__count_i range MIN__COUNT_I .. MAX__COUNT_I, b__count_i range MIN__COUNT_I .. MAX__COUNT_I) {{
{body}
    return;
}} end work;

procedure main(void) {{
    work(MAX__COUNT_I, -1__count_i);
    work(MIN__COUNT_I, 0);
    return;
}} end main;
"
    );
    run(&src).expect_err("it stops")
}

#[test]
fn every_operator_stops_where_128_bits_overflow() {
    let line = |e: &str| {
        format!("    constant R__COUNT_I := {e};\n    write_output(\"{{R__COUNT_I}}\\n\");")
    };
    // MAX + 1, MAX - (-1)... each first call overflows; `work(MIN, 0)`
    // divides by zero.
    assert_eq!(stops(&line("a__count_i + 1__count_i")), ["L1009"]);
    assert_eq!(stops(&line("a__count_i - b__count_i")), ["L1009"]);
    assert_eq!(stops(&line("a__count_i * 2__count_i")), ["L1009"]);
    assert_eq!(
        stops(&line("-(a__count_i + b__count_i) - 2__count_i")),
        ["L1009"]
    );
    let second = |e: &str| {
        format!("    start context_a if b__count_i == 0 {{\n        constant R__COUNT_I := {e};\n        write_output(\"{{R__COUNT_I}}\\n\");\n        leave context_a;\n    }} end context_a;")
    };
    assert_eq!(stops(&second("-a__count_i")), ["L1009"]);
    assert_eq!(stops(&second("absolute_value(a__count_i)")), ["L1009"]);
    assert_eq!(
        stops(&second("(a__count_i / -1__count_i).round_toward_zero()")),
        ["L1009"]
    );
    assert_eq!(
        stops(&line(
            "(1__count_i / (b__count_i + 1__count_i)).round_toward_zero()"
        )),
        ["L1002"]
    );
    assert_eq!(
        stops(&line("a__count_i rem (b__count_i + 1__count_i)")),
        ["L1002"]
    );
    // `MIN rem -1` is 0.
    let src = format!(
        "{LIMITS}procedure main(void) {{
    variable m__count_i range MIN__COUNT_I .. MAX__COUNT_I := MIN__COUNT_I;
    variable d__count_i range -1__count_i .. 1__count_i := -1__count_i;
    constant R__COUNT_I := m__count_i rem d__count_i;
    constant S__COUNT_I := m__count_i mod d__count_i;
    write_output(\"{{R__COUNT_I}} {{S__COUNT_I}}\\n\");
    return;
}} end main;
"
    );
    assert_eq!(run(&src), Ok("0 0\n".to_string()));
}

#[test]
fn sums_products_and_comparisons_meet_64_bit_numbers() {
    let src = format!(
        "{LIMITS}function factorial__count_i(n__count_i range 0 .. 33__count_i) range 1__count_i .. MAX__COUNT_I {{
    variable product__count_i range 1__count_i .. MAX__COUNT_I := 1__count_i;
    variable k__count_i range 1__count_i .. 34__count_i := 1__count_i;
    start loop_k if k__count_i <= n__count_i {{
        product__count_i := product__count_i * k__count_i;
        k__count_i := k__count_i + 1__count_i;
        restart loop_k;
    }} end loop_k;
    return product__count_i;
}} end factorial__count_i;

function power_mod__count_i(base__count_i range 0 .. 999_999_999_999_999_999__count_i,
        exponent__count_i range 0 .. 1_000_000__count_i,
        modulus__count_i range 1__count_i .. 1_000_000_000_000_000_000__count_i)
        range 0 .. 999_999_999_999_999_999__count_i {{
    variable result__count_i range 0 .. 999_999_999_999_999_999__count_i := 1__count_i rem modulus__count_i;
    variable square__count_i range 0 .. 999_999_999_999_999_999__count_i := base__count_i rem modulus__count_i;
    variable left__count_i range 0 .. 1_000_000__count_i := exponent__count_i;
    variable wide__count_i range 0 .. MAX__COUNT_I := 0;
    start loop_bits if left__count_i > 0 {{
        -- decreases left__count_i;
        start context_odd if (left__count_i rem 2__count_i) == 1__count_i {{
            wide__count_i := result__count_i;
            result__count_i := (wide__count_i * square__count_i) rem modulus__count_i;
            leave context_odd;
        }} end context_odd;
        wide__count_i := square__count_i;
        square__count_i := (wide__count_i * square__count_i) rem modulus__count_i;
        left__count_i := (left__count_i / 2__count_i).round_toward_zero();
        restart loop_bits;
    }} end loop_bits;
    return result__count_i;
}} end power_mod__count_i;

procedure main(void) {{
    variable f__count_i range 1__count_i .. MAX__COUNT_I := factorial__count_i(30__count_i);
    variable small__count_i range 0 .. 1_000__count_i := 7__count_i;
    variable p__count_i range ? := power_mod__count_i(123_456_789__count_i, 1_000_000__count_i, 999_999_999_999_999_989__count_i);
    variable g__count_i range ? := 0;
    g__count_i := f__count_i - small__count_i;
    start context_c if (f__count_i > small__count_i) and (small__count_i < (MAX__COUNT_I - f__count_i)) and (g__count_i != f__count_i) {{
        write_output(\"{{f__count_i}} {{g__count_i}} {{p__count_i}}\\n\");
        leave context_c;
    }} end context_c;
    write_output(\"{{MAX__COUNT_I}} {{MIN__COUNT_I}}\\n\");
    return;
}} end main;
"
    );
    assert!(diags(&src).is_empty(), "{:#?}", diags(&src));
    // 30! and 123_456_789^1_000_000 mod 999_999_999_999_999_989 (a
    // prime), as Python's `math.factorial` and `pow` give them.
    let f: i128 = (1..=30).product();
    let mut p: u128 = 1;
    let (mut b, mut e, m) = (123_456_789u128, 1_000_000u32, 999_999_999_999_999_989u128);
    while e > 0 {
        if e & 1 == 1 {
            p = p * b % m;
        }
        b = b * b % m;
        e >>= 1;
    }
    assert_eq!(
        run(&src),
        Ok(format!(
            "{f} {} {p}\n170141183460469231731687303715884105727 -170141183460469231731687303715884105728\n",
            f - 7
        ))
    );
    assert_eq!(f.to_string(), "265252859812191058636308480000000");
}

#[test]
fn arrays_records_collections_and_nullable_ones_hold_128_bits() {
    let recipe = vec![Recipe {
        file: "wide.recipe".into(),
        source: "record account {
    cents__count_i range 0 .. 170_141_183_460_469_231_731_687_303_715_884_105_727__count_i;
    id__count_i range 0 .. 99__count_i;
}
"
        .into(),
    }];
    let src = format!(
        "{LIMITS}constant BIG__COUNT_I := 100_000_000_000_000_000_000__count_i;

function twice__count_i(x__count_i range 0 .. BIG__COUNT_I) range 0 .. MAX__COUNT_I {{
    return x__count_i + x__count_i;
}} end twice__count_i;

function richer__account(a__account, b__account) {{
    return a__account if a__account.cents__count_i >= b__account.cents__count_i;
    return b__account;
}} end richer__account;

procedure main(void) {{
    variable xs__count_i[3__count_i] range MIN__COUNT_I .. MAX__COUNT_I := {{ all := 0 }};
    variable ys__count_i[2__count_i] range 0 .. MAX__COUNT_I := {{
        2__count_i,
        MAX__COUNT_I,
    }};
    variable s__count_i_set[8__count_i] range MIN__COUNT_I .. MAX__COUNT_I := {{}};
    variable m__count_i_to_count_i_map[4__count_i] range MIN__COUNT_I .. MAX__COUNT_I := {{}};
    variable acc__account := account {{
        cents__count_i := BIG__COUNT_I,
        id__count_i := 7__count_i,
    }};
    variable other__account := account {{
        cents__count_i := 5__count_i,
        id__count_i := 8__count_i,
    }};
    variable top__account := richer__account(acc__account, other__account);
    xs__count_i[first + 1__count_i] := twice__count_i(BIG__COUNT_I);
    xs__count_i[first] := -5__count_i;
    xs__count_i[last] := MIN__COUNT_I;
    s__count_i_set := s__count_i_set.add(BIG__COUNT_I);
    s__count_i_set := s__count_i_set.add(-BIG__COUNT_I);
    s__count_i_set := s__count_i_set.add(3__count_i);
    s__count_i_set := s__count_i_set.add(MAX__COUNT_I);
    s__count_i_set := s__count_i_set.add(MIN__COUNT_I);
    s__count_i_set := s__count_i_set.add(-1__count_i);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(BIG__COUNT_I, MIN__COUNT_I);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(-1__count_i, 4__count_i);
    acc__account.cents__count_i := acc__account.cents__count_i * 2__count_i;
    write_output(\"{{xs__count_i[first]}} {{xs__count_i[first + 1__count_i]}} {{xs__count_i[last]}} {{ys__count_i[last]}}\\n\");
    start loop_each for v__count_i in s__count_i_set {{
        write_output(\"{{v__count_i}}\\n\");
        restart loop_each;
    }} end loop_each;
    start loop_keys for k__count_i in m__count_i_to_count_i_map {{
        constant V__COUNT_I_N := m__count_i_to_count_i_map[k__count_i];
        restart loop_keys if V__COUNT_I_N is null;
        write_output(\"{{k__count_i}} {{V__COUNT_I_N}}\\n\");
        restart loop_keys;
    }} end loop_keys;
    write_output(\"{{top__account.id__count_i}} {{acc__account.cents__count_i}}\\n\");
    start context_same if acc__account != other__account {{
        write_output(\"different\\n\");
        leave context_same;
    }} end context_same;
    return;
}} end main;
"
    );
    let d = crate::front_end_with(&src, &recipe).1;
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&recipe, &src, "main", ".".into()),
        Ok("-5 200000000000000000000 -170141183460469231731687303715884105728 170141183460469231731687303715884105727\n\
-170141183460469231731687303715884105728\n-100000000000000000000\n-1\n3\n100000000000000000000\n170141183460469231731687303715884105727\n\
-1 4\n100000000000000000000 -170141183460469231731687303715884105728\n\
7 200000000000000000000\ndifferent\n"
            .to_string())
    );
}

#[test]
fn a_128_bit_number_narrows_only_where_a_64_bit_range_is_checked() {
    let src = format!(
        "{LIMITS}procedure take(n__count_i range 0 .. 1_000__count_i) {{
    write_output(\"{{n__count_i}}\\n\");
    return;
}} end take;

procedure main(void) {{
    variable w__count_i range 0 .. MAX__COUNT_I := 999__count_i;
    variable n__count_i range 0 .. 1_000__count_i := w__count_i;
    take(w__count_i + 1__count_i);
    w__count_i := w__count_i * 1_000_000_000_000_000_000_000__count_i;
    write_output(\"{{n__count_i}}\\n\");
    n__count_i := w__count_i;
    return;
}} end main;
"
    );
    // The last store is checked and stops (L1020) on both engines, with
    // the 128-bit value in the message.
    let (out, r) = crate::tests::run_shown(&[], &src, "main", ".".into());
    assert_eq!(out, "1000\n999\n");
    let d = r.expect_err("it stops");
    assert_eq!(d[0].code, "L1020");
    assert!(
        d[0].message
            .starts_with("999000000000000000000000 is outside the range 0 to 1000"),
        "{}",
        d[0].message
    );
}

#[test]
fn parse_integer_stored_into_128_bits_parses_128_bits() {
    let cases = [
        (
            "170141183460469231731687303715884105727",
            "170141183460469231731687303715884105727",
        ),
        ("170141183460469231731687303715884105728", "null"),
        (
            "-170141183460469231731687303715884105728",
            "-170141183460469231731687303715884105728",
        ),
        ("-170141183460469231731687303715884105729", "null"),
        ("+12 apples", "12"),
        ("9223372036854775808", "9223372036854775808"),
        ("- 5", "null"),
        ("x1", "null"),
    ];
    let mut decls = String::new();
    let mut body = String::new();
    let mut out = String::new();
    let letter = |k: usize| (b'a' + k as u8) as char;
    for (k, (text, want)) in cases.iter().enumerate() {
        let l = letter(k);
        decls.push_str(&format!(
            "    variable n{l}__count_i_n range MIN__COUNT_I .. MAX__COUNT_I := \"{text}\".parse_integer();\n"
        ));
        out.push_str(want);
        out.push('\n');
    }
    for k in 0..cases.len() {
        let l = letter(k);
        body.push_str(&format!(
            "    start context_{l} on n{l}__count_i_n {{\n        null {{\n            write_output(\"null\\n\");\n            leave context_{l};\n        }}\n        not null {{\n            write_output(\"{{n{l}__count_i_n}}\\n\");\n            leave context_{l};\n        }}\n    }} end context_{l};\n"
        ));
    }
    // A 64-bit destination parses 64 bits, as before.
    decls.push_str(
        "    variable small__count_i_n range ? := \"9223372036854775808\".parse_integer();\n",
    );
    let src = format!(
        "{LIMITS}procedure main(void) {{\n{decls}{body}    start context_s if small__count_i_n is null {{\n        write_output(\"null\\n\");\n        leave context_s;\n    }} end context_s;\n    return;\n}} end main;\n"
    );
    out.push_str("null\n");
    assert_eq!(run(&src), Ok(out));
}

#[test]
fn minimum_maximum_absolute_value_and_conversions() {
    let recipe = vec![Recipe {
        file: "units.recipe".into(),
        source: "unit metres;\nunit kilometres equals 1_000 * metres;\n".into(),
    }];
    let src = "constant FAR__KILOMETRES_I := 100_000_000_000_000_000_000_000__kilometres_i;

procedure main(void) {
    variable d__metres_i range 0 .. 170_141_183_460_469_231_731_687_303_715_884_105_727__metres_i := FAR__KILOMETRES_I;
    variable k__kilometres_i range ? := 0;
    variable a__count_i range ? := absolute_value(-100_000_000_000_000_000_000__count_i);
    variable lo__count_i range ? := minimum(a__count_i, 5__count_i);
    variable hi__count_i range ? := maximum(a__count_i, 5__count_i);
    k__kilometres_i := (d__metres_i + 1_500__metres_i).round_nearest_even();
    write_output(\"{d__metres_i} {k__kilometres_i} {a__count_i} {lo__count_i} {hi__count_i}\\n\");
    return;
} end main;
";
    let d = crate::front_end_with(src, &recipe).1;
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&recipe, src, "main", ".".into()),
        Ok("100000000000000000000000000 100000000000000000000002 100000000000000000000 5 100000000000000000000\n".to_string())
    );
}

#[test]
fn a_range_question_mark_local_takes_128_bits_from_what_is_stored() {
    let src = format!(
        "{LIMITS}procedure main(void) {{
    variable total__count_i range ? := 0;
    variable n__count_i range 0 .. 10__count_i := 3__count_i;
    total__count_i := n__count_i * 100_000_000_000_000_000_000__count_i;
    write_output(\"{{total__count_i}}\\n\");
    return;
}} end main;
"
    );
    assert!(diags(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(run(&src), Ok("300000000000000000000\n".to_string()));
}

#[test]
fn a_64_bit_operation_stored_into_128_bits_is_done_in_128_bits() {
    // LN-1572: arithmetic stored straight into a 128-bit name (a
    // declaration, an assignment, a `return` from a 128-bit function, an
    // argument for a 128-bit parameter, method style too) is done in 128
    // bits, all of it, so the product of two 64-bit maxima can't overflow
    // at 64 bits; a 64-bit value stays exact wherever it widens.
    let src = "constant MAX__COUNT_I := 9_223_372_036_854_775_807__count_i;
constant LIMIT__COUNT_I := 170_141_183_460_469_231_731_687_303_715_884_105_727__count_i;

function same__count_i(x__count_i range 0 .. LIMIT__COUNT_I) range 0 .. LIMIT__COUNT_I {
    return x__count_i;
} end same__count_i;

function square__count_i(a__count_i range 0 .. MAX__COUNT_I) range 0 .. LIMIT__COUNT_I {
    return a__count_i * a__count_i;
} end square__count_i;

procedure main(void) {
    variable a__count_i range 0 .. MAX__COUNT_I := MAX__COUNT_I;
    variable b__count_i range 0 .. MAX__COUNT_I := MAX__COUNT_I;
    variable big__count_i range 0 .. LIMIT__COUNT_I := a__count_i * b__count_i;
    write_output(\"{big__count_i}\\n\");
    big__count_i := (a__count_i * b__count_i) + a__count_i;
    write_output(\"{big__count_i}\\n\");
    write_output(\"{square__count_i(b__count_i)}\\n\");
    write_output(\"{same__count_i(a__count_i * 4__count_i)}\\n\");
    write_output(\"{a__count_i.same__count_i()}\\n\");
    return;
} end main;
";
    assert!(diags(src).is_empty(), "{:#?}", diags(src));
    let m = i128::from(i64::MAX);
    assert_eq!(
        run(src),
        Ok(format!(
            "{}\n{}\n{}\n{}\n{m}\n",
            m * m,
            m * m + m,
            m * m,
            m * 4
        ))
    );
    // Stored into 64 bits, the same product still overflows at 64 bits,
    // and one beyond 128 bits at 128 (L1009), on both engines.
    let narrow = src.replace(
        "variable big__count_i range 0 .. LIMIT__COUNT_I := a__count_i * b__count_i;",
        "variable big__count_i range 0 .. LIMIT__COUNT_I := 0;
    variable small__count_i range 0 .. MAX__COUNT_I := a__count_i * b__count_i;",
    );
    assert_eq!(run(&narrow), Err(vec!["L1009"]));
    let beyond = src.replace(
        "big__count_i := (a__count_i * b__count_i) + a__count_i;",
        "big__count_i := (a__count_i * b__count_i) * a__count_i;",
    );
    assert_eq!(run(&beyond), Err(vec!["L1009"]));
}

#[test]
fn a_range_question_mark_local_whose_range_passes_64_bits_holds_128() {
    // LN-1753: the calculated range of `p__count_i` passes 64 bits, so it
    // holds 128 and the product stored into it is done in 128 bits
    // (LN-1572), as is a running total of products in a bounded loop and
    // a local computed from either (LN-1570); on both engines.
    let src = "constant MAX__COUNT_I := 9_223_372_036_854_775_807__count_i;

procedure main(void) {
    variable a__count_i range 0 .. MAX__COUNT_I := MAX__COUNT_I;
    variable b__count_i range 0 .. MAX__COUNT_I := MAX__COUNT_I - 2__count_i;
    variable xs__count_i[2__count_i] range 0 .. MAX__COUNT_I := { all := MAX__COUNT_I };
    variable p__count_i range ? := a__count_i * b__count_i;
    variable q__count_i range ? := p__count_i + 1__count_i;
    variable total__count_i range ? := 0;
    variable i__count_i range 0 .. 2__count_i := 0;
    start loop_sum if i__count_i < 2__count_i {
        total__count_i := total__count_i + (xs__count_i[first + i__count_i] * xs__count_i[first + i__count_i]);
        i__count_i := i__count_i + 1__count_i;
        restart loop_sum;
    } end loop_sum;
    write_output(\"{p__count_i} {q__count_i} {total__count_i}\\n\");
    return;
} end main;
";
    assert!(diags(src).is_empty(), "{:#?}", diags(src));
    let m = i128::from(i64::MAX);
    assert_eq!(
        run(src),
        Ok(format!(
            "{} {} {}\n",
            m * (m - 2),
            m * (m - 2) + 1,
            2 * m * m
        ))
    );
    // A range calculated beyond 128 bits is held in 256 (LN-1940), and
    // so is `q__count_i`, computed from it.
    let cube = src.replace(
        "variable p__count_i range ? := a__count_i * b__count_i;",
        "variable p__count_i range ? := (a__count_i * b__count_i) * a__count_i;",
    );
    assert!(diags(&cube).is_empty(), "{:#?}", diags(&cube));
    assert_eq!(
        run(&cube),
        Ok("784637716923335095054120719249785222748139775526277480445 784637716923335095054120719249785222748139775526277480446 170141183460469231694793815568465002498\n".to_string())
    );
    // One beyond 256 bits is still L0723, and says so, as for
    // `q__count_i`, computed from it.
    let beyond = src.replace(
        "variable p__count_i range ? := a__count_i * b__count_i;",
        "variable p__count_i range ? := ((a__count_i * b__count_i) * a__count_i) * (a__count_i * b__count_i);",
    );
    let d = diags(&beyond);
    assert_eq!(codes(&beyond), vec!["L0723", "L0723"], "{d:#?}");
    assert!(d[1]
        .message
        .starts_with("the calculated range of `q__count_i`, 1 to "));
    assert!(
        d[0].message
            .starts_with("the calculated range of `p__count_i`, 0 to ")
            && d[0].message.contains("is wider than 256 bits"),
        "{}",
        d[0].message
    );
    // Stored into a declared 64-bit range, it is checked there (L1020),
    // as any 128-bit value is; where only 64 bits will do, it is L0866.
    let narrowed = src.replace(
        "    write_output(",
        "    i__count_i := q__count_i;\n    write_output(",
    );
    assert_eq!(run(&narrowed), Err(vec!["L1020"]));
    let index = src.replace(
        "    write_output(",
        "    xs__count_i[first + p__count_i] := 1__count_i;\n    write_output(",
    );
    assert_eq!(codes(&index), vec!["L0866"]);
}

#[test]
fn to_float_of_a_128_bit_number_rounds_once_to_nearest_even() {
    // LN-1575: `to_float` takes a 128-bit number, rounded once to the
    // nearest float, ties to even, as Rust's `as f64` rounds an `i128`;
    // the 64-bit ones beside them as before. Ties at 2^80 (whose step is
    // 2^28): 2^80 + 2^27 rounds down to the even 2^80, 2^80 + 2^28 + 2^27
    // up, and one more than a tie up; and the extremes, 2^127 - 1 rounding
    // to 2^127.
    let vals: [i128; 12] = [
        1 << 100,
        -(1 << 100),
        i128::MAX,
        i128::MIN,
        (1 << 53) + 1,
        (1 << 64) + 1,
        (1 << 80) + (1 << 27),
        (1 << 80) + (1 << 28) + (1 << 27),
        (1 << 80) + (1 << 27) + 1,
        -((1 << 80) + (1 << 27) + 1),
        -(1 << 63) - 1,
        12_345_678_901_234_567_890_123_456_789,
    ];
    let mut src = String::from("procedure main(void) {\n");
    for (k, v) in vals.iter().enumerate() {
        src += &format!("    constant N{k}__COUNT_I := {};\n", named(*v));
    }
    for k in 0..vals.len() {
        src += &format!("    write_output(\"{{to_float(N{k}__COUNT_I):exact}}\\n\");\n");
    }
    src += "    return;\n} end main;\n";
    let want: String = vals
        .iter()
        .map(|&v| {
            let f = v as f64;
            let sign = if f < 0.0 { "-" } else { "" };
            format!("{sign}{}.0\n", f.abs() as u128)
        })
        .collect();
    assert_eq!(
        crate::tests::run_in_formats(&[], &crate::tests::exact_format(), &src),
        Ok(want)
    );
    // In a binary32 place, rounded once to binary32: 2^100 + 2^75 is a
    // tie between 2^100 and 2^100 + 2^77 (binary32's step there), so it
    // rounds to the even 2^100.
    let src = format!(
        "procedure main(void) {{
    constant N__VOLTS_I := {};
    constant X__VOLTS_F := to_float(N__VOLTS_I);
    write_output(\"{{X__VOLTS_F:exact}}\\n\");
    return;
}} end main;
",
        named((1 << 100) + (1 << 75)).replace("count", "volts")
    );
    let units = crate::Recipe {
        file: "units.recipe".into(),
        source: crate::tests_floats::SINGLE_UNITS.into(),
    };
    assert_eq!(
        crate::tests::run_in_formats(&[units], &crate::tests::exact_format(), &src),
        Ok(format!("{}.0\n", ((1u128 << 100) as f32) as u128))
    );
}

#[test]
fn where_64_bits_are_needed_a_128_bit_number_is_l0839() {
    let src = |body: &str| {
        format!(
            "{LIMITS}procedure main(void) {{
    variable xs__count_i[4__count_i] range 0 .. 9__count_i := {{ all := 0 }};
    variable w__count_i range 0 .. MAX__COUNT_I := 1__count_i;
    variable b__bits8 := 0x1;
{body}
    return;
}} end main;
"
        )
    };
    for body in [
        "    xs__count_i[first + w__count_i] := 1__count_i;",
        "    write_output(character_from_code(w__count_i));",
        "    b__bits8 := b__bits8 << w__count_i;",
        "    variable p__bits64 := to_bits64(w__count_i);",
    ] {
        assert!(
            codes(&src(body)).contains(&"L0866"),
            "{body}: {:?}",
            codes(&src(body))
        );
    }
}

#[test]
fn a_record_field_of_128_bits_reads_back_from_the_ir_text() {
    let recipe = vec![Recipe {
        file: "wide.recipe".into(),
        source: "record ledger {\n    total__count_i range 0 .. 100_000_000_000_000_000_000__count_i;\n}\n".into(),
    }];
    let src = "procedure main(void) {
    variable l__ledger := ledger {
        total__count_i := 99_999_999_999_999_999_999__count_i,
    };
    write_output(\"{l__ledger.total__count_i}\\n\");
    return;
} end main;
";
    assert_eq!(
        run_in(&recipe, src, "main", ".".into()),
        Ok("99999999999999999999\n".to_string())
    );
}

#[test]
fn a_128_bit_number_shows_in_text_and_orders_a_set_of_records() {
    let recipe = vec![Recipe {
        file: "wide.recipe".into(),
        source: "record entry {
    key__count_i range -170_141_183_460_469_231_731_687_303_715_884_105_728__count_i .. 170_141_183_460_469_231_731_687_303_715_884_105_727__count_i;
    tag__count_i range 0 .. 9__count_i;
}
"
        .into(),
    }];
    let src = format!(
        "{LIMITS}procedure main(void) {{
    variable s__entry_set[4__count_i] := {{}};
    variable w__count_i range MIN__COUNT_I .. MAX__COUNT_I := MIN__COUNT_I;
    variable line__text[60__count_i] := \"\";
    s__entry_set := s__entry_set.add(entry {{
        key__count_i := MAX__COUNT_I,
        tag__count_i := 1__count_i,
    }});
    s__entry_set := s__entry_set.add(entry {{
        key__count_i := -1__count_i,
        tag__count_i := 2__count_i,
    }});
    s__entry_set := s__entry_set.add(entry {{
        key__count_i := MIN__COUNT_I,
        tag__count_i := 3__count_i,
    }});
    line__text := \"w={{w__count_i}}!\";
    write_output(line__text);
    write_output(\"\\n\");
    start loop_each for e__entry in s__entry_set {{
        write_output(\"{{e__entry.tag__count_i}} {{e__entry.key__count_i}}\\n\");
        restart loop_each;
    }} end loop_each;
    return;
}} end main;
"
    );
    let d = crate::front_end_with(&src, &recipe).1;
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&recipe, &src, "main", ".".into()),
        Ok("w=-170141183460469231731687303715884105728!\n3 -170141183460469231731687303715884105728\n2 -1\n1 170141183460469231731687303715884105727\n".to_string())
    );
}

#[test]
fn a_128_bit_unit_conversion_is_exact_inside() {
    // LN-1574: `(x * num + add) / den` in 256 bits, so a product past 128
    // bits whose quotient fits is right, rounded as asked; the expected
    // values are Python's `fractions`.
    let recipe = vec![Recipe {
        file: "units.recipe".into(),
        source: "unit metres;\nunit feet equals 381/1_250 * metres;\nunit links equals 2_000_000_000_000_000_001/2 * metres;\nunit kelvin;\nunit celsius is reading of kelvin offset 27_315/100;\nunit absolute_kelvin is reading of kelvin;\n".into(),
    }];
    let src = "procedure main(void) {
    variable a0__links_i range ? := 100_000_000_000_000_000_001__links_i;
    variable b00__metres_i range ? := 0;
    variable b01__metres_i range ? := 0;
    variable b02__metres_i range ? := 0;
    variable b03__metres_i range ? := 0;
    variable b04__metres_i range ? := 0;
    variable a1__links_i range ? := -100_000_000_000_000_000_003__links_i;
    variable b10__metres_i range ? := 0;
    variable b11__metres_i range ? := 0;
    variable b12__metres_i range ? := 0;
    variable b13__metres_i range ? := 0;
    variable b14__metres_i range ? := 0;
    variable a2__metres_i range ? := 50_000_000_000_000_000_000_000_000_000_000_000_000__metres_i;
    variable b20__feet_i range ? := 0;
    variable b21__feet_i range ? := 0;
    variable b22__feet_i range ? := 0;
    variable b23__feet_i range ? := 0;
    variable b24__feet_i range ? := 0;
    variable a3__metres_i range ? := -51_000_000_000_000_000_000_000_000_000_000_000_007__metres_i;
    variable b30__feet_i range ? := 0;
    variable b31__feet_i range ? := 0;
    variable b32__feet_i range ? := 0;
    variable b33__feet_i range ? := 0;
    variable b34__feet_i range ? := 0;
    variable a4__celsius_i range ? := 170_000_000_000_000_000_000_000_000_000_000_000_000__celsius_i;
    variable b40__absolute_kelvin_i range ? := 0;
    variable b41__absolute_kelvin_i range ? := 0;
    variable b42__absolute_kelvin_i range ? := 0;
    variable b43__absolute_kelvin_i range ? := 0;
    variable b44__absolute_kelvin_i range ? := 0;
    variable a5__celsius_i range ? := -170_000_000_000_000_000_000_000_000_000_000_000_001__celsius_i;
    variable b50__absolute_kelvin_i range ? := 0;
    variable b51__absolute_kelvin_i range ? := 0;
    variable b52__absolute_kelvin_i range ? := 0;
    variable b53__absolute_kelvin_i range ? := 0;
    variable b54__absolute_kelvin_i range ? := 0;
    b00__metres_i := a0__links_i.round_toward_negative();
    b01__metres_i := a0__links_i.round_toward_positive();
    b02__metres_i := a0__links_i.round_toward_zero();
    b03__metres_i := a0__links_i.round_away_from_zero();
    b04__metres_i := a0__links_i.round_nearest_even();
    write_output(\"{b00__metres_i} {b01__metres_i} {b02__metres_i} {b03__metres_i} {b04__metres_i}\\n\");
    b10__metres_i := a1__links_i.round_toward_negative();
    b11__metres_i := a1__links_i.round_toward_positive();
    b12__metres_i := a1__links_i.round_toward_zero();
    b13__metres_i := a1__links_i.round_away_from_zero();
    b14__metres_i := a1__links_i.round_nearest_even();
    write_output(\"{b10__metres_i} {b11__metres_i} {b12__metres_i} {b13__metres_i} {b14__metres_i}\\n\");
    b20__feet_i := a2__metres_i.round_toward_negative();
    b21__feet_i := a2__metres_i.round_toward_positive();
    b22__feet_i := a2__metres_i.round_toward_zero();
    b23__feet_i := a2__metres_i.round_away_from_zero();
    b24__feet_i := a2__metres_i.round_nearest_even();
    write_output(\"{b20__feet_i} {b21__feet_i} {b22__feet_i} {b23__feet_i} {b24__feet_i}\\n\");
    b30__feet_i := a3__metres_i.round_toward_negative();
    b31__feet_i := a3__metres_i.round_toward_positive();
    b32__feet_i := a3__metres_i.round_toward_zero();
    b33__feet_i := a3__metres_i.round_away_from_zero();
    b34__feet_i := a3__metres_i.round_nearest_even();
    write_output(\"{b30__feet_i} {b31__feet_i} {b32__feet_i} {b33__feet_i} {b34__feet_i}\\n\");
    b40__absolute_kelvin_i := a4__celsius_i.round_toward_negative();
    b41__absolute_kelvin_i := a4__celsius_i.round_toward_positive();
    b42__absolute_kelvin_i := a4__celsius_i.round_toward_zero();
    b43__absolute_kelvin_i := a4__celsius_i.round_away_from_zero();
    b44__absolute_kelvin_i := a4__celsius_i.round_nearest_even();
    write_output(\"{b40__absolute_kelvin_i} {b41__absolute_kelvin_i} {b42__absolute_kelvin_i} {b43__absolute_kelvin_i} {b44__absolute_kelvin_i}\\n\");
    b50__absolute_kelvin_i := a5__celsius_i.round_toward_negative();
    b51__absolute_kelvin_i := a5__celsius_i.round_toward_positive();
    b52__absolute_kelvin_i := a5__celsius_i.round_toward_zero();
    b53__absolute_kelvin_i := a5__celsius_i.round_away_from_zero();
    b54__absolute_kelvin_i := a5__celsius_i.round_nearest_even();
    write_output(\"{b50__absolute_kelvin_i} {b51__absolute_kelvin_i} {b52__absolute_kelvin_i} {b53__absolute_kelvin_i} {b54__absolute_kelvin_i}\\n\");
    return;
} end main;
";
    let d = crate::front_end_with(src, &recipe).1;
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&recipe, src, "main", ".".into()),
        Ok("100000000000000000051000000000000000000 100000000000000000051000000000000000001 100000000000000000051000000000000000000 100000000000000000051000000000000000001 100000000000000000051000000000000000000\n-100000000000000000053000000000000000002 -100000000000000000053000000000000000001 -100000000000000000053000000000000000001 -100000000000000000053000000000000000002 -100000000000000000053000000000000000002\n164041994750656167979002624671916010498 164041994750656167979002624671916010499 164041994750656167979002624671916010498 164041994750656167979002624671916010499 164041994750656167979002624671916010499\n-167322834645669291338582677165354330732 -167322834645669291338582677165354330731 -167322834645669291338582677165354330731 -167322834645669291338582677165354330732 -167322834645669291338582677165354330732\n170000000000000000000000000000000000273 170000000000000000000000000000000000274 170000000000000000000000000000000000273 170000000000000000000000000000000000274 170000000000000000000000000000000000273\n-169999999999999999999999999999999999728 -169999999999999999999999999999999999727 -169999999999999999999999999999999999727 -169999999999999999999999999999999999728 -169999999999999999999999999999999999728\n".to_string())
    );
    // A quotient past 128 bits still stops (L1009), on both engines,
    // stored into a declared range; a `range ?` local it is stored into
    // has a calculated range past 128 bits, so it holds 256 and the
    // conversion is done in 256 (LN-1940).
    let far = src.replace(
        "-51_000_000_000_000_000_000_000_000_000_000_000_007",
        "-51_862_068_965_517_241_379_310_344_827_586_206_897",
    );
    let d = crate::front_end_with(&far, &recipe).1;
    assert!(d.is_empty(), "{d:#?}");
    let out = run_in(&recipe, &far, "main", ".".into()).expect("runs");
    assert_eq!(
        out.lines().nth(3),
        Some("-170151144899990949407186170694180468823 -170151144899990949407186170694180468822 -170151144899990949407186170694180468822 -170151144899990949407186170694180468823 -170151144899990949407186170694180468822")
    );
    let mut declared = far.replace(
        "variable a3__metres_i range ? :=",
        "variable a3__metres_i range -60_000_000_000_000_000_000_000_000_000_000_000_000__metres_i .. 0 :=",
    );
    for k in 0..5 {
        declared = declared.replace(
            &format!("variable b3{k}__feet_i range ? := 0;"),
            &format!("variable b3{k}__feet_i range -170_141_183_460_469_231_731_687_303_715_884_105_728__feet_i .. 170_141_183_460_469_231_731_687_303_715_884_105_727__feet_i := 0;"),
        );
    }
    assert_eq!(
        run_in(&recipe, &declared, "main", ".".into()),
        Err(vec!["L1009"])
    );
}

#[test]
fn a_fixed_point_range_beyond_64_bits_of_steps_is_held_in_128() {
    // LN-1573: stored whole numbers of 128 bits, summed, rescaled (a
    // conversion, exact inside in 256 bits), negated, multiplied and
    // divided, shown, made a float, and checked against their range, on
    // both engines; the expected values are Python's `fractions`.
    let src = "constant STEP__METRES_Q delta 0.01 := 123_456_789_012_345_678_901.25__metres_q;
constant FIRST__COUNT_Q delta 0.01 := 12_345_678_901_234.56__count_q;
constant SECOND__COUNT_Q delta 0.01 := -9_876_543_210.98__count_q;

procedure main(void) {
    variable total__metres_q range -1_000_000_000_000_000_000_000.0__metres_q .. 1_000_000_000_000_000_000_000.0__metres_q delta 0.01 := 0;
    variable fine__metres_q range -1_000_000_000_000_000_000_000.0__metres_q .. 1_000_000_000_000_000_000_000.0__metres_q delta 0.001 := 0;
    variable half__metres_q range -1_000_000_000_000_000_000_000.0__metres_q .. 1_000_000_000_000_000_000_000.0__metres_q delta 0.5 := 0;
    variable f__metres_f := 0.0__metres_f;
    variable a__count_q range -100_000_000_000_000.0__count_q .. 100_000_000_000_000.0__count_q delta 0.01 := FIRST__COUNT_Q;
    variable b__count_q range -100_000_000_000.0__count_q .. 100_000_000_000.0__count_q delta 0.01 := SECOND__COUNT_Q;
    variable p__count_q range -1_000_000_000_000_000_000_000_000_000.0__count_q .. 1_000_000_000_000_000_000_000_000_000.0__count_q delta 0.01 := 0;
    variable i__count_i range 0 .. 10__count_i := 0;
    start loop_sum if i__count_i < 5__count_i {
        total__metres_q := total__metres_q + STEP__METRES_Q;
        i__count_i := i__count_i + 1__count_i;
        restart loop_sum;
    } end loop_sum;
    fine__metres_q := total__metres_q;
    half__metres_q := (-total__metres_q).round_nearest_even();
    f__metres_f := to_float(total__metres_q);
    p__count_q := (a__count_q * b__count_q).round_nearest_even();
    write_output(\"{total__metres_q} {fine__metres_q} {half__metres_q} {p__count_q}\\n\");
    write_output(\"{f__metres_f:exact}\\n\");
    write_output(-total__metres_q);
    write_output(\"\\n\");
    total__metres_q := total__metres_q * 2__count_i;
    return;
} end main;
";
    let units = crate::Recipe {
        file: "units.recipe".into(),
        source: "unit metres;\n".into(),
    };
    let (out, r) = crate::tests::run_shown_formats(
        &[units],
        &crate::tests::exact_format(),
        src,
        "main",
        ".".into(),
    );
    assert_eq!(
        out,
        "617283945061728394506.25 617283945061728394506.250 -617283945061728394506.0 -121932631136927219508547.47\n617283945061728387072.0\n-617283945061728394506.25\n"
    );
    let d = r.unwrap_err();
    assert_eq!(d[0].code, "L1020");
    assert_eq!(
        d[0].message,
        "1234567890123456789012.50 is outside the range -1000000000000000000000.00 to 1000000000000000000000.00 of `total__metres_q`"
    );
}

#[test]
fn products_quotients_and_comparisons_agree_inline_and_in_routines() {
    // LN-1577: natively a product of numbers within 64 bits is one
    // `imul`, a quotient toward zero or `rem` of such numbers by a
    // positive divisor one `idiv`, and a comparison, `minimum` and
    // `maximum` `cmp`/`sbb` in a register pair; the rest call routines.
    // Both ways, at each edge, as the VM gives them; the expected values
    // are Python's.
    let src = format!(
        "{LIMITS}procedure show(a__count_i range MIN__COUNT_I .. MAX__COUNT_I, b__count_i range MIN__COUNT_I .. MAX__COUNT_I) {{
    variable p__count_i range MIN__COUNT_I .. MAX__COUNT_I := a__count_i * b__count_i;
    variable q__count_i range MIN__COUNT_I .. MAX__COUNT_I := (a__count_i / b__count_i).round_toward_zero();
    variable r__count_i range MIN__COUNT_I .. MAX__COUNT_I := a__count_i rem b__count_i;
    variable flags__count_i range 0 .. 111__count_i := 0;
    start context_lt if a__count_i < b__count_i {{
        flags__count_i := flags__count_i + 100__count_i;
        leave context_lt;
    }} end context_lt;
    start context_le if a__count_i <= b__count_i {{
        flags__count_i := flags__count_i + 10__count_i;
        leave context_le;
    }} end context_le;
    start context_eq if a__count_i == b__count_i {{
        flags__count_i := flags__count_i + 1__count_i;
        leave context_eq;
    }} end context_eq;
    write_output(\"{{p__count_i}} {{q__count_i}} {{r__count_i}} {{flags__count_i}} {{minimum(a__count_i, b__count_i)}} {{maximum(a__count_i, b__count_i)}}\\n\");
    return;
}} end show;

procedure main(void) {{
    show(9_223_372_036_854_775_807__count_i, 9_223_372_036_854_775_807__count_i);
    show(-9_223_372_036_854_775_808__count_i, -9_223_372_036_854_775_808__count_i);
    show(-9_223_372_036_854_775_808__count_i, 9_223_372_036_854_775_807__count_i);
    show(18_446_744_073_709_551_616__count_i, 3__count_i);
    show(-18_446_744_073_709_551_609__count_i, -1__count_i);
    show(1_000_000_000_000_000_000_000_000_000_000__count_i, 7__count_i);
    show(-1_000_000_000_000_000_000_000_000_000_001__count_i, 7__count_i);
    show(7__count_i, -1_000_000_000_000_000_000_000_000_000_001__count_i);
    show(-17__count_i, 5__count_i);
    show(17__count_i, -5__count_i);
    show(-9_223_372_036_854_775_808__count_i, 1__count_i);
    return;
}} end main;
"
    );
    assert_eq!(
        run(&src),
        Ok("85070591730234615847396907784232501249 1 0 11 9223372036854775807 9223372036854775807\n85070591730234615865843651857942052864 1 0 11 -9223372036854775808 -9223372036854775808\n-85070591730234615856620279821087277056 -1 -1 110 -9223372036854775808 9223372036854775807\n55340232221128654848 6148914691236517205 1 0 3 18446744073709551616\n18446744073709551609 18446744073709551609 0 110 -18446744073709551609 -1\n7000000000000000000000000000000 142857142857142857142857142857 1 0 7 1000000000000000000000000000000\n-7000000000000000000000000000007 -142857142857142857142857142857 -2 110 -1000000000000000000000000000001 7\n-7000000000000000000000000000007 0 7 0 -1000000000000000000000000000001 7\n-85 -3 -2 110 -17 5\n-85 -3 2 0 -5 17\n-9223372036854775808 -9223372036854775808 0 110 -9223372036854775808 1\n".to_string())
    );
}

/// LN-1746: a fixed-point product converted to where it is stored is one
/// operation, `(a * b * num + add) / den` exact inside and rounded once,
/// so only the rounded result must fit: at 64 bits (the product of the
/// stored numbers may pass 64 bits) and at 128 (it may pass 128). Every
/// rounding, ties both ways, both signs, a product within 64 bits (one
/// `imul` natively) and beyond (the routine), on both engines; the
/// expected values are Python's `fractions`, rounded each way by hand.
#[test]
fn a_fixed_point_product_and_its_rescaling_are_one_operation() {
    let program = |range: &str, dest: &str, calls: &str| {
        format!(
            "procedure show(a__count_q range -{range}.0__count_q .. {range}.0__count_q delta 0.001, b__count_q range -{range}.0__count_q .. {range}.0__count_q delta 0.001) {{
    variable p0__count_q range -{dest}__count_q .. {dest}__count_q delta 0.5 := (a__count_q * b__count_q).round_toward_negative();
    variable p1__count_q range -{dest}__count_q .. {dest}__count_q delta 0.5 := (a__count_q * b__count_q).round_toward_positive();
    variable p2__count_q range -{dest}__count_q .. {dest}__count_q delta 0.5 := (a__count_q * b__count_q).round_toward_zero();
    variable p3__count_q range -{dest}__count_q .. {dest}__count_q delta 0.5 := (a__count_q * b__count_q).round_away_from_zero();
    variable p4__count_q range -{dest}__count_q .. {dest}__count_q delta 0.5 := (a__count_q * b__count_q).round_nearest_even();
    write_output(\"{{p0__count_q}} {{p1__count_q}} {{p2__count_q}} {{p3__count_q}} {{p4__count_q}}\\n\");
    return;
}} end show;

procedure main(void) {{
{calls}    return;
}} end main;
"
        )
    };
    // 64 bits: stored numbers below 2^42, a product of them up to 2^84,
    // the result at delta 0.5 within 64 bits.
    let narrow = |calls: &str| program("3_000_000_000", "4_500_000_000_000_000_000.0", calls);
    let src = narrow(
        "    show(2_000_000_000.123__count_q, -1_999_999_999.877__count_q);
    show(2_000_000_000.5__count_q, 1_999_999_999.5__count_q);
    show(-2_000_000_000.5__count_q, 1_999_999_999.5__count_q);
    show(0.5__count_q, 0.5__count_q);
    show(1.5__count_q, 0.5__count_q);
    show(-1.5__count_q, 0.5__count_q);
    show(2_000_000_000.123__count_q, 0.007__count_q);
",
    );
    assert!(diags(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(
        run(&src),
        Ok("-4000000000000000000.0 -3999999999999999999.5 -3999999999999999999.5 -4000000000000000000.0 -4000000000000000000.0
3999999999999999999.5 4000000000000000000.0 3999999999999999999.5 4000000000000000000.0 4000000000000000000.0
-4000000000000000000.0 -3999999999999999999.5 -3999999999999999999.5 -4000000000000000000.0 -4000000000000000000.0
0.0 0.5 0.0 0.5 0.0
0.5 1.0 0.5 1.0 1.0
-1.0 -0.5 -0.5 -1.0 -1.0
14000000.0 14000000.5 14000000.0 14000000.5 14000000.0
"
        .to_string())
    );
    // A result beyond 64 bits still stops (L1009), on both engines.
    let beyond = narrow("    show(3_000_000_000.0__count_q, 3_000_000_000.0__count_q);\n");
    assert_eq!(run(&beyond), Err(vec!["L1009"]));
    // 128 bits: stored numbers below 2^70, a product of them up to 2^140,
    // the result at delta 0.5 within 128 bits (its bounds written whole:
    // as decimals their digits would pass 128 bits, LN-1941).
    let wide = |calls: &str| {
        program(
            "10_000_000_000_000_000_000",
            "85_000_000_000_000_000_000_000_000_000_000_000_000",
            calls,
        )
        .replace("delta 0.001", "delta 0.01")
    };
    let src = wide(
        "    show(9_500_000_000_000_000_000.37__count_q, -8_500_000_000_000_000_000.29__count_q);
    show(9_500_000_000_000_000_000.5__count_q, 8_500_000_000_000_000_000.5__count_q);
    show(-9_500_000_000_000_000_000.5__count_q, 8_500_000_000_000_000_000.5__count_q);
    show(9_500_000_000_000_000_000.37__count_q, 0.03__count_q);
",
    );
    assert!(diags(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(
        run(&src),
        Ok("-80750000000000000005900000000000000000.5 -80750000000000000005900000000000000000.0 -80750000000000000005900000000000000000.0 -80750000000000000005900000000000000000.5 -80750000000000000005900000000000000000.0
80750000000000000009000000000000000000.0 80750000000000000009000000000000000000.5 80750000000000000009000000000000000000.0 80750000000000000009000000000000000000.5 80750000000000000009000000000000000000.0
-80750000000000000009000000000000000000.5 -80750000000000000009000000000000000000.0 -80750000000000000009000000000000000000.0 -80750000000000000009000000000000000000.5 -80750000000000000009000000000000000000.0
285000000000000000.0 285000000000000000.5 285000000000000000.0 285000000000000000.5 285000000000000000.0
"
        .to_string())
    );
    let beyond = wide(
        "    show(9_900_000_000_000_000_000.0__count_q, 9_900_000_000_000_000_000.0__count_q);\n",
    );
    assert_eq!(run(&beyond), Err(vec!["L1009"]));
}

/// LN-1943: a 64-bit value converted where 128 bits are held converts in
/// 128 bits on the VM as natively (it stopped with L1009 on the VM, and
/// gave the product natively), alone or inside a calculation (LN-1572).
#[test]
fn a_64_bit_value_converted_into_128_bits_converts_in_128_bits() {
    let recipe = vec![Recipe {
        file: "units.recipe".into(),
        source: "unit metres;\nunit kilometres equals 1_000 * metres;\n".into(),
    }];
    let src = "procedure main(void) {
    variable k__kilometres_i range 0 .. 9_000_000_000_000_000_000__kilometres_i := 8_000_000_000_000_000_000__kilometres_i;
    variable m__metres_i range 0 .. 90_000_000_000_000_000_000_000__metres_i := k__kilometres_i;
    write_output(\"{m__metres_i}\\n\");
    m__metres_i := k__kilometres_i + 1__kilometres_i;
    write_output(\"{m__metres_i}\\n\");
    return;
} end main;
";
    let d = crate::front_end_with(src, &recipe).1;
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&recipe, src, "main", ".".into()),
        Ok("8000000000000000000000\n8000000000000000001000\n".to_string())
    );
}
