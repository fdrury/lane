//! Patterns in Lane programs (LN-476, design notes 10.6a): `find_basic`,
//! `find_extended`, and the backtracking searches, run on the VM and
//! natively (`tests::run_in` builds and runs every program both ways and
//! compares them), against the matcher itself (`regex`), and what the
//! checker says of a pattern when compiling.

use crate::regex::{self, Flavour, INSTRUCTIONS_MAX};
use crate::tests::run_in;

fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end(src)
        .1
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| d.code)
        .collect()
}

/// A Lane text literal of `s`.
fn literal(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '{' => out.push_str("{{"),
            '}' => out.push_str("}}"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What `SHOW` prints for a match, from the matcher.
fn shown(c: Option<regex::Captures>) -> String {
    let Some(c) = c else {
        return "none\n".to_string();
    };
    let part = |s: Option<usize>, e: Option<usize>| match (s, e) {
        (Some(s), Some(e)) => format!("{s}+{}", e - s),
        _ => "-".to_string(),
    };
    let mut out = part(c[0], c[1]);
    for g in 1..=regex::GROUPS {
        out.push(' ');
        out.push_str(&part(c[2 * g], c[2 * g + 1]));
    }
    out.push('\n');
    out
}

pub(crate) const SHOW: &str = r#"procedure show_span(span__pattern_span_n) {
    start context_span on span__pattern_span_n {
        null {
            write_output(" -");
            leave context_span;
        }
        not null {
            constant AT__COUNT_I := span__pattern_span_n.at__index_i - first;
            write_output(" {AT__COUNT_I}+{span__pattern_span_n.length__count_i}");
            leave context_span;
        }
    } end context_span;
    return;
} end show_span;

procedure show(found__pattern_match_n) {
    start context_show on found__pattern_match_n {
        null {
            write_output("none\n");
            leave context_show;
        }
        not null {
            constant AT__COUNT_I := found__pattern_match_n.at__index_i - first;
            write_output("{AT__COUNT_I}+{found__pattern_match_n.length__count_i}");
            start loop_groups for group__pattern_span_n in found__pattern_match_n.groups__pattern_span_n {
                show_span(group__pattern_span_n);
                restart loop_groups;
            } end loop_groups;
            write_output("\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show;

procedure show_backtracked(searched__backtracked_match) {
    start context_searched on searched__backtracked_match {
        FOUND__BACKTRACKED_MATCH {
            show(searched__backtracked_match.found__pattern_match);
            leave context_searched;
        }
        NOT_FOUND__BACKTRACKED_MATCH {
            write_output("none\n");
            leave context_searched;
        }
        BUDGET_SPENT__BACKTRACKED_MATCH {
            write_output("spent\n");
            leave context_searched;
        }
    } end context_searched;
    return;
} end show_backtracked;
"#;

/// Patterns and texts on which the VM, native code, and the matcher agree:
/// leftmost-longest, both syntaxes' quoting, brackets, intervals, anchors,
/// empty matches, and groups.
pub(crate) const CASES: &[(Flavour, &str, &[&str])] = &[
    (Flavour::Basic, "abc", &["xxabcxx", "ab", ""]),
    (Flavour::Extended, "a|ab", &["xab", "bb"]),
    (Flavour::Extended, "(a|ab)(c|bcd)(d*)", &["abcd", "abcdd"]),
    (
        Flavour::Extended,
        "(wee|week)(knights|night)",
        &["weeknights"],
    ),
    (Flavour::Basic, "\\(a*\\)\\(b*\\)", &["aabbc", "cc", ""]),
    (Flavour::Basic, "a+|b", &["a+|b", "aa"]),
    (Flavour::Basic, "*a\\{2\\}", &["x*aaa"]),
    (Flavour::Extended, "a{2,3}", &["aaaa", "ab"]),
    (Flavour::Extended, "(ab){1,2}c?", &["abababc", "xabc"]),
    (Flavour::Basic, "^ab", &["ab ab", "xab"]),
    (Flavour::Basic, "ab$", &["ab ab", "abx"]),
    (Flavour::Basic, "a^b$c", &["a^b$c"]),
    (Flavour::Extended, "^$", &["", "ab"]),
    (Flavour::Basic, "[]a]*", &["a]]ab"]),
    (Flavour::Basic, "[^]]*", &["ab]c"]),
    (Flavour::Basic, "[[:digit:]]\\{1,\\}", &["ab123c", "abc"]),
    (
        Flavour::Extended,
        "[[:alpha:]_][[:alnum:]_]*",
        &["  x_1 = 2"],
    ),
    (Flavour::Extended, "[^a-z ]+", &["abc DEF ghi"]),
    (Flavour::Extended, "(a*)*", &["bb", "aab"]),
    (Flavour::Extended, "(a|b)*c", &["abac", "ababx"]),
    (Flavour::Extended, "(a)|(b)|(c)", &["xc"]),
    (Flavour::Extended, "((a)(b))((c)(d))((e)f)(g)", &["abcdefg"]),
    (Flavour::Basic, "\\(.*\\)x", &["abxcx"]),
    (Flavour::Extended, "x*", &["aaa"]),
    (Flavour::Extended, "a\\.b\\*", &["a.b*", "axb"]),
    (Flavour::Extended, "\"[^\"]*\"", &["say \"hi\" now"]),
];

/// The program of [`CASES`], and what it prints, worked out by the
/// matcher; `native/differential.rs` runs it on Linux too.
pub(crate) fn cases_program() -> (String, String) {
    let mut src = String::from(SHOW);
    let mut expected = String::new();
    src.push_str("\nprocedure main(void) {\n");
    for (flavour, pattern, texts) in CASES {
        let p = regex::compile(pattern.as_bytes(), *flavour, false, INSTRUCTIONS_MAX)
            .unwrap_or_else(|e| panic!("{pattern}: {}", e.message()));
        let method = match flavour {
            Flavour::Basic => "find_basic",
            Flavour::Extended => "find_extended",
        };
        for text in *texts {
            src.push_str(&format!(
                "    show({}.{method}({}));\n",
                literal(text),
                literal(pattern)
            ));
            expected.push_str(&shown(p.search(text.as_bytes())));
        }
    }
    src.push_str("    return;\n} end main;\n");
    (src, expected)
}

#[test]
fn matches_agree_with_the_matcher_on_every_engine() {
    let (src, expected) = cases_program();
    assert_eq!(run_in(&[], &src, "main", ".".into()).unwrap(), expected);
}

/// A pattern named by a constant, at module level or in the block, and a
/// receiver that is a view, a variable, or a call's result.
#[test]
fn a_pattern_may_be_a_constant_and_the_text_any_text() {
    let src = SHOW.to_string()
        + r#"
constant NUMBER__TEXT := "[0-9]+";

function sample__text(void) {
    return "id 42 and 7";
} end sample__text;

procedure main(void) {
    constant WORD__TEXT := "[a-z]\\{{2,\\}}";
    constant ALIAS__TEXT := NUMBER__TEXT;
    variable line__text[20__count_i] := "x 123 yy";
    show(line__text.find_extended(NUMBER__TEXT));
    show(line__text.find_basic(WORD__TEXT));
    show(line__text[first + 3__count_i .. last].find_extended(ALIAS__TEXT));
    show(sample__text().find_extended(NUMBER__TEXT));
    show("ab".find_basic("b"));
    return;
} end main;
"#;
    assert_eq!(
        run_in(&[], &src, "main", ".".into()).unwrap(),
        "2+3 - - - - - - - - -\n\
         6+2 - - - - - - - - -\n\
         0+2 - - - - - - - - -\n\
         3+2 - - - - - - - - -\n\
         1+1 - - - - - - - - -\n"
    );
}

#[test]
fn back_references_backtrack_within_their_budget() {
    let src = format!(
        r#"{SHOW}
procedure main(void) {{
    variable long__character[60__count_i] := {{ all := "a" }};
    variable text__text[60__count_i] := "{{long__character}}";
    show_backtracked("abccd".find_backtracking_basic("\\(.\\)\\1", 1_000__count_i));
    show_backtracked("abab".find_backtracking_extended("(a|ab)\\1", 1_000__count_i));
    show_backtracked("abcd".find_backtracking_basic("\\(.\\)\\1", 1_000__count_i));
    show_backtracked("ab".find_backtracking_basic("ab", 5__count_i));
    show_backtracked("ab".find_backtracking_basic("ab", 4__count_i));
    show_backtracked(text__text.find_backtracking_extended("(a*)*\\1b", 100_000__count_i));
    return;
}} end main;
"#
    );
    assert_eq!(
        run_in(&[], &src, "main", ".".into()).unwrap(),
        "2+2 2+1 - - - - - - - -\n\
         0+4 0+2 - - - - - - - -\n\
         none\n\
         0+2 - - - - - - - - -\n\
         spent\n\
         spent\n"
    );
}

/// `(a*)*b` on 200,000 a's and no b: exponential for a backtracking
/// matcher, and linear here, on the VM and natively.
#[test]
fn a_pathological_pattern_runs_in_linear_time_on_every_engine() {
    let src = r#"procedure main(void) {
    variable long__character[200_000__count_i] := { all := "a" };
    variable text__text[200_000__count_i] := "{long__character}";
    start context_found if text__text.find_extended("(a*)*b") is null {
        write_output("none\n");
        leave context_found;
    } else {
        write_output("found\n");
        leave context_found;
    } end context_found;
    return;
} end main;
"#;
    // Counted in the matcher's steps, not timed, so a loaded machine
    // can't fail it (LN-2171): the VM searches twice (the program, then
    // its IR read back), each within a bound linear in the text.
    let s0 = crate::regex::search_steps();
    assert_eq!(run_in(&[], src, "main", ".".into()).unwrap(), "none\n");
    let steps = crate::regex::search_steps() - s0;
    assert!(steps >= 200_000, "{steps}");
    assert!(
        steps <= crate::regex::pathological_bound(200_000, 2),
        "{steps} steps"
    );
}

#[test]
fn patterns_are_checked_when_compiling() {
    let body = |call: &str| {
        format!(
            "procedure main(void) {{\n    variable line__text[8__count_i] := \"ab\";\n    variable found__pattern_match_n := {call};\n    return;\n}} end main;\n"
        )
    };
    assert_eq!(
        codes(&body("line__text.find_basic(\"a\\\\(b\")")),
        ["L1220"]
    );
    assert_eq!(codes(&body("line__text.find_extended(\"a**\")")), ["L1220"]);
    assert_eq!(
        codes(&body("line__text.find_extended(\"[z-a]\")")),
        ["L1220"]
    );
    assert_eq!(codes(&body("line__text.find_basic(\"a\\\\+\")")), ["L1220"]);
    assert_eq!(
        codes(&body("line__text.find_basic(\"\\\\(a\\\\)\\\\1\")")),
        ["L1221"]
    );
    assert_eq!(
        codes(&body("line__text.find_extended(\"(a{{200}}){{200}}\")")),
        ["L1222"]
    );
    assert_eq!(codes(&body("line__text.find_basic(line__text)")), ["L1223"]);
    let outcome = |call: &str| {
        format!(
            "procedure main(void) {{\n    variable line__text[8__count_i] := \"ab\";\n    variable budget__count_i range 1__count_i .. 10__count_i := 5__count_i;\n    variable searched__backtracked_match := {call};\n    return;\n}} end main;\n"
        )
    };
    assert_eq!(
        codes(&outcome(
            "line__text.find_backtracking_basic(\"a\", budget__count_i)"
        )),
        ["L1224"]
    );
    assert_eq!(
        codes(&outcome(
            "line__text.find_backtracking_basic(\"a\", 2_000_000__count_i)"
        )),
        ["L1224"]
    );
    assert!(codes(&outcome(
        "line__text.find_backtracking_basic(\"\\\\(a\\\\)\\\\1\", 10__count_i)"
    ))
    .is_empty());
}

/// The caret points at the character where the pattern stops being
/// valid, in the literal as written: escapes and doubled braces count
/// two columns.
#[test]
fn a_syntax_error_points_into_the_literal() {
    let src = "procedure main(void) {\n    variable line__text[8__count_i] := \"ab\";\n    variable found__pattern_match_n := line__text.find_extended(\"\\\\.{{2}}[b-a]\");\n    return;\n} end main;\n";
    let (_, diags) = crate::front_end(src);
    let d = diags.iter().find(|d| d.code == "L1220").expect("L1220");
    let line = src.lines().nth(2).unwrap();
    let col = line.find("b-a").unwrap() as u32 + 1;
    assert_eq!((d.span.line, d.span.col), (3, col), "{d:#?}");
    // A pattern named by a constant: the caret is in the constant's value.
    let src = "constant BAD__TEXT := \"a\\\\(b\";\n\nprocedure main(void) {\n    variable line__text[8__count_i] := \"ab\";\n    variable found__pattern_match_n := line__text.find_basic(BAD__TEXT);\n    return;\n} end main;\n";
    let (_, diags) = crate::front_end(src);
    let d = diags.iter().find(|d| d.code == "L1220").expect("L1220");
    assert_eq!((d.span.line, d.span.col), (1, 25), "{d:#?}");
}
