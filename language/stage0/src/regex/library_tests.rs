//! Patterns compiled while running (LN-1836): the Lane compiler
//! (`compiler.lane`) against the compile-time one (`parse.rs`,
//! `compile.rs`), and the searches that run what it compiles, on the VM
//! and natively.

use super::{compile, Flavour, PATTERN_ERRORS};
use crate::tests::run_in;

/// A Lane text literal of `s`.
pub(crate) fn literal(s: &[u8]) -> String {
    let mut out = String::from("\"");
    for &c in s {
        match c {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            b'{' => out.push_str("{{"),
            b'}' => out.push_str("}}"),
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            c => out.push(c as char),
        }
    }
    out.push('"');
    out
}

/// `dump(result__pattern_result)`: the program's bytes, as many as its
/// header says it has, or why the pattern was refused and where.
pub(crate) fn dump_procedure() -> String {
    let mut reasons = String::new();
    for (k, member) in PATTERN_ERRORS.iter().enumerate() {
        let word = if k == 0 {
            "start context_reason if"
        } else {
            "} else if"
        };
        reasons.push_str(&format!(
            "            {word} result__pattern_result.error__pattern_error == {member} {{\n                write_output(\"{member}\");\n                leave context_reason;\n"
        ));
    }
    reasons.push_str(
        "            } else {\n                write_output(\"?\");\n                leave context_reason;\n            } end context_reason;\n",
    );
    format!(
        r#"procedure dump(result__pattern_result) {{
    start context_show on result__pattern_result {{
        COMPILED__PATTERN_RESULT {{
            constant COUNT__COUNT_I := to_count(result__pattern_result.compiled__compiled_pattern.program__byte[first])
                    + (256__count_i * to_count(result__pattern_result.compiled__compiled_pattern.program__byte[first + 1__count_i]));
            start loop_bytes if loop_bytes.restarts() < (32__count_i * (COUNT__COUNT_I + 1__count_i)) {{
                constant B__COUNT_I := to_count(result__pattern_result.compiled__compiled_pattern.program__byte[first + loop_bytes.restarts()]);
                write_output(" {{B__COUNT_I}}");
                restart loop_bytes;
            }} end loop_bytes;
            write_output("\n");
            leave context_show;
        }}
        MALFORMED__PATTERN_RESULT {{
            constant AT__COUNT_I := result__pattern_result.error_at__index_i - first;
            write_output("malformed ");
{reasons}            write_output(" at {{AT__COUNT_I}}\n");
            leave context_show;
        }}
    }} end context_show;
    return;
}} end dump;
"#
    )
}

/// What `dump` prints for a pattern, from the compile-time compiler.
fn expected(pattern: &[u8], flavour: Flavour, backtracking: bool) -> String {
    match compile(pattern, flavour, backtracking, super::INSTRUCTIONS_MAX) {
        Ok(p) => {
            let mut out = String::new();
            for b in p.encode() {
                out.push_str(&format!(" {b}"));
            }
            out.push('\n');
            out
        }
        Err(e) => format!("malformed {} at {}\n", e.reason().member(), e.at),
    }
}

/// The compiler function for a flavour and whether it backtracks.
fn compiler(flavour: Flavour, backtracking: bool) -> &'static str {
    match (flavour, backtracking) {
        (Flavour::Basic, false) => "compile_basic",
        (Flavour::Extended, false) => "compile_extended",
        (Flavour::Basic, true) => "compile_backtracking_basic",
        (Flavour::Extended, true) => "compile_backtracking_extended",
    }
}

/// A program that dumps each pattern's compilation, and what it must
/// print. `bytes`: the patterns are passed as bytes, not text.
fn dump_program(patterns: &[(&[u8], Flavour, bool)], bytes: bool) -> (String, String) {
    let mut src = dump_procedure();
    let mut want = String::new();
    src.push_str("\nprocedure main(void) {\n");
    for (k, (p, flavour, backtracking)) in patterns.iter().enumerate() {
        if bytes && !p.is_empty() {
            // Each pattern as a byte array, one item per line.
            src.push_str(&format!("    start context_p{k} {{\n"));
            src.push_str(&format!(
                "        constant PATTERN{k}__BYTE[{}__count_i] := {{\n",
                p.len()
            ));
            for b in p.iter() {
                src.push_str(&format!("            0x{b:02X},\n"));
            }
            src.push_str("        };\n");
            src.push_str(&format!(
                "        dump({}(PATTERN{k}__BYTE));\n        leave context_p{k};\n    }} end context_p{k};\n",
                compiler(*flavour, *backtracking)
            ));
        } else {
            src.push_str(&format!(
                "    dump({}({}));\n",
                compiler(*flavour, *backtracking),
                literal(p)
            ));
        }
        want.push_str(&expected(p, *flavour, *backtracking));
    }
    src.push_str("    return;\n} end main;\n");
    (src, want)
}

