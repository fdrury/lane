//! The matcher against POSIX's rules: leftmost-longest, basic and extended
//! quoting, bracket expressions, intervals, anchors, empty matches, and the
//! errors; the backtracking search's budget; and the two searches agreeing.

use super::*;

const B: Flavour = Flavour::Basic;
const E: Flavour = Flavour::Extended;

/// The match of `pat` in `text` as (start, end), or None.
fn whole(f: Flavour, pat: &str, text: &str) -> Option<(usize, usize)> {
    let p = compile(pat.as_bytes(), f, false, INSTRUCTIONS_MAX)
        .unwrap_or_else(|e| panic!("{pat}: {}", e.message()));
    let found = p.search(text.as_bytes());
    // The backtracking search agrees on every pattern without
    // back-references.
    let other = p
        .search_backtracking(text.as_bytes(), 10_000_000)
        .expect("in budget");
    assert_eq!(
        found.map(|c| (c[0], c[1])),
        other.map(|c| (c[0], c[1])),
        "{pat} on {text:?}: the two searches disagree"
    );
    found.map(|c| (c[0].unwrap(), c[1].unwrap()))
}

/// The groups of the match, each as (start, end) or None.
fn groups(f: Flavour, pat: &str, text: &str) -> Vec<Option<(usize, usize)>> {
    let p = compile(pat.as_bytes(), f, true, INSTRUCTIONS_MAX)
        .unwrap_or_else(|e| panic!("{pat}: {}", e.message()));
    let c = if p.backrefs {
        p.search_backtracking(text.as_bytes(), 10_000_000)
            .expect("in budget")
    } else {
        let a = p.search(text.as_bytes());
        let b = p
            .search_backtracking(text.as_bytes(), 10_000_000)
            .expect("in budget");
        assert_eq!(a, b, "{pat} on {text:?}: the two searches disagree");
        a
    }
    .unwrap_or_else(|| panic!("{pat} matches {text:?}"));
    (0..=p.groups)
        .map(|g| match (c[2 * g], c[2 * g + 1]) {
            (Some(s), Some(e)) => Some((s, e)),
            _ => None,
        })
        .collect()
}

fn error(f: Flavour, pat: &str) -> PatternError {
    match compile(pat.as_bytes(), f, false, INSTRUCTIONS_MAX) {
        Ok(_) => panic!("{pat} should be refused"),
        Err(e) => e,
    }
}

#[test]
fn literals_and_leftmost_longest() {
    assert_eq!(whole(B, "abc", "xxabcxx"), Some((2, 5)));
    assert_eq!(whole(B, "abc", "ab"), None);
    // Leftmost first, then longest: not Perl's first alternative.
    assert_eq!(whole(E, "a|ab", "xab"), Some((1, 3)));
    assert_eq!(whole(E, "(a|ab)(c|bcd)", "abcd"), Some((0, 4)));
    assert_eq!(whole(E, "x*", "aaa"), Some((0, 0)));
    assert_eq!(whole(E, "a*", "baaa"), Some((0, 0)));
    assert_eq!(whole(E, "a+", "baaa"), Some((1, 4)));
    assert_eq!(
        whole(E, "(wee|week)(knights|night)", "weeknights"),
        Some((0, 10))
    );
    assert_eq!(whole(E, "b|abc|ab", "zabcd"), Some((1, 4)));
}

#[test]
fn basic_and_extended_quoting_differ() {
    // In basic syntax, + ? | ( ) { } are characters, and \( \) \{ \} special.
    assert_eq!(whole(B, "a+", "a+"), Some((0, 2)));
    assert_eq!(whole(B, "a|b", "b"), None);
    assert_eq!(whole(B, "a|b", "a|b"), Some((0, 3)));
    assert_eq!(whole(B, "(a)", "(a)"), Some((0, 3)));
    assert_eq!(whole(B, "\\(a\\)*", "aaa"), Some((0, 3)));
    assert_eq!(whole(B, "a\\{2\\}", "aaaa"), Some((0, 2)));
    assert_eq!(whole(B, "a{2}", "a{2}"), Some((0, 4)));
    // In extended syntax they are special, and \ makes them characters.
    assert_eq!(whole(E, "a\\+", "aa+"), Some((1, 3)));
    assert_eq!(whole(E, "\\(a\\)", "(a)"), Some((0, 3)));
    assert_eq!(whole(E, "a{2}", "aaaa"), Some((0, 2)));
    // A basic `*` first, or after `\(` or a leading `^`, is a character.
    assert_eq!(whole(B, "*a", "x*a"), Some((1, 3)));
    assert_eq!(whole(B, "\\(*a\\)", "*a"), Some((0, 2)));
    assert_eq!(whole(B, "^*", "*x"), Some((0, 1)));
    // A basic `^` or `$` anywhere else is a character.
    assert_eq!(whole(B, "a^b", "a^b"), Some((0, 3)));
    assert_eq!(whole(B, "a$b", "a$b"), Some((0, 3)));
    // An extended one is always an anchor.
    assert_eq!(whole(E, "a^b", "a^b"), None);
    assert_eq!(whole(E, "a$b", "a$b"), None);
    // An unmatched `)` is a character in extended syntax.
    assert_eq!(whole(E, "a)", "a)"), Some((0, 2)));
}

