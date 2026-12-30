//! Tests of array operations (LN-590 to LN-599): operators on whole
//! arrays and views, reductions, `.each`, and what the checker, the units,
//! and the ranges say about them. Every program runs on the VM and
//! natively, which must agree (`tests::run_in`).

use crate::tests::{main_with, run_in};

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", ".".into())
}

/// The errors `lane check` gives, by code.
fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end(src)
        .1
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| d.code)
        .collect()
}

/// The errors with their messages.
fn messages(src: &str) -> Vec<(&'static str, String)> {
    crate::front_end(src)
        .1
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| (d.code, d.message.clone()))
        .collect()
}

/// A procedure that writes one number on a line, for the programs below.
const SHOW: &str =
    "procedure show(shown__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    write_output(\"{shown__count_i}\\n\");
    return;
} end show;
";

/// `main` with `body`, the constants the programs share, and `show`.
fn program(body: &str) -> String {
    format!(
        "constant N__COUNT_I := 4__count_i;\nconstant TWO__COUNT_I := 2__count_i;\nconstant THREE__COUNT_I := 3__count_i;\nconstant TEN__COUNT_I := 10__count_i;\n{}{SHOW}",
        main_with(body)
    )
}

/// Arithmetic, comparisons, and logic on whole arrays, rows, and views of
/// one and two dimensions, with a single value beside an array (LN-590,
/// LN-591), and the reductions of each (LN-592).
pub(crate) const ELEMENT_BY_ELEMENT: &str = r#"constant N__COUNT_I := 4__count_i;
constant TWO__COUNT_I := 2__count_i;
constant LIMIT__COUNT_I := 2__count_i;

function total__count_i(xs__count_i[] range 0 .. 100__count_i) range 0 .. 10_000__count_i {
    return xs__count_i.sum();
} end total__count_i;

procedure show(shown__count_i range -1_000_000__count_i .. 1_000_000__count_i) {
    write_output("{shown__count_i}\n");
    return;
} end show;

procedure show_flag(shown__flag) {
    start context_flag if shown__flag {
        write_output("true\n");
        leave context_flag;
    } else {
        write_output("false\n");
        leave context_flag;
    } end context_flag;
    return;
} end show_flag;

procedure main(void) {
    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable b__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := TWO__COUNT_I };
    variable c__count_i[N__COUNT_I] range 0 .. 20__count_i := { all := 0 };
    variable g__count_i[x: TWO__COUNT_I, y: N__COUNT_I] range 0 .. 50__count_i := { all := 1__count_i };
    variable h__count_i[x: TWO__COUNT_I, y: N__COUNT_I] range 0 .. 50__count_i := { all := TWO__COUNT_I };
    variable hot__flag[N__COUNT_I] := { all := false };
    variable cold__flag[N__COUNT_I] := { all := false };
    a__count_i[first + 1__count_i] := TWO__COUNT_I + TWO__COUNT_I;
    c__count_i := a__count_i + b__count_i;
    show(c__count_i[first]);
    show(c__count_i[first + 1__count_i]);
    c__count_i := (a__count_i * b__count_i) - 1__count_i;
    show(c__count_i[first]);
    show(c__count_i[first + 1__count_i]);
    hot__flag := a__count_i > LIMIT__COUNT_I;
    cold__flag := not hot__flag;
    show(hot__flag.count_of(true));
    show((hot__flag or cold__flag).count_of(true));
    show(c__count_i.sum());
    g__count_i := g__count_i + h__count_i;
    show(g__count_i.sum());
    show(g__count_i[x: first, y: all].sum());
    g__count_i[x: first + 1__count_i, y: all] := g__count_i[x: first, y: all] * b__count_i;
    show(g__count_i.maximum());
    c__count_i[first + 1__count_i .. first + TWO__COUNT_I] := a__count_i[first .. first + (TWO__COUNT_I - 1__count_i)] + 1__count_i;
    show(c__count_i[first + 1__count_i]);
    show(c__count_i[first + TWO__COUNT_I]);
    show(total__count_i(c__count_i));
    show((a__count_i + b__count_i).maximum());
    show((a__count_i - b__count_i).minimum());
    show(a__count_i.count_of(1__count_i));
    show_flag(b__count_i.all_of(TWO__COUNT_I));
    show_flag(a__count_i.any_of(LIMIT__COUNT_I));
    return;
} end main;
"#;