/// Run on the VM only (the compiler is the same Lane code natively).
fn run_vm(src: &str) -> String {
    let mut out = Vec::new();
    let r = crate::run_source(src, "main", ".".into(), &mut out);
    if let Err(d) = r {
        panic!(
            "{:#?}\n{}",
            d.iter()
                .map(|d| (d.code, &d.message, d.span.line))
                .collect::<Vec<_>>(),
            src
        );
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Patterns that cover every form and every refusal.
const PATTERNS: &[(&str, Flavour)] = &[
    ("", Flavour::Basic),
    ("abc", Flavour::Basic),
    ("a\\(b*\\)c", Flavour::Basic),
    ("(a|bc)*d{2,3}[[:digit:]x-z]", Flavour::Extended),
    ("(a*)*", Flavour::Extended),
    ("(a|ab)(c|bcd)(d*)", Flavour::Extended),
    ("a{0}b", Flavour::Extended),
    ("(ab){0,2}c?", Flavour::Extended),
    ("(a*|b)+", Flavour::Extended),
    ("x{2,}", Flavour::Extended),
    ("(x?){3,5}", Flavour::Extended),
    ("^a|b$|^$", Flavour::Extended),
    ("*a\\{2\\}", Flavour::Basic),
    ("a^b$c", Flavour::Basic),
    ("^*ab", Flavour::Basic),
    ("\\(^a\\)\\(b$\\)", Flavour::Basic),
    ("[]a]*[^]]", Flavour::Basic),
    ("[[:alpha:]_][[:alnum:]_]*", Flavour::Extended),
    (
        "[[:space:][:punct:][:print:][:graph:][:cntrl:][:xdigit:][:upper:][:lower:][:blank:]]",
        Flavour::Extended,
    ),
    ("[^a-z ]+", Flavour::Extended),
    ("[a-]x[-a][[.-.]-z][[=a=]]", Flavour::Basic),
    ("((a)(b))((c)(d))((e)f)(g)", Flavour::Extended),
    (
        "a\\.b\\*\\{\\}\\(\\)\\|\\+\\?\\^\\$\\[\\\\",
        Flavour::Extended,
    ),
    ("a+|b?c{1}", Flavour::Basic),
    ("()", Flavour::Extended),
    ("(()|a)*", Flavour::Extended),
    ("a)b", Flavour::Extended),
    ("a|b|c|d", Flavour::Extended),
    ("((a|b)|(c|d))*", Flavour::Extended),
    ("\\(a\\)\\1", Flavour::Basic),
    ("(a)\\1*", Flavour::Extended),
    ("\\(a\\)\\1\\{0\\}", Flavour::Basic),
    ("((a{255}){255}){0}b", Flavour::Extended),
    ("(a{200}){200}", Flavour::Extended),
    ("(a{2,255}){16}", Flavour::Extended),
    ("a{4093}", Flavour::Extended),
    // Refused.
    ("a**", Flavour::Extended),
    ("*a", Flavour::Extended),
    ("^*", Flavour::Extended),
    ("a|", Flavour::Extended),
    ("|a", Flavour::Extended),
    ("(a|)", Flavour::Extended),
    ("a\\", Flavour::Basic),
    ("a\\)", Flavour::Basic),
    ("a\\}", Flavour::Basic),
    ("\\1", Flavour::Basic),
    ("\\(a\\1\\)", Flavour::Basic),
    ("\\w", Flavour::Basic),
    ("a\\+", Flavour::Basic),
    ("\\%", Flavour::Extended),
    ("(a", Flavour::Extended),
    ("\\(\\(a\\)", Flavour::Basic),
    ("(((((((((())))))))))", Flavour::Extended),
    ("a{", Flavour::Extended),
    ("a{x}", Flavour::Extended),
    ("a\\{1", Flavour::Basic),
    ("a{1,2", Flavour::Extended),
    ("a{256}", Flavour::Extended),
    ("a{3,2}", Flavour::Extended),
    ("[a", Flavour::Basic),
    ("[a-c-e]", Flavour::Basic),
    ("[[:digit:]-z]", Flavour::Basic),
    ("[a-[:digit:]]", Flavour::Basic),
    ("[z-a]", Flavour::Basic),
    ("[[:digit:", Flavour::Basic),
    ("[[:digits:]]", Flavour::Basic),
    ("[[=ab=]]", Flavour::Basic),
    ("[[.a", Flavour::Basic),
    ("(a)\\1", Flavour::Extended),
    ("(a{255}){255}", Flavour::Extended),
    ("a{4094}", Flavour::Extended),
    ("(a{255}){255}\\(", Flavour::Basic),
];

#[test]
fn the_lane_compiler_gives_the_compile_time_compilers_program() {
    let mut cases: Vec<(&[u8], Flavour, bool)> = Vec::new();
    for (p, flavour) in PATTERNS {
        cases.push((p.as_bytes(), *flavour, false));
        cases.push((p.as_bytes(), *flavour, true));
    }
    let (src, want) = dump_program(&cases, false);
    let got = run_vm(&src);
    for (k, (g, w)) in got.lines().zip(want.lines()).enumerate() {
        assert_eq!(
            g,
            w,
            "pattern {:?} ({:?}, backtracking {})",
            String::from_utf8_lossy(cases[k].0),
            cases[k].1,
            cases[k].2
        );
    }
    assert_eq!(got.lines().count(), want.lines().count());
}

/// Random patterns over the characters that matter, most of them refused
/// somewhere: the two compilers refuse each at the same place, for the
/// same reason, or give the same program.
#[test]
fn the_lane_compiler_agrees_on_random_patterns() {
    const ALPHABET: &[u8] = b"aab()|*+?{}[]^$\\.1,2-:=";
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut patterns: Vec<Vec<u8>> = Vec::new();
    for _ in 0..1_500 {
        let len = 1 + (next() % 12) as usize;
        patterns.push(
            (0..len)
                .map(|_| ALPHABET[(next() % ALPHABET.len() as u64) as usize])
                .collect(),
        );
    }
    let cases: Vec<(&[u8], Flavour, bool)> = patterns
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let flavour = if k % 2 == 0 {
                Flavour::Basic
            } else {
                Flavour::Extended
            };
            (&p[..], flavour, k % 3 == 0)
        })
        .collect();
    let (src, want) = dump_program(&cases, false);
    let got = run_vm(&src);
    for (k, (g, w)) in got.lines().zip(want.lines()).enumerate() {
        assert_eq!(
            g,
            w,
            "pattern {:?} ({:?}, backtracking {})",
            String::from_utf8_lossy(cases[k].0),
            cases[k].1,
            cases[k].2
        );
    }
    assert_eq!(got.lines().count(), want.lines().count());
}

