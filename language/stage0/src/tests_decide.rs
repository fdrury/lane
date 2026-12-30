//! Tests of prover phase 3 (design notes 5.2a): the decision procedure
//! (`decide.rs`) at the proof lines the fixed rules leave open
//! (`ranges/solve.rs`), and its proofs in the certificate, replayed by the
//! checker (`proofcheck.rs`).

use crate::ranges::ContractKind;
use crate::Recipe;

/// The choice the tests use, in a recipe (R80).
fn shapes() -> Vec<Recipe> {
    vec![Recipe {
        file: "shapes.recipe".into(),
        source: "choice shape {\n    SQUARE__SHAPE,\n    WIDE__SHAPE,\n}\n".into(),
    }]
}

/// The errors of `src`, by code.
fn codes(src: &str) -> Vec<&'static str> {
    let (_, diags) = crate::front_end_with(src, &shapes());
    diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| d.code)
        .collect()
}

/// Each contract entry of `src`: (kind, line, shown, by the procedure).
fn verdicts(src: &str) -> Vec<(ContractKind, u32, bool, bool)> {
    let (program, diags) = crate::front_end_with(src, &shapes());
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:?}"
    );
    let mut out: Vec<_> = program
        .ranges
        .contracts
        .iter()
        .map(|c| {
            (
                c.kind,
                c.span.line,
                c.proof.is_some(),
                c.certificate.is_some(),
            )
        })
        .collect();
    out.sort_by_key(|v| (v.1, v.0 as u8));
    out
}

/// A call whose precondition is the caller's own line, with a call in
/// it: equal terms are one value.
const SAME_TERM: &str = "constant LIMIT__COUNT_I := 50__count_i;
constant CAP__COUNT_I := 9__count_i;
constant TEN__COUNT_I := 10__count_i;
constant TWO__COUNT_I := 2__count_i;
constant PROBE__COUNT_I := 12__count_i;

function digits__count_i(n__count_i range 0 .. 999__count_i) range 1__count_i .. 2__count_i {
    return 1__count_i if n__count_i < TEN__COUNT_I;
    return TWO__COUNT_I;
} end digits__count_i;

function fits__count_i(key__text[], n__count_i range 0 .. 999__count_i) range 0 .. 99__count_i
-- requires (key__text.used() + digits__count_i(n__count_i)) <= LIMIT__COUNT_I;
{
    return key__text.used() + digits__count_i(n__count_i);
} end fits__count_i;

function outer__count_i(key__text[], n__count_i range 0 .. 999__count_i) range 0 .. 99__count_i
-- requires (key__text.used() + digits__count_i(n__count_i)) <= LIMIT__COUNT_I;
{
    return fits__count_i(key__text, n__count_i);
} end outer__count_i;

