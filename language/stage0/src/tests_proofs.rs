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

/// The ranges' verdicts on the contracts of `src`: (kind, line, shown).
fn contracts(src: &str) -> Vec<(&'static str, u32, bool)> {
    // A call not shown is an error (L0909, LN-601); the verdicts are
    // what these tests read.
    crate::ranges::allow_unshown_here(true);
    let (program, diags) = crate::front_end(src);
    crate::ranges::allow_unshown_here(false);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:?}"
    );
    let mut out: Vec<(&'static str, u32, bool)> = program
        .ranges
        .contracts
        .iter()
        .map(|c| {
            let kind = match c.kind {
                crate::ranges::ContractKind::Requires => "requires",
                crate::ranges::ContractKind::Ensures => "ensures",
                crate::ranges::ContractKind::Measure => "measure",
                crate::ranges::ContractKind::Depth => "depth",
                crate::ranges::ContractKind::Decreases => "decreases",
                crate::ranges::ContractKind::Invariant => "invariant",
                crate::ranges::ContractKind::Predicate => "predicate",
            };
            (kind, c.span.line, c.proof.is_some())
        })
        .collect();
    out.sort();
    out
}

/// The errors a proven build of `src` (from `main`) reports, by code.
fn proven_codes(src: &str) -> Vec<&'static str> {
    let (program, _) = crate::front_end(src);
    let files = vec![("main.lane".to_string(), src.to_string())];
    let lowered = crate::native::proven_program(&program);
    let built = crate::native::codegen::build_files_for(
        &lowered,
        "main",
        files,
        crate::native::target::Target::WindowsX64,
    )
    .unwrap();
    let mut codes: Vec<&'static str> = crate::native::certify_output(&built, &program, "main")
        .map(|(d, _)| d.iter().map(|d| d.code).collect())
        .unwrap_or_default();
    codes.sort();
    codes.dedup();
    codes
}

/// A precondition the ranges show at one call and not at the other, and
/// a postcondition they show at the `return`.
const CALLS: &str = "constant LIMIT__COUNT_I := 10__count_i;
constant TWO__COUNT_I := 2__count_i;

function half__count_i(x__count_i range 0 .. 100__count_i) range 0 .. 50__count_i
-- requires x__count_i <= LIMIT__COUNT_I;
-- ensures half__count_i <= LIMIT__COUNT_I;
{
    return (x__count_i / TWO__COUNT_I).round_toward_zero();
} end half__count_i;