/// `show` and `show_backtracked` for searches, from `tests_patterns`.
fn shows() -> String {
    crate::tests_patterns::SHOW.to_string()
}

/// What `show` prints for a match, from the matcher.
fn shown(c: Option<super::Captures>) -> String {
    let Some(c) = c else {
        return "none\n".to_string();
    };
    let part = |s: Option<usize>, e: Option<usize>| match (s, e) {
        (Some(s), Some(e)) => format!("{s}+{}", e - s),
        _ => "-".to_string(),
    };
    let mut out = part(c[0], c[1]);
    for g in 1..=super::GROUPS {
        out.push(' ');
        out.push_str(&part(c[2 * g], c[2 * g + 1]));
    }
    out.push('\n');
    out
}

/// Each pattern of `tests_patterns`' cases compiled while running and
/// searched with `find_compiled`, `matches_compiled` and
/// `find_backtracking_compiled`: the same matches as the matcher's, on the
/// VM and natively.
#[test]
fn compiled_searches_agree_with_the_matcher_on_every_engine() {
    let mut src = shows();
    let mut want = String::new();
    src.push_str(
        r#"
procedure search(text__text[], result__pattern_result) {
    start context_result on result__pattern_result {
        COMPILED__PATTERN_RESULT {
            show(text__text.find_compiled(result__pattern_result.compiled__compiled_pattern));
            start context_whether if text__text.matches_compiled(result__pattern_result.compiled__compiled_pattern) {
                write_output("yes\n");
                leave context_whether;
            } else {
                write_output("no\n");
                leave context_whether;
            } end context_whether;
            show_backtracked(text__text.find_backtracking_compiled(result__pattern_result.compiled__compiled_pattern, 100_000__count_i));
            leave context_result;
        }
        MALFORMED__PATTERN_RESULT {
            write_output("malformed\n");
            leave context_result;
        }
    } end context_result;
    return;
} end search;

procedure main(void) {
"#,
    );
    for (flavour, pattern, texts) in crate::tests_patterns::CASES {
        let p = compile(pattern.as_bytes(), *flavour, false, super::INSTRUCTIONS_MAX)
            .unwrap_or_else(|e| panic!("{pattern}: {}", e.message()));
        for text in *texts {
            src.push_str(&format!(
                "    search({}, {}({}));\n",
                literal(text.as_bytes()),
                compiler(*flavour, false),
                literal(pattern.as_bytes())
            ));
            let found = p.search(text.as_bytes());
            want.push_str(&shown(found));
            want.push_str(if p.matches(text.as_bytes()) {
                "yes\n"
            } else {
                "no\n"
            });
            assert_eq!(p.matches(text.as_bytes()), found.is_some());
            want.push_str(&match p.search_backtracking(text.as_bytes(), 100_000) {
                Ok(c) => shown(c),
                Err(_) => "spent\n".to_string(),
            });
        }
    }
    src.push_str("    return;\n} end main;\n");
    assert_eq!(run_in(&[], &src, "main", ".".into()).unwrap(), want);
}

/// A back-reference: compiled only by the backtracking compilers, searched
/// by backtracking within the budget, and a stop (L1061) for a search that
/// never backtracks, on the VM and natively.
#[test]
fn a_compiled_back_reference_needs_the_backtracking_search() {
    let src = shows()
        + r#"
procedure main(void) {
    variable result__pattern_result := compile_backtracking_basic("\\(.\\)\\1");
    variable refused__pattern_result := compile_basic("\\(.\\)\\1");
    start context_refused on refused__pattern_result {
        COMPILED__PATTERN_RESULT {
            write_output("compiled\n");
            leave context_refused;
        }
        MALFORMED__PATTERN_RESULT {
            start context_why if refused__pattern_result.error__pattern_error == BACK_REFERENCE__PATTERN_ERROR {
                constant AT__COUNT_I := refused__pattern_result.error_at__index_i - first;
                write_output("back-reference at {AT__COUNT_I}\n");
                leave context_why;
            } end context_why;
            leave context_refused;
        }
    } end context_refused;
    start context_result on result__pattern_result {
        COMPILED__PATTERN_RESULT {
            start context_flag if result__pattern_result.compiled__compiled_pattern.back_references__flag {
                write_output("holds one\n");
                leave context_flag;
            } end context_flag;
            show_backtracked("abccd".find_backtracking_compiled(result__pattern_result.compiled__compiled_pattern, 1_000__count_i));
            show_backtracked("abcd".find_backtracking_compiled(result__pattern_result.compiled__compiled_pattern, 1_000__count_i));
            show_backtracked("abcd".find_backtracking_compiled(result__pattern_result.compiled__compiled_pattern, 3__count_i));
            show("abccd".find_compiled(result__pattern_result.compiled__compiled_pattern));
            leave context_result;
        }
        MALFORMED__PATTERN_RESULT {
            write_output("malformed\n");
            leave context_result;
        }
    } end context_result;
    return;
} end main;
"#;
    let (out, r) = crate::tests::run_shown(&[], &src, "main", ".".into());
    assert_eq!(
        out,
        "back-reference at 5\nholds one\n2+2 2+1 - - - - - - - -\nnone\nspent\n"
    );
    let errors = r.unwrap_err();
    assert_eq!(
        errors.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L1061"]
    );
}

/// `(a*)*b` on 200,000 a's and no b, compiled while running: linear, on
/// the VM and natively; and a pattern of every bracket and interval at
/// once compiles quickly.
#[test]
fn a_compiled_pathological_pattern_runs_in_linear_time() {
    let src = r#"procedure main(void) {
    variable long__character[200_000__count_i] := { all := "a" };
    variable text__text[200_000__count_i] := "{long__character}";
    variable result__pattern_result := compile_extended("(a*)*b");
    start context_result on result__pattern_result {
        COMPILED__PATTERN_RESULT {
            start context_found if text__text.find_compiled(result__pattern_result.compiled__compiled_pattern) is null {
                write_output("none\n");
                leave context_found;
            } else {
                write_output("found\n");
                leave context_found;
            } end context_found;
            leave context_result;
        }
        MALFORMED__PATTERN_RESULT {
            write_output("malformed\n");
            leave context_result;
        }
    } end context_result;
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

/// What the checker says: a compiler given no pattern or two (L1225), a
/// compiled pattern made by hand (L1226), and a compiled search given
/// something else (L1227).
#[test]
fn compiled_patterns_are_checked_when_compiling() {
    let codes = |src: &str| -> Vec<&'static str> {
        crate::front_end(src)
            .1
            .iter()
            .filter(|d| d.severity == crate::diag::Severity::Error)
            .map(|d| d.code)
            .collect()
    };
    let body = |lines: &str| format!("procedure main(void) {{\n{lines}    return;\n}} end main;\n");
    assert_eq!(
        codes(&body(
            "    variable r__pattern_result := compile_basic(\"a\", \"b\");\n"
        )),
        vec!["L1225"]
    );
    assert_eq!(
        codes(&body(
            "    variable r__pattern_result := compile_basic(\"a\");\n    variable p__compiled_pattern;\n    start context_r on r__pattern_result {\n        COMPILED__PATTERN_RESULT {\n            p__compiled_pattern := r__pattern_result.compiled__compiled_pattern;\n            p__compiled_pattern.groups__count_i := 2__count_i;\n            leave context_r;\n        }\n        MALFORMED__PATTERN_RESULT {\n            leave context_r;\n        }\n    } end context_r;\n"
        )),
        vec!["L1226"]
    );
    assert_eq!(
        codes(&body(
            "    variable found__pattern_match_n := \"ab\".find_compiled(\"a\");\n"
        )),
        vec!["L1227"]
    );
    assert!(codes(&body(
        "    variable r__pattern_result := compile_extended(argument(0));\n"
    ))
    .is_empty());
}

/// Bytes, as a command line gives them: the same programs, and a byte
/// outside 7-bit ASCII refused where it is, natively too.
#[test]
fn a_pattern_of_bytes_compiles_on_every_engine() {
    let cases: Vec<(&[u8], Flavour, bool)> = vec![
        (b"a\\(b*\\)c", Flavour::Basic, false),
        (b"x|y+", Flavour::Extended, false),
        (b"ab\xC3\xA9", Flavour::Basic, false),
        (b"[a\x80]", Flavour::Basic, false),
        (b"[[=\x80=]]", Flavour::Basic, false),
        (b"", Flavour::Extended, false),
    ];
    let (src, want) = dump_program(&cases, true);
    assert_eq!(run_in(&[], &src, "main", ".".into()).unwrap(), want);
}

/// A byte from 128 up, in bytes searched: it matches `.` and a negated
/// bracket expression, as in the C locale, and never a character or a
/// bracket expression that lists characters; the pattern may be a view
/// of bytes. The same on the VM and natively.
#[test]
fn a_byte_beyond_ascii_matches_only_dot_and_negated_sets() {
    let patterns: [&[u8]; 6] = [
        b"a.b",
        b"a[^x]b",
        b"a[x]b",
        b"a[[:alpha:]]b",
        b"a[^[:alpha:]]b",
        b"a\\(.*\\)",
    ];
    let subject: &[u8] = b"a\xFFb";
    let mut src = shows();
    src.push_str("\nprocedure main(void) {\n");
    src.push_str("    constant SUBJECT__BYTE[3__count_i] := {\n        0x61,\n        0xFF,\n        0x62,\n    };\n");
    let mut want = String::new();
    for (k, p) in patterns.iter().enumerate() {
        src.push_str(&format!("    start context_p{k} {{\n"));
        src.push_str(&format!(
            "        constant PATTERN{k}__BYTE[{}__count_i] := {{\n",
            p.len() + 1
        ));
        for b in p.iter() {
            src.push_str(&format!("            0x{b:02X},\n"));
        }
        // One byte more, left out by the view.
        src.push_str("            0x2A,\n        };\n");
        src.push_str(&format!(
            "        constant RESULT{k}__PATTERN_RESULT := compile_basic(PATTERN{k}__BYTE[first .. first + {}__count_i]);\n",
            p.len() - 1
        ));
        src.push_str(&format!(
            "        start context_r{k} on RESULT{k}__PATTERN_RESULT {{\n            COMPILED__PATTERN_RESULT {{\n                show(SUBJECT__BYTE.find_compiled(RESULT{k}__PATTERN_RESULT.compiled__compiled_pattern));\n                leave context_r{k};\n            }}\n            MALFORMED__PATTERN_RESULT {{\n                write_output(\"malformed\\n\");\n                leave context_r{k};\n            }}\n        }} end context_r{k};\n        leave context_p{k};\n    }} end context_p{k};\n"
        ));
        let prog = compile(p, Flavour::Basic, false, super::INSTRUCTIONS_MAX).unwrap();
        want.push_str(&shown(prog.search(subject)));
    }
    src.push_str("    return;\n} end main;\n");
    assert_eq!(
        want,
        "0+3 - - - - - - - - -\n0+3 - - - - - - - - -\nnone\nnone\n0+3 - - - - - - - - -\n0+3 1+2 - - - - - - - -\n"
    );
    assert_eq!(run_in(&[], &src, "main", ".".into()).unwrap(), want);
}

/// `matches_basic` and `matches_extended` (LN-1837) on each case of
/// `tests_patterns`: a flag that agrees with the matcher's search, on the
/// VM and natively.
#[test]
fn matches_gives_whether_the_search_finds_one_on_every_engine() {
    let mut src = String::from("procedure main(void) {\n");
    let mut want = String::new();
    for (flavour, pattern, texts) in crate::tests_patterns::CASES {
        let Ok(p) = compile(pattern.as_bytes(), *flavour, false, super::INSTRUCTIONS_MAX) else {
            continue;
        };
        let method = match flavour {
            Flavour::Basic => "matches_basic",
            Flavour::Extended => "matches_extended",
        };
        for text in *texts {
            src.push_str(&format!(
                "    start context_m{} if {}.{method}({}) {{\n        write_output(\"yes\\n\");\n        leave context_m{};\n    }} else {{\n        write_output(\"no\\n\");\n        leave context_m{};\n    }}\n    end context_m{};\n",
                want.len(),
                literal(text.as_bytes()),
                literal(pattern.as_bytes()),
                want.len(),
                want.len(),
                want.len()
            ));
            let found = p.search(text.as_bytes()).is_some();
            assert_eq!(p.matches(text.as_bytes()), found);
            want.push_str(if found { "yes\n" } else { "no\n" });
        }
    }
    src.push_str("    return;\n} end main;\n");
    assert_eq!(run_in(&[], &src, "main", ".".into()).unwrap(), want);
}

/// What the VM reads back from a `compiled_pattern` (L1060): every
/// program a compiler makes decodes to itself, and bytes changed so a
/// search could leave the program or its captures are refused.
#[test]
fn a_program_decodes_to_itself_and_changed_bytes_are_refused() {
    use super::{Program, INSTRUCTION_BYTES};
    for (pattern, flavour) in PATTERNS {
        for backtracking in [false, true] {
            if let Ok(p) = compile(
                pattern.as_bytes(),
                *flavour,
                backtracking,
                super::INSTRUCTIONS_MAX,
            ) {
                assert_eq!(Program::decode(&p.encode()).as_ref(), Ok(&p), "{pattern}");
            }
        }
    }
    let good = compile(
        b"a\\(b*\\)[^c]",
        Flavour::Basic,
        false,
        super::INSTRUCTIONS_MAX,
    )
    .unwrap()
    .encode();
    assert!(Program::decode(&good).is_ok());
    let word = |bytes: &mut Vec<u8>, at: usize, v: u32| {
        bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
    };
    let changed: Vec<(&str, Box<dyn Fn(&mut Vec<u8>)>)> = vec![
        ("no instructions", Box::new(move |b| word(b, 0, 0))),
        ("too many groups", Box::new(move |b| word(b, 4, 10))),
        (
            "a character past 127",
            Box::new(move |b| word(b, INSTRUCTION_BYTES + 4, 200)),
        ),
        ("an unknown code", Box::new(|b| b[INSTRUCTION_BYTES] = 99)),
        (
            "a set's flag past 1",
            Box::new(move |b| {
                let set = (1..b.len() / INSTRUCTION_BYTES)
                    .find(|k| b[k * INSTRUCTION_BYTES] == super::code::SET)
                    .unwrap();
                word(b, set * INSTRUCTION_BYTES + 4, 2);
            }),
        ),
        (
            "a jump outside the program",
            Box::new(|b| {
                let at = (1..b.len() / INSTRUCTION_BYTES)
                    .find(|k| {
                        matches!(
                            b[k * INSTRUCTION_BYTES],
                            super::code::SPLIT | super::code::JUMP
                        )
                    })
                    .unwrap();
                b[at * INSTRUCTION_BYTES + 4..at * INSTRUCTION_BYTES + 8]
                    .copy_from_slice(&5000u32.to_le_bytes());
            }),
        ),
        (
            "a capture slot past the last",
            Box::new(|b| {
                let at = (1..b.len() / INSTRUCTION_BYTES)
                    .find(|k| b[k * INSTRUCTION_BYTES] == super::code::SAVE)
                    .unwrap();
                b[at * INSTRUCTION_BYTES + 4..at * INSTRUCTION_BYTES + 8]
                    .copy_from_slice(&64u32.to_le_bytes());
            }),
        ),
        (
            "cut short",
            Box::new(|b| b.truncate(b.len() - INSTRUCTION_BYTES + 2)),
        ),
    ];
    for (why, change) in changed {
        let mut bytes = good.clone();
        change(&mut bytes);
        assert!(Program::decode(&bytes).is_err(), "{why}");
    }
}

/// `search_from(text, result, at)`: `find_compiled_from` and
/// `find_backtracking_compiled_from` from position `at` (LN-1838).
const SEARCH_FROM: &str = r#"
procedure search_from(text__text[], result__pattern_result, at__index_i range 0 .. 1_000__index_i) {
    start context_result on result__pattern_result {
        COMPILED__PATTERN_RESULT {
            show(text__text.find_compiled_from(result__pattern_result.compiled__compiled_pattern, at__index_i));
            show_backtracked(text__text.find_backtracking_compiled_from(result__pattern_result.compiled__compiled_pattern, 100_000__count_i, at__index_i));
            leave context_result;
        }
        MALFORMED__PATTERN_RESULT {
            write_output("malformed\n");
            leave context_result;
        }
    } end context_result;
    return;
} end search_from;
"#;

/// Each pattern of `tests_patterns`' cases searched from the start, the
/// second position and the end: the matcher's matches, on the VM and
/// natively (LN-1838).
#[test]
fn a_search_from_a_position_agrees_with_the_matcher_on_every_engine() {
    let mut src = shows() + SEARCH_FROM;
    let mut want = String::new();
    src.push_str("\nprocedure main(void) {\n");
    for (flavour, pattern, texts) in crate::tests_patterns::CASES {
        let p = compile(pattern.as_bytes(), *flavour, false, super::INSTRUCTIONS_MAX)
            .unwrap_or_else(|e| panic!("{pattern}: {}", e.message()));
        for text in *texts {
            let mut froms = vec![0, 1, text.len()];
            froms.retain(|&f| f <= text.len());
            froms.dedup();
            for from in froms {
                src.push_str(&format!(
                    "    search_from({}, {}({}), first + {from}__count_i);\n",
                    literal(text.as_bytes()),
                    compiler(*flavour, false),
                    literal(pattern.as_bytes())
                ));
                want.push_str(&shown(p.search_from(text.as_bytes(), from)));
                want.push_str(
                    &match p.search_backtracking_from(text.as_bytes(), from, 100_000) {
                        Ok(c) => shown(c),
                        Err(_) => "spent\n".to_string(),
                    },
                );
            }
        }
    }
    src.push_str("    return;\n} end main;\n");
    assert_eq!(run_in(&[], &src, "main", ".".into()).unwrap(), want);
}

/// From a later position `^` doesn't match, `$` still matches only at the
/// end, an empty match is found at the end itself, and a start past the
/// end stops the program (L1062), on the VM and natively (LN-1838).
#[test]
fn a_search_from_a_position_keeps_the_whole_texts_anchors() {
    let src = shows()
        + SEARCH_FROM
        + r#"
procedure main(void) {
    search_from("aa", compile_extended("^a"), first + 1__count_i);
    search_from("aa", compile_extended("^a"), first);
    search_from("aba", compile_extended("a$"), first + 1__count_i);
    search_from("abc", compile_extended("x*"), first + 3__count_i);
    search_from("abc", compile_extended("c"), first + 4__count_i);
    return;
} end main;
"#;
    let (out, r) = crate::tests::run_shown(&[], &src, "main", ".".into());
    let none = "none\n";
    assert_eq!(
        out,
        [
            none,
            none,
            "0+1 - - - - - - - - -\n",
            "0+1 - - - - - - - - -\n",
            "2+1 - - - - - - - - -\n",
            "2+1 - - - - - - - - -\n",
            "3+0 - - - - - - - - -\n",
            "3+0 - - - - - - - - -\n",
        ]
        .concat()
    );
    let errors = r.unwrap_err();
    assert_eq!(
        errors.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L1062"]
    );
}

/// `search_within(text, result, at, end)`: `find_compiled_within` and
/// `find_backtracking_compiled_within` from position `at` up to `end`
/// (LN-2084).
const SEARCH_WITHIN: &str = r#"
procedure search_within(text__text[], result__pattern_result, at__index_i range 0 .. 1_000__index_i,
        end__index_i range 0 .. 1_000__index_i) {
    start context_result on result__pattern_result {
        COMPILED__PATTERN_RESULT {
            show(text__text.find_compiled_within(result__pattern_result.compiled__compiled_pattern, at__index_i, end__index_i));
            show_backtracked(text__text.find_backtracking_compiled_within(result__pattern_result.compiled__compiled_pattern, 100_000__count_i, at__index_i, end__index_i));
            leave context_result;
        }
        MALFORMED__PATTERN_RESULT {
            write_output("malformed\n");
            leave context_result;
        }
    } end context_result;
    return;
} end search_within;
"#;

/// Each pattern of `tests_patterns`' cases searched within the whole text,
/// all but its last byte, and from its second byte to its last but one:
/// the matcher's matches, on the VM and natively (LN-2084).
#[test]
fn a_search_within_agrees_with_the_matcher_on_every_engine() {
    let mut src = shows() + SEARCH_WITHIN;
    let mut want = String::new();
    src.push_str("\nprocedure main(void) {\n");
    for (flavour, pattern, texts) in crate::tests_patterns::CASES {
        let p = compile(pattern.as_bytes(), *flavour, false, super::INSTRUCTIONS_MAX)
            .unwrap_or_else(|e| panic!("{pattern}: {}", e.message()));
        for text in *texts {
            let n = text.len();
            let mut spans = vec![(0, n)];
            if n >= 1 {
                spans.push((0, n - 1));
            }
            if n >= 2 {
                spans.push((1, n - 1));
            }
            for (from, end) in spans {
                src.push_str(&format!(
                    "    search_within({}, {}({}), first + {from}__count_i, first + {end}__count_i);\n",
                    literal(text.as_bytes()),
                    compiler(*flavour, false),
                    literal(pattern.as_bytes())
                ));
                want.push_str(&shown(p.search_within(text.as_bytes(), from, end)));
                want.push_str(&match p.search_backtracking_within(
                    text.as_bytes(),
                    from,
                    end,
                    100_000,
                ) {
                    Ok(c) => shown(c),
                    Err(_) => "spent\n".to_string(),
                });
            }
        }
    }
    src.push_str("    return;\n} end main;\n");
    assert_eq!(run_in(&[], &src, "main", ".".into()).unwrap(), want);
}

/// Within a cut text `$` doesn't match at the cut, only at the text's own
/// end; a match ends at the cut or before it; and an end before the start
/// stops the program (L1063), on the VM and natively (LN-2084).
#[test]
fn a_search_within_matches_dollar_only_at_the_texts_end() {
    let src = shows()
        + SEARCH_WITHIN
        + r#"
procedure main(void) {
    search_within("ab-x", compile_extended("ab$|ab-"), first, first + 3__count_i);
    search_within("ab-x", compile_extended("ab$|ab-"), first, first + 2__count_i);
    search_within("aba", compile_extended("a$"), first + 1__count_i, first + 3__count_i);
    search_within("abcd", compile_extended("b.*"), first, first + 3__count_i);
    search_within("abc", compile_extended("c"), first + 2__count_i, first + 1__count_i);
    return;
} end main;
"#;
    let (out, r) = crate::tests::run_shown(&[], &src, "main", ".".into());
    let none = "none\n";
    assert_eq!(
        out,
        [
            "0+3 - - - - - - - - -\n",
            "0+3 - - - - - - - - -\n",
            none,
            none,
            "2+1 - - - - - - - - -\n",
            "2+1 - - - - - - - - -\n",
            "1+2 - - - - - - - - -\n",
            "1+2 - - - - - - - - -\n",
        ]
        .concat()
    );
    let errors = r.unwrap_err();
    assert_eq!(
        errors.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L1063"]
    );
}

/// A short pattern compiled alone, so the range checks see only its
/// length: the compiler's code that can't run for it is never "always out
/// of range" (LN-2083).
#[test]
fn a_short_pattern_compiled_alone_passes_the_checks() {
    let short: Vec<&str> = PATTERNS
        .iter()
        .map(|p| p.0)
        .filter(|p| p.len() <= 4)
        .chain(["^a", "[[:", "[[.a.]", "a]"])
        .collect();
    std::thread::scope(|s| {
        let handles: Vec<_> = short
            .iter()
            .map(|p| {
                let b = std::thread::Builder::new().stack_size(256 << 20);
                b.spawn_scoped(s, move || {
                    let src = format!(
                        "procedure main(void) {{\n    constant B__PATTERN_RESULT := compile_basic({0});\n    constant E__PATTERN_RESULT := compile_backtracking_extended({0});\n    return;\n}} end main;\n",
                        literal(p.as_bytes())
                    );
                    let errors: Vec<_> = crate::check_source(&src)
                        .into_iter()
                        .filter(|d| d.severity == crate::diag::Severity::Error)
                        .map(|d| (d.code, d.message))
                        .collect();
                    assert!(errors.is_empty(), "{p:?}: {errors:?}");
                })
                .unwrap()
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    });
}

/// The compilers that ignore case give the compile-time compiler's
/// program, folded (LN-1838).
#[test]
fn the_compilers_ignoring_case_give_the_folded_program() {
    let mut src = dump_procedure();
    let mut want = String::new();
    src.push_str("\nprocedure main(void) {\n");
    for (p, flavour) in PATTERNS {
        for backtracking in [false, true] {
            let name = format!("{}_ignoring_case", compiler(*flavour, backtracking));
            src.push_str(&format!("    dump({name}({}));\n", literal(p.as_bytes())));
            want.push_str(&match compile(
                p.as_bytes(),
                *flavour,
                backtracking,
                super::INSTRUCTIONS_MAX,
            ) {
                Ok(program) => {
                    let mut out = String::new();
                    for b in program.folded().encode() {
                        out.push_str(&format!(" {b}"));
                    }
                    out.push('\n');
                    out
                }
                Err(e) => format!("malformed {} at {}\n", e.reason().member(), e.at),
            });
        }
    }
    src.push_str("    return;\n} end main;\n");
    let got = run_vm(&src);
    for (g, w) in got.lines().zip(want.lines()) {
        assert_eq!(g, w);
    }
    assert_eq!(got.lines().count(), want.lines().count());
}

/// A pattern compiled ignoring case: letters, sets, negated sets and a
/// back-reference match either case, on the VM and natively (LN-1838).
#[test]
fn a_pattern_ignoring_case_matches_either_case_on_every_engine() {
    let src = shows()
        + r#"
procedure search(text__text[], result__pattern_result) {
    start context_result on result__pattern_result {
        COMPILED__PATTERN_RESULT {
            show_backtracked(text__text.find_backtracking_compiled(result__pattern_result.compiled__compiled_pattern, 10_000__count_i));
            leave context_result;
        }
        MALFORMED__PATTERN_RESULT {
            write_output("malformed\n");
            leave context_result;
        }
    } end context_result;
    return;
} end search;

procedure main(void) {
    search("xaAy", compile_backtracking_basic_ignoring_case("\\(a\\)\\1"));
    search("xaAy", compile_backtracking_basic("\\(a\\)\\1"));
    search("b-B", compile_backtracking_extended_ignoring_case("(b).\\1"));
    search("aAb", compile_extended_ignoring_case("[^a]"));
    search("say HeLLo", compile_basic_ignoring_case("hello"));
    search("abC1", compile_extended_ignoring_case("[[:upper:]]+"));
    search("1Zz", compile_extended_ignoring_case("[^[:lower:]]+"));
    return;
} end main;
"#;
    let want = [
        "1+2 1+1 - - - - - - - -\n",
        "none\n",
        "0+3 0+1 - - - - - - - -\n",
        "2+1 - - - - - - - - -\n",
        "4+5 - - - - - - - - -\n",
        "0+3 - - - - - - - - -\n",
        "0+1 - - - - - - - - -\n",
    ]
    .concat();
    assert_eq!(run_in(&[], &src, "main", ".".into()).unwrap(), want);
}
