//! The help audit of 2026-11-30 (LN-1450 to LN-1499): each help line
//! that offers code to write is checked by writing it, and each follow-on
//! error the audit met is checked gone.

use crate::diag::Diagnostic;

const UNITS: &str = "unit metres;\nunit seconds;\n";

fn diags_with(src: &str, recipe: &str) -> Vec<Diagnostic> {
    let recipes = [crate::Recipe {
        file: "units.recipe".into(),
        source: format!("{UNITS}{recipe}"),
    }];
    crate::front_end_with(src, &recipes).1
}

fn diags(src: &str) -> Vec<Diagnostic> {
    diags_with(src, "")
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

/// A program of one procedure, `main`, with `body`.
fn main_with(body: &str) -> String {
    format!("procedure main(void) {{\n{body}    return;\n}} end main;\n")
}

/// `bad` gets `code` (and only errors of that code) with a help holding
/// `fix`, and `good`, which writes `fix`, checks clean.
fn fixes(bad: &str, code: &str, fix: &str, good: &str) {
    fixes_with(bad, "", code, fix, good, "");
}

fn fixes_with(bad: &str, bad_recipe: &str, code: &str, fix: &str, good: &str, good_recipe: &str) {
    let d = diags_with(bad, bad_recipe);
    let found = d
        .iter()
        .find(|d| d.code == code)
        .unwrap_or_else(|| panic!("{code} not reported:\n{bad}\n{d:#?}"));
    let help = found.help.clone().unwrap_or_default();
    assert!(help.contains(fix), "{code}'s help lacks `{fix}`: {help}");
    let after = diags_with(good, good_recipe);
    assert!(
        after.is_empty(),
        "the fix doesn't check:\n{good}\n{after:#?}"
    );
    assert!(
        good.contains(fix.trim_matches('`')),
        "the fix isn't in the program"
    );
}

#[test]
fn argument_bytes_are_never_text_when_checking() {
    // LN-1450: stored in text, `argument(k)` stopped every run (L1010).
    let src = main_with(
        "    constant ARG__TEXT[64__count_i] := argument(0);\n    write_output(\"{ARG__TEXT}\\n\");\n",
    );
    let d = diags(&src);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0818"],
        "{d:#?}"
    );
    assert!(d[0]
        .help
        .as_deref()
        .unwrap_or("")
        .contains("`name__byte[]`"));
    let sizeless = main_with("    constant ARG__TEXT := argument(0);\n");
    let d = diags(&sizeless);
    let l0852 = d.iter().find(|d| d.code == "L0852").expect("L0852");
    assert!(l0852.message.contains("bytes"), "{}", l0852.message);
    assert!(l0852
        .help
        .as_deref()
        .unwrap_or("")
        .contains("write_output(argument(k));"));
    // Passed straight on, it checks.
    assert!(codes(&main_with("    write_output(argument(0));\n")).is_empty());
}

#[test]
fn a_context_that_falls_off_its_end_is_left_not_restarted() {
    // LN-1451.
    let bad = main_with(
        "    start context_a if argument_count() > 0 {\n        write_output(\"a\");\n    } end context_a;\n",
    );
    let good = main_with("    start context_a if argument_count() > 0 {\n        write_output(\"a\");\n        leave context_a;\n    } end context_a;\n");
    fixes(&bad, "L0502", "`leave context_a;`", &good);
    let help = diags(&bad)[0].help.clone().unwrap_or_default();
    assert!(!help.contains("restart"), "{help}");
}

#[test]
fn a_late_declaration_is_written_as_it_must_be() {
    // LN-1452: lower case, and a whole number's `range ?`.
    let bad = main_with("    write_output(\"a\");\n    constant A__COUNT_I_N := null;\n    write_output(\"{A__COUNT_I_N is null}\");\n");
    let d = diags(&bad);
    let l0627 = d.iter().find(|d| d.code == "L0627").expect("L0627");
    assert!(
        l0627
            .help
            .as_deref()
            .unwrap_or("")
            .contains("`variable a__count_i_n range ?;`"),
        "{l0627:#?}"
    );
}

