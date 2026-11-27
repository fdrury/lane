//! Tests of proof lines (LN-206): how they are lexed and parsed, what the
//! checker refuses, and what a development build runs, the same on the
//! VM and natively (`tests::run_in`).

use crate::tests::run_in;

fn codes(src: &str) -> Vec<&'static str> {
    crate::check_source(src).iter().map(|d| d.code).collect()
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", std::env::temp_dir())
}

/// Every proof line in its place: a function's contracts and `derives`,
/// a loop's measure and invariant, and a variable's predicate, one going
/// on over two lines.
const ALL_LINES: &str = "constant LIMIT__COUNT_I := 10;

function capped__count_i(x__count_i range 0 to 100, y__count_i range 0 to 100) range 0 to 100
-- requires x__count_i <= y__count_i;
-- ensures (capped__count_i <= y__count_i)
--     and (capped__count_i >= x__count_i);
-- derives capped__count_i from (x__count_i, y__count_i);
{
    return minimum(maximum(x__count_i, LIMIT__COUNT_I), y__count_i);
}

procedure main(void) {
    variable n__count_i range 0 to 10 := 0;
    -- invariant n__count_i <= LIMIT__COUNT_I;
    variable total__count_i range 0 to 1000 := 0;
    start context_count if n__count_i < LIMIT__COUNT_I {
        -- decreases LIMIT__COUNT_I - n__count_i;
        -- invariant total__count_i <= (n__count_i * LIMIT__COUNT_I);
        total__count_i := total__count_i + capped__count_i(n__count_i, LIMIT__COUNT_I);
        n__count_i := n__count_i + 1;
        restart context_count;
    } end context_count
    write_output(\"{total__count_i}\\n\");
    return;
}
";

#[test]
fn every_proof_line_parses_checks_and_runs() {
    assert_eq!(codes(ALL_LINES), Vec::<&str>::new());
    assert_eq!(run(ALL_LINES).unwrap(), "100\n");
}

#[test]
fn a_contract_without_its_mark_is_l0217() {
    let src = "procedure p(x__flag)\nrequires x__flag;\n{\n    return;\n}\n";
    assert_eq!(codes(src), vec!["L0217"]);
}

#[test]
fn a_proof_line_goes_on_only_with_its_mark() {
    let src =
        "procedure p(x__flag, y__flag)\n-- requires x__flag\n    and y__flag;\n{\n    return;\n}\n";
    assert!(codes(src).contains(&"L0112"), "{:?}", codes(src));
}

#[test]
fn proof_lines_where_none_belong_are_refused() {
    // After a statement.
    let src = "procedure main(void) {\n    variable n__count_i range 0 to 9 := 0;\n    n__count_i := 1;\n    -- invariant n__count_i < 9;\n    return;\n}\n";
    assert_eq!(codes(src), vec!["L0218"]);
    // A routine's line in a block.
    let src = "procedure main(void) {\n    -- requires true;\n    return;\n}\n";
    assert_eq!(codes(src), vec!["L0218"]);
    // `-- invariant` after a signature.
    let src = "procedure main(void)\n-- invariant true;\n{\n    return;\n}\n";
    assert_eq!(codes(src), vec!["L0218"]);
}

#[test]
fn a_loop_line_needs_the_one_block_of_a_loop() {
    // A function's body.
    let src = "procedure main(void) {\n    -- invariant true;\n    return;\n}\n";
    assert_eq!(codes(src), vec!["L0910"]);
    // A context that doesn't restart.
    let src = "procedure main(void) {\n    start context_once {\n        -- invariant true;\n        leave context_once;\n    } end context_once\n    return;\n}\n";
    assert_eq!(codes(src), vec!["L0910"]);
    // A loop with two arms.
    let src = "procedure main(void) {\n    variable n__count_i range 0 to 9 := 0;\n    start context_n if n__count_i < 1 {\n        -- invariant true;\n        n__count_i := n__count_i + 1;\n        restart context_n;\n    } else {\n        // done\n        leave context_n;\n    } end context_n\n    return;\n}\n";
    assert_eq!(codes(src), vec!["L0910"]);
}

#[test]
fn proof_line_types_and_effects_are_checked() {
    // A measure is a whole number.
    let src = "procedure main(void) {\n    variable n__count_i range 0 to 9 := 0;\n    start context_n if n__count_i < 1 {\n        -- decreases true;\n        n__count_i := n__count_i + 1;\n        restart context_n;\n    } end context_n\n    return;\n}\n";
    assert!(codes(src).contains(&"L0908"), "{:?}", codes(src));
    // A condition is a flag.
    let src = "procedure p(x__count_i range 0 to 9)\n-- requires x__count_i;\n{\n    return;\n}\n";
    assert!(!codes(src).is_empty());
    // No procedure in a proof line.
    let src = "procedure q__flag(void) {\n    return true;\n}\n\nprocedure p(void)\n-- requires q__flag();\n{\n    return;\n}\n";
    assert!(codes(src).contains(&"L0908"), "{:?}", codes(src));
}

#[test]
fn a_predicate_names_its_variable() {
    let src = "procedure main(void) {\n    variable n__count_i range 0 to 9 := 0;\n    -- invariant true;\n    write_output(n__count_i);\n    return;\n}\n";
    assert_eq!(codes(src), vec!["L0911"]);
}

#[test]
fn recursion_lines_are_read_then_refused() {
    let src = "constant MAX_DEPTH__COUNT_I := 8;\n\nfunction depth__count_i(d__count_i range 0 to 8) range 0 to 8\n-- recursion <= MAX_DEPTH__COUNT_I;\n-- decreases d__count_i;\n{\n    return d__count_i;\n}\n";
    assert_eq!(codes(src), vec!["L0912"]);
}

#[test]
fn a_false_loop_invariant_stops_the_program() {
    let src = "constant THREE__COUNT_I := 3;\nconstant TWO__COUNT_I := 2;\n\nprocedure main(void) {\n    variable n__count_i range 0 to 9 := 0;\n    start context_n if n__count_i < THREE__COUNT_I {\n        -- invariant n__count_i < TWO__COUNT_I;\n        n__count_i := n__count_i + 1;\n        restart context_n;\n    } end context_n\n    return;\n}\n";
    assert_eq!(run(src), Err(vec!["L1023"]));
}

#[test]
fn a_measure_that_doesnt_shrink_stops_the_program() {
    // Not smaller at the `restart`.
    let src = "constant TEN__COUNT_I := 10;\nconstant THREE__COUNT_I := 3;\n\nprocedure main(void) {\n    variable n__count_i range 0 to 9 := 0;\n    start context_n if n__count_i < THREE__COUNT_I {\n        -- decreases TEN__COUNT_I - (n__count_i * 0);\n        n__count_i := n__count_i + 1;\n        restart context_n;\n    } end context_n\n    return;\n}\n";
    assert_eq!(run(src), Err(vec!["L1024"]));
    // Below 0 as a pass starts.
    let src = "constant THREE__COUNT_I := 3;\n\nprocedure main(void) {\n    variable n__count_i range 0 to 9 := 0;\n    start context_n if n__count_i < THREE__COUNT_I {\n        -- decreases 1 - n__count_i;\n        n__count_i := n__count_i + 1;\n        restart context_n if n__count_i < THREE__COUNT_I;\n        leave context_n;\n    } end context_n\n    return;\n}\n";
    assert_eq!(run(src), Err(vec!["L1024"]));
    // A guarded restart that shrinks it runs.
    let src = "constant THREE__COUNT_I := 3;\n\nprocedure main(void) {\n    variable n__count_i range 0 to 9 := 0;\n    start context_n if n__count_i < THREE__COUNT_I {\n        -- decreases THREE__COUNT_I - n__count_i;\n        n__count_i := n__count_i + 1;\n        restart context_n if n__count_i < THREE__COUNT_I;\n        leave context_n;\n    } end context_n\n    write_output(\"{n__count_i}\\n\");\n    return;\n}\n";
    assert_eq!(run(src).unwrap(), "3\n");
}

#[test]
fn a_false_predicate_stops_the_program_after_the_store() {
    let src = "constant FOUR__COUNT_I := 4;\n\nprocedure main(void) {\n    variable n__count_i range 0 to 9 := 0;\n    -- invariant n__count_i < FOUR__COUNT_I;\n    n__count_i := n__count_i + 1;\n    write_output(\"{n__count_i}\\n\");\n    n__count_i := FOUR__COUNT_I;\n    write_output(\"not reached\\n\");\n    return;\n}\n";
    assert_eq!(run(src), Err(vec!["L1025"]));
}