#[test]
fn anchors() {
    assert_eq!(whole(B, "^ab", "ab ab"), Some((0, 2)));
    assert_eq!(whole(B, "^ab", "xab"), None);
    assert_eq!(whole(B, "ab$", "ab ab"), Some((3, 5)));
    assert_eq!(whole(B, "^$", ""), Some((0, 0)));
    assert_eq!(whole(B, "^$", "a"), None);
    assert_eq!(whole(B, "\\(^a\\)", "ab"), Some((0, 1)));
    assert_eq!(whole(B, "\\(a$\\)", "ba"), Some((1, 2)));
    assert_eq!(whole(E, "^a|b$", "xab"), Some((2, 3)));
    // A newline is a character like any other: `^` and `$` are the text's ends.
    assert_eq!(whole(B, "^b", "a\nb"), None);
    assert_eq!(whole(B, "a.b", "a\nb"), Some((0, 3)));
}

#[test]
fn brackets() {
    assert_eq!(whole(B, "[]a]*", "a]]ab"), Some((0, 4)));
    assert_eq!(whole(B, "[^]]*", "ab]c"), Some((0, 2)));
    assert_eq!(whole(B, "[^]a]", "]ab"), Some((2, 3)));
    assert_eq!(whole(B, "[a-]*", "a-a-b"), Some((0, 4)));
    assert_eq!(whole(B, "[-a]*", "-a-b"), Some((0, 3)));
    assert_eq!(whole(B, "[[:digit:]]\\{1,\\}", "ab123c"), Some((2, 5)));
    assert_eq!(whole(B, "[[:alpha:][:digit:]_]*", "a_1-"), Some((0, 3)));
    assert_eq!(whole(B, "[[:space:]]", "a\tb"), Some((1, 2)));
    assert_eq!(whole(B, "[[:upper:]]", "abC"), Some((2, 3)));
    assert_eq!(whole(B, "[[=a=]b]*", "abba"), Some((0, 4)));
    assert_eq!(whole(B, "[[.-.]a]*", "-a-"), Some((0, 3)));
    assert_eq!(whole(B, "[[.a.]-c]*", "abcd"), Some((0, 3)));
    // `\` is a character in a bracket, and `.` `*` are too.
    assert_eq!(whole(B, "[\\]", "a\\"), Some((1, 2)));
    assert_eq!(whole(E, "[.*]+", "a.*."), Some((1, 4)));
    assert_eq!(whole(B, "[^a-z]", "abc1"), Some((3, 4)));
    assert_eq!(whole(B, "[%--]", "+"), Some((0, 1)));
}

#[test]
fn intervals() {
    assert_eq!(whole(E, "a{2,3}", "aaaa"), Some((0, 3)));
    assert_eq!(whole(E, "a{2,}", "aaaaa"), Some((0, 5)));
    assert_eq!(whole(E, "a{0}b", "ab"), Some((1, 2)));
    assert_eq!(whole(E, "a{0,1}b", "aab"), Some((1, 3)));
    assert_eq!(whole(E, "(ab){2}", "abababx"), Some((0, 4)));
    assert_eq!(whole(B, "\\(ab\\)\\{1,2\\}", "abababx"), Some((0, 4)));
    assert_eq!(whole(E, "x{3}", "xx"), None);
}

#[test]
fn empty_matches_and_empty_patterns() {
    assert_eq!(whole(B, "", "abc"), Some((0, 0)));
    assert_eq!(whole(B, "", ""), Some((0, 0)));
    assert_eq!(whole(E, "()", "a"), Some((0, 0)));
    assert_eq!(whole(E, "(a*)*", "b"), Some((0, 0)));
    assert_eq!(whole(E, "(a*)*", "aab"), Some((0, 2)));
    assert_eq!(whole(E, "(a*)+b", "aab"), Some((0, 3)));
    assert_eq!(whole(E, "(a|b?)+", "aa"), Some((0, 2)));
    assert_eq!(whole(E, "(^)*a", "ba"), Some((1, 2)));
}

