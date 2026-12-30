//! Tests of prover phase 2 (design notes 5.2a): the relational rules
//! (`ranges/relations.rs`), the exit condition after a loop, loop
//! invariants inferred for running sums and counters, `-- decreases`
//! required and proved (L0955), and checked narrowing (`narrow.rs`,
//! L0950 to L0954), each the same on the VM and natively.

use crate::tests::run_in;

fn codes(src: &str) -> Vec<&'static str> {
    crate::check_source(src).iter().map(|d| d.code).collect()
}

fn listing(src: &str) -> String {
    let (program, diags) = crate::front_end(src);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:?}"
    );
    crate::ranges::listing(&program.ranges, &|_| "main.lane".to_string())
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", std::env::temp_dir())
}

/// An index below a parameter that every call relates to an array's
/// length, a view whose length comes from a callee's `-- ensures`, and a
/// loop whose exit condition bounds what follows it.
const RELATIONS: &str = "constant CAP__COUNT_I := 4__count_i;
constant TEXT_LIMIT__COUNT_I := 400__count_i;

function line_length__count_i(text__text[]) range 0 .. TEXT_LIMIT__COUNT_I
-- ensures line_length__count_i <= text__text.used();
{
    constant NEWLINE__INDEX_I_N := text__text.find(\"\\n\");
    start context_end on NEWLINE__INDEX_I_N {
        null {
            return text__text.used();
        }
        not null {
            return NEWLINE__INDEX_I_N - first;
        }
    } end context_end;
} end line_length__count_i;

function xs__count_i(line__text[], length__count_i range 0 .. CAP__COUNT_I) range 0 .. CAP__COUNT_I {
    variable found__count_i range 0 .. CAP__COUNT_I := 0;
    variable index__count_i range ? := 0;
    start loop_scan if index__count_i < length__count_i {
        start context_x if line__text[first + index__count_i] == \"x\" {
            found__count_i := found__count_i + 1__count_i;
            leave context_x;
        } end context_x;
        index__count_i := index__count_i + 1__count_i;
        restart loop_scan;
    } end loop_scan;
    return found__count_i;
} end xs__count_i;

