//! Tests of procedures that give a result (R37, LN-252), the main procedure's exit
//! status (LN-197), and bytes (LN-246): the checker's rules, and the same
//! results on the VM and natively (`tests::run_in`; on Linux too in
//! `native/differential.rs`).

use crate::tests::run_in;
use crate::Recipe;

pub(crate) const PROCEDURE_TYPES: &str = "unit metres;
unit centimetres equals 1/100 * metres;
record tally {
    seen__count_i range 0 .. 1_000__count_i;
    last__count_i range 0 .. 1_000__count_i;
}
outcome taken {
    TAKEN__TAKEN gives (items__count_i[3__count_i] range 0 .. 1_000__count_i, taken__count_i range 1__count_i .. 3__count_i),
    EMPTY__TAKEN,
}
";

pub(crate) fn procedure_types() -> Vec<Recipe> {
    vec![Recipe {
        file: "procedures.recipe".into(),
        source: PROCEDURE_TYPES.into(),
    }]
}

/// Procedures giving a number with a range and a unit, a record, an
/// outcome with two payloads (one an array), an array, and a nullable
/// number; read as a declaration's, an assignment's, and a `return`'s whole
/// value, in method form, and discarded with `null :=`. Each prints, so
/// the order of effects shows.
pub(crate) const PROCEDURE_RESULTS: &str = "constant LIMIT__COUNT_I := 1_000__count_i;
constant SEVEN__COUNT_I := 7__count_i;
constant HALF__METRES_I := 2__metres_i;