/// What `ELEMENT_BY_ELEMENT` writes.
pub(crate) const ELEMENT_BY_ELEMENT_OUTPUT: &str =
    "3\n6\n1\n7\n1\n4\n10\n24\n12\n6\n2\n5\n9\n6\n-1\n3\ntrue\nfalse\n";

#[test]
fn operators_work_element_by_element() {
    assert_eq!(run(ELEMENT_BY_ELEMENT).unwrap(), ELEMENT_BY_ELEMENT_OUTPUT);
}

/// An array operation lowers to well-formed stack code, with and without
/// Taster's probes, including the stop after a shape check that fails
/// (LN-753). `lane run` checks this only in a debug build, so it is
/// checked here in every build.
#[test]
fn array_operations_lower_to_well_formed_stack_code() {
    let late = program(
        "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable c__count_i[N__COUNT_I] range 0 .. 20__count_i := { all := 0 };
    variable short__count_i range 0 .. 4__count_i := THREE__COUNT_I;
    c__count_i := a__count_i[first .. first + (short__count_i - 1__count_i)] + 1__count_i;
",
    );
    for src in [ELEMENT_BY_ELEMENT, late.as_str()] {
        let (program, diags) = crate::front_end(src);
        assert!(
            diags
                .iter()
                .all(|d| d.severity != crate::diag::Severity::Error),
            "{diags:?}"
        );
        assert_eq!(crate::ir::lower(&program).validate(), Ok(()));
        assert_eq!(crate::ir::lower_covered(&program).0.validate(), Ok(()));
    }
}

/// `.minimum()` and `.maximum()` give null for an empty view unless its
/// lengths are known above 0 when compiling (LN-593); a sum and a count
/// of nothing are 0, and `.all_of` of nothing is true.
#[test]
fn reductions_of_an_empty_view() {
    let body = "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable none__count_i range 0 .. 4__count_i := 0;
    variable low__count_i_n range ? := a__count_i[first .. first + (none__count_i - 1__count_i)].minimum();
    variable top__count_i range ? := a__count_i.maximum();
    start context_low on low__count_i_n {
        null {
            write_output(\"none\\n\");
            leave context_low;
        }
        not null {
            show(low__count_i_n);
            leave context_low;
        }
    } end context_low;
    show(top__count_i);
    show(a__count_i[first .. first + (none__count_i - 1__count_i)].sum());
    show(a__count_i[first .. first + (none__count_i - 1__count_i)].count_of(1__count_i));
    show(a__count_i[first .. first + none__count_i].count_of(1__count_i));
";
    assert_eq!(run(&program(body)).unwrap(), "none\n1\n0\n0\n1\n");
    // A minimum that may be null is checked before it is used (R82).
    let body =
        "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable none__count_i range 0 .. 4__count_i := 0;
    show(a__count_i[first .. first + (none__count_i - 1__count_i)].minimum());
";
    assert_eq!(codes(&program(body)), vec!["L0815"]);
}

/// The range of a reduction is worked out from the declarations (R98,
/// LN-592): 4 elements in `0 to 10` sum to `0 to 40`, so storing the sum
/// in `0 to 40` needs no check, and in `0 to 39` keeps one, which stops
/// when it fails (L1020); a sum that can never fit is L0724.
#[test]
fn reduction_ranges_come_from_declarations() {
    let with = |range: &str| {
        program(&format!(
            "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := {{ all := TEN__COUNT_I }};
    variable total__count_i range {range}__count_i := a__count_i.sum();
    show(total__count_i);
"
        ))
    };
    assert_eq!(run(&with("0 .. 40")).unwrap(), "40\n");
    assert_eq!(run(&with("0 .. 39")).unwrap_err(), vec!["L1020"]);
    assert_eq!(codes(&with("50__count_i .. 60")), vec!["L0724"]);
    let (_, report, _) = {
        let (program, _) = crate::front_end(&with("0 .. 40"));
        (0, program.ranges, 0)
    };
    assert!(report.checks.iter().all(|c| !c.kept), "{:?}", report.checks);
    // A count of `n` elements is `0 to n`; an element-wise result is the
    // element's range, worked out from the operands' (LN-590).
    let counted = program(
        "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable c__count_i[N__COUNT_I] range 0 .. 20__count_i := { all := 0 };
    variable many__count_i range 0 .. 4__count_i := a__count_i.count_of(1__count_i);
    c__count_i := a__count_i + a__count_i;
    show(many__count_i);
    show(c__count_i.sum());
",
    );
    let (p, d) = crate::front_end(&counted);
    assert!(d.is_empty(), "{d:#?}");
    assert!(
        p.ranges.checks.iter().all(|c| !c.kept),
        "{:?}",
        p.ranges.checks
    );
    assert_eq!(run(&counted).unwrap(), "4\n8\n");
    // An element that leaves the target's range stops at that element.
    let over = program(
        "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := TEN__COUNT_I };
    variable c__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 0 };
    c__count_i := a__count_i + 1__count_i;
",
    );
    assert_eq!(run(&over).unwrap_err(), vec!["L1020"]);
    let some = program(
        "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable c__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 0 };
    a__count_i[last] := TEN__COUNT_I;
    c__count_i := a__count_i + 1__count_i;
",
    );
    assert_eq!(run(&some).unwrap_err(), vec!["L1020"]);
}