procedure main(void) {
    constant SMALL__COUNT_I := 4__count_i;
    variable n__count_i range 0 .. 100__count_i := 0;
    write_output(\"{half__count_i(SMALL__COUNT_I)}\");
    n__count_i := LIMIT__COUNT_I * TWO__COUNT_I;
    write_output(\"{half__count_i(n__count_i)}\");
    return;
} end main;
";

#[test]
fn requires_is_shown_at_each_call_by_the_ranges() {
    assert_eq!(
        contracts(CALLS),
        vec![
            ("ensures", 6, true),
            ("requires", 14, true),
            ("requires", 16, false),
        ]
    );
    // Every build refuses the call nothing shows (L0909, LN-601).
    assert_eq!(run(CALLS), Err(vec!["L0909"]));
    // With that error off, a development build still checks the line when
    // the callee runs (R110); a proven build proves the postcondition, so
    // no L0917.
    crate::ranges::allow_unshown_here(true);
    assert_eq!(run(CALLS), Err(vec!["L1013"]));
    let codes = proven_codes(CALLS);
    crate::ranges::allow_unshown_here(false);
    assert!(!codes.contains(&"L0917"), "{codes:?}");
}

/// `first` decides by `b`, so its result is derived from `b` by control.
const FLOWS: &str = "function chosen__count_i(a__count_i range 0 .. 9__count_i, b__count_i range 0 .. 9__count_i, pick__flag) range 0 .. 9__count_i
-- derives chosen__count_i from (a__count_i, b__count_i, pick__flag);
{
    return a__count_i if pick__flag;
    return b__count_i;
} end chosen__count_i;

function first__count_i(a__count_i range 0 .. 9__count_i, b__count_i range 0 .. 9__count_i) range 0 .. 9__count_i
-- derives first__count_i from (a__count_i);
{
    return chosen__count_i(a__count_i, a__count_i, b__count_i > 1__count_i);
} end first__count_i;

procedure main(void) {
    write_output(\"{first__count_i(1__count_i, 1__count_i)}\");
    return;
} end main;
";

#[test]
fn derives_lines_are_checked_against_the_flow() {
    assert_eq!(codes(FLOWS), vec!["L0914"]);
    let fixed = FLOWS.replace(
        "-- derives first__count_i from (a__count_i);",
        "-- derives first__count_i from (a__count_i, b__count_i);",
    );
    assert_eq!(codes(&fixed), Vec::<&str>::new());
    // Listed but never used: a warning.
    let wide = fixed.replace(
        "-- derives chosen__count_i from (a__count_i, b__count_i, pick__flag);",
        "-- derives chosen__count_i from (a__count_i, b__count_i, pick__flag);\n-- ensures chosen__count_i >= 0;",
    );
    assert_eq!(codes(&wide), Vec::<&str>::new());
    let wide = fixed.replace(
        "first__count_i(a__count_i range 0 .. 9__count_i, b__count_i range 0 .. 9__count_i)",
        "first__count_i(a__count_i range 0 .. 9__count_i, b__count_i range 0 .. 9__count_i, c__flag)",
    );
    let wide = wide
        .replace(
            "from (a__count_i, b__count_i);",
            "from (a__count_i, b__count_i, c__flag);",
        )
        .replace(
            "first__count_i(1__count_i, 1__count_i)",
            "first__count_i(1__count_i, 1__count_i, true)",
        );
    assert_eq!(codes(&wide), vec!["L0915"]);
    // Not a parameter.
    let bad = fixed.replace(
        "from (a__count_i, b__count_i);",
        "from (a__count_i, z__count_i);",
    );
    assert_eq!(codes(&bad), vec!["L0913"]);
    // A result derived from nothing.
    let void = "function k__count_i(a__count_i range 0 .. 9__count_i) range 0 .. 9__count_i\n-- derives k__count_i from (void);\n{\n    return 0;\n} end k__count_i;\n";
    assert_eq!(codes(void), Vec::<&str>::new());
}

#[test]
fn lane_flow_prints_every_routine() {
    let src = FLOWS.replace("-- derives first__count_i from (a__count_i);\n", "");
    let (program, _) = crate::front_end(&src);
    let (flows, diags) = crate::flow::analyse(&program);
    assert!(diags.is_empty(), "{diags:?}");
    let text = crate::flow::report(&flows, &|_| "main.lane".to_string());
    assert!(
        text.contains(
            "chosen__count_i derives from (a__count_i, b__count_i, pick__flag)  [written, checked]"
        ),
        "{text}"
    );
    assert!(
        text.contains("first__count_i derives from (a__count_i, b__count_i)\n"),
        "{text}"
    );
    assert!(text.contains("procedure main: no result"), "{text}");
}

#[test]
fn a_proven_build_has_no_code_for_proof_lines() {
    // The loop's lines and the predicate are refused (L0917); the contract
    // checks are gone from the code, and the precondition is shown at its
    // call.
    let codes = proven_codes(ALL_LINES);
    assert!(codes.contains(&"L0917"), "{codes:?}");
    assert!(!codes.contains(&"L0909"), "{codes:?}");
}

/// Every proof line in its place: a function's contracts and `derives`,
/// a loop's measure and invariant, and a variable's predicate, one going
/// on over two lines.
const ALL_LINES: &str = "constant LIMIT__COUNT_I := 10__count_i;

function capped__count_i(x__count_i range 0 .. 100__count_i, y__count_i range 0 .. 100__count_i) range 0 .. 100__count_i
-- requires x__count_i <= y__count_i;
-- ensures (capped__count_i <= y__count_i)
--     and (capped__count_i >= x__count_i);
-- derives capped__count_i from (x__count_i, y__count_i);
{
    return minimum(maximum(x__count_i, LIMIT__COUNT_I), y__count_i);
} end capped__count_i;

procedure main(void) {
    variable n__count_i range 0 .. 10__count_i := 0;
    -- invariant n__count_i <= LIMIT__COUNT_I;
    variable total__count_i range 0 .. 1_000__count_i := 0;
    start loop_count if n__count_i < LIMIT__COUNT_I {
        -- decreases LIMIT__COUNT_I - n__count_i;
        -- invariant total__count_i <= (n__count_i * LIMIT__COUNT_I);
        total__count_i := total__count_i + capped__count_i(n__count_i, LIMIT__COUNT_I);
        n__count_i := n__count_i + 1__count_i;
        restart loop_count;
    } end loop_count;
    write_output(\"{total__count_i}\\n\");
    return;
} end main;
";

#[test]
fn every_proof_line_parses_checks_and_runs() {
    assert_eq!(codes(ALL_LINES), Vec::<&str>::new());
    assert_eq!(run(ALL_LINES).unwrap(), "100\n");
}

#[test]
fn a_contract_without_its_mark_is_l0217() {
    let src = "procedure p(x__flag)\nrequires x__flag;\n{\n    return;\n} end p;\n";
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
    let src = "procedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 0;\n    n__count_i := 1__count_i;\n    -- invariant n__count_i < 9;\n    return;\n} end main;\n";
    assert_eq!(codes(src), vec!["L0218"]);
    // A routine's line in a block.
    let src = "procedure main(void) {\n    -- requires true;\n    return;\n} end main;\n";
    assert_eq!(codes(src), vec!["L0218"]);
    // `-- invariant` after a signature.
    let src = "procedure main(void)\n-- invariant true;\n{\n    return;\n} end main;\n";
    assert_eq!(codes(src), vec!["L0218"]);
}

#[test]
fn a_loop_line_needs_the_one_block_of_a_loop() {
    // A function's body.
    let src = "procedure main(void) {\n    -- invariant true;\n    return;\n} end main;\n";
    assert_eq!(codes(src), vec!["L0910"]);
    // A context that doesn't restart.
    let src = "procedure main(void) {\n    start context_once {\n        -- invariant true;\n        leave context_once;\n    } end context_once;\n    return;\n} end main;\n";
    assert_eq!(codes(src), vec!["L0910"]);
    // A loop with two arms.
    let src = "procedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 0;\n    start loop_n if n__count_i < 1__count_i {\n        -- invariant true;\n        n__count_i := n__count_i + 1__count_i;\n        restart loop_n;\n    } else {\n        // done\n        leave loop_n;\n    } end loop_n;\n    return;\n} end main;\n";
    assert_eq!(codes(src), vec!["L0910"]);
}

#[test]
fn proof_line_types_and_effects_are_checked() {
    // A measure is a whole number.
    let src = "procedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 0;\n    start loop_n if n__count_i < 1__count_i {\n        -- decreases true;\n        n__count_i := n__count_i + 1__count_i;\n        restart loop_n;\n    } end loop_n;\n    return;\n} end main;\n";
    assert!(codes(src).contains(&"L0908"), "{:?}", codes(src));
    // A condition is a flag.
    let src = "procedure p(x__count_i range 0 .. 9__count_i)\n-- requires x__count_i;\n{\n    return;\n} end p;\n";
    assert!(!codes(src).is_empty());
    // No procedure in a proof line.
    let src = "procedure q__flag(void) {\n    return true;\n} end q__flag;\n\nprocedure p(void)\n-- requires q__flag();\n{\n    return;\n} end p;\n";
    assert!(codes(src).contains(&"L0908"), "{:?}", codes(src));
}

#[test]
fn a_predicate_names_its_variable() {
    let src = "procedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 0;\n    -- invariant true;\n    write_output(\"{n__count_i}\");\n    return;\n} end main;\n";
    assert_eq!(codes(src), vec!["L0911"]);
}

#[test]
fn recursion_lines_on_a_routine_that_never_recurses() {
    let src = "constant MAX_DEPTH__COUNT_I := 8__count_i;\n\nfunction depth__count_i(d__count_i range 0 .. 8__count_i) range 0 .. 8__count_i\n-- recursion <= MAX_DEPTH__COUNT_I;\n-- decreases d__count_i;\n{\n    return d__count_i;\n} end depth__count_i;\n";
    assert_eq!(codes(src), vec!["L0912"]);
}

#[test]
fn a_false_loop_invariant_stops_the_program() {
    let src = "constant THREE__COUNT_I := 3__count_i;\nconstant TWO__COUNT_I := 2__count_i;\n\nprocedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 0;\n    start loop_n if n__count_i < THREE__COUNT_I {\n        -- invariant n__count_i < TWO__COUNT_I;\n        n__count_i := n__count_i + 1__count_i;\n        restart loop_n;\n    } end loop_n;\n    return;\n} end main;\n";
    assert_eq!(run(src), Err(vec!["L1023"]));
}

#[test]
fn a_measure_that_doesnt_shrink_stops_the_program() {
    // Not smaller at the `restart`.
    let src = "constant TEN__COUNT_I := 10__count_i;\nconstant THREE__COUNT_I := 3__count_i;\n\nprocedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 0;\n    start loop_n if n__count_i < THREE__COUNT_I {\n        -- decreases TEN__COUNT_I - (n__count_i * 0);\n        n__count_i := n__count_i + 1__count_i;\n        restart loop_n;\n    } end loop_n;\n    return;\n} end main;\n";
    assert_eq!(run(src), Err(vec!["L1024"]));
    // Below 0 as a pass starts.
    let src = "constant THREE__COUNT_I := 3__count_i;\n\nprocedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 0;\n    start loop_n if n__count_i < THREE__COUNT_I {\n        -- decreases 1__count_i - n__count_i;\n        n__count_i := n__count_i + 1__count_i;\n        restart loop_n if n__count_i < THREE__COUNT_I;\n        leave loop_n;\n    } end loop_n;\n    return;\n} end main;\n";
    assert_eq!(run(src), Err(vec!["L1024"]));
    // A guarded restart that shrinks it runs.
    let src = "constant THREE__COUNT_I := 3__count_i;\n\nprocedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 0;\n    start loop_n if n__count_i < THREE__COUNT_I {\n        -- decreases THREE__COUNT_I - n__count_i;\n        n__count_i := n__count_i + 1__count_i;\n        restart loop_n if n__count_i < THREE__COUNT_I;\n        leave loop_n;\n    } end loop_n;\n    write_output(\"{n__count_i}\\n\");\n    return;\n} end main;\n";
    assert_eq!(run(src).unwrap(), "3\n");
}

#[test]
fn a_false_predicate_stops_the_program_after_the_store() {
    let src = "constant FOUR__COUNT_I := 4__count_i;\n\nprocedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 0;\n    -- invariant n__count_i < FOUR__COUNT_I;\n    n__count_i := n__count_i + 1__count_i;\n    write_output(\"{n__count_i}\\n\");\n    n__count_i := FOUR__COUNT_I;\n    write_output(\"not reached\\n\");\n    return;\n} end main;\n";
    assert_eq!(run(src), Err(vec!["L1025"]));
}

#[test]
fn a_proof_line_may_read_restarts() {
    // LN-1102: a measure or invariant reading `.restarts()`, with no
    // statement of the loop reading it, gave the counter no slot, and
    // the VM and native code read slot `u32::MAX`.
    let src = "constant LIMIT__COUNT_I := 10__count_i;\n\nprocedure main(void) {\n    variable left__count_i range 0 .. LIMIT__COUNT_I := LIMIT__COUNT_I;\n    start loop_loop {\n        -- decreases LIMIT__COUNT_I - loop_loop.restarts();\n        -- invariant (loop_loop.restarts() + left__count_i) == LIMIT__COUNT_I;\n        leave loop_loop if left__count_i == 0;\n        left__count_i := left__count_i - 1__count_i;\n        restart loop_loop;\n    } end loop_loop;\n    write_output(\"{left__count_i}\\n\");\n    return;\n} end main;\n";
    assert_eq!(codes(src), Vec::<&str>::new());
    assert_eq!(run(src).unwrap(), "0\n");
    // A measure that doesn't shrink still stops the program.
    let src = "constant LIMIT__COUNT_I := 10__count_i;\n\nprocedure main(void) {\n    variable left__count_i range 0 .. LIMIT__COUNT_I := LIMIT__COUNT_I;\n    start loop_loop {\n        -- decreases LIMIT__COUNT_I + loop_loop.restarts();\n        leave loop_loop if left__count_i == 0;\n        left__count_i := left__count_i - 1__count_i;\n        restart loop_loop;\n    } end loop_loop;\n    return;\n} end main;\n";
    assert_eq!(run(src), Err(vec!["L1024"]));
}
