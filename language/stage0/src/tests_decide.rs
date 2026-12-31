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

/// A guard that holds for rational values but no whole ones (Pugh's
/// example: `27 <= 11x + 13y <= 45`, `-10 <= 7x - 9y <= 4`) makes the call
/// inside it dead, so its precondition holds there: shown only by
/// branch-and-bound over whole numbers (LN-860). Widened so that `x = 3,
/// y = 1` passes it, the call is reachable and its precondition not shown.
fn pugh(high: &str, wide: &str) -> String {
    format!(
        "constant LOW__COUNT_I := 27__count_i;
constant HIGH__COUNT_I := {high}__count_i;
constant WIDE__COUNT_I := {wide}__count_i;
constant TEN__COUNT_I := 10__count_i;
constant BIG__COUNT_I := 50__count_i;

function big_only__count_i(x__count_i range 0 .. 99__count_i) range 50__count_i .. 99__count_i
-- requires x__count_i >= BIG__COUNT_I;
{{
    return x__count_i;
}} end big_only__count_i;

procedure show(x__count_i range 0 .. 9__count_i, y__count_i range 0 .. 9__count_i) {{
    start context_dead if (((11__count_i * x__count_i) + (13__count_i * y__count_i)) >= LOW__COUNT_I) and (((11__count_i * x__count_i) + (13__count_i * y__count_i)) <= HIGH__COUNT_I) and (((7__count_i * x__count_i) + TEN__COUNT_I) >= (9__count_i * y__count_i)) and ((7__count_i * x__count_i) <= ((9__count_i * y__count_i) + WIDE__COUNT_I)) {{
        write_output(\"{{big_only__count_i(x__count_i)}}\");
        leave context_dead;
    }} end context_dead;
    write_output(\"\\n\");
    return;
}} end show;

procedure main(void) {{
    show(3__count_i, 1__count_i);
    show(1__count_i, 3__count_i);
    return;
}} end main;
"
    )
}

#[test]
fn branch_and_bound_shows_a_call_only_whole_numbers_make_dead() {
    let dead = pugh("45", "4");
    assert_eq!(codes(&dead), Vec::<&str>::new());
    let v = verdicts(&dead);
    let calls: Vec<_> = v.iter().filter(|c| c.0 == ContractKind::Requires).collect();
    assert!(calls.len() == 1 && calls[0].2 && calls[0].3, "{v:?}");
    // Its proof replays in the certificate, with a branch over whole
    // numbers.
    let (program, _) = crate::front_end_with(&dead, &shapes());
    let ir = crate::ir::lower(&program);
    let text = crate::ir::print(&ir, "main.lane", "main");
    let cert = crate::proofcheck::write(&ir, &text, "main", &program.ranges.contracts, &|_| {
        "main.lane".to_string()
    });
    assert!(cert.contains("\n  branch b1 "), "{cert}");
    let c = crate::proofcheck::read(&cert).unwrap();
    let v = crate::proofcheck::check(&ir, &text, &c).unwrap();
    assert!(v.decided > 0 && v.replayed == v.decided, "{v:?}\n{cert}");
    // A branch whose second case is changed to a constraint that isn't
    // the first's denial can't be written: the checker makes the denial
    // itself; a branch's case used outside it is refused.
    let at = cert.find("b1.2").expect("the second case used");
    let wrong = format!("{}b1.3{}", &cert[..at], &cert[at + 4..]);
    let refused =
        crate::proofcheck::read(&wrong).and_then(|c| crate::proofcheck::check(&ir, &text, &c));
    assert!(refused.is_err(), "{wrong}");
    // Widened, the call can run with `x = 3`: not shown, in every build.
    assert_eq!(codes(&pugh("46", "12")), vec!["L0909"]);
}

/// Values of 100 bits (R86): the procedure's numbers have no fixed size
/// (LN-860), so atoms whose ranges pass 2^96 are read, where before they
/// left the line unread.
const HUGE: &str = "constant HUGE__COUNT_I := 1_000_000_000_000_000_000_000_000_000_000__count_i;

function below__count_i(x__count_i range 0 .. HUGE__COUNT_I, y__count_i range 0 .. HUGE__COUNT_I) range 0 .. 1__count_i
-- requires minimum(x__count_i, y__count_i) < x__count_i;
{
    return 1__count_i;
} end below__count_i;

procedure show(x__count_i range 0 .. HUGE__COUNT_I, y__count_i range 0 .. HUGE__COUNT_I) {
    start context_apart if x__count_i > y__count_i {
        write_output(\"{below__count_i(x__count_i, y__count_i)}\\n\");
        leave context_apart;
    } end context_apart;
    return;
} end show;

procedure main(void) {
    show(5__count_i, 3__count_i);
    show(3__count_i, 5__count_i);
    return;
} end main;
";

#[test]
fn values_beyond_96_bits_are_read_by_the_procedure() {
    assert_eq!(codes(HUGE), Vec::<&str>::new());
    let v = verdicts(HUGE);
    assert!(
        v.iter()
            .any(|c| c.0 == ContractKind::Requires && c.2 && c.3),
        "{v:?}"
    );
    let flipped = HUGE.replace("x__count_i > y__count_i {", "x__count_i < y__count_i {");
    assert_eq!(codes(&flipped), vec!["L0909"]);
}

/// A precondition on an element just stored (LN-861): McCarthy's
/// read-over-write rules give the element the value stored where the
/// positions are equal. Where they may differ, or a later store ends the
/// fact, it isn't shown.
fn stored(store: &str, read: &str) -> String {
    format!(
        "constant N__COUNT_I := 4__count_i;
constant FIVE__COUNT_I := 5__count_i;

function needs_five__count_i(x__count_i range 0 .. 9__count_i) range 5__count_i .. 5__count_i
-- requires x__count_i == FIVE__COUNT_I;
{{
    return x__count_i;
}} end needs_five__count_i;

procedure show(k__count_i range 0 .. 3__count_i, j__count_i range 0 .. 3__count_i) {{
    variable a__count_i[N__COUNT_I] range 0 .. 9__count_i := {{ all := 0 }};
{store}
    write_output(\"{{needs_five__count_i(a__count_i[{read}])}}\\n\");
    return;
}} end show;

procedure main(void) {{
    show(1__count_i, 2__count_i);
    return;
}} end main;
"
    )
}

#[test]
fn an_element_just_stored_is_read_over_the_write() {
    let same = stored(
        "    a__count_i[first + k__count_i] := FIVE__COUNT_I;",
        "first + k__count_i",
    );
    assert_eq!(codes(&same), Vec::<&str>::new());
    let v = verdicts(&same);
    assert!(
        v.iter()
            .any(|c| c.0 == ContractKind::Requires && c.2 && c.3),
        "{v:?}"
    );
    // Its proof replays.
    let (program, _) = crate::front_end_with(&same, &shapes());
    let ir = crate::ir::lower(&program);
    let text = crate::ir::print(&ir, "main.lane", "main");
    let cert = crate::proofcheck::write(&ir, &text, "main", &program.ranges.contracts, &|_| {
        "main.lane".to_string()
    });
    assert!(cert.contains("was stored at"), "{cert}");
    let c = crate::proofcheck::read(&cert).unwrap();
    let v = crate::proofcheck::check(&ir, &text, &c).unwrap();
    assert!(v.decided > 0 && v.replayed == v.decided, "{v:?}\n{cert}");
    // Another store first, at a position known to differ: the last store
    // is the one read.
    let two = stored(
        "    a__count_i[first + j__count_i] := 3__count_i;\n    a__count_i[first + k__count_i] := FIVE__COUNT_I;",
        "first + k__count_i",
    );
    assert_eq!(codes(&two), Vec::<&str>::new());
    // A position that may differ: the old element, not shown.
    let other = stored(
        "    a__count_i[first + k__count_i] := FIVE__COUNT_I;",
        "first + j__count_i",
    );
    assert_eq!(codes(&other), vec!["L0909"]);
    // A store after it, at a position that may be the same: not shown.
    let later = stored(
        "    a__count_i[first + k__count_i] := FIVE__COUNT_I;\n    a__count_i[first + j__count_i] := 3__count_i;",
        "first + k__count_i",
    );
    assert_eq!(codes(&later), vec!["L0909"]);
    // Known to be another position: read across both stores (LN-2272).
    let across = stored(
        "    a__count_i[first + k__count_i] := FIVE__COUNT_I;\n    a__count_i[first + j__count_i] := 3__count_i;\n    return if j__count_i == k__count_i;",
        "first + k__count_i",
    );
    assert_eq!(codes(&across), Vec::<&str>::new());
    // A whole store into the array between ends the chain.
    let whole = stored(
        "    a__count_i[first + k__count_i] := FIVE__COUNT_I;\n    a__count_i := { all := 0 };\n    a__count_i[first + j__count_i] := 3__count_i;\n    return if j__count_i == k__count_i;",
        "first + k__count_i",
    );
    assert_eq!(codes(&whole), vec!["L0909"]);
    // A store into what the first position reads ends it too.
    let moved = stored(
        "    variable m__count_i range 0 .. 3__count_i := k__count_i;\n    a__count_i[first + m__count_i] := FIVE__COUNT_I;\n    a__count_i[first + j__count_i] := 3__count_i;\n    m__count_i := j__count_i;\n    return if j__count_i == k__count_i;",
        "first + k__count_i",
    );
    assert_eq!(codes(&moved), vec!["L0909"]);
    // A position that reads the array itself isn't kept as a fact.
    let own = stored(
        "    a__count_i[first + a__count_i[first]] := FIVE__COUNT_I;",
        "first + a__count_i[first]",
    );
    assert_eq!(codes(&own), vec!["L0909"]);
}

/// A module whose public `padded` requires a call of its `digits`, which
/// the importer doesn't import: `digits`' `-- ensures` reaches the call in
/// the contract (LN-862). And an importer's own `digits`, a different
/// function of the same name, is never read for the module's (LN-2271).
#[test]
fn a_callees_ensures_reaches_through_an_import() {
    let dir = std::env::temp_dir().join(format!("lane-ln862-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("common")).unwrap();
    std::fs::write(dir.join(crate::project::BAKERY), "").unwrap();
    let digits = "function digits__count_i(n__count_i range 0 .. 999__count_i) range 1__count_i .. 3__count_i
-- ensures (n__count_i >= 10__count_i) or (digits__count_i == 1__count_i);
";
    let padded =
        "function padded__count_i(n__count_i range 0 .. 999__count_i) range 0 .. 9__count_i
-- requires digits__count_i(n__count_i) == 1__count_i;
";
    std::fs::write(
        dir.join("common").join("digits.liner"),
        format!("{digits}\n{padded}"),
    )
    .unwrap();
    std::fs::write(
        dir.join("common").join("digits.lane"),
        format!(
            "{digits}{{
    return 1__count_i if n__count_i < 10__count_i;
    return 2__count_i if n__count_i < 100__count_i;
    return 3__count_i;
}} end digits__count_i;

{padded}{{
    return n__count_i if n__count_i <= 9__count_i;
    return 0;
}} end padded__count_i;
"
        ),
    )
    .unwrap();
    let errors = |source: &str| -> Vec<&'static str> {
        let path = dir.join("main.lane");
        std::fs::write(&path, source).unwrap();
        let l = crate::project::load(&path, source).unwrap();
        l.diags
            .iter()
            .filter(|d| d.severity == crate::diag::Severity::Error)
            .map(|d| d.code)
            .collect()
    };
    let main = |arg: &str, own: &str| {
        format!(
            "use local common::digits {{ padded__count_i }};
{own}
procedure main(void) {{
    write_output(\"{{padded__count_i({arg})}}\\n\");
    return;
}} end main;
"
        )
    };
    // 7 has one digit, by `digits`' line.
    assert_eq!(errors(&main("7__count_i", "")), Vec::<&str>::new());
    // 50 hasn't: not shown.
    assert_eq!(errors(&main("50__count_i", "")), vec!["L0909"]);
    // The importer's own `digits` says every number has one digit; it is
    // another function, so 50 is still not shown.
    let own = "
function digits__count_i(n__count_i range 0 .. 999__count_i) range 1__count_i .. 1__count_i
-- ensures digits__count_i == 1__count_i;
{
    return 1__count_i;
} end digits__count_i;
";
    assert_eq!(errors(&main("50__count_i", own)), vec!["L0909"]);
    assert_eq!(errors(&main("7__count_i", own)), Vec::<&str>::new());
    let _ = std::fs::remove_dir_all(&dir);
}