/// The arrays of an operation have one shape (LN-590, LN-591): lengths
/// known when compiling are compared then (L0922), others before the pass
/// (L1011); dimensions are named alike (L0637), and nothing else spreads.
#[test]
fn shapes_must_match() {
    let fixed = program(
        "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable b__count_i[THREE__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable c__count_i[N__COUNT_I] range 0 .. 20__count_i := { all := 0 };
    c__count_i := a__count_i + b__count_i;
",
    );
    let m = messages(&fixed);
    assert_eq!(m.iter().map(|m| m.0).collect::<Vec<_>>(), vec!["L0922"]);
    assert!(m[0].1.contains("4 and 3"), "{m:?}");
    let late = program(
        "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable c__count_i[N__COUNT_I] range 0 .. 20__count_i := { all := 0 };
    variable short__count_i range 0 .. 4__count_i := THREE__COUNT_I;
    c__count_i := a__count_i[first .. first + (short__count_i - 1__count_i)] + 1__count_i;
",
    );
    assert_eq!(run(&late).unwrap_err(), vec!["L1011"]);
    let ranks = program(
        "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 1__count_i };
    variable g__count_i[x: N__COUNT_I, y: N__COUNT_I] range 0 .. 20__count_i := { all := 0 };
    g__count_i := g__count_i + a__count_i;
",
    );
    assert_eq!(codes(&ranks), vec!["L0922"]);
    let names = program(
        "    variable g__count_i[x: N__COUNT_I, y: N__COUNT_I] range 0 .. 20__count_i := { all := 0 };
    variable h__count_i[row: N__COUNT_I, col: N__COUNT_I] range 0 .. 20__count_i := { all := 0 };
    g__count_i := g__count_i + h__count_i;
",
    );
    assert_eq!(codes(&names), vec!["L0637"]);
}

/// An array operation stands where it is computed into a place: the right
/// of `:=`, an operand, or a reduction's array (L0920).
#[test]
fn array_operations_stand_in_places() {
    for line in [
        "    write_output(a__count_i + 1__count_i);\n",
        "    show(total__count_i(a__count_i + 1__count_i));\n",
        "    start context_x if (a__count_i > 1__count_i) {\n        leave context_x;\n    } end context_x;\n",
    ] {
        let src = format!(
            "function total__count_i(xs__count_i[] range 0 .. 100__count_i) range 0 .. 10_000__count_i {{\n    return xs__count_i.sum();\n}} end total__count_i;\n{}",
            program(&format!(
                "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := {{ all := 1__count_i }};\n{line}"
            ))
        );
        assert!(codes(&src).contains(&"L0920"), "{line}: {:?}", codes(&src));
    }
    // Not outside a procedure.
    let module = "constant A__COUNT_I[2__count_i] := {\n    1__count_i,\n    1__count_i,\n};\nconstant B__COUNT_I[2__count_i] := A__COUNT_I + 1__count_i;\n";
    assert!(codes(module).contains(&"L0920"), "{:?}", codes(module));
}