#[test]
fn text_types_and_numbers_in_help_carry_their_names() {
    // LN-1453: an array of texts.
    let bad = "constant WORDS__TEXT := {\n    \"ab\",\n    \"cde\",\n};\n";
    let good = "constant WORDS__WORD[2__count_i] := {\n    \"ab\",\n    \"cde\",\n};\n";
    fixes_with(
        bad,
        "",
        "L0243",
        "`WORDS__WORD[2__count_i]`",
        good,
        "type word is text[3__count_i];\n",
    );
    let help = diags(bad)[0].help.clone().unwrap_or_default();
    assert!(help.contains("`type word is text[3__count_i];`"), "{help}");
    // LN-1454: a number beside a float is a float.
    let bad = "function half__metres_f(d__metres_f) {\n    return d__metres_f * 0.5;\n} end half__metres_f;\n";
    let good =
        "function half__metres_f(d__metres_f) {\n    return d__metres_f * 0.5__count_f;\n} end half__metres_f;\n";
    fixes(bad, "L0311", "`0.5__count_f`", good);
    assert_eq!(codes(bad), vec!["L0311"], "no L0305 beside it");
    // LN-1459: a bare hex constant, shown as written.
    let d = diags("constant MASK__COUNT_I := 0xFF;\n");
    assert_eq!(d.len(), 1, "{d:#?}");
    assert!(d[0].message.contains("`0xFF`"), "{}", d[0].message);
    fixes(
        "constant MASK__COUNT_I := 0xFF;\n",
        "L0311",
        "`0xFF__count_i`",
        "constant MASK__COUNT_I := 0xFF__count_i;\n",
    );
    // LN-1485: one wording where no unit is known.
    let d = diags(&main_with("    variable xs__count_i[4__count_i] range 0 .. 9__count_i := { all := 0 };\n    write_output(\"{xs__count_i[3]}\");\n"));
    let l0311 = d.iter().find(|d| d.code == "L0311").expect("L0311");
    assert!(
        l0311
            .help
            .as_deref()
            .unwrap_or("")
            .contains("the number with the unit and letter of where it stands"),
        "{l0311:#?}"
    );
}

const XS: &str = "    variable xs__count_i[5__count_i] range 0 .. 9__count_i := { all := 0 };\n    variable i__count_i range 0 .. 3__count_i := 1__count_i;\n    variable at__index_i range ? := first;\n";