// A distance read from the outside world (printed, as an effect).
procedure measured__centimetres_i(n__count_i range 0 .. 9__count_i) range 0 .. 900__centimetres_i {
    write_output(\"{n__count_i}\\n\");
    return n__count_i * HALF__METRES_I;
} end measured__centimetres_i;

// A procedure gives the result of another as its own.
procedure doubled__centimetres_i(n__count_i range 0 .. 9__count_i) range 0 .. 900__centimetres_i {
    return measured__centimetres_i(n__count_i);
} end doubled__centimetres_i;

procedure counted__tally(tally__tally, n__count_i range 0 .. 1_000__count_i) {
    write_output(\"count\\n\");
    return tally {
        seen__count_i := minimum(tally__tally.seen__count_i + 1__count_i, LIMIT__COUNT_I),
        last__count_i := n__count_i,
    };
} end counted__tally;

procedure take__taken(n__count_i range 0 .. 3__count_i) {
    variable items__count_i[3__count_i] range 0 .. 1_000__count_i := { all := 0 };
    write_output(\"take\\n\");
    return EMPTY__TAKEN if n__count_i == 0;
    items__count_i[first] := SEVEN__COUNT_I;
    return TAKEN__TAKEN(items__count_i, n__count_i);
} end take__taken;

procedure squares__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 81__count_i {
    variable out__count_i[3__count_i] range 0 .. 81__count_i := { all := 0 };
    write_output(\"squares\\n\");
    out__count_i[first] := n__count_i * n__count_i;
    out__count_i[last] := n__count_i;
    return out__count_i;
} end squares__count_i;

procedure found__count_i_n(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {
    write_output(\"find\\n\");
    return null if n__count_i == 0;
    return n__count_i;
} end found__count_i_n;

procedure main(void) {
    constant THREE__COUNT_I := 3__count_i;
    variable length__metres_i range 0 .. 9__metres_i := measured__centimetres_i(THREE__COUNT_I).round_toward_zero();
    variable tally__tally := tally {
        seen__count_i := 0,
        last__count_i := 0,
    };
    variable got__taken := take__taken(0);
    variable table__count_i[3__count_i] range 0 .. 81__count_i := squares__count_i(THREE__COUNT_I);
    variable spot__count_i_n range 0 .. 9__count_i := found__count_i_n(0);
    write_output(\"{length__metres_i}\\n\");
    tally__tally := tally__tally.counted__tally(SEVEN__COUNT_I);
    tally__tally := counted__tally(tally__tally, THREE__COUNT_I);
    write_output(\"{tally__tally.seen__count_i}\\n\");
    write_output(\"{tally__tally.last__count_i}\\n\");
    null := doubled__centimetres_i(1__count_i);
    got__taken := take__taken(1__count_i);
    start context_taken on got__taken {
        TAKEN__TAKEN {
            write_output(\"{got__taken.items__count_i[first]}\");
            write_output(\"\\n\");
            write_output(\"{got__taken.taken__count_i}\\n\");
            leave context_taken;
        }
        EMPTY__TAKEN {
            write_output(\"empty\\n\");
            leave context_taken;
        }
    } end context_taken;
    write_output(\"{table__count_i[first]}\");
    write_output(\"\\n\");
    start context_shown_28 if spot__count_i_n is null {
        write_output(\"true\\n\");
        leave context_shown_28;
    } else {
        write_output(\"false\\n\");
        leave context_shown_28;
    } end context_shown_28;
    spot__count_i_n := found__count_i_n(THREE__COUNT_I);
    start context_shown_28_2 if spot__count_i_n is null {
        write_output(\"true\\n\");
        leave context_shown_28_2;
    } else {
        write_output(\"false\\n\");
        leave context_shown_28_2;
    } end context_shown_28_2;
    return;
} end main;
";

pub(crate) const PROCEDURE_RESULTS_OUTPUT: &str =
    "3\ntake\nsquares\nfind\n6\ncount\ncount\n2\n3\n1\ntake\n7\n1\n9\ntrue\nfind\nfalse\n";

fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end_with(src, &procedure_types())
        .1
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| d.code)
        .collect()
}

#[test]
fn procedures_give_results_on_both_engines() {
    let out = run_in(
        &procedure_types(),
        PROCEDURE_RESULTS,
        "main",
        std::path::PathBuf::from("."),
    );
    assert_eq!(out.unwrap(), PROCEDURE_RESULTS_OUTPUT);
}

#[test]
fn a_procedure_result_is_a_whole_value() {
    let with = |body: &str| {
        format!(
            "procedure next__count_i(void) range 0 .. 9__count_i {{
    write_output(\"1\\n\");
    return 1__count_i;
}} end next__count_i;

procedure quiet(void) {{
    return;
}} end quiet;

function twice__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 18__count_i {{
    return n__count_i + n__count_i;
}} end twice__count_i;

procedure main(void) {{
    variable n__count_i range 0 .. 99__count_i := 0;
{body}    return;
}} end main;
"
        )
    };
    // Inside a larger expression, a condition, an argument: one effect per
    // statement, in plain order (L0630).
    for body in [
        "    n__count_i := next__count_i() + 1__count_i;\n",
        "    start context_x if next__count_i() > 0 {\n        leave context_x;\n    } end context_x;\n",
        "    n__count_i := twice__count_i(next__count_i());\n",
        "    write_output(\"{next__count_i()}\");\n",
        "    return if next__count_i() == 0;\n",
    ] {
        assert_eq!(codes(&with(body)), ["L0630"], "{body}");
    }
    // Dropped silently (L0612); discarded on purpose it is fine.
    assert_eq!(codes(&with("    next__count_i();\n")), ["L0612"]);
    assert!(codes(&with("    null := next__count_i();\n")).is_empty());
    // A procedure with no unit gives nothing (L0611, L0817).
    assert_eq!(codes(&with("    n__count_i := quiet();\n")), ["L0611"]);
    assert_eq!(codes(&with("    null := quiet();\n")), ["L0817"]);
    // The whole value of a declaration, an assignment, and a `return`.
    assert!(codes(&with(
        "    n__count_i := next__count_i();\n    write_output(\"{n__count_i}\\n\");\n"
    ))
    .is_empty());
    // A function stays pure: it can't call a procedure (L0622).
    let pure = "procedure next__count_i(void) range 0 .. 9__count_i {
    write_output(\"1\\n\");
    return 1__count_i;
} end next__count_i;

function pure__count_i(void) range 0 .. 9__count_i {
    variable n__count_i range 0 .. 9__count_i := next__count_i();
    return n__count_i;
} end pure__count_i;
";
    assert_eq!(codes(pure), ["L0622"]);
}

#[test]
fn procedure_results_keep_units_and_ranges() {
    // A unit mismatch on a procedure's result (L0713), and a result out of
    // its declared range stops (L1020), as for functions.
    let units = "unit metres;
procedure main(void) {
    variable n__count_i range 0 .. 9__count_i := far__metres_i();
    write_output(\"{n__count_i}\\n\");
    return;
} end main;

procedure far__metres_i(void) range 0 .. 9__metres_i {
    return 1__metres_i;
} end far__metres_i;
";
    assert!(codes(units).contains(&"L0713"), "{:?}", codes(units));
    let range = "procedure main(void) {
    variable n__count_i range 0 .. 9__count_i := small__count_i(argument_count());
    write_output(\"{n__count_i}\\n\");
    return;
} end main;

procedure small__count_i(n__count_i range 0 .. 2_147_483_647__count_i) range 0 .. 1__count_i {
    return n__count_i;
} end small__count_i;
";
    let out = run_in(&[], range, "main", std::path::PathBuf::from("."));
    assert_eq!(out, Ok("0\n".to_string()));
}

#[test]
fn outcomes_give_several_values() {
    // A member with two payloads takes both, in order (L0830).
    let one = "procedure main(void) {
    variable t__taken := TAKEN__TAKEN(1__count_i);
    write_output(t__taken == EMPTY__TAKEN);
    return;
} end main;
";
    assert!(codes(one).contains(&"L0830"), "{:?}", codes(one));
    // Payloads are read only in their member's branch (L0831).
    let outside = "procedure main(void) {
    variable t__taken := EMPTY__TAKEN;
    write_output(\"{t__taken.taken__count_i}\\n\");
    return;
} end main;
";
    assert_eq!(codes(outside), ["L0831"]);
}