/// LN-595: a source that views the target at another offset is refused
/// (L0923); the target itself, and views the constants keep apart, are
/// not. A single value read from the target is refused (L0924).
#[test]
fn overlap_is_refused() {
    let with = |line: &str| {
        program(&format!(
            "    variable a__count_i[N__COUNT_I] range -100__count_i .. 100__count_i := {{ all := 1__count_i }};\n    variable g__count_i[x: N__COUNT_I, y: N__COUNT_I] range -100__count_i .. 100__count_i := {{ all := 1__count_i }};\n{line}"
        ))
    };
    for (line, want) in [
        ("    a__count_i := a__count_i + 1__count_i;\n", vec![]),
        ("    a__count_i[first .. first + (TWO__COUNT_I - 1__count_i)] := a__count_i[first .. first + (TWO__COUNT_I - 1__count_i)] - 1__count_i;\n", vec![]),
        ("    a__count_i[first .. first + (TWO__COUNT_I - 1__count_i)] := a__count_i[first + TWO__COUNT_I .. first + TWO__COUNT_I + (TWO__COUNT_I - 1__count_i)] - 1__count_i;\n", vec![]),
        ("    g__count_i[x: first, y: all] := g__count_i[x: first + 1__count_i, y: all] + 1__count_i;\n", vec![]),
        ("    a__count_i[first + 1__count_i .. first + THREE__COUNT_I] := a__count_i[first .. first + (THREE__COUNT_I - 1__count_i)] + 1__count_i;\n", vec!["L0923"]),
        ("    a__count_i[first .. first + (THREE__COUNT_I - 1__count_i)] := a__count_i[first + 1__count_i .. first + THREE__COUNT_I] + 1__count_i;\n", vec!["L0923"]),
        ("    g__count_i[x: first, y: all] := g__count_i[x: all, y: first] + 1__count_i;\n", vec!["L0923"]),
        ("    a__count_i := a__count_i - a__count_i[first];\n", vec!["L0924"]),
        ("    a__count_i := a__count_i - a__count_i.capacity();\n", vec![]),
    ] {
        assert_eq!(codes(&with(line)), want, "{line}");
    }
    // The order is the declaration's, first dimension slowest; reading
    // and writing one element in the same step is safe.
    let src = with(
        "    a__count_i[last] := 0;\n    a__count_i := a__count_i * a__count_i;\n    show(a__count_i.sum());\n",
    );
    assert_eq!(run(&src).unwrap(), "3\n");
}

/// The elements an operator works on, and what a reduction reduces
/// (L0921, L0925), and arity (L0618).
#[test]
fn kinds_of_elements() {
    let with = |line: &str| {
        program(&format!(
            "    variable a__count_i[N__COUNT_I] range -100__count_i .. 100__count_i := {{ all := 1__count_i }};\n    variable f__flag[N__COUNT_I] := {{ all := false }};\n    variable n__count_i_n[N__COUNT_I] range -100__count_i .. 100__count_i := {{ all := null }};\n    variable one__count_i range ? := 1__count_i;\n{line}"
        ))
    };
    for (line, want) in [
        ("    a__count_i := n__count_i_n + 1__count_i;\n", "L0921"),
        ("    show(f__flag.sum());\n", "L0925"),
        ("    show(one__count_i.sum());\n", "L0925"),
        ("    show(a__count_i.count_of());\n", "L0618"),
        // The elements' types meet the operators' rules (L0834).
        ("    f__flag := f__flag + 1__count_i;\n", "L0834"),
        ("    f__flag := f__flag and a__count_i;\n", "L0834"),
    ] {
        assert!(
            codes(&with(line)).contains(&want),
            "{line}: {:?}",
            codes(&with(line))
        );
    }
    // A comparison gives flags, stored only where flags are held.
    assert_eq!(
        codes(&with("    a__count_i := a__count_i > 0;\n")),
        vec!["L0818"]
    );
    // A procedure may not take a helper's name (K18).
    let helper = "procedure sum(void) {\n    return;\n} end sum;\n";
    assert_eq!(codes(helper), vec!["L0604"]);
}