#[test]
fn positions_in_help_are_anchored_and_named() {
    // LN-1455: `-1` is the last item.
    fixes(
        &main_with(&format!(
            "{XS}    write_output(\"{{xs__count_i[-1__count_i]}}\");\n"
        )),
        "L0827",
        "`xs__count_i[last]`",
        &main_with(&format!(
            "{XS}    write_output(\"{{xs__count_i[last]}}\");\n"
        )),
    );
    // LN-1456: bare numbers are named, and a position is the anchor.
    fixes(
        &main_with(&format!(
            "{XS}    write_output(\"{{xs__count_i[i__count_i + 1]}}\");\n"
        )),
        "L0827",
        "`xs__count_i[first + i__count_i + 1__count_i]`",
        &main_with(&format!(
            "{XS}    write_output(\"{{xs__count_i[first + i__count_i + 1__count_i]}}\");\n"
        )),
    );
    fixes(
        &main_with(&format!(
            "{XS}    write_output(\"{{xs__count_i[i__count_i + at__index_i]}}\");\n"
        )),
        "L0827",
        "`xs__count_i[at__index_i + i__count_i]`",
        &main_with(&format!(
            "{XS}    write_output(\"{{xs__count_i[at__index_i + i__count_i]}}\");\n"
        )),
    );
    // LN-1456, LN-1464: brackets of their own, as C writes them; the
    // positions in them aren't reported again.
    let grid = "    variable g__count_i[x: 4__count_i][y: 3__count_i] range 0 .. 9__count_i := { all := 0 };\n    variable r__count_i range 0 .. 2__count_i := 1__count_i;\n    variable c__count_i range 0 .. 3__count_i := 1__count_i;\n";
    let bad = main_with(&format!(
        "{grid}    write_output(\"{{g__count_i[r__count_i][c__count_i]}}\");\n"
    ));
    assert_eq!(codes(&bad), vec!["L0633"]);
    fixes(
        &bad,
        "L0633",
        "`g__count_i[x: first + c__count_i][y: first + r__count_i]`",
        &main_with(&format!("{grid}    write_output(\"{{g__count_i[x: first + c__count_i][y: first + r__count_i]}}\");\n")),
    );
    let bad = "constant H__COUNT_I := 3__count_i;\nconstant W__COUNT_I := 4__count_i;\nconstant GRID__FLAG[H__COUNT_I][W__COUNT_I] := { all := false };\n";
    let d = diags(bad);
    let l0633 = d.iter().find(|d| d.code == "L0633").expect("L0633");
    assert!(
        l0633
            .help
            .as_deref()
            .unwrap_or("")
            .contains("`GRID__FLAG[x: W__COUNT_I][y: H__COUNT_I]`"),
        "{l0633:#?}"
    );
    // LN-1457, LN-1655: a chain of `+` and `-` goes on without parentheses;
    // LN-1651: the help leads with the count from `first`, and names no
    // made-up position.
    let d = diags(&main_with(&format!("{XS}    variable n__count_i range ? := 0;\n    n__count_i := i__count_i + at__index_i;\n    write_output(\"{{n__count_i}}\");\n")));
    let l0716 = d.iter().find(|d| d.code == "L0716").expect("L0716");
    let help = l0716.help.as_deref().unwrap_or("");
    assert!(
        help.contains("its count from the start is `i__count_i + at__index_i - first`"),
        "{l0716:#?}"
    );
    assert!(!help.contains("start__index_i"), "{l0716:#?}");
}

#[test]
fn constants_and_lists_say_what_they_are() {
    // LN-1462.
    let d = diags(&main_with(
        "    constant K__COUNT_I := 4__count_i;\n    K__COUNT_I := 5__count_i;\n",
    ));
    assert!(d[0].message.contains("is a constant"), "{d:#?}");
    // LN-1494: a list on one line is one error, with its items named.
    let bad = main_with("    constant XS__COUNT_I[3__count_i] := {5, 3, 9};\n    write_output(\"{XS__COUNT_I[first]}\");\n");
    let d = diags(&bad);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0603"],
        "{d:#?}"
    );
    assert!(d[0].help.as_deref().unwrap_or("").contains("`5__count_i,`"));
}

#[test]
fn text_is_joined_with_holes_and_declares_its_capacity() {
    // LN-1486.
    let bad = main_with(
        "    variable out__text[8__count_i] := \"\";\n    out__text := out__text + \"x\";\n",
    );
    fixes(
        &bad,
        "L0609",
        "`out__text := \"{out__text}x\";`",
        &main_with("    variable out__text[8__count_i] := \"\";\n    out__text := \"{out__text}x\";\n    write_output(out__text);\n"),
    );
    // LN-1483: one error, at the declaration.
    let bad = main_with("    variable t__text := \"abc\";\n    write_output(t__text[first]);\n    start loop_c for c__character in t__text {\n        restart loop_c;\n    } end loop_c;\n");
    let d = diags(&bad);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0609"],
        "{d:#?}"
    );
    assert!(d[0]
        .help
        .as_deref()
        .unwrap_or("")
        .contains("`variable t__text[80__count_i] := ...;`"));
}

