//! Tests of wrapping ranges (LN-028, `wrapping.rs`): headings and timers
//! on a circle, `+%`, `-%`, `*%`, `shortest_difference`, `to_plain`,
//! fixed-point circles, readings, the errors, and every check proved
//! absent. Each program runs on the VM and natively (`tests::run_in`,
//! which must agree to the byte), and a random sweep checks both against
//! arithmetic done here.

use crate::tests::{main_with, run_in};

fn units() -> Vec<crate::Recipe> {
    vec![crate::Recipe {
        file: "units.recipe".into(),
        source: "unit degrees;
unit metres;
unit ticks;
unit stamp_ticks is reading of ticks;
unit turns;

record ship {
    heading__degrees_i range 0 .. 359__degrees_i wrapping;
    speed__metres_i range 0 .. 100__metres_i;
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

/// The run-time range checks and the native overflow, division and
/// bounds checks a program keeps.
fn kept(src: &str) -> usize {
    let (p, d) = crate::front_end_with(src, &units());
    assert!(d.is_empty(), "{d:#?}");
    p.ranges.checks.iter().filter(|c| c.kept).count()
        + p.ranges.proofs.iter().filter(|c| c.proof.is_none()).count()
}

const HEADINGS: &str = "constant QUARTER__DEGREES_I := 90__degrees_i;
constant STEP__DEGREES_I := 7__degrees_i;

function turned__degrees_i(h__degrees_i range 0 .. 359__degrees_i wrapping, by__degrees_i range -1_000__degrees_i .. 1_000__degrees_i)
        range 0 .. 359__degrees_i wrapping {
    return h__degrees_i +% by__degrees_i;
} end turned__degrees_i;

procedure main(void) {
    variable h__degrees_i range 0 .. 359__degrees_i wrapping := 0;
    variable g__degrees_i range 0 .. 359__degrees_i wrapping := 0;
    variable s__degrees_i range -180__degrees_i .. 179__degrees_i wrapping := 0;
    variable d__degrees_i range -180__degrees_i .. 179__degrees_i := 0;
    variable p__degrees_i range 0 .. 359__degrees_i := 0;
    variable k__count_i range 0 .. 6__count_i wrapping := 0;
    variable boat__ship := ship {
        heading__degrees_i := 0,
        speed__metres_i := 0,
    };
    h__degrees_i := h__degrees_i -% QUARTER__DEGREES_I;
    write_output(\"{h__degrees_i}\\n\");
    g__degrees_i := h__degrees_i +% (QUARTER__DEGREES_I * 3__count_i);
    write_output(\"{g__degrees_i}\\n\");
    d__degrees_i := shortest_difference(g__degrees_i, h__degrees_i);
    write_output(\"{d__degrees_i}\\n\");
    d__degrees_i := shortest_difference(h__degrees_i, g__degrees_i);
    write_output(\"{d__degrees_i}\\n\");
    s__degrees_i := (s__degrees_i -% QUARTER__DEGREES_I) -% (QUARTER__DEGREES_I + STEP__DEGREES_I);
    write_output(\"{s__degrees_i}\\n\");
    p__degrees_i := to_plain(h__degrees_i);
    write_output(\"{p__degrees_i}\\n\");
    h__degrees_i := turned__degrees_i(h__degrees_i, -1_000__degrees_i);
    write_output(\"{h__degrees_i}\\n\");
    k__count_i := k__count_i -% 1__count_i;
    k__count_i := k__count_i *% 3__count_i;
    k__count_i := k__count_i *% k__count_i;
    write_output(\"{k__count_i}\\n\");
    boat__ship.heading__degrees_i := boat__ship.heading__degrees_i -% STEP__DEGREES_I;
    write_output(\"{boat__ship.heading__degrees_i}\\n\");
    p__degrees_i := h__degrees_i.to_plain();
    start context_same if h__degrees_i == boat__ship.heading__degrees_i {
        write_output(\"same\\n\");
        leave context_same;
    } end context_same;
    return;
} end main;
";

#[test]
fn headings_wrap_on_the_vm_and_natively() {
    assert_eq!(
        run(HEADINGS).unwrap(),
        "270\n180\n-90\n90\n173\n270\n350\n2\n353\n"
    );
}

#[test]
fn wrapping_arithmetic_has_no_checks_left() {
    // Every step of `+%`, `-%`, `*%` and `shortest_difference` is proved
    // inside 64 bits, and each result inside its circle (R100).
    assert_eq!(kept(HEADINGS), 0);
}

#[test]
fn a_timer_reading_wraps_and_two_readings_give_a_difference() {
    // R101 on a circle: a reading minus a difference is a reading, and a
    // reading minus a reading a difference, here across the wrap.
    let src = main_with(
        "    variable then__stamp_ticks_i range 0 .. 4_294_967_295__stamp_ticks_i wrapping := 0;
    variable now__stamp_ticks_i range 0 .. 4_294_967_295__stamp_ticks_i wrapping := 0;
    variable gone__ticks_i range 0 .. 4_294_967_295__ticks_i wrapping := 0;
    variable late__ticks_i range -2_147_483_648__ticks_i .. 2_147_483_647__ticks_i := 0;
    then__stamp_ticks_i := then__stamp_ticks_i -% 5__ticks_i;
    now__stamp_ticks_i := now__stamp_ticks_i +% 12__ticks_i;
    gone__ticks_i := now__stamp_ticks_i -% then__stamp_ticks_i;
    late__ticks_i := shortest_difference(then__stamp_ticks_i, now__stamp_ticks_i);
    write_output(\"{then__stamp_ticks_i} {now__stamp_ticks_i} {gone__ticks_i} {late__ticks_i}\\n\");
",
    );
    assert_eq!(run(&src).unwrap(), "4294967291 12 17 -17\n");
    assert_eq!(kept(&src), 0);
}

#[test]
fn fixed_point_circles_and_arrays_on_a_circle() {
    let src = main_with(
        "    variable h__degrees_q range 0.0 .. 359.99__degrees_q wrapping delta 0.01 := 0;
    variable t__turns_q range 0.0 .. 0.937_5__turns_q wrapping delta 1/16 := 0;
    variable d__degrees_q range -180.0__degrees_q .. 179.99__degrees_q delta 0.01 := 0;
    variable a__degrees_i[3__count_i] range 0 .. 359__degrees_i wrapping := {
        10__degrees_i,
        350__degrees_i,
        0,
    };
    variable p__degrees_i range 0 .. 359__degrees_i := 0;
    h__degrees_q := h__degrees_q -% 0.25__degrees_q;
    write_output(\"{h__degrees_q}\\n\");
    t__turns_q := t__turns_q -% 0.125__turns_q;
    t__turns_q := t__turns_q +% 0.25__turns_q;
    write_output(\"{t__turns_q}\\n\");
    d__degrees_q := shortest_difference(h__degrees_q, 10.5__degrees_q);
    write_output(\"{d__degrees_q}\\n\");
    start loop_each for x__degrees_i in a__degrees_i {
        p__degrees_i := to_plain(x__degrees_i +% 20__degrees_i);
        write_output(\"{p__degrees_i}\\n\");
        restart loop_each;
    } end loop_each;
    a__degrees_i[last] := a__degrees_i[last] -% a__degrees_i[first];
    write_output(\"{a__degrees_i[last]}\\n\");
",
    );
    assert_eq!(
        run(&src).unwrap(),
        "359.75\n0.1250\n-10.75\n30\n10\n20\n350\n"
    );
    assert_eq!(kept(&src), 0);
}

#[test]
fn a_plain_number_stored_on_a_circle_is_checked_not_wrapped() {
    // Storing a plain number on a circle is a store into a range: it
    // never wraps, and one outside stops the program (L1020).
    let src = "function heading__degrees_i(n__degrees_i range 0 .. 1_000__degrees_i) range 0 .. 359__degrees_i wrapping {
    return n__degrees_i;
} end heading__degrees_i;

procedure main(void) {
    constant FAR__DEGREES_I := 400__degrees_i;
    variable h__degrees_i range 0 .. 359__degrees_i wrapping := heading__degrees_i(FAR__DEGREES_I);
    write_output(\"{h__degrees_i}\\n\");
    return;
} end main;
";
    assert_eq!(run(src).unwrap_err(), ["L1020"]);
}

// ----- the errors ---------------------------------------------------------

#[test]
fn a_wrapping_range_goes_only_on_numbers_that_cant_be_null() {
    assert_eq!(
        codes(&main_with(
            "    variable n__degrees_i_n range 0 .. 359__degrees_i wrapping := null;\n    write_output(\"{n__degrees_i_n}\\n\");\n"
        )),
        ["L1280"]
    );
}

#[test]
fn a_circle_has_two_values_or_more_and_fits_64_bits() {
    assert_eq!(
        codes(&main_with(
            "    variable n__degrees_i range 5__degrees_i .. 5__degrees_i wrapping := 5__degrees_i;\n    write_output(\"{n__degrees_i}\\n\");\n"
        )),
        ["L1281"]
    );
    assert_eq!(
        codes(&main_with(
            "    variable n__ticks_i range 0 .. 9_223_372_036_854_775_807__ticks_i wrapping := 0;\n    write_output(\"{n__ticks_i}\\n\");\n"
        )),
        ["L1281"]
    );
}

#[test]
fn plain_arithmetic_and_orders_on_a_circle_are_errors() {
    for (expr, store) in [
        ("h__degrees_i + 1__degrees_i", "p__degrees_i"),
        ("-h__degrees_i", "p__degrees_i"),
        ("minimum(h__degrees_i, p__degrees_i)", "p__degrees_i"),
        ("h__degrees_i < p__degrees_i", "z__flag"),
    ] {
        let src = main_with(&format!(
            "    variable h__degrees_i range 0 .. 359__degrees_i wrapping := 0;
    variable p__degrees_i range 0 .. 359__degrees_i := 0;
    variable z__flag := false;
    {store} := {expr};
    start context_z if z__flag {{
        write_output(\"{{p__degrees_i}}\\n\");
        leave context_z;
    }} end context_z;
"
        ));
        assert_eq!(codes(&src), ["L1282"], "{expr}");
    }
}

#[test]
fn a_wrapping_value_leaves_its_circle_only_by_to_plain() {
    let body = |stmt: &str| {
        format!(
            "function plain__degrees_i(p__degrees_i range 0 .. 359__degrees_i) range 0 .. 359__degrees_i {{
    return p__degrees_i;
}} end plain__degrees_i;

{}",
            main_with(&format!(
                "    variable h__degrees_i range 0 .. 359__degrees_i wrapping := 0;
    variable p__degrees_i range 0 .. 359__degrees_i := 0;
    {stmt}
    write_output(\"{{p__degrees_i}}\\n\");
"
            ))
        )
    };
    assert_eq!(codes(&body("p__degrees_i := h__degrees_i;")), ["L1283"]);
    assert_eq!(
        codes(&body("p__degrees_i := plain__degrees_i(h__degrees_i);")),
        ["L1283"]
    );
    assert!(codes(&body(
        "p__degrees_i := plain__degrees_i(to_plain(h__degrees_i));"
    ))
    .is_empty());
}

#[test]
fn two_circles_never_meet_in_one_operation() {
    let src = main_with(
        "    variable h__degrees_i range 0 .. 359__degrees_i wrapping := 0;
    variable g__degrees_i range 0 .. 99__degrees_i wrapping := 0;
    h__degrees_i := h__degrees_i +% g__degrees_i;
    write_output(\"{h__degrees_i}\\n\");
",
    );
    assert_eq!(codes(&src), ["L1284"]);
}

#[test]
fn a_product_on_a_large_or_fixed_point_circle_is_refused() {
    let large = main_with(
        "    variable t__ticks_i range 0 .. 4_294_967_295__ticks_i wrapping := 0;
    t__ticks_i := t__ticks_i *% 3__count_i;
    write_output(\"{t__ticks_i}\\n\");
",
    );
    assert_eq!(codes(&large), ["L1285"]);
    let fixed = main_with(
        "    variable h__degrees_q range 0.0 .. 359.99__degrees_q wrapping delta 0.01 := 0;
    h__degrees_q := h__degrees_q *% 3__count_i;
    write_output(\"{h__degrees_q}\\n\");
",
    );
    assert_eq!(codes(&fixed), ["L1285"]);
}

#[test]
fn to_plain_and_shortest_difference_need_a_circle() {
    let src = main_with(
        "    variable p__degrees_i range 0 .. 359__degrees_i := 0;
    p__degrees_i := to_plain(p__degrees_i);
    write_output(\"{p__degrees_i}\\n\");
",
    );
    assert_eq!(codes(&src), ["L1286"]);
    let two = main_with(
        "    variable p__degrees_i range -1_000__degrees_i .. 1_000__degrees_i := 0;
    p__degrees_i := shortest_difference(p__degrees_i, p__degrees_i);
    write_output(\"{p__degrees_i}\\n\");
",
    );
    assert_eq!(codes(&two), ["L1286"]);
}

#[test]
fn wrapping_arithmetic_on_a_whole_array_is_not_built() {
    let src = main_with(
        "    variable a__degrees_i[2__count_i] range 0 .. 359__degrees_i wrapping := { all := 0 };
    a__degrees_i := a__degrees_i +% 1__degrees_i;
    write_output(\"{a__degrees_i[first]}\\n\");
",
    );
    assert_eq!(codes(&src), ["L1287"]);
}

#[test]
fn two_readings_on_a_circle_never_add() {
    let src = main_with(
        "    variable a__stamp_ticks_i range 0 .. 99__stamp_ticks_i wrapping := 0;
    a__stamp_ticks_i := a__stamp_ticks_i +% a__stamp_ticks_i;
    write_output(\"{a__stamp_ticks_i}\\n\");
",
    );
    assert_eq!(codes(&src), ["L1288"]);
}

#[test]
fn wrapping_is_written_before_the_delta() {
    let src = main_with(
        "    variable h__degrees_q range 0.0 .. 359.99__degrees_q delta 0.01 wrapping := 0;
    write_output(\"{h__degrees_q}\\n\");
",
    );
    assert_eq!(codes(&src), ["L1289"]);
}

// ----- a random sweep against arithmetic done here -------------------------

/// The value of `a op b` on the circle `low ..= high`.
fn on_circle(low: i128, high: i128, v: i128) -> i128 {
    low + (v - low).rem_euclid(high - low + 1)
}

#[test]
fn random_wrapping_arithmetic_matches_exact_arithmetic() {
    // Each program walks a value round a random circle with random
    // steps, `+%`, `-%` and `*%`, and its shortest differences; the VM and
    // native code must give what exact arithmetic gives.
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = |n: i128| -> i128 {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        i128::from(seed >> 11) % n
    };
    let shapes: [(i128, i128); 6] = [
        (0, 359),
        (-180, 179),
        (0, 6),
        (1, 12),
        (-5, 1_000_003),
        (0, 4_294_967_295),
    ];
    for (low, high) in shapes {
        let m = high - low + 1;
        let lit = |k: i128| {
            if k == 0 {
                "0".to_string()
            } else {
                format!("{}__count_i", show(k))
            }
        };
        let mut body = format!(
            "    variable x__count_i range {} .. {} wrapping := {};
    variable y__count_i range {} .. {} wrapping := {};
    variable d__count_i range ? := 0;
",
            lit(low),
            lit(high),
            lit(low),
            lit(low),
            lit(high),
            lit(high),
        );
        let (mut x, mut y) = (low, high);
        let mut want = String::new();
        for _ in 0..24 {
            let k = next(2_000_001) - 1_000_000;
            match next(if m <= super::wrapping::MOST_PRODUCT {
                6
            } else {
                5
            }) {
                0 => {
                    x = on_circle(low, high, x + k);
                    body.push_str(&format!("    x__count_i := x__count_i +% {};\n", lit(k)));
                }
                1 => {
                    x = on_circle(low, high, x - k);
                    body.push_str(&format!("    x__count_i := x__count_i -% {};\n", lit(k)));
                }
                2 => {
                    y = on_circle(low, high, x + y);
                    body.push_str("    y__count_i := x__count_i +% y__count_i;\n");
                }
                3 => {
                    y = on_circle(low, high, k - y);
                    body.push_str(&format!("    y__count_i := {} -% y__count_i;\n", lit(k)));
                }
                4 => {
                    let h = m / 2;
                    let d = (x - y + h).rem_euclid(m) - h;
                    want.push_str(&format!("d {d}\n"));
                    body.push_str(
                        "    d__count_i := shortest_difference(x__count_i, y__count_i);\n    write_output(\"d {d__count_i}\\n\");\n",
                    );
                    continue;
                }
                _ => {
                    x = on_circle(low, high, x * y);
                    body.push_str("    x__count_i := x__count_i *% y__count_i;\n");
                }
            }
            want.push_str(&format!("{x} {y}\n"));
            body.push_str("    write_output(\"{x__count_i} {y__count_i}\\n\");\n");
        }
        let src = main_with(&body);
        assert_eq!(run(&src).unwrap(), want, "{src}");
    }
}

/// A whole number as Lane writes it, grouped by threes.
fn show(k: i128) -> String {
    let digits = crate::lexer::show_int(&k.unsigned_abs().to_string());
    if k < 0 {
        format!("-{digits}")
    } else {
        digits
    }
}