procedure main(void) {
    variable input__text[8__count_i] := \"axbx\\nxx\\n\";
    variable start__count_i range 0 .. 9__count_i := 0;
    start loop_lines if start__count_i < input__text.used() {
        constant LENGTH__COUNT_I := line_length__count_i(input__text[first + start__count_i .. last]);
        start context_long if LENGTH__COUNT_I > CAP__COUNT_I {
            return;
        } end context_long;
        write_output(\"{xs__count_i(input__text[first + start__count_i .. first + start__count_i + (LENGTH__COUNT_I - 1__count_i)], LENGTH__COUNT_I)}\");
        write_output(\"\\n\");
        start__count_i := start__count_i + LENGTH__COUNT_I + 1__count_i;
        restart loop_lines;
    } end loop_lines;
    return;
} end main;
";

#[test]
fn relations_prove_indices_views_and_stores() {
    assert_eq!(run(RELATIONS).unwrap(), "2\n2\n");
    let l = listing(RELATIONS);
    // `index < length`, and `length <= line.capacity()` at every call.
    assert!(
        l.contains("`length__count_i <= line__text.used()` at every call"),
        "{l}"
    );
    // The view's end, from `line_length`'s `-- ensures` (LN-600).
    assert!(l.contains("`line_length__count_i`'s `-- ensures"), "{l}");
    // The exit condition of `context_long` bounds `LENGTH__COUNT_I`, and
    // the counter `found__count_i` is bounded by the passes (an inferred
    // invariant); `start + LENGTH + 1` is at most the length plus 1.
    assert!(l.contains("an invariant inferred from its stores"), "{l}");
    assert!(
        l.contains("Overflow, division, and bounds checks (native code): 0 kept"),
        "{l}"
    );
    assert!(l.contains("Run-time range checks: 0 kept"), "{l}");
    // The postcondition itself is shown at every `return`.
    assert!(l.contains("shown    main.lane:5:"), "{l}");
}

/// A store a relation keeps in range: `remaining` is `n - used`, and
/// `used <= n`.
#[test]
fn a_relation_proves_a_store_in_range() {
    let src = "constant MAX__COUNT_I := 100__count_i;

function rest__count_i(n__count_i range 0 .. MAX__COUNT_I, used__count_i range 0 .. MAX__COUNT_I) range 0 .. MAX__COUNT_I {
    variable remaining__count_i range 0 .. MAX__COUNT_I := 0;
    start context_fits if used__count_i <= n__count_i {
        remaining__count_i := n__count_i - used__count_i;
        leave context_fits;
    } end context_fits;
    return remaining__count_i;
} end rest__count_i;

procedure main(void) {
    constant SEVEN__COUNT_I := 7__count_i;
    constant THREE__COUNT_I := 3__count_i;
    write_output(\"{rest__count_i(SEVEN__COUNT_I, THREE__COUNT_I)}\");
    write_output(\"{rest__count_i(THREE__COUNT_I, SEVEN__COUNT_I)}\");
    return;
} end main;
";
    assert_eq!(run(src).unwrap(), "40");
    let l = listing(src);
    assert!(l.contains("Run-time range checks: 0 kept"), "{l}");
    assert!(l.contains("by `used__count_i <= n__count_i`"), "{l}");
}

/// A loop measure proved, one not proved, and a loop that needs one.
const MEASURES: &str = "constant LIMIT__COUNT_I := 10__count_i;
constant THREE__COUNT_I := 3__count_i;

function down__count_i(n__count_i range 0 .. LIMIT__COUNT_I) range 0 .. LIMIT__COUNT_I {
    variable left__count_i range 0 .. LIMIT__COUNT_I := n__count_i;
    variable steps__count_i range 0 .. LIMIT__COUNT_I := 0;
    start loop_down if left__count_i > 0 {
        -- decreases left__count_i;
        left__count_i := left__count_i - 1__count_i;
        steps__count_i := minimum(steps__count_i + 1__count_i, LIMIT__COUNT_I);
        restart loop_down;
    } end loop_down;
    return steps__count_i;
} end down__count_i;

function bits__count_i(n__count_i range 0 .. LIMIT__COUNT_I) range 0 .. LIMIT__COUNT_I {
    variable left__count_i range 0 .. LIMIT__COUNT_I := n__count_i;
    variable digits__count_i range 0 .. LIMIT__COUNT_I := 0;
    start loop_bits if left__count_i > 0 {
        left__count_i := (left__count_i / THREE__COUNT_I).round_toward_zero();
        digits__count_i := minimum(digits__count_i + 1__count_i, LIMIT__COUNT_I);
        restart loop_bits;
    } end loop_bits;
    return digits__count_i;
} end bits__count_i;

procedure main(void) {
    constant SIX__COUNT_I := 6__count_i;
    write_output(\"{down__count_i(SIX__COUNT_I)}\");
    write_output(\"{bits__count_i(SIX__COUNT_I)}\");
    return;
} end main;
";

#[test]
fn loops_not_bounded_by_construction_need_a_measure() {
    assert_eq!(run(MEASURES).unwrap(), "62");
    // `loop_bits` has no bound the ranges find and no measure (LN-548).
    assert_eq!(codes(MEASURES), vec!["L0955"]);
    let l = listing(MEASURES);
    assert!(
        l.contains("shown    main.lane:8:9  loop measure of `down__count_i`"),
        "{l}"
    );
    assert!(l.contains("at most 11 passes"), "{l}");
    assert!(
        l.contains("no measure  main.lane:19:11  `loop_bits`"),
        "{l}"
    );
}

/// A narrowing in each shape, run on the VM and natively.
const NARROWING: &str = "constant LIMIT__COUNT_I := 120__count_i;
constant MIDDLE__COUNT_I := 50__count_i;
constant BELOW__COUNT_I := -5__count_i;
constant ABOVE__COUNT_I := 500__count_i;
constant SMALL__COUNT_I := 3__count_i;

function travel__count_i(raw__count_i range -32_768__count_i .. 32_767__count_i) range 0 .. 120__count_i {
    variable kept__count_i range 0 .. LIMIT__COUNT_I;
    start context_raw on narrow(raw__count_i to kept__count_i) {
        FITS__NARROWED {
            leave context_raw;
        }
        TOO_LOW__NARROWED, TOO_HIGH__NARROWED {
            kept__count_i := 0;
            leave context_raw;
        }
    } end context_raw;
    return kept__count_i;
} end travel__count_i;

function side__count_i(raw__count_i range -32_768__count_i .. 32_767__count_i) range -1__count_i .. 1__count_i {
    variable kept__count_i range 0 .. 10__count_i;
    start context_side on narrow(raw__count_i to kept__count_i) {
        TOO_LOW__NARROWED {
            return -1__count_i;
        }
        FITS__NARROWED {
            return 0;
        }
        TOO_HIGH__NARROWED {
            return 1__count_i;
        }
    } end context_side;
} end side__count_i;

procedure main(void) {
    write_output(\"{travel__count_i(MIDDLE__COUNT_I)}\");
    write_output(\"{travel__count_i(BELOW__COUNT_I)}\");
    write_output(\"{travel__count_i(ABOVE__COUNT_I)}\");
    write_output(\"\\n\");
    write_output(\"{side__count_i(-SMALL__COUNT_I)}\");
    write_output(\"{side__count_i(SMALL__COUNT_I)}\");
    write_output(\"{side__count_i(ABOVE__COUNT_I)}\");
    return;
} end main;
";

#[test]
fn narrowing_validates_into_the_destination() {
    assert_eq!(run(NARROWING).unwrap(), "5000\n-101");
    // The store in `FITS__NARROWED` needs no check: the compares are the
    // validation.
    let l = listing(NARROWING);
    assert!(l.contains("Run-time range checks: 0 kept"), "{l}");
}

#[test]
fn narrowing_is_refused_where_it_cant_work() {
    let wrap = |body: &str| {
        format!(
            "procedure main(void) {{
    constant RAW__COUNT_I := 7__count_i;
    variable raw__count_i_n range ? := null;
    variable kept__count_i range 0 .. 10__count_i;
    variable calc__count_i range ? := 0;
    variable other__metres_i range 0 .. 10__metres_i := 0;
{body}
    return;
}} end main;
"
        )
    };
    let shape = |value: &str, dest: &str, branches: &str| {
        wrap(&format!(
            "    start context_n on narrow({value} to {dest}) {{\n{branches}\n    }} end context_n;"
        ))
    };
    let all = "        FITS__NARROWED {\n            leave context_n;\n        }\n        TOO_LOW__NARROWED, TOO_HIGH__NARROWED {\n            leave context_n;\n        }";
    // A destination with no declared range, or a constant.
    assert!(codes(&shape("RAW__COUNT_I", "calc__count_i", all)).contains(&"L0950"));
    assert!(codes(&shape("RAW__COUNT_I", "RAW__COUNT_I", all)).contains(&"L0950"));
    // A nullable value, or a computed one.
    assert!(codes(&shape("raw__count_i_n", "kept__count_i", all)).contains(&"L0952"));
    assert!(codes(&shape("RAW__COUNT_I + 1__count_i", "kept__count_i", all)).contains(&"L0952"));
    // Another unit.
    let units = shape("RAW__COUNT_I", "other__metres_i", all);
    assert!(codes(&units).contains(&"L0953"));
    // A member missing, or `FITS__NARROWED` sharing a branch.
    let missing = "        FITS__NARROWED {\n            leave context_n;\n        }\n        TOO_LOW__NARROWED {\n            leave context_n;\n        }";
    assert!(codes(&shape("RAW__COUNT_I", "kept__count_i", missing)).contains(&"L0954"));
    let shared = "        FITS__NARROWED, TOO_LOW__NARROWED {\n            leave context_n;\n        }\n        TOO_HIGH__NARROWED {\n            leave context_n;\n        }";
    assert!(codes(&shape("RAW__COUNT_I", "kept__count_i", shared)).contains(&"L0954"));
}