/// `x.each(f, extra...)` (LN-599): a named pure function applied to every
/// element, the extra arguments passed unchanged to every call; it gives
/// an array of the function's results, which may be stored, combined, or
/// reduced.
pub(crate) const EACH_ELEMENT: &str = r#"constant N__COUNT_I := 4__count_i;
constant CAP__COUNT_I := 5__count_i;
constant STEP__COUNT_I := 3__count_i;

function clamped__count_i(value__count_i range 0 .. 100__count_i, limit__count_i range 0 .. 100__count_i) range 0 .. 100__count_i {
    return minimum(value__count_i, limit__count_i);
} end clamped__count_i;

function doubled__count_i(value__count_i range 0 .. 100__count_i) range 0 .. 200__count_i {
    return value__count_i + value__count_i;
} end doubled__count_i;

procedure show(shown__count_i range -1_000_000__count_i .. 1_000_000__count_i) {
    write_output("{shown__count_i}\n");
    return;
} end show;

procedure main(void) {
    variable a__count_i[N__COUNT_I] range 0 .. 100__count_i := { all := 1__count_i };
    variable c__count_i[N__COUNT_I] range 0 .. 100__count_i := { all := 0 };
    variable d__count_i[N__COUNT_I] range 0 .. 300__count_i := { all := 0 };
    a__count_i[first + 1__count_i] := STEP__COUNT_I * STEP__COUNT_I;
    c__count_i := a__count_i.each(clamped__count_i, CAP__COUNT_I);
    show(c__count_i[first + 1__count_i]);
    show(c__count_i.sum());
    d__count_i := a__count_i.each(doubled__count_i) + 1__count_i;
    show(d__count_i[first + 1__count_i]);
    show(a__count_i[first + 1__count_i .. first + STEP__COUNT_I].each(doubled__count_i).sum());
    show(a__count_i.each(clamped__count_i, CAP__COUNT_I).maximum());
    return;
} end main;
"#;

/// What `EACH_ELEMENT` writes.
pub(crate) const EACH_ELEMENT_OUTPUT: &str = "5\n8\n19\n22\n5\n";

#[test]
fn each_applies_a_function() {
    assert_eq!(run(EACH_ELEMENT).unwrap(), EACH_ELEMENT_OUTPUT);
    let with = |line: &str| {
        format!(
            "function twice__count_i(v__count_i range 0 .. 10__count_i) range 0 .. 20__count_i {{\n    return v__count_i + v__count_i;\n}} end twice__count_i;\nprocedure note(v__count_i range 0 .. 10__count_i) {{\n    return;\n}} end note;\n{}",
            program(&format!(
                "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := {{ all := 1__count_i }};\n    variable c__count_i[N__COUNT_I] range 0 .. 20__count_i := {{ all := 1__count_i }};\n{line}"
            ))
        )
    };
    for (line, want) in [
        ("    c__count_i := a__count_i.each(note);\n", "L0926"),
        (
            "    c__count_i := a__count_i.each(twice__count_i(1__count_i));\n",
            "L0926",
        ),
        (
            "    c__count_i := a__count_i.each(twice__count_i, 1__count_i);\n",
            "L0926",
        ),
        (
            "    c__count_i := a__count_i.each(absolute_value);\n",
            "L0926",
        ),
        (
            "    c__count_i := a__count_i.each(missing__count_i);\n",
            "L0605",
        ),
        ("    show(a__count_i.each(twice__count_i));\n", "L0920"),
    ] {
        assert!(
            codes(&with(line)).contains(&want),
            "{line}: {:?}",
            codes(&with(line))
        );
    }
    assert!(codes(&with(
        "    c__count_i := a__count_i.each(twice__count_i);\n"
    ))
    .is_empty());
}