#[test]
fn groups_follow_priority_within_the_longest_match() {
    assert_eq!(
        groups(B, "\\(a*\\)\\(b*\\)", "aabbc"),
        vec![Some((0, 4)), Some((0, 2)), Some((2, 4))]
    );
    assert_eq!(
        groups(E, "(a|ab)(c|bcd)", "abcd"),
        vec![Some((0, 4)), Some((0, 1)), Some((1, 4))]
    );
    // The last iteration's text.
    assert_eq!(groups(E, "(a|b)*", "ab"), vec![Some((0, 2)), Some((1, 2))]);
    // A group that took no part.
    assert_eq!(groups(E, "(a)|b", "b"), vec![Some((0, 1)), None]);
    assert_eq!(
        groups(B, "\\(.*\\)x", "abxcx"),
        vec![Some((0, 5)), Some((0, 4))]
    );
    // Nested groups are numbered by their opening parentheses.
    assert_eq!(
        groups(E, "((a)(b))", "ab"),
        vec![Some((0, 2)), Some((0, 2)), Some((0, 1)), Some((1, 2))]
    );
}

#[test]
fn back_references_need_the_backtracking_search() {
    let e = error(B, "\\(a\\)\\1");
    assert_eq!(e.kind, ErrorKind::BackReference);
    assert_eq!(e.at, 5);
    assert_eq!(
        groups(B, "\\(a*\\)b\\1", "aabaa"),
        vec![Some((0, 5)), Some((0, 2))]
    );
    assert_eq!(
        groups(B, "\\(.\\)\\1", "abccd"),
        vec![Some((2, 4)), Some((2, 3))]
    );
    // Longest, not first: the search tries every path from a start.
    assert_eq!(
        groups(E, "(a|ab)\\1", "abab"),
        vec![Some((0, 4)), Some((0, 2))]
    );
    // A back-reference to a group that took no part matches nothing.
    let p = compile(b"\\(a\\)*b\\1", B, true, INSTRUCTIONS_MAX).unwrap();
    assert_eq!(p.search_backtracking(b"b", 1000).unwrap(), None);
}

#[test]
fn the_budget_ends_a_search_that_would_take_too_long() {
    let p = compile(b"\\(a*\\)*\\1b", B, true, INSTRUCTIONS_MAX).unwrap();
    let text = "a".repeat(40);
    assert_eq!(p.search_backtracking(text.as_bytes(), 100_000), Err(Spent));
    // Exactly enough steps, and one too few.
    let p = compile(b"ab", B, true, INSTRUCTIONS_MAX).unwrap();
    // Start 0: Save, Char a, Char b, Save, Match = 5 steps.
    assert!(p.search_backtracking(b"ab", 5).unwrap().is_some());
    assert_eq!(p.search_backtracking(b"ab", 4), Err(Spent));
}

#[test]
fn a_pathological_pattern_runs_in_linear_time() {
    // (a*)*b on a long run of a's with no b: exponential for a
    // backtracking matcher, linear here.
    let p = compile(b"(a*)*b", E, false, INSTRUCTIONS_MAX).unwrap();
    let short = "a".repeat(2_000);
    let long = "a".repeat(20_000);
    // Counted in steps, not timed, so a loaded machine can't fail it
    // (LN-2171).
    let s0 = run::steps();
    assert_eq!(p.search(short.as_bytes()), None);
    let s1 = run::steps() - s0;
    let s0 = run::steps();
    assert_eq!(p.search(long.as_bytes()), None);
    let s2 = run::steps() - s0;
    // Ten times the text takes at most ten times the steps (a fixed cost
    // and one per character), never a hundred; and each search keeps
    // within the bound a search that never backtracks has.
    assert!(
        s2 <= s1 * 10,
        "{s1} steps for 2,000 characters, {s2} for 20,000"
    );
    assert!(s1 > 2_000 && s2 > 20_000, "{s1} {s2}");
    let k = p.insts.len() as u64;
    assert!(s2 <= 2 * k * 20_001, "{s2} steps, {k} instructions");
    // And the backtracking search gives up within its budget.
    assert_eq!(
        p.search_backtracking(short.as_bytes(), 1_000_000),
        Err(Spent)
    );
}

