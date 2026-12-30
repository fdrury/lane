//! Tests of bounded fractions (LN-066, `fractions.rs` and
//! `fractions.lane`): exact arithmetic, the five roundings to a bounded
//! denominator, conversions to and from whole numbers, holes, units,
//! ranges, and the errors. Each program runs on the VM and natively
//! (`tests::run_in`, which must agree to the byte), and a random sweep
//! checks every rounding against the nearest fractions found here by
//! counting.

use crate::tests::run_in;

fn units() -> Vec<crate::Recipe> {
    vec![crate::Recipe {
        file: "units.recipe".into(),
        source: "unit metres;
unit ratio;
unit seconds;
unit stamp_seconds is reading of seconds;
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

/// `body` in a procedure `main`.
fn main_of(body: &str) -> String {
    format!("procedure main(void) {{\n{body}    return;\n}} end main;\n")
}

const ARITHMETIC: &str =
    "function half__count_r(x__count_r range -10__count_r .. 10__count_r denominator 100)
        range -5__count_r .. 5__count_r denominator 200 {
    return x__count_r / 2__count_i;
} end half__count_r;

procedure main(void) {
    constant THIRD__COUNT_R := 1__count_r / 3__count_i;
    variable a__count_r range -10__count_r .. 10__count_r denominator 1_000 := THIRD__COUNT_R;
    variable b__count_r range -10__count_r .. 10__count_r denominator 1_000 := 0.25__count_r;
    variable c__count_r range -100__count_r .. 100__count_r denominator 1_000_000 := 0;
    variable s__count_r range 0 .. 4__count_r denominator 7 := 0;
    variable h__count_r range -5__count_r .. 5__count_r denominator 200 := 0;
    variable w__count_i range -100__count_i .. 100__count_i := 0;
    variable n__count_i range -100__count_i .. 100__count_i := 3__count_i;
    c__count_r := a__count_r + b__count_r;
    write_output(\"{c__count_r}\\n\");
    c__count_r := a__count_r * b__count_r;
    write_output(\"{c__count_r}\\n\");
    c__count_r := a__count_r - (b__count_r * 2__count_i);
    write_output(\"{c__count_r}\\n\");
    c__count_r := -(a__count_r / 2__count_i);
    write_output(\"{c__count_r}\\n\");
    c__count_r := (a__count_r / b__count_r).round_nearest_even();
    write_output(\"{c__count_r}\\n\");
    c__count_r := (a__count_r + n__count_i) - 1__count_i;
    write_output(\"{c__count_r}\\n\");
    s__count_r := 3.141_59__count_r.round_nearest_even();
    write_output(\"{s__count_r}\\n\");
    s__count_r := 3.141_59__count_r.round_toward_positive();
    write_output(\"{s__count_r}\\n\");
    s__count_r := 3.141_59__count_r.round_toward_negative();
    write_output(\"{s__count_r}\\n\");
    a__count_r := (a__count_r / 7__count_i).round_nearest_even();
    write_output(\"{a__count_r}\\n\");
    b__count_r := (b__count_r + (a__count_r / 9__count_i)).round_toward_zero();
    write_output(\"{b__count_r}\\n\");
    w__count_i := (c__count_r * 10__count_i).round_toward_negative();
    write_output(\"{w__count_i}\\n\");
    w__count_i := (c__count_r * 10__count_i).round_away_from_zero();
    write_output(\"{w__count_i}\\n\");
    h__count_r := half__count_r(0.37__count_r);
    write_output(\"{h__count_r}\\n\");
    start context_less if a__count_r < b__count_r {
        write_output(\"less\\n\");
        leave context_less;
    } end context_less;
    start context_same if (a__count_r * 21__count_i) == 1__count_r {
        write_output(\"one\\n\");
        leave context_same;
    } end context_same;
    return;
} end main;
";

#[test]
fn fractions_are_exact_and_round_as_named_on_the_vm_and_natively() {
    assert_eq!(
        run(ARITHMETIC).unwrap(),
        "7/12\n1/12\n-1/6\n-1/6\n4/3\n7/3\n22/7\n22/7\n3/1\n1/21\n193/756\n23\n24\n37/200\nless\none\n"
    );
}

#[test]
fn fractions_keep_their_units() {
    let src = main_of(
        "    variable d0__metres_r range 0 .. 100__metres_r denominator 10 := 3__metres_i;
    variable d__metres_r range 0 .. 100__metres_r denominator 20 := 0;
    variable e__metres_r range -100__metres_r .. 100__metres_r denominator 100 := 0;
    variable m__metres_i range 0 .. 1_000__metres_i := 0;
    variable k__count_r range 0 .. 10__count_r denominator 100 := 0;
    d__metres_r := (d0__metres_r * 5__count_i) / 2__count_i;
    write_output(\"{d__metres_r}\\n\");
    e__metres_r := d__metres_r - 7.25__metres_r;
    write_output(\"{e__metres_r}\\n\");
    k__count_r := (e__metres_r / d__metres_r).round_toward_negative();
    write_output(\"{k__count_r}\\n\");
    m__metres_i := d__metres_r.round_nearest_even();
    write_output(\"{m__metres_i}\\n\");
",
    );
    assert_eq!(run(&src).unwrap(), "15/2\n1/4\n1/30\n8\n");
}

#[test]
fn a_fraction_outside_its_range_stops() {
    let src = "function third__count_r(x__count_i range 0 .. 100__count_i) range 0 .. 1__count_r denominator 300 {
    return x__count_i / 3__count_i;
} end third__count_r;

procedure main(void) {
    variable t__count_r range 0 .. 1__count_r denominator 300 := 0;
    variable i__count_i range 0 .. 9__count_i := 0;
    start loop_up if i__count_i < 9__count_i {
        t__count_r := third__count_r(i__count_i);
        write_output(\"{t__count_r}\\n\");
        i__count_i := i__count_i + 1__count_i;
        restart loop_up;
    } end loop_up;
    return;
} end main;
";
    assert_eq!(run(src), Err(vec!["L1020"]));
    let (out, r) = crate::tests::run_shown(&units(), src, "main", ".".into());
    assert_eq!(out, "0/1\n1/3\n2/3\n1/1\n");
    let shown = crate::render(&r.unwrap_err()[0], "main.lane", src, &units());
    assert!(
        shown.contains("-1 is outside the range 0 to 1 of `fraction_not_above_its_high__count_i`"),
        "{shown}"
    );
    assert!(shown.contains(crate::fractions::PATH), "{shown}");
}

#[test]
fn each_error_has_its_code() {
    let decl = |d: &str| main_of(&format!("    {d}\n"));
    // L1290: where a fraction isn't built yet.
    assert!(codes(&decl(
        "variable xs__count_r[3__count_i] range 0 .. 1__count_r denominator 10 := { all := 0 };"
    ))
    .contains(&"L1290"));
    assert!(codes(
        "constant HALF__COUNT_R := 0.5__count_r;\n\nprocedure main(void) {\n    return;\n} end main;\n"
    )
    .contains(&"L1290"));
    // L1291: a denominator that may not fit.
    assert_eq!(
        codes(&decl(
            "variable c__count_r range 0 .. 1__count_r denominator 10 := 1__count_r / 30__count_i;"
        )),
        ["L1291"]
    );
    // L1292: a fraction into a whole number with no rounding.
    assert_eq!(
        codes(&decl(
            "variable w__count_i range 0 .. 9__count_i := 0.5__count_r;"
        )),
        ["L1292"]
    );
    // L1293: units.
    assert_eq!(
        codes(&decl(
            "variable d__metres_r range 0 .. 10__metres_r denominator 10 := 0.5__count_r;"
        )),
        ["L1293"]
    );
    assert_eq!(codes(&decl("variable d__metres_r range 0 .. 10__metres_r denominator 10 := 0.5__metres_r * 2__metres_r;")), ["L1293"]);
    assert!(codes(&decl(
        "variable s__stamp_seconds_r range 0 .. 10__stamp_seconds_r denominator 10 := 0;"
    ))
    .contains(&"L1293"));
    // L1294: a rounding away from its store.
    assert_eq!(codes(&decl("variable c__count_r range 0 .. 10__count_r denominator 10 := 0.5__count_r.round_toward_zero() + 1__count_r;")), ["L1294"]);
    // L1295: where a fraction can't go.
    assert_eq!(
        codes(&decl(
            "variable n__count_i range 0 .. 9__count_i := absolute_value(0.5__count_r);"
        )),
        ["L1295"]
    );
    // L1296: a declaration without its denominator, or with bad bounds.
    assert_eq!(
        codes(&decl("variable g__count_r range 0 .. 10__count_r := 0;")),
        ["L1296"]
    );
    assert_eq!(
        codes(&decl(
            "variable g__count_r range 10__count_r .. 0 denominator 10 := 0;"
        )),
        ["L1296"]
    );
    assert_eq!(
        codes(&decl(
            "variable g__count_r range 0 .. 10__count_r denominator 0 := 0;"
        )),
        ["L1296"]
    );
    assert_eq!(
        codes(&decl(
            "variable g__count_r range 0 .. 10__count_r denominator 2_147_483_648 := 0;"
        )),
        ["L1296"]
    );
    // L1297: a denominator on a whole number.
    assert_eq!(
        codes(&decl(
            "variable n__count_i range 0 .. 10__count_i denominator 10 := 0;"
        )),
        ["L1297"]
    );
}

/// The nearest fractions to `n/d` below and above with a denominator at
/// most `bound`, found by counting.
fn neighbours(n: i128, d: i128, bound: i128) -> ((i128, i128), (i128, i128)) {
    let mut low = (n.div_euclid(d), 1);
    let mut high = (-(-n).div_euclid(d), 1);
    for q in 1..=bound {
        let p_low = (n * q).div_euclid(d);
        let p_high = -(-(n * q)).div_euclid(d);
        if p_low * low.1 > low.0 * q {
            low = (p_low, q);
        }
        if p_high * high.1 < high.0 * q {
            high = (p_high, q);
        }
    }
    let lowest = |(p, q): (i128, i128)| {
        let mut a = p.abs();
        let mut b = q;
        while b != 0 {
            (a, b) = (b, a % b);
        }
        (p / a.max(1), q / a.max(1))
    };
    (lowest(low), lowest(high))
}

/// What `fractions.lane` must give for rounding `n/d` by `method`.
fn expected(n: i128, d: i128, bound: i128, method: usize) -> (i128, i128) {
    let (low, high) = neighbours(n, d, bound);
    if low == high {
        return low;
    }
    match method {
        0 => low,
        1 => high,
        2 => {
            if n > 0 {
                low
            } else {
                high
            }
        }
        3 => {
            if n > 0 {
                high
            } else {
                low
            }
        }
        _ => {
            // 2x against low + high: the nearer, a tie to the even
            // numerator, or else the even denominator.
            let side = (2 * n * low.1 * high.1) - (d * (low.0 * high.1 + high.0 * low.1));
            if side < 0 {
                low
            } else if side > 0 {
                high
            } else if low.0 % 2 == 0 {
                low
            } else if high.0 % 2 == 0 {
                high
            } else if low.1 % 2 == 0 {
                low
            } else {
                high
            }
        }
    }
}

#[test]
fn random_roundings_give_the_nearest_fractions() {
    const METHODS: [&str; 5] = [
        "round_toward_negative",
        "round_toward_positive",
        "round_toward_zero",
        "round_away_from_zero",
        "round_nearest_even",
    ];
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = |m: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % m
    };
    let bounds = [1i128, 2, 7, 10, 64, 1_000];
    let mut decls = String::new();
    let mut body = String::new();
    let mut want = String::new();
    for (b, bound) in bounds.iter().enumerate() {
        decls += &format!(
            "    variable r{b}__count_r range -1_000__count_r .. 1_000__count_r denominator {} := 0;\n",
            show(*bound)
        );
    }
    for case in 0..90 {
        let b = case % bounds.len();
        let method = (case / bounds.len()) % 5;
        let d = 1 + next(99_999) as i128;
        let mut n = next(2 * 999 * d as u64) as i128 - 999 * d;
        if case % 7 == 0 {
            // A tie: halfway between two neighbours of a small bound.
            n = 2 * n + 1;
        }
        let (d, n) = if case % 7 == 0 { (2 * d, n) } else { (d, n) };
        let (n, d) = {
            let mut a = n.abs();
            let mut c = d;
            while c != 0 {
                (a, c) = (c, a % c);
            }
            (n / a.max(1), d / a.max(1))
        };
        let (p, q) = expected(n, d, bounds[b], method);
        let lit = if n < 0 {
            format!("(-{}__count_r)", show(-n))
        } else if n == 0 {
            "0".to_string()
        } else {
            format!("{}__count_r", show(n))
        };
        body += &format!(
            "    r{b}__count_r := ({lit} / {}__count_i).{}();\n    write_output(\"{{r{b}__count_r}}\\n\");\n",
            show(d),
            METHODS[method]
        );
        want += &format!("{p}/{q}\n");
    }
    let src = main_of(&(decls + &body));
    assert_eq!(run(&src).unwrap(), want);
}

/// A whole number as Lane writes it, grouped by threes (R105).
fn show(k: i128) -> String {
    let digits = k.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('_');
        }
        out.push(c);
    }
    out
}