/// LN-596: a view renames the dimensions it keeps (`row is x`, the
/// array's own name first, as in a call, LN-475), in their order, so an
/// array of other names joins an operation; turning it is an argument's
/// alone (L0639).
pub(crate) const RENAMED_VIEWS: &str = r#"constant ROWS__COUNT_I := 2__count_i;
constant COLUMNS__COUNT_I := 3__count_i;

procedure show(shown__count_i range -1_000_000__count_i .. 1_000_000__count_i) {
    write_output("{shown__count_i}\n");
    return;
} end show;

procedure main(void) {
    variable grid__count_i[x: ROWS__COUNT_I, y: COLUMNS__COUNT_I] range 0 .. 100__count_i := { all := 1__count_i };
    variable other__count_i[row: ROWS__COUNT_I, col: COLUMNS__COUNT_I] range 0 .. 10__count_i := { all := ROWS__COUNT_I };
    variable wide__count_i[row: ROWS__COUNT_I, col: COLUMNS__COUNT_I + 1__count_i] range 0 .. 10__count_i := { all := 1__count_i };
    other__count_i[row: first, col: last] := COLUMNS__COUNT_I;
    grid__count_i := grid__count_i + other__count_i[row is x, col is y];
    show(grid__count_i.sum());
    show(grid__count_i[x: first, y: last]);
    grid__count_i[x: first, y: all] := grid__count_i[x: first, y: all] - wide__count_i[row: first, col: first + 1__count_i .. first + COLUMNS__COUNT_I];
    show(grid__count_i.sum());
    show(other__count_i[row is x, col is y].maximum());
    return;
} end main;
"#;

/// What `RENAMED_VIEWS` writes.
pub(crate) const RENAMED_VIEWS_OUTPUT: &str = "19\n4\n16\n3\n";

#[test]
fn views_rename_their_dimensions() {
    assert_eq!(run(RENAMED_VIEWS).unwrap(), RENAMED_VIEWS_OUTPUT);
    let with = |line: &str| {
        program(&format!(
            "    variable g__count_i[x: N__COUNT_I, y: N__COUNT_I] range 0 .. 20__count_i := {{ all := 0 }};\n    variable h__count_i[row: N__COUNT_I, col: N__COUNT_I] range 0 .. 20__count_i := {{ all := 0 }};\n{line}"
        ))
    };
    assert!(codes(&with(
        "    g__count_i := g__count_i + h__count_i[row is x, col is y];\n"
    ))
    .is_empty());
    assert!(codes(&with(
        "    g__count_i := g__count_i + h__count_i[row is x, col: all];\n"
    ))
    .contains(&"L0637"));
    assert_eq!(
        codes(&with(
            "    g__count_i := g__count_i + h__count_i[col is y, row is x];\n"
        )),
        vec!["L0639"]
    );
    assert_eq!(
        codes(&with(
            "    g__count_i := g__count_i + h__count_i[row is x, col is x];\n"
        )),
        vec!["L0635"]
    );
}

/// The warnings, with their help, for a program that checks.
fn lints(src: &str) -> Vec<(&'static str, String)> {
    let (_, d) = crate::front_end(src);
    assert!(
        d.iter().all(|d| d.severity != crate::diag::Severity::Error),
        "{d:#?}"
    );
    d.iter()
        .map(|d| (d.code, d.help.clone().unwrap_or_default()))
        .collect()
}