#[test]
fn habits_from_other_languages_get_lanes_word() {
    let one = |body: &str, code: &str, says: &str| {
        let d = diags(&main_with(&format!("    variable i__count_i range 0 .. 10__count_i := 1__count_i;\n    variable p__flag := true;\n{body}")));
        let e = d
            .iter()
            .find(|d| d.code == code)
            .unwrap_or_else(|| panic!("{body}: {d:#?}"));
        let text = format!("{} {}", e.message, e.help.clone().unwrap_or_default());
        assert!(text.contains(says), "{body}: {text}");
        d
    };
    // LN-1480: `&&` and `||` once each.
    let d = one(
        "    p__flag := (i__count_i > 0) && p__flag;\n",
        "L0101",
        "`and`",
    );
    assert_eq!(d.iter().filter(|d| d.code == "L0101").count(), 1);
    one(
        "    p__flag := (i__count_i > 0) || p__flag;\n",
        "L0101",
        "`or`",
    );
    one(
        "    i__count_i := i__count_i ** 2__count_i;\n",
        "L0201",
        "`**`",
    );
    one(
        "    i__count_i := p__flag ? 1__count_i : 2__count_i;\n",
        "L0201",
        "`? :`",
    );
    one(
        "    p__flag := i__count_i <> 2__count_i;\n",
        "L0201",
        "`!=`",
    );
    // LN-1490.
    one(
        "    i__count_i := i__count_i // 2__count_i;\n",
        "L0213",
        "`(a / b).round_toward_negative()`",
    );
    // LN-1468.
    one("    write_output(\"a\" + \"b\");\n", "L0834", "holes");
    one(
        "    i__count_i := i__count_i << 2__count_i;\n",
        "L0834",
        "`to_bits64(n) << 2__count_i`",
    );
    // LN-1491.
    one(
        "    i__count_i := abs(i__count_i);\n",
        "L0605",
        "`absolute_value(x)`",
    );
    one("    i__count_i := len(\"abc\");\n", "L0605", "`t.used()`");
    one(
        "    i__count_i := min(i__count_i, 3__count_i);\n",
        "L0605",
        "`minimum(a, b)`",
    );
    one("    p__flag := None;\n", "L0605", "`null`");
    one(
        "    i__count_i := i + 1__count_i;\n",
        "L0605",
        "`i__count_i`",
    );
    // LN-1492.
    let loop_with = |word: &str| {
        format!("    start loop_a if loop_a.restarts() < 3__count_i {{\n        {word};\n    }} end loop_a;\n")
    };
    let d = one(&loop_with("break"), "L0212", "`leave loop_name;`");
    assert!(!d.iter().any(|d| d.code == "L0307"), "LN-1463: {d:#?}");
    one(&loop_with("continue"), "L0212", "`restart loop_name;`");
    // LN-1493.
    for (src, says) in [
        ("struct point {\n}\n", "`record point {`"),
        ("enum color {\n}\n", "`choice"),
        ("import common;\n", "`use local"),
        ("class thing {\n}\n", "`record"),
    ] {
        let d = diags(src);
        assert!(
            d.iter()
                .any(|d| d.code == "L0212" && d.help.as_deref().unwrap_or("").contains(says)),
            "{src}: {d:#?}"
        );
    }
    // LN-1480: a `for` over numbers.
    one(
        "    start loop_i for k__count_i in 0 .. 10__count_i {\n        restart loop_i;\n    } end loop_i;\n",
        "L0201",
        "`start loop_i if loop_i.restarts() < 11__count_i {`",
    );
}

#[test]
fn one_mistake_gets_one_error() {
    // LN-1465: an unknown name in a hole isn't said to have no unit.
    assert_eq!(
        codes(&main_with("    write_output(\"{nothere__count_i}\");\n")),
        vec!["L0605"]
    );
    assert_eq!(
        codes(&main_with(
            "    write_output(\"{doubled__count_i(2__count_i)}\");\n"
        )),
        vec!["L0605"]
    );
    // LN-1499: an unknown context's leave, then a `return`.
    let src = main_with("    start context_a {\n        leave context_b;\n    } end context_a;\n");
    assert_eq!(codes(&src), vec!["L0501"]);
    // LN-1499: text left open, and what it swallowed.
    let src = main_with("    write_output(\"abc);\n");
    assert_eq!(codes(&src), vec!["L0102"]);
    // LN-1463: a parse error hid the `restart`.
    let src = main_with("    start loop_a if loop_a.restarts() < 3__count_i {\n        if true {\n        }\n        restart loop_a;\n    } end loop_a;\n");
    assert!(!codes(&src).contains(&"L0307"), "{:?}", codes(&src));
}