procedure main(void) {
    variable key__text[CAP__COUNT_I] := \"abc\";
    write_output(\"{outer__count_i(key__text, PROBE__COUNT_I)}\");
    write_output(\"\\n\");
    return;
} end main;
";

#[test]
fn equal_terms_are_one_value_at_a_call() {
    assert_eq!(codes(SAME_TERM), Vec::<&str>::new());
    let v = verdicts(SAME_TERM);
    let calls: Vec<_> = v.iter().filter(|c| c.0 == ContractKind::Requires).collect();
    assert_eq!(calls.len(), 2, "{v:?}");
    assert!(calls.iter().all(|c| c.2), "{v:?}");
    // The one in `outer`, by the decision procedure.
    assert!(calls.iter().any(|c| c.3), "{v:?}");
}

/// A guard by a flag function whose `-- ensures` says what it checks, and
/// a branch of an `on` that fixes a choice.
const FLAG_AND_CHOICE: &str = "constant WIDE__COUNT_I := 2__count_i;

function digit__flag(symbol__character)
-- ensures (not digit__flag) or ((symbol__character >= \"0\") and (symbol__character <= \"9\"));
{
    return (symbol__character >= \"0\") and (symbol__character <= \"9\");
} end digit__flag;

function value__count_i(symbol__character) range 0 .. 9__count_i
-- requires (symbol__character >= \"0\") and (symbol__character <= \"9\");
{
    return character_code(symbol__character) - character_code(\"0\");
} end value__count_i;

function width__count_i(kind__shape) range 1__count_i .. 2__count_i
-- ensures (kind__shape != WIDE__SHAPE) or (width__count_i == WIDE__COUNT_I);
{
    start context_kind on kind__shape {
        SQUARE__SHAPE {
            return 1__count_i;
        }
        WIDE__SHAPE {
            return WIDE__COUNT_I;
        }
    } end context_kind;
} end width__count_i;

function wide_only__count_i(columns__count_i range 1__count_i .. 2__count_i) range 2__count_i .. 2__count_i
-- requires columns__count_i == WIDE__COUNT_I;
{
    return columns__count_i;
} end wide_only__count_i;

procedure show(line__text[], kind__shape) {
    start context_first if digit__flag(line__text[first]) {
        write_output(\"{value__count_i(line__text[first])}\");
        leave context_first;
    } end context_first;
    start context_kind on kind__shape {
        SQUARE__SHAPE {
            leave context_kind;
        }
        WIDE__SHAPE {
            write_output(\"{wide_only__count_i(width__count_i(kind__shape))}\");
            leave context_kind;
        }
    } end context_kind;
    write_output(\"\\n\");
    return;
} end show;

procedure main(void) {
    show(\"7x\", WIDE__SHAPE);
    return;
} end main;
";

#[test]
fn a_flag_functions_ensures_and_a_branch_choice_show_calls() {
    assert_eq!(codes(FLAG_AND_CHOICE), Vec::<&str>::new());
    let v = verdicts(FLAG_AND_CHOICE);
    assert!(v.iter().all(|c| c.2), "{v:?}");
    assert!(
        v.iter()
            .filter(|c| c.0 == ContractKind::Requires)
            .all(|c| c.3),
        "{v:?}"
    );
}

/// Loop invariants the facts at each start show or don't, and a
/// predicate every store keeps.
const LINES: &str = "constant LIMIT__COUNT_I := 10__count_i;
constant HALF__COUNT_I := 5__count_i;

procedure main(void) {
    variable n__count_i range 0 .. 20__count_i := 0;
    variable m__count_i range 0 .. 20__count_i := 0;
    -- invariant m__count_i <= LIMIT__COUNT_I;
    start loop_count if n__count_i < LIMIT__COUNT_I {
        -- invariant n__count_i < LIMIT__COUNT_I;
        -- invariant n__count_i < HALF__COUNT_I;
        n__count_i := n__count_i + 1__count_i;
        m__count_i := n__count_i;
        restart loop_count;
    } end loop_count;
    write_output(\"{m__count_i}\\n\");
    return;
} end main;
";

#[test]
fn loop_invariants_and_predicates_are_proved_or_not() {
    let v = verdicts(LINES);
    let line = |k: ContractKind, l: u32| v.iter().find(|c| c.0 == k && c.1 == l).map(|c| c.2);
    // The predicate holds after `:= 0`, and after `:= n` (n below the limit
    // at the guard, plus 1).
    assert_eq!(line(ContractKind::Predicate, 7), Some(true), "{v:?}");
    // `n < LIMIT` at each start: the arm's condition says so.
    assert_eq!(line(ContractKind::Invariant, 9), Some(true), "{v:?}");
    // `n < HALF` isn't: the loop runs to the limit.
    assert_eq!(line(ContractKind::Invariant, 10), Some(false), "{v:?}");
}

#[test]
fn decided_proofs_replay_in_the_certificate_and_a_wrong_one_is_refused() {
    let (program, diags) = crate::front_end(SAME_TERM);
    assert!(diags
        .iter()
        .all(|d| d.severity != crate::diag::Severity::Error));
    let ir = crate::ir::lower(&program);
    let text = crate::ir::print(&ir, "main.lane", "main");
    let cert = crate::proofcheck::write(&ir, &text, "main", &program.ranges.contracts, &|_| {
        "main.lane".to_string()
    });
    assert!(
        cert.contains("\ndecided D1 requires at main.lane:"),
        "{cert}"
    );
    let c = crate::proofcheck::read(&cert).unwrap();
    let v = crate::proofcheck::check(&ir, &text, &c).unwrap();
    assert!(v.decided > 0 && v.replayed == v.decided, "{v:?}\n{cert}");
    // A multiplier changed: the sum no longer ends in a contradiction.
    let at = cert.find("sum(1 ").expect("a sum");
    let wrong = format!("{}sum(2 {}", &cert[..at], &cert[at + 6..]);
    let refused =
        crate::proofcheck::read(&wrong).and_then(|c| crate::proofcheck::check(&ir, &text, &c));
    assert!(refused.is_err(), "{wrong}");
}

/// A guard on a record field with `==` shows a `-- requires` with `<`,
/// by the field's declared range (LN-1106); a guard at the wrong value
/// doesn't.
#[test]
fn a_field_guard_shows_a_requires_by_the_declared_range() {
    let bag = vec![Recipe {
        file: "bag.recipe".into(),
        source: "record bag {\n    count__count_i range 0 .. 10__count_i;\n}\n".into(),
    }];
    let src = |guard: &str| {
        format!(
            "constant CAP__COUNT_I := 10__count_i;

function grown__bag(bag__bag)
-- requires bag__bag.count__count_i < CAP__COUNT_I;
{{
    return bag {{
        count__count_i := bag__bag.count__count_i + 1__count_i,
    }};
}} end grown__bag;

function topped__bag(held__bag) {{
    return held__bag if held__bag.count__count_i == {guard};
    return held__bag.grown__bag();
}} end topped__bag;

procedure main(void) {{
    variable b__bag := bag {{
        count__count_i := 0,
    }};
    b__bag := b__bag.topped__bag();
    write_output(\"{{b__bag.count__count_i}}\\n\");
    return;
}} end main;
"
        )
    };
    let errors = |src: &str| -> Vec<&'static str> {
        let (_, diags) = crate::front_end_with(src, &bag);
        diags
            .iter()
            .filter(|d| d.severity == crate::diag::Severity::Error)
            .map(|d| d.code)
            .collect()
    };
    let shown = src("CAP__COUNT_I");
    assert_eq!(errors(&shown), Vec::<&str>::new());
    assert_eq!(
        crate::tests::run_in(&bag, &shown, "main", std::env::temp_dir()).unwrap(),
        "1\n"
    );
    assert_eq!(errors(&src("(CAP__COUNT_I - 1__count_i)")), vec!["L0909"]);
}