/// LN-597, LN-598: a loop that is one array operation or one reduction is
/// a warning whose help is the replacement; a loop with a condition, an
/// early exit, a call, or a dependence between elements is not flagged.
#[test]
fn loops_that_are_array_operations_are_flagged() {
    let with = |lines: &str| {
        program(&format!(
            "    variable a__count_i[N__COUNT_I] range 0 .. 10__count_i := {{ all := 1__count_i }};\n    variable c__count_i[N__COUNT_I] range 0 .. 20__count_i := {{ all := 0 }};\n    variable f__flag[N__COUNT_I] := {{ all := true }};\n    variable total__count_i range ? := 0;\n    variable on__count_i range ? := 0;\n    variable best__count_i range ? := 0;\n{lines}    show(total__count_i + on__count_i + best__count_i);\n"
        ))
    };
    let flagged = [
        (
            "    start loop_add for x__count_i in a__count_i {\n        total__count_i := total__count_i + x__count_i;\n        restart loop_add;\n    } end loop_add;\n",
            "L0928",
            "total__count_i := total__count_i + a__count_i.sum();",
        ),
        (
            "    start loop_on for x__flag in f__flag {\n        start context_lit if x__flag {\n            on__count_i := on__count_i + 1__count_i;\n            leave context_lit;\n        } end context_lit;\n        restart loop_on;\n    } end loop_on;\n",
            "L0928",
            "on__count_i := on__count_i + f__flag.count_of(true);",
        ),
        (
            "    start loop_top for x__count_i in a__count_i {\n        start context_more if x__count_i > best__count_i {\n            best__count_i := x__count_i;\n            leave context_more;\n        } end context_more;\n        restart loop_top;\n    } end loop_top;\n",
            "L0928",
            "best__count_i := maximum(best__count_i, a__count_i.maximum())",
        ),
        (
            "    start loop_add if loop_add.restarts() < N__COUNT_I {\n        total__count_i := total__count_i + a__count_i[first + loop_add.restarts()];\n        restart loop_add;\n    } end loop_add;\n",
            "L0928",
            "total__count_i := total__count_i + a__count_i[first .. first + N__COUNT_I - 1__count_i].sum();",
        ),
        (
            "    start loop_copy if loop_copy.restarts() < N__COUNT_I {\n        c__count_i[first + loop_copy.restarts()] := a__count_i[first + loop_copy.restarts()] + 1__count_i;\n        restart loop_copy;\n    } end loop_copy;\n",
            "L0927",
            "c__count_i[first .. first + N__COUNT_I - 1__count_i] := a__count_i[first .. first + N__COUNT_I - 1__count_i] + 1__count_i;",
        ),
    ];
    for (lines, code, help) in flagged {
        let got = lints(&with(lines));
        assert_eq!(got.len(), 1, "{lines}: {got:?}");
        assert_eq!(got[0].0, code, "{lines}");
        assert!(got[0].1.contains(help), "{lines}: {}", got[0].1);
    }
    let kept = [
        // A condition on each element: a masked update stays a loop (LN-594).
        "    start loop_dim if loop_dim.restarts() < N__COUNT_I {\n        start context_low if a__count_i[first + loop_dim.restarts()] > 0 {\n            c__count_i[first + loop_dim.restarts()] := 1__count_i;\n            leave context_low;\n        } end context_low;\n        restart loop_dim;\n    } end loop_dim;\n",
        // A dependence between elements: a running total.
        "    start loop_run if loop_run.restarts() < THREE__COUNT_I {\n        c__count_i[first + loop_run.restarts() + 1__count_i] := c__count_i[first + loop_run.restarts()] + 1__count_i;\n        restart loop_run;\n    } end loop_run;\n",
        // The counter used as a value.
        "    start loop_count if loop_count.restarts() < N__COUNT_I {\n        c__count_i[first + loop_count.restarts()] := loop_count.restarts();\n        restart loop_count;\n    } end loop_count;\n",
        // An early exit: a search.
        "    start loop_find for x__count_i in a__count_i {\n        leave loop_find if x__count_i > 1__count_i;\n        total__count_i := total__count_i + x__count_i;\n        restart loop_find;\n    } end loop_find;\n",
    ];
    for lines in kept {
        assert!(lints(&with(lines)).is_empty(), "{lines}");
    }
    // The array forms give the same results as the loops.
    let looped = with(flagged[0].0);
    let reduced = with("    total__count_i := total__count_i + a__count_i.sum();\n");
    assert_eq!(run(&looped), run(&reduced));
}