#[test]
fn certain_failures_are_reported_when_checking() {
    // LN-1487 (R100).
    let index = main_with("    variable a__count_i[3__count_i] range 0 .. 9__count_i := { all := 0 };\n    a__count_i[first + 5__count_i] := 1__count_i;\n");
    let d = diags(&index);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0726"],
        "{d:#?}"
    );
    assert!(
        d[0].message.contains("`first + 5`") && d[0].message.contains("`first + 2`"),
        "{}",
        d[0].message
    );
    let past = main_with("    variable xs__count_i[3__count_i] range 0 .. 9__count_i := { all := 0 };\n    write_output(\"{xs__count_i[last + 1__count_i]}\");\n");
    assert_eq!(codes(&past), vec!["L0726"]);
    let zero = main_with("    variable i__count_i range 0 .. 9__count_i := 4__count_i;\n    constant Q__COUNT_I := (i__count_i / 0).round_toward_zero();\n    write_output(\"{Q__COUNT_I}\");\n");
    assert_eq!(codes(&zero), vec!["L0727"]);
    let compare = main_with("    variable xs__count_i[3__count_i] range 0 .. 9__count_i := { all := 0 };\n    variable ys__count_i[4__count_i] range 0 .. 9__count_i := { all := 0 };\n    start context_x if xs__count_i == ys__count_i {\n        leave context_x;\n    } end context_x;\n");
    assert_eq!(codes(&compare), vec!["L0922"]);
    // An index or divisor that may be fine is checked when it runs.
    let maybe = main_with("    variable a__count_i[3__count_i] range 0 .. 9__count_i := { all := 0 };\n    variable k__count_i range 0 .. 9__count_i := 1__count_i;\n    a__count_i[first + k__count_i] := (9__count_i / k__count_i).round_toward_zero();\n");
    assert!(codes(&maybe).is_empty(), "{:?}", codes(&maybe));
}

#[test]
fn help_names_what_the_caller_wrote_and_what_is_built_in() {
    // LN-1496.
    let src = "function halved__count_i(n__count_i range 0 .. 100__count_i) range 0 .. 50__count_i\n-- requires (n__count_i rem 2__count_i) == 0;\n{\n    return (n__count_i / 2__count_i).round_toward_zero();\n} end halved__count_i;\nprocedure main(void) {\n    variable k__count_i range 0 .. 100__count_i := 3__count_i;\n    write_output(\"{halved__count_i(k__count_i)}\");\n    return;\n} end main;\n";
    let d = diags(src);
    let l0909 = d.iter().find(|d| d.code == "L0909").expect("L0909");
    assert!(
        l0909.message.contains("(k__count_i rem 2__count_i) == 0"),
        "{}",
        l0909.message
    );
    // LN-1478.
    let d = diags(&main_with(
        "    variable a__teaspoons_i range 0 .. 9__teaspoons_i := 0;\n",
    ));
    let l0710 = d.iter().find(|d| d.code == "L0710").expect("L0710");
    assert!(l0710.message.contains("`byte`") && l0710.message.contains("`index`"));
    // LN-1479: a type that isn't declared.
    let d = diags("function f__flag(here__point) {\n    return true;\n} end f__flag;\n");
    let l0409 = d.iter().find(|d| d.code == "L0409").expect("L0409");
    assert!(
        l0409
            .message
            .contains("no record, choice, outcome, or text type `point`"),
        "{}",
        l0409.message
    );
    assert!(!l0409.message.contains("`_r`"));
}

#[test]
fn lane_explain_finds_a_code_written_another_way() {
    // LN-1498.
    assert_eq!(crate::diag::normalized("311").as_deref(), Some("L0311"));
    assert_eq!(crate::diag::normalized("L311").as_deref(), Some("L0311"));
    assert_eq!(crate::diag::normalized("l0311").as_deref(), Some("L0311"));
    assert_eq!(crate::diag::normalized("R22"), None);
    assert!(crate::diag::near("L0113").contains("`L0112`"));
    assert!(crate::diag::list()
        .lines()
        .any(|l| l.starts_with("L0311  ")));
}

