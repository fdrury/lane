//! Taster on small programs whose coverage is known exactly.

use super::mcdc::{self, Independence, Suggestion, Vector};
use super::report::{Analysis, Source, Tally, Totals};
use super::*;

/// Run each entry procedure of `src` once with coverage, accumulating, and
/// check each run prints what an uninstrumented run prints.
fn taste(src: &str, entries: &[&str]) -> (Model, Hits, Vec<Source>) {
    let (program, diags) = crate::front_end_with(src, &[]);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let (ir, model) = crate::ir::lower_covered(&program);
    // The probes are all Taster adds: the rest is what every engine runs.
    assert_eq!(
        ir.without_probes(),
        crate::ir::lower(&program).without_probes()
    );
    let mut hits = Hits::new(&model);
    for entry in entries {
        let mut covered = Vec::new();
        let mut vm = crate::vm::Vm::new(&ir, std::path::PathBuf::new(), &mut covered);
        vm.set_coverage(Hits::new(&model));
        let r1 = vm.run_entry_covered(entry).map_err(|e| e.code);
        hits.merge(&vm.take_coverage().unwrap());
        drop(vm);
        let mut plain = Vec::new();
        let r2 = crate::run_checked(
            program.clone(),
            Vec::new(),
            entry,
            std::path::PathBuf::new(),
            &mut plain,
        )
        .map(|_| ())
        .map_err(|d| d[0].code);
        assert_eq!(covered, plain, "output of {entry}");
        assert_eq!(r1, r2, "result of {entry}");
    }
    let files = vec![Source {
        path: "main.lane".into(),
        text: src.into(),
    }];
    (model, hits, files)
}

fn totals(model: &Model, hits: &Hits, files: &[Source]) -> Totals {
    Analysis::new(model, hits, files).totals().1
}

fn tally(covered: u64, total: u64) -> Tally {
    Tally { covered, total }
}

fn v(values: &str, outcome: bool) -> Vector {
    Vector {
        values: values
            .chars()
            .map(|c| match c {
                'T' => mcdc::TRUE,
                'F' => mcdc::FALSE,
                _ => mcdc::NOT_EVALUATED,
            })
            .collect(),
        outcome,
        count: 0,
    }
}

const AND: &str = "function both__flag(a__flag, b__flag) {
    return a__flag and b__flag;
} end both__flag;

procedure tt(void) {
    variable x__flag := both__flag(true, true);
    return;
} end tt;

procedure ft(void) {
    variable x__flag := both__flag(false, true);
    return;
} end ft;

procedure tf(void) {
    variable x__flag := both__flag(true, false);
    return;
} end tf;
";

#[test]
fn and_needs_three_vectors() {
    // Two tests: `a` is shown, `b` is not, and the vector that would show
    // it pairs with the first.
    let (model, hits, files) = taste(AND, &["tt", "ft"]);
    assert_eq!(model.decisions.len(), 1);
    assert_eq!(model.decisions[0].conds.len(), 2);
    let a = Analysis::new(&model, &hits, &files);
    let d = &a.decisions[0];
    assert_eq!(
        d.conds[0],
        Independence::Shown {
            a: 0,
            b: 1,
            unique_cause: false
        }
    );
    assert_eq!(
        d.conds[1],
        Independence::NotShown(Suggestion::Add {
            vector: v("TF", false),
            with: 0
        })
    );
    let t = a.totals().1;
    assert_eq!(t.mcdc, tally(1, 2));
    assert_eq!(t.mcdc.percent(), "50.0%");
    // Both outcomes; 3 entries of 4; 3 exits of 4 (`tf` never ran).
    assert_eq!(t.decisions, tally(8, 10));
    assert_eq!(t.statements, tally(5, 7));
    let text = a.text("main.lane", false, false);
    assert!(text.contains("MC/DC 1 of 2"), "{text}");
    assert!(
        text.contains("B  b__flag  NOT SHOWN: add T F -> F  (pairs with #1)"),
        "{text}"
    );
    assert!(
        text.contains("#1 T T -> T (x1)   #2 F - -> F (x1)"),
        "{text}"
    );

    // The third vector completes MC/DC.
    let (model, hits, files) = taste(AND, &["tt", "ft", "tf"]);
    let t = totals(&model, &hits, &files);
    assert_eq!(t.mcdc, tally(2, 2));
    assert_eq!(t.mcdc.percent(), "100.0%");
    assert_eq!(t.decisions, tally(10, 10));
    assert_eq!(t.statements, tally(7, 7));
}