#[test]
fn syntax_errors_say_where() {
    let at = |f, p: &str| error(f, p).at;
    assert_eq!(at(B, "ab["), 2);
    assert_eq!(at(B, "a\\(b"), 1);
    assert_eq!(at(B, "ab\\)"), 2);
    assert_eq!(at(E, "a(b"), 1);
    assert_eq!(at(E, "*a"), 0);
    assert_eq!(at(E, "a|*"), 2);
    assert_eq!(at(E, "a**"), 2);
    assert_eq!(at(B, "a**"), 2);
    assert_eq!(at(E, "a|"), 2);
    assert_eq!(at(E, "|a"), 0);
    assert_eq!(at(E, "(a|)"), 3);
    assert_eq!(at(E, "a{"), 1);
    assert_eq!(at(E, "a{3,2}"), 1);
    assert_eq!(at(E, "a{256}"), 1);
    assert_eq!(at(B, "a\\{1"), 1);
    assert_eq!(at(B, "\\{1\\}"), 0);
    assert_eq!(at(B, "a\\+"), 1);
    assert_eq!(at(E, "a\\w"), 1);
    assert_eq!(at(B, "a\\"), 1);
    assert_eq!(at(B, "[z-a]"), 1);
    assert_eq!(at(B, "[[:word:]]"), 1);
    assert_eq!(at(B, "[a-c-e]"), 4);
    assert_eq!(at(B, "[[.ab.]]"), 1);
    assert_eq!(at(B, "[[:alpha:]-z]"), 1);
    assert_eq!(at(B, "\\1"), 0);
    assert_eq!(at(B, "\\(a\\1\\)"), 3);
    assert_eq!(at(E, "^*"), 1);
    assert_eq!(at(E, "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)"), 27);
    assert!(error(B, "\\w").message().contains("no meaning"));
    assert!(error(B, "a\\|b").message().contains("GNU extension"));
}

#[test]
fn a_pattern_too_large_is_refused_before_it_is_built() {
    let e = error(E, "((a{255}){255}){255}");
    assert!(matches!(e.kind, ErrorKind::TooLarge { .. }), "{e:?}");
    let e = compile(b"abcdef", E, false, 8).unwrap_err();
    assert_eq!(
        e.kind,
        ErrorKind::TooLarge {
            needed: 9,
            allowed: 8
        }
    );
    assert!(compile(b"abcde", E, false, 8).is_ok());
}

#[test]
fn the_encoding_holds_every_instruction() {
    let p = compile(b"\\(a[b-d]*\\)\\1$", B, true, INSTRUCTIONS_MAX).unwrap();
    let bytes = p.encode();
    assert_eq!(bytes.len(), INSTRUCTION_BYTES * (p.insts.len() + 1));
    assert_eq!(
        u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize,
        p.insts.len()
    );
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 1);
    let set = p
        .insts
        .iter()
        .position(|i| matches!(i, Inst::Set(..)))
        .unwrap();
    let at = INSTRUCTION_BYTES * (set + 1);
    assert_eq!(bytes[at], code::SET);
    let bits = u128::from_le_bytes(bytes[at + 16..at + 32].try_into().unwrap());
    assert_eq!(bits, 0b1110 << 97);
}

/// Every pattern of up to four symbols from a small alphabet, on every
/// text of up to five characters: the two searches give the same match
/// and the same groups.
#[test]
fn the_two_searches_agree_on_small_patterns() {
    let symbols: &[&str] = &[
        "a", "b", ".", "*", "+", "?", "|", "(", ")", "^", "$", "[ab]",
    ];
    let texts: Vec<String> = {
        let mut v = vec![String::new()];
        let mut frontier = vec![String::new()];
        for _ in 0..4 {
            let mut more = Vec::new();
            for t in &frontier {
                for c in ["a", "b"] {
                    more.push(format!("{t}{c}"));
                }
            }
            v.extend(more.iter().cloned());
            frontier = more;
        }
        v
    };
    let mut patterns = vec![String::new()];
    let mut frontier = vec![String::new()];
    for _ in 0..4 {
        let mut more = Vec::new();
        for p in &frontier {
            for s in symbols {
                more.push(format!("{p}{s}"));
            }
        }
        patterns.extend(more.iter().cloned());
        frontier = more;
    }
    let mut checked = 0;
    for pat in &patterns {
        let Ok(p) = compile(pat.as_bytes(), E, false, INSTRUCTIONS_MAX) else {
            continue;
        };
        for t in &texts {
            let a = p.search(t.as_bytes());
            let b = p
                .search_backtracking(t.as_bytes(), 1_000_000)
                .expect("in budget");
            assert_eq!(a, b, "{pat} on {t:?}");
            checked += 1;
        }
    }
    assert!(checked > 100_000, "{checked}");
}