#[test]
fn an_unknown_start_names_the_file_and_the_starts() {
    // LN-1466.
    let (program, _) = crate::front_end_with(&main_with(""), &[]);
    let d = crate::start::find(&program, "nothere").unwrap_err();
    assert!(d.help.as_deref().unwrap_or("").contains("`main`"), "{d:#?}");
    let shown = crate::diag::render_human(&d, "p.lane", "procedure main(void) {");
    assert!(
        shown.contains("--> p.lane\n") && !shown.contains(":0:0"),
        "{shown}"
    );
}

/// `lane help` names every launch field `lane debug --dap` reads, and the
/// requests of Lane's own (LN-1595, LN-1603, LN-1620, LN-1642).
#[test]
fn help_documents_every_launch_field_of_debug() {
    let help = crate::help::HELP;
    let section = &help[help.find("  debug --dap").expect("a debug section")..];
    let section = &section[..section.find("\n\n").unwrap_or(section.len())];
    for field in [
        "`main`",
        "`args`",
        "`input`",
        "`stopOnEntry`",
        "`target`",
        "`keepChecks`",
        "`auditChecks`",
        "`stepBackMemory`",
        "`stepBackInto`",
        "`stepBackOut`",
    ] {
        assert!(
            section.contains(field),
            "`lane help` doesn't say what `lane debug` does with {field}"
        );
    }
}

/// `lane help` says what `lane debug` evaluates and where (LN-1591,
/// LN-1720, LN-1722, LN-1726, LN-1727, LN-1742).
#[test]
fn help_says_what_debug_evaluates() {
    let help = crate::help::HELP;
    let section = &help[help.find("  debug --dap").expect("a debug section")..];
    let section = &section[..section.find("\n\n").unwrap_or(section.len())];
    let flat = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for said in [
        "Copy Value copies every item of an array, up to 100,000",
        "take any Lane expression",
        "in a module's routine with that module's names",
        "against the files as the launch read them",
        "hovering a part of a path shows the path up to it",
        "each connection with its item's type",
    ] {
        assert!(flat.contains(said), "`lane help` doesn't say: {said}");
    }
}

/// `lane help` says a test program that drives tasks is debugged, and how
/// its threads, logical time and steps go (LN-1590).
#[test]
fn help_says_how_a_program_with_tasks_is_debugged() {
    let help = crate::help::HELP;
    let section = &help[help.find("  debug --dap").expect("a debug section")..];
    let section = &section[..section.find("\n\n").unwrap_or(section.len())];
    let flat = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for said in [
        "A test program that drives a program with tasks is debugged",
        "each task is a thread",
        "a stop holds logical time",
        "`Logical time` scope",
        "Step Over at a job's last statement goes to the next job",
    ] {
        assert!(flat.contains(said), "`lane help` doesn't say: {said}");
    }
}

/// `lane help` documents every flag `lane build` takes, `--debug-info`
/// and `--debug-info=embedded` (LN-1586, LN-1610) among them, in the
/// command's own section.
#[test]
fn help_documents_every_flag_of_build() {
    let help = crate::help::HELP;
    let section = &help[help.find("  build <file.lane>").expect("a build section")..];
    let section = &section[..section.find("\n\n").unwrap_or(section.len())];
    for flag in [
        "--main",
        "--target",
        "-o out",
        "--checks needed|all|none",
        "--debug-info",
        "--debug-info=embedded",
        "--listing <file>",
        "--listing-format",
        "--format json",
        "--ir <file.ir>",
        "--library",
        "--header <file.h>",
    ] {
        assert!(
            section.contains(flag),
            "`lane help` doesn't document `lane build {flag}`"
        );
    }
    // What `--debug-info` adds to a Windows executable (LN-1628).
    for name in [".dbgdir", ".pdata", ".xdata"] {
        assert!(
            section.contains(name),
            "`lane help` doesn't say `--debug-info` adds {name}"
        );
    }
}