const WARN: &str = "constant LIMIT__COUNT_I := 160__count_i;
constant FAST__COUNT_I := 170__count_i;
constant SLOW__COUNT_I := 100__count_i;

function warn__flag(speed__count_i range 0 .. 400__count_i, flaps__flag, slats__flag) {
    return (speed__count_i > LIMIT__COUNT_I) and (flaps__flag or slats__flag);
} end warn__flag;

procedure t1(void) {
    variable x__flag := warn__flag(FAST__COUNT_I, true, false);
    return;
} end t1;

procedure t2(void) {
    variable x__flag := warn__flag(SLOW__COUNT_I, true, true);
    return;
} end t2;

procedure t3(void) {
    variable x__flag := warn__flag(FAST__COUNT_I, false, false);
    return;
} end t3;

procedure t4(void) {
    variable x__flag := warn__flag(FAST__COUNT_I, false, true);
    return;
} end t4;
";

/// certification.md 1.8, the first example: four tests, n + 1.
#[test]
fn spec_example_and_or() {
    let (model, hits, files) = taste(WARN, &["t1", "t2", "t3"]);
    let a = Analysis::new(&model, &hits, &files);
    let d = &a.decisions[0];
    assert_eq!(
        d.vectors.iter().map(|v| v.show()).collect::<Vec<_>>(),
        ["T T - -> T", "F - - -> F", "T F F -> F"]
    );
    // A by tests 1 and 2, B by 1 and 3 (C not evaluated in 1: masking).
    assert!(matches!(d.conds[0], Independence::Shown { a: 0, b: 1, .. }));
    assert_eq!(
        d.conds[1],
        Independence::Shown {
            a: 0,
            b: 2,
            unique_cause: false
        }
    );
    assert_eq!(
        d.conds[2],
        Independence::NotShown(Suggestion::Add {
            vector: v("TFT", true),
            with: 2
        })
    );
    assert_eq!(a.totals().1.mcdc.percent(), "66.7%");

    let (model, hits, files) = taste(WARN, &["t1", "t2", "t3", "t4"]);
    let a = Analysis::new(&model, &hits, &files);
    // C by tests 3 and 4, which differ only in C.
    assert_eq!(
        a.decisions[0].conds[2],
        Independence::Shown {
            a: 2,
            b: 3,
            unique_cause: true
        }
    );
    assert_eq!(a.totals().1.mcdc, tally(3, 3));
}

#[test]
fn masking_allows_a_masked_condition_to_differ() {
    // `(a or b) and c`: (T - T -> T) and (F T F -> F) show `c`: `a`
    // differs, but in the second vector `b` decides the `or`, masking it.
    let tree = Node::And(
        Box::new(Node::Or(Box::new(Node::Leaf(0)), Box::new(Node::Leaf(1)))),
        Box::new(Node::Leaf(2)),
    );
    let observed = [v("T-T", true), v("FTF", false)];
    let r = mcdc::analyse(&tree, &[None, None, None], &observed);
    assert_eq!(
        r[2],
        Independence::Shown {
            a: 0,
            b: 1,
            unique_cause: false
        }
    );
    // `a` is not shown by them: it is masked in the second.
    assert!(matches!(r[0], Independence::NotShown(_)));
    // `xor` masks nothing: three operands changing together show none.
    let x = Node::Strict(
        crate::ast::BinOp::Xor,
        Box::new(Node::Strict(
            crate::ast::BinOp::Xor,
            Box::new(Node::Leaf(0)),
            Box::new(Node::Leaf(1)),
        )),
        Box::new(Node::Leaf(2)),
    );
    let r = mcdc::analyse(&x, &[None; 3], &[v("FFF", false), v("TTT", true)]);
    assert!(r.iter().all(|c| matches!(c, Independence::NotShown(_))));
    // A constant condition can never be shown.
    let r = mcdc::analyse(
        &Node::And(Box::new(Node::Leaf(0)), Box::new(Node::Leaf(1))),
        &[None, Some(true)],
        &[v("TT", true), v("F-", false)],
    );
    assert_eq!(r[1], Independence::NotShown(Suggestion::Impossible));
}

