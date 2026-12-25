//! Tests of the fixes for Advent of Code 2016's findings 38, 46, 47, and
//! 50, and of the bounds message for an empty array. Programs run on the
//! VM and natively here (`tests::run_in`, which must agree), and on Linux
//! too in `native/differential.rs`.

use crate::tests::{main_with, run_in};

fn diags(src: &str) -> Vec<crate::diag::Diagnostic> {
    crate::front_end_with(src, &[]).1
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", ".".into())
}

/// Finding 38: digits that don't fit 64 bits are no number, so
/// `parse_integer()` gives null on every engine (the VM's 128 bits would
/// hold them), and the program validates the line where it reads it.
pub(crate) const PARSE_PAST_64_BITS: &str = "procedure main(void) {
    show(\"9223372036854775807\");
    show(\"9223372036854775808\");
    show(\"-9223372036854775808\");
    show(\"-9223372036854775809\");
    show(\"+9223372036854775807\");
    show(\"3-99999999999999999999999\");
    show(\"99999999999999999999999-3\");
    show(\"000000000000000000000000042\");
    show(\"12x\");
    show(\"x\");
    return;
}

procedure show(t__text[]) {
    constant N__COUNT_I_N := t__text.parse_integer();
    start context_n on N__COUNT_I_N {
        null {
            write_output(\"null\\n\");
            leave context_n;
        }
        not null {
            write_output(\"{N__COUNT_I_N}\\n\");
            leave context_n;
        }
    } end context_n;
    return;
}
";

pub(crate) const PARSE_PAST_64_BITS_OUT: &str = "9223372036854775807\nnull\n-9223372036854775808\nnull\n9223372036854775807\n3\nnull\n42\n12\nnull\n";

/// Finding 47: a view of an array of nullable values is read as the array
/// is, by `for` and as an argument.
pub(crate) const NULLABLE_VIEWS: &str = "constant LEG_STARTS__COUNT_I_N := {
    1__count_i,
    null,
    3__count_i,
    4__count_i,
};
constant LEGS__COUNT_I := 3__count_i;
constant SPAN__COUNT_I := 2__count_i;

procedure show(xs__count_i_n[] range 0 .. 9__count_i) {
    start loop_each for x__count_i_n in xs__count_i_n {
        start context_x on x__count_i_n {
            null {
                write_output(\"null\\n\");
                leave context_x;
            }
            not null {
                write_output(\"{x__count_i_n}\\n\");
                leave context_x;
            }
        } end context_x;
        restart loop_each;
    } end loop_each;
    return;
}

procedure main(void) {
    variable starts__count_i_n[4__count_i] range 0 .. 9__count_i := LEG_STARTS__COUNT_I_N;
    variable n__count_i range 0 .. 4__count_i := LEGS__COUNT_I;
    start loop_legs for start__count_i_n in starts__count_i_n[first .. first + (n__count_i - 1__count_i)] {
        start context_shown_12 if start__count_i_n is null {
            write_output(\"true\\n\");
            leave context_shown_12;
        } else {
            write_output(\"false\\n\");
            leave context_shown_12;
        } end context_shown_12;
        restart loop_legs;
    } end loop_legs;
    show(starts__count_i_n[first + 1__count_i .. first + SPAN__COUNT_I]);
    show(starts__count_i_n[last .. last]);
    return;
}
";

pub(crate) const NULLABLE_VIEWS_OUT: &str = "false\ntrue\nfalse\nnull\n3\n4\n";

/// An index into an empty array (here a view of none of an array's
/// elements) says the array is empty, not that the index is outside 0..0.
pub(crate) const EMPTY_INDEX: &str = "procedure at(xs__count_i[] range 0 .. 9__count_i) {
    write_output(\"{xs__count_i.capacity()}\");
    write_output(\"\\n\");
    write_output(\"{xs__count_i[first]}\");
    write_output(\"\\n\");
    return;
}

procedure main(void) {
    variable x__count_i[3__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    at(x__count_i[first .. first - 1__count_i]);
    at(x__count_i);
    return;
}
";

#[test]
fn parse_integer_past_64_bits_is_null() {
    assert_eq!(run(PARSE_PAST_64_BITS).unwrap(), PARSE_PAST_64_BITS_OUT);
}

#[test]
fn views_of_nullable_arrays_are_read_as_the_array() {
    assert!(
        diags(NULLABLE_VIEWS).is_empty(),
        "{:#?}",
        diags(NULLABLE_VIEWS)
    );
    assert_eq!(run(NULLABLE_VIEWS).unwrap(), NULLABLE_VIEWS_OUT);
    // Its elements still may be null: a parameter that holds none takes
    // neither the array nor a view of it.
    let src = format!(
        "{}\nprocedure total(xs__count_i[] range 0 .. 9__count_i) {{\n    return;\n}}\n",
        NULLABLE_VIEWS.replace(
            "    show(starts__count_i_n[last .. last]);\n",
            "    total(starts__count_i_n[first .. first + (SPAN__COUNT_I - 1__count_i)]);\n    total(starts__count_i_n);\n"
        )
    );
    let d = diags(&src);
    let got: Vec<(&str, &str)> = d.iter().map(|d| (d.code, d.message.as_str())).collect();
    assert_eq!(
        got,
        vec![
            (
                "L0815",
                "`starts__count_i_n[first .. first + (SPAN__COUNT_I - 1__count_i)]` may hold null, but `xs__count_i` holds no null"
            ),
            (
                "L0815",
                "`starts__count_i_n` may hold null, but `xs__count_i` holds no null"
            ),
        ]
    );
    // A nullable text is one value: its view needs a check first.
    let text =
        main_with("    constant SPAN__COUNT_I := 2__count_i;\n    variable t__text_n[5__count_i] := null;\n    write_output(t__text_n[first .. first + (SPAN__COUNT_I - 1__count_i)]);\n");
    let d = diags(&text);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(
        d[0].message,
        "`t__text_n` may be null; check it before using it"
    );
}

#[test]
fn an_index_into_an_empty_array_says_it_is_empty() {
    let mut out = Vec::new();
    let errors = crate::run_program(EMPTY_INDEX, &[], "main", ".".into(), &mut out).unwrap_err();
    assert_eq!(String::from_utf8(out).unwrap(), "0\n");
    assert_eq!(errors[0].code, "L1001");
    assert_eq!(errors[0].message, "first is outside an empty array");
    assert_eq!(run(EMPTY_INDEX), Err(vec!["L1001"]));
    // A store, and an array that isn't empty.
    let src = main_with(
        "    constant PAST_END__COUNT_I := 3__count_i;\n    constant MARK__COUNT_I := 2__count_i;\n    variable x__count_i[3__count_i] range 0 .. 9__count_i := { all := 1__count_i };\n    variable i__count_i range 0 .. 9__count_i := PAST_END__COUNT_I;\n    x__count_i[first + i__count_i] := MARK__COUNT_I;\n",
    );
    let errors = crate::tests::run_shown(&[], &src, "main", ".".into())
        .1
        .unwrap_err();
    assert_eq!(errors[0].message, "first + 3 is past last (first + 2)");
}

#[test]
fn anchors_are_written_once() {
    let src = |index: &str| {
        main_with(&format!(
            "    constant WIDTH__COUNT_I := 2__count_i;\n    constant REACH__COUNT_I := 3__count_i;\n    variable x__count_i[5__count_i] range 0 .. 9__count_i := {{ all := 0 }};\n    variable w__count_i range 1__count_i .. 3__count_i := WIDTH__COUNT_I;\n    write_output(\"{{x__count_i[{index}]}}\");\n"
        ))
    };
    // Finding 46: L0827's help keeps the one `first` and groups the count.
    let d = diags(&src("first + w__count_i - 1__count_i"));
    let l0827 = d.iter().find(|d| d.code == "L0827").expect("L0827");
    assert!(
        l0827
            .help
            .as_deref()
            .unwrap()
            .starts_with("write `x__count_i[first + (w__count_i - 1__count_i)]`"),
        "{l0827:#?}"
    );
    let d = diags(&src("first - w__count_i + REACH__COUNT_I"));
    let l0827 = d.iter().find(|d| d.code == "L0827").expect("L0827");
    assert!(
        l0827
            .help
            .as_deref()
            .unwrap()
            .starts_with("write `x__count_i[first - (w__count_i - REACH__COUNT_I)]`"),
        "{l0827:#?}"
    );
    // The help as it was written, and every other anchor inside the count,
    // are errors: the anchor would be counted twice.
    for (index, better) in [
        (
            "first + ((first + w__count_i) - 1__count_i)",
            "x__count_i[first + (w__count_i - 1__count_i)]",
        ),
        (
            "first + (first + w__count_i)",
            "x__count_i[first + w__count_i]",
        ),
        (
            "last - (first + 1__count_i)",
            "x__count_i[last - 1__count_i]",
        ),
    ] {
        let d = diags(&src(index));
        assert_eq!(d.len(), 1, "{index}: {d:#?}");
        assert_eq!(d[0].code, "L0826", "{index}");
        assert_eq!(
            d[0].help.as_deref(),
            Some(format!("write `{better}`").as_str())
        );
    }
    let d = diags(&src("last - (last - 1__count_i)"));
    assert_eq!(d[0].code, "L0826");
    assert!(d[0]
        .message
        .contains("counts from `last` and then from `last` again"));
    // A position inside another index is that index's own.
    let nested = main_with(
        "    variable x__count_i[5__count_i] range 0 .. 4__count_i := { all := 0 };\n    write_output(\"{x__count_i[first + x__count_i[first]]}\");\n    write_output(\"\\n\");\n",
    );
    assert!(diags(&nested).is_empty(), "{:#?}", diags(&nested));
    assert_eq!(run(&nested).unwrap(), "0\n");
}

#[test]
fn a_nullable_value_is_compared_after_a_test() {
    // Finding 50: null is no value, so `==` and `!=` don't take it (R82,
    // R91); the help gives the one-line form, which runs the comparison
    // only when the value is present (R106). The value is read, so it may
    // be null (a value stored is known present, LN-1522).
    let body = |line: &str| {
        main_with(&format!(
            "    constant TARGET__COUNT_I := 3__count_i;\n    variable x__count_i_n range 0 .. 9__count_i := \"03\".parse_integer();\n    start context_check if {line} {{\n        write_output(\"true\\n\");\n        leave context_check;\n    }} else {{\n        write_output(\"false\\n\");\n        leave context_check;\n    }} end context_check;\n"
        ))
    };
    let d = diags(&body("x__count_i_n == TARGET__COUNT_I"));
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0815");
    assert_eq!(
        d[0].message,
        "`x__count_i_n` may be null, and null is no value, so `==` can't compare it"
    );
    assert!(d[0].help.as_deref().unwrap().starts_with(
        "test it first, in one line: `(x__count_i_n is not null) and (x__count_i_n == TARGET__COUNT_I)`"
    ));
    let d = diags(&body("TARGET__COUNT_I != x__count_i_n"));
    assert!(d[0].help.as_deref().unwrap().contains(
        "`(x__count_i_n is null) or (x__count_i_n != TARGET__COUNT_I)` if null counts as different, or `(x__count_i_n is not null) and (x__count_i_n != TARGET__COUNT_I)` if it doesn't"
    ));
    // An array (or a view) that may hold null isn't compared whole either.
    let arrays = main_with(
        "    variable a__count_i_n[2__count_i] range 0 .. 9__count_i := { all := null };\n    variable b__count_i_n[2__count_i] range 0 .. 9__count_i := { all := 1__count_i };\n    write_output(a__count_i_n[first .. first] == b__count_i_n[first .. first]);\n",
    );
    let d = diags(&arrays);
    assert_eq!(d.len(), 2, "{d:#?}");
    assert_eq!(
        d[0].message,
        "`a__count_i_n[first .. first]` may hold null, and null is no value, so `==` can't compare it"
    );
    // The forms the help gives check and run.
    for (line, out) in [
        (
            "(x__count_i_n is not null) and (x__count_i_n == TARGET__COUNT_I)",
            "true\n",
        ),
        (
            "(x__count_i_n is null) or (x__count_i_n != TARGET__COUNT_I)",
            "false\n",
        ),
    ] {
        assert!(diags(&body(line)).is_empty(), "{line}");
        assert_eq!(run(&body(line)).unwrap(), out, "{line}");
    }
}