const BAND: &str = "constant SLOW_LIMIT__COUNT_I := 100__count_i;
constant FAST_LIMIT__COUNT_I := 160__count_i;
constant FAST_BAND__COUNT_I := 2__count_i;
constant CRAWL__COUNT_I := 50__count_i;
constant CRUISE__COUNT_I := 120__count_i;
constant RACE__COUNT_I := 170__count_i;

function band__count_i(speed__count_i range 0 .. 400__count_i) range 0 .. 2__count_i {
    start context_band if speed__count_i < SLOW_LIMIT__COUNT_I {
        return 0;
    } else if speed__count_i < FAST_LIMIT__COUNT_I {
        return 1__count_i;
    } else {
        return FAST_BAND__COUNT_I;
    } end context_band;
} end band__count_i;

procedure slow(void) {
    write_output(\"{band__count_i(CRAWL__COUNT_I)}\");
    return;
} end slow;

procedure middle(void) {
    write_output(\"{band__count_i(CRUISE__COUNT_I)}\");
    return;
} end middle;

procedure fast(void) {
    write_output(\"{band__count_i(RACE__COUNT_I)}\");
    return;
} end fast;
";

/// certification.md 1.8: an `else if` chain; speeds 50, 120 and 170.
#[test]
fn else_if_chain() {
    let (model, hits, files) = taste(BAND, &["slow", "middle"]);
    assert_eq!(model.decisions.len(), 2);
    assert!(matches!(
        model.decisions[1].kind,
        DecisionKind::Arm { index: 1, .. }
    ));
    let t = totals(&model, &hits, &files);
    // Arm 2 never false; `return FAST_BAND__COUNT_I` never run (statement and exit).
    // Outcomes: arm 1 (2), arm 2 (1 of 2), entries 3 of 4, exits 4 of 6.
    assert_eq!(t.decisions, tally(10, 14));
    assert_eq!(t.statements, tally(7, 10));
    let text = Analysis::new(&model, &hits, &files).text("main.lane", true, false);
    assert!(
        text.contains("else-if arm 2 of context_band: true 1, false 0"),
        "{text}"
    );
    assert!(
        text.contains("#####          return FAST_BAND__COUNT_I;"),
        "{text}"
    );

    let (model, hits, files) = taste(BAND, &["slow", "middle", "fast"]);
    let t = totals(&model, &hits, &files);
    assert_eq!(t.decisions, tally(14, 14));
    assert_eq!(t.statements, tally(10, 10));
    assert_eq!(t.mcdc, tally(2, 2));
}

const GUARD: &str = "constant SAMPLE__COUNT_I := 5__count_i;

function scan__count_i(values__count_i[] range 0 .. 100__count_i, done__flag) range 0 .. 1_000__count_i {
    variable total__count_i range 0 .. 1_000__count_i := 0;
    start loop_scan for value__count_i in values__count_i {
        leave loop_scan if (value__count_i == 0) or done__flag;
        total__count_i := total__count_i + value__count_i;
        restart loop_scan;
    } end loop_scan;
    return total__count_i;
} end scan__count_i;

procedure zero(void) {
    variable values__count_i[2__count_i] range 0 .. 100__count_i := {
        0,
        1__count_i,
    };
    write_output(\"{scan__count_i(values__count_i, false)}\");
    write_output(\"\\n\");
    return;
} end zero;

procedure stays(void) {
    variable values__count_i[1__count_i] range 0 .. 100__count_i := {
        SAMPLE__COUNT_I,
    };
    write_output(\"{scan__count_i(values__count_i, false)}\");
    write_output(\"\\n\");
    return;
} end stays;

procedure done(void) {
    variable values__count_i[1__count_i] range 0 .. 100__count_i := {
        SAMPLE__COUNT_I,
    };
    write_output(\"{scan__count_i(values__count_i, true)}\");
    write_output(\"\\n\");
    return;
} end done;
";

/// certification.md 1.8: a guard, and a for-each's two outcomes.
#[test]
fn guard_and_for_each() {
    let (model, hits, files) = taste(GUARD, &["zero"]);
    assert_eq!(model.branch_points.len(), 1);
    assert_eq!(model.branch_points[0].kind, BranchKind::ForEach);
    // The guard leaves at once: the loop never runs out.
    assert_eq!(hits.outcomes[0], [1, 0]);
    let a = Analysis::new(&model, &hits, &files);
    assert_eq!(a.decisions[0].true_count, 1);
    assert_eq!(a.decisions[0].false_count, 0);

    let (model, hits, files) = taste(GUARD, &["zero", "stays", "done"]);
    assert_eq!(hits.outcomes[0], [3, 1]);
    let a = Analysis::new(&model, &hits, &files);
    let d = &a.decisions[0];
    assert!(matches!(
        model.decisions[0].kind,
        DecisionKind::Guard { verb: "leave", .. }
    ));
    // (T, -) leaves; (F, F) stays; (F, T) leaves.
    assert_eq!(
        d.vectors.iter().map(|v| v.show()).collect::<Vec<_>>(),
        ["T - -> T", "F F -> F", "F T -> T"]
    );
    assert!(matches!(d.conds[0], Independence::Shown { a: 0, b: 1, .. }));
    assert!(matches!(d.conds[1], Independence::Shown { a: 1, b: 2, .. }));
    let t = a.totals().1;
    assert_eq!(t.mcdc, tally(2, 2));
    assert_eq!(t.decisions.covered, t.decisions.total);
}

const GEAR: &str = "procedure show(gear__gear_state) {
    start context_gear on gear__gear_state {
        UP__GEAR_STATE, TRANSIT__GEAR_STATE {
            write_output(\"0\\n\");
            leave context_gear;
        }
        DOWN__GEAR_STATE {
            write_output(\"1\\n\");
            leave context_gear;
        }
    } end context_gear;
    return;
} end show;

procedure up(void) {
    show(UP__GEAR_STATE);
    return;
} end up;

procedure down(void) {
    show(DOWN__GEAR_STATE);
    return;
} end down;

procedure transit(void) {
    show(TRANSIT__GEAR_STATE);
    return;
} end transit;
";

/// certification.md 1.8: `on` with a shared branch, and D5.
#[test]
fn on_branches_and_members() {
    let recipe = crate::Recipe {
        file: "gear.recipe".into(),
        source: "choice gear_state {\n    UP__GEAR_STATE,\n    TRANSIT__GEAR_STATE,\n    DOWN__GEAR_STATE,\n}\n".into(),
    };
    let run = |entries: &[&str]| {
        let (program, diags) = crate::front_end_with(GEAR, std::slice::from_ref(&recipe));
        assert!(diags.is_empty(), "{diags:#?}");
        let (ir, model) = crate::ir::lower_covered(&program);
        let mut hits = Hits::new(&model);
        for e in entries {
            let mut out = Vec::new();
            let mut vm = crate::vm::Vm::new(&ir, std::path::PathBuf::new(), &mut out);
            vm.set_coverage(Hits::new(&model));
            vm.run_entry_covered(e).unwrap();
            hits.merge(&vm.take_coverage().unwrap());
        }
        let files = vec![Source {
            path: "main.lane".into(),
            text: GEAR.into(),
        }];
        (model, hits, files)
    };
    // Two tests: every branch (decision coverage), not every member.
    let (model, hits, files) = run(&["up", "down"]);
    assert_eq!(hits.outcomes[0], [1, 0, 1]);
    let t = totals(&model, &hits, &files);
    // 2 branches, 4 entries, 4 exits: all covered except `transit`'s
    // entry and its exit.
    assert_eq!(t.decisions, tally(8, 10));
    assert_eq!(t.mcdc, tally(2, 3));
    let text = Analysis::new(&model, &hits, &files).text("main.lane", false, false);
    assert!(
        text.contains("on context_gear: UP__GEAR_STATE 1, TRANSIT__GEAR_STATE 0, DOWN__GEAR_STATE 1; never matched: TRANSIT__GEAR_STATE"),
        "{text}"
    );
    let (model, hits, files) = run(&["up", "down", "transit"]);
    assert_eq!(totals(&model, &hits, &files).mcdc, tally(3, 3));
}

#[test]
fn values_contracts_bits_and_flag_equality() {
    let src = "constant RAW__COUNT_I := 200__count_i;
constant LOW_NIBBLE__BITS8 := 0x0F;
constant OTHER__COUNT_I := 2__count_i;
constant SAME__COUNT_I := 3__count_i;

function f__flag(a__count_i range 0 .. 9__count_i, b__count_i range 0 .. 9__count_i)
-- requires (a__count_i > 0) and (b__count_i > 0);
{
    return a__count_i == b__count_i;
} end f__flag;

function same__flag(a__flag, b__flag) {
    return not (a__flag xor b__flag);
} end same__flag;

procedure main(void) {
    variable low__bits8 := to_bits8(RAW__COUNT_I) and LOW_NIBBLE__BITS8;
    variable gate__flag := f__flag(1__count_i, OTHER__COUNT_I) or f__flag(SAME__COUNT_I, SAME__COUNT_I);
    variable k__flag := same__flag(true, false);
    start context_x if gate__flag {
        write_output(\"{to_count(low__bits8)}\");
        leave context_x;
    } end context_x;
    return;
} end main;
";
    let (model, hits, files) = taste(src, &["main"]);
    let kinds: Vec<String> = model.decisions.iter().map(|d| d.kind.describe()).collect();
    // The contract and the bit pattern `and` are not decisions; `xor`
    // between flags is a Boolean operator (D2, LN-144); the stored flag's later
    // use is shown beside it (D6).
    assert_eq!(
        kinds,
        [
            "flag value (returned value)",
            "flag value (initializer of `gate__flag`)",
            "arm of context_x"
        ]
    );
    assert_eq!(model.decisions[0].conds.len(), 2);
    let a = Analysis::new(&model, &hits, &files);
    let text = a.text("main.lane", false, false);
    assert!(
        text.contains("stored flag used as a condition at line(s) 20 (D6)"),
        "{text}"
    );
    // `not (a xor b)` with (T, F) -> F only: neither shown.
    assert_eq!(a.decisions[0].vectors.len(), 1);
    assert!(model.checks.iter().any(|c| c.kind == CheckKind::Contract));
}

#[test]
fn inserted_checks_count_and_fail() {
    let src = "procedure main(void) {
    variable a__count_i[2__count_i] range 0 .. 9__count_i := { all := 0 };
    variable k__count_i range 0 .. 9__count_i := 1__count_i;
    write_output(\"{a__count_i[first + k__count_i]}\");
    k__count_i := k__count_i + 1__count_i;
    write_output(\"{a__count_i[first + k__count_i]}\");
    return;
} end main;
";
    let (model, hits, files) = taste(src, &["main"]);
    let index: Vec<(usize, [u64; 2])> = model
        .checks
        .iter()
        .zip(&hits.checks)
        .filter(|(c, _)| c.kind == CheckKind::Index)
        .map(|(c, h)| (c.span.line as usize, *h))
        .collect();
    assert_eq!(index, [(4, [1, 0]), (6, [1, 1])]);
    let t = totals(&model, &hits, &files);
    assert_eq!(t.statements, tally(5, 6));
    let text = Analysis::new(&model, &hits, &files).text("main.lane", false, false);
    assert!(text.contains("failed: main.lane:6:"), "{text}");
}

#[test]
fn saved_coverage_reads_back_and_merges() {
    let (model, one, files) = taste(WARN, &["t1", "t2"]);
    let (_, two, _) = taste(WARN, &["t3", "t4"]);
    let text = store::save(&model, &one, &files, "main.lane", "/abs/main.lane");
    assert!(text.starts_with("lane-taste 1\nprogram main.lane\nat /abs/main.lane\n"));
    assert!(text.contains("\nvector 0 TT- T 1\n"), "{text}");
    let back = store::load(&text, &model, &files).unwrap();
    assert_eq!(
        store::save(&model, &back, &files, "main.lane", "/abs/main.lane"),
        text
    );
    let mut both = back;
    both.merge(&two);
    assert_eq!(both.runs, 4);
    assert_eq!(totals(&model, &both, &files).mcdc, tally(3, 3));
    // Another program's text is refused.
    let other = vec![Source {
        path: "main.lane".into(),
        text: format!("{WARN}\n"),
    }];
    let err = store::load(&text, &model, &other).unwrap_err();
    assert!(err.contains("has changed"), "{err}");
}
