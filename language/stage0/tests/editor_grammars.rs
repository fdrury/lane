//! Checks the editor grammars in `editors/` against the shared keyword list
//! that `lane keywords --json` prints (the lexer's own table), so a keyword
//! added to the compiler without updating the editors fails CI.
//!
//! It also checks that the TextMate grammar is valid JSON with the expected
//! structure, and runs its name patterns on example names (with a small
//! regex engine below) to check that each part of a name gets its scope.
//! No dependencies: the JSON parser and regex engine are deliberately tiny.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

const TEXTMATE: &str = "editors/vscode/syntaxes/lane.tmLanguage.json";
const VIM: &str = "editors/vim/syntax/lane.vim";
const NOTEPAD: &str = "editors/notepad++/lane.xml";

fn read_repo_file(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
        .replace("\r\n", "\n")
}

// ---------------------------------------------------------------- keywords

struct Keyword {
    word: String,
    kind: String,
    planned: bool,
    /// Where the word is reserved (R93, K11): `source`, `proof` (proof
    /// lines only), `bakery` (the bakery only), or `name-end`.
    scope: String,
}

fn shared_keywords() -> Vec<Keyword> {
    let out = Command::new(env!("CARGO_BIN_EXE_lane"))
        .args(["keywords", "--json"])
        .output()
        .expect("run `lane keywords --json`");
    assert!(out.status.success(), "`lane keywords --json` failed");
    let text = String::from_utf8(out.stdout).expect("utf-8 output");
    let json = parse_json(&text).expect("`lane keywords --json` prints valid JSON");
    let list = json
        .get("keywords")
        .and_then(Json::as_array)
        .expect("keywords array");
    let keywords: Vec<Keyword> = list
        .iter()
        .map(|item| {
            let field = |name| item.get(name).and_then(Json::as_str).unwrap().to_string();
            let status = field("status");
            assert!(
                status == "current" || status == "planned",
                "bad status {status}"
            );
            let scope = field("scope");
            assert!(
                ["source", "proof", "declarations", "bakery", "name-end"].contains(&scope.as_str()),
                "bad scope {scope}"
            );
            Keyword {
                word: field("word"),
                kind: field("kind"),
                planned: status == "planned",
                scope,
            }
        })
        .collect();
    assert!(keywords.iter().any(|k| k.word == "restart" && !k.planned));
    assert!(keywords.iter().any(|k| k.word == "last" && !k.planned));
    // There is no null default (R91).
    assert!(!keywords.iter().any(|k| k.word == "otherwise"));
    assert!(keywords.iter().any(|k| k.word == "outcome" && !k.planned));
    assert!(keywords.iter().any(|k| k.word == "use" && !k.planned));
    // A reading scale's words (R101) are reserved everywhere (R93); `point`
    // is no longer a keyword.
    for word in ["reading", "of", "offset"] {
        assert!(keywords.iter().any(|k| k.word == word && !k.planned));
    }
    assert!(!keywords.iter().any(|k| k.word == "point"));
    keywords
}

/// Words of `kind`, current and planned, sorted: the words of `.lane`
/// text, so not the bakery's (K11).
fn words_of_kind(keywords: &[Keyword], kind: &str) -> Vec<String> {
    let mut words: Vec<String> = keywords
        .iter()
        .filter(|k| k.kind == kind && k.scope != "bakery")
        .map(|k| k.word.clone())
        .collect();
    words.sort();
    words
}

const KINDS: [&str; 7] = [
    "declaration",
    "control",
    "operator",
    "contract",
    "literal",
    "other",
    "collection",
];

#[test]
fn every_kind_is_known() {
    for k in shared_keywords() {
        assert!(KINDS.contains(&k.kind.as_str()), "unknown kind {}", k.kind);
    }
}

#[test]
fn every_current_keyword_appears_in_every_grammar() {
    let files = [TEXTMATE, VIM, NOTEPAD].map(|f| (f, read_repo_file(f)));
    // The bakery's words are in no `.lane` grammar (K11, LN-512).
    for k in shared_keywords()
        .iter()
        .filter(|k| !k.planned && k.scope != "bakery")
    {
        for (name, text) in &files {
            assert!(
                contains_word(text, &k.word),
                "keyword `{}` is missing from {name}",
                k.word
            );
        }
    }
}

fn contains_word(text: &str, word: &str) -> bool {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

// ---------------------------------------------------------------- TextMate

fn textmate() -> Json {
    parse_json(&read_repo_file(TEXTMATE)).unwrap_or_else(|e| panic!("{TEXTMATE}: {e}"))
}

/// The scope a keyword of `kind` gets in the TextMate grammar. None is
/// `storage.type` or `keyword.other`, which Dark 2026 and Light 2026 show
/// in the red next to their error colour (LN-1664).
fn textmate_scope(kind: &str, planned: bool) -> String {
    let base = match kind {
        "declaration" => "storage.modifier.declaration",
        "control" => "keyword.control",
        "operator" => "keyword.operator.word",
        "contract" => "keyword.control.contract",
        "literal" => "constant.language",
        "other" => "constant.language.anchor",
        "collection" => "support.type.collection",
        _ => panic!("no TextMate scope for kind {kind}"),
    };
    if planned {
        format!("{base}.planned.lane")
    } else {
        format!("{base}.lane")
    }
}

#[test]
fn textmate_grammar_structure() {
    let g = textmate();
    assert_eq!(
        g.get("scopeName").and_then(Json::as_str),
        Some("source.lane")
    );
    assert_eq!(g.get("name").and_then(Json::as_str), Some("Lane"));
    let patterns = g
        .get("patterns")
        .and_then(Json::as_array)
        .expect("patterns");
    assert!(!patterns.is_empty());
    let repo = g
        .get("repository")
        .and_then(Json::as_object)
        .expect("repository");
    // Every rule's regexes compile, and every include names a repository entry.
    fn visit(rule: &Json, repo: &[(String, Json)], path: &str) {
        let obj = rule
            .as_object()
            .unwrap_or_else(|| panic!("{path} is not an object"));
        for (key, value) in obj {
            match key.as_str() {
                "match" | "begin" | "end" => {
                    let src = value.as_str().unwrap_or_else(|| panic!("{path}.{key}"));
                    Regex::new(src).unwrap_or_else(|e| panic!("{path}.{key} `{src}`: {e}"));
                }
                "include" => {
                    let target = value.as_str().unwrap();
                    let name = target.strip_prefix('#').unwrap_or_else(|| {
                        panic!("{path}: only #repository includes are used, got {target}")
                    });
                    assert!(
                        repo.iter().any(|(k, _)| k == name),
                        "{path}: include {target} has no repository entry"
                    );
                }
                "patterns" => {
                    for (i, p) in value.as_array().expect("patterns array").iter().enumerate() {
                        visit(p, repo, &format!("{path}.patterns[{i}]"));
                    }
                }
                "captures" | "beginCaptures" | "endCaptures" => {
                    for (n, c) in value.as_object().expect("captures object") {
                        assert!(n.parse::<usize>().is_ok(), "{path}: capture key {n}");
                        assert!(c.get("name").and_then(Json::as_str).is_some());
                    }
                }
                "name" | "comment" | "contentName" => {
                    assert!(value.as_str().is_some(), "{path}.{key}")
                }
                other => panic!("{path}: unexpected key {other}"),
            }
        }
        assert!(
            obj.iter().any(|(k, _)| k == "begin") == obj.iter().any(|(k, _)| k == "end"),
            "{path}: begin and end go together"
        );
    }
    for (i, p) in patterns.iter().enumerate() {
        visit(p, repo, &format!("patterns[{i}]"));
    }
    for (name, rule) in repo {
        visit(rule, repo, &format!("repository.{name}"));
    }
}

/// The words of a repository entry's keyword patterns, with their scopes.
fn textmate_words(g: &Json, entry: &str) -> BTreeMap<String, String> {
    let patterns = g
        .get("repository")
        .and_then(|r| r.get(entry))
        .and_then(|k| k.get("patterns"))
        .and_then(Json::as_array)
        .unwrap_or_else(|| panic!("repository.{entry}.patterns"));
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for p in patterns {
        let scope = p.get("name").and_then(Json::as_str).expect("name");
        let src = p.get("match").and_then(Json::as_str).expect("match");
        let inner = src
            .strip_prefix("\\b(")
            .and_then(|s| s.strip_suffix(")\\b"))
            .unwrap_or_else(|| panic!("keyword pattern `{src}` must be \\b(a|b|c)\\b"));
        for word in inner.split('|') {
            assert!(
                seen.insert(word.to_string(), scope.to_string()).is_none(),
                "`{word}` appears twice in the TextMate {entry}"
            );
        }
    }
    seen
}

#[test]
fn textmate_keywords_match_shared_list() {
    let g = textmate();
    let keywords = shared_keywords();
    // Each word in its own kind of text (K11): proof-line words only in
    // `proof-keywords`, which only proof lines include; the bakery's in
    // neither; the rest in `keywords`.
    let mut seen = textmate_words(&g, "keywords");
    let mut proof = textmate_words(&g, "proof-keywords");
    for k in &keywords {
        let expected = textmate_scope(&k.kind, k.planned);
        let (list, name) = match k.scope.as_str() {
            "proof" => (&mut proof, "proof-keywords"),
            "bakery" => {
                assert!(
                    !seen.contains_key(&k.word) && !proof.contains_key(&k.word),
                    "TextMate grammar: `{}` is a bakery word, not a `.lane` keyword",
                    k.word
                );
                continue;
            }
            _ => (&mut seen, "keywords"),
        };
        assert_eq!(
            list.remove(&k.word).as_deref(),
            Some(expected.as_str()),
            "TextMate grammar: `{}` needs scope {expected} in {name}",
            k.word
        );
    }
    assert!(
        seen.is_empty(),
        "TextMate keywords not in `lane keywords`: {seen:?}"
    );
    assert!(
        proof.is_empty(),
        "TextMate proof keywords not in `lane keywords`: {proof:?}"
    );
    let proof_lines = g
        .get("repository")
        .and_then(|r| r.get("proof-lines"))
        .and_then(|p| p.get("patterns"))
        .and_then(Json::as_array)
        .expect("repository.proof-lines.patterns");
    assert!(
        proof_lines
            .iter()
            .any(|p| p.get("include").and_then(Json::as_str) == Some("#proof-keywords")),
        "proof lines include #proof-keywords"
    );
    let top = g
        .get("patterns")
        .and_then(Json::as_array)
        .expect("patterns");
    assert!(
        !top.iter()
            .any(|p| p.get("include").and_then(Json::as_str) == Some("#proof-keywords")),
        "proof-line words are keywords only in proof lines (K11)"
    );
    // Run the whole grammar on each keyword alone, so a name pattern listed
    // earlier cannot steal it; a proof-line word alone is no keyword.
    let tm = TextMate::new(&g);
    for k in keywords.iter().filter(|k| k.scope != "bakery") {
        let expected = textmate_scope(&k.kind, k.planned);
        if k.scope == "proof" {
            assert!(
                tm.scopes(&k.word).iter().all(|(_, s)| *s != expected),
                "`{}` alone is a name (K11)",
                k.word
            );
        } else {
            assert_eq!(tm.scopes(&k.word), vec![(k.word.clone(), expected)]);
        }
    }
}

/// Each example is `text` then the expected `piece=scope` list (`.lane`
/// is added to each scope).
const NAME_EXAMPLES: &[(&str, &str)] = &[
    (
        "floor__count_i",
        "floor=variable.other __=entity.name.type.unit.separator count=entity.name.type.unit \
         _=entity.name.type.unit.separator i=entity.name.type.unit.representation",
    ),
    (
        "speed__metres_per_second_q",
        "speed=variable.other __=entity.name.type.unit.separator metres_per_second=entity.name.type.unit \
         _=entity.name.type.unit.separator q=entity.name.type.unit.representation",
    ),
    (
        "best__position_i_n",
        "best=variable.other __=entity.name.type.unit.separator position=entity.name.type.unit \
         _=entity.name.type.unit.separator i=entity.name.type.unit.representation \
         _=entity.name.type.unit.separator n=storage.modifier.nullable",
    ),
    (
        "LOW__COUNT_I_N",
        "LOW=variable.other.constant __=entity.name.type.unit.separator \
         COUNT=entity.name.type.unit _=entity.name.type.unit.separator \
         I=entity.name.type.unit.representation _=entity.name.type.unit.separator \
         N=storage.modifier.nullable",
    ),
    (
        "found__flag_n",
        "found=variable.other __=entity.name.type.unit.separator flag=entity.name.type.unit \
         _=entity.name.type.unit.separator n=storage.modifier.nullable",
    ),
    (
        "drag__newtons_f",
        "drag=variable.other __=entity.name.type.unit.separator newtons=entity.name.type.unit \
         _=entity.name.type.unit.separator f=entity.name.type.unit.representation",
    ),
    (
        "INPUT_CAPACITY__COUNT_I",
        "INPUT_CAPACITY=variable.other.constant __=entity.name.type.unit.separator \
         COUNT=entity.name.type.unit _=entity.name.type.unit.separator \
         I=entity.name.type.unit.representation",
    ),
    (
        "AND__GATE",
        "AND=variable.other.constant __=entity.name.type.unit.separator GATE=entity.name.type.unit",
    ),
    (
        "word__bits32",
        "word=variable.other __=entity.name.type.unit.separator bits32=entity.name.type.unit",
    ),
    (
        "line__text",
        "line=variable.other __=entity.name.type.unit.separator text=entity.name.type.unit",
    ),
    (
        "context_walk",
        "context_=support.class.component.context.prefix walk=support.class.component.context",
    ),
    (
        "loop_walk",
        "loop_=support.class.component.context.prefix walk=support.class.component.context",
    ),
    // A routine's end names it in a routine's colour (LN-1653); a
    // context's end, in the context's.
    (
        "end solve;",
        "end=keyword.control solve=entity.name.function ;=punctuation.terminator.statement",
    ),
    (
        "end twice__count_i;",
        "end=keyword.control twice=entity.name.function __=entity.name.type.unit.separator \
         count=entity.name.type.unit _=entity.name.type.unit.separator \
         i=entity.name.type.unit.representation ;=punctuation.terminator.statement",
    ),
    (
        "end loop_walk;",
        "end=keyword.control loop_=support.class.component.context.prefix walk=support.class.component.context \
         ;=punctuation.terminator.statement",
    ),
    // A value whose description is `loop` is no context (LN-1518).
    (
        "loop__count_i",
        "loop=variable.other __=entity.name.type.unit.separator count=entity.name.type.unit \
         _=entity.name.type.unit.separator i=entity.name.type.unit.representation",
    ),
    (
        "front__wheel_state",
        "front=variable.other __=entity.name.type.unit.separator wheel_state=entity.name.type.unit",
    ),
    // A type's name is lower case (LN-1317): it reads as a type where it
    // is declared, and as a plain name elsewhere.
    (
        "record wheel_state {",
        "record=storage.modifier.declaration wheel_state=entity.name.type \
         {=punctuation.section.braces",
    ),
    ("wheel_state", ""),
    // A unit where it is declared takes the colour of a name's unit part.
    (
        "unit metres_per_second is metres / seconds;",
        "unit=storage.modifier.declaration metres_per_second=entity.name.type.unit \
         is=keyword.operator.word /=keyword.operator.arithmetic \
         ;=punctuation.terminator.statement",
    ),
    ("GATE_AND", "GATE_AND=variable.other.constant"),
    // A name being typed takes its unit colour from its `__` (LN-1666).
    ("speed__", "speed=variable.other __=entity.name.type.unit.separator"),
    ("MAX__", "MAX=variable.other.constant __=entity.name.type.unit.separator"),
    (
        "total__(",
        "total=entity.name.function __=entity.name.type.unit.separator (=punctuation.section.parens",
    ),
    // The anchors are language constants, never `keyword.other` (LN-1664).
    (
        "xs[first]",
        "[=punctuation.section.brackets first=constant.language.anchor ]=punctuation.section.brackets",
    ),
    (
        "digit_value__count_i(x)",
        "digit_value=entity.name.function __=entity.name.type.unit.separator count=entity.name.type.unit \
         _=entity.name.type.unit.separator i=entity.name.type.unit.representation \
         (=punctuation.section.parens )=punctuation.section.parens",
    ),
    (
        "end_time__seconds_q",
        "end_time=variable.other __=entity.name.type.unit.separator seconds=entity.name.type.unit \
         _=entity.name.type.unit.separator q=entity.name.type.unit.representation",
    ),
    (
        "x := 0x1f; // note",
        ":==keyword.operator.assignment 0x1f=constant.numeric.hex \
         ;=punctuation.terminator.statement //=punctuation.definition.comment",
    ),
    // Digit separators (R105).
    (
        "x := 4_294_967_295;",
        ":==keyword.operator.assignment 4_294_967_295=constant.numeric.integer \
         ;=punctuation.terminator.statement",
    ),
    (
        "x := 0xFFFF_FFFF;",
        ":==keyword.operator.assignment 0xFFFF_FFFF=constant.numeric.hex \
         ;=punctuation.terminator.statement",
    ),
    (
        "x := 0b1010_0101;",
        ":==keyword.operator.assignment 0b1010_0101=constant.numeric.binary \
         ;=punctuation.terminator.statement",
    ),
    // A named number (LN-1144): coloured as a name's parts are.
    (
        "x := 5__metres_i + 0.0f;",
        ":==keyword.operator.assignment 5=constant.numeric.named __=entity.name.type.unit.separator \
         metres=entity.name.type.unit _=entity.name.type.unit.separator \
         i=entity.name.type.unit.representation +=keyword.operator.arithmetic \
         0.0f=constant.numeric.float ;=punctuation.terminator.statement",
    ),
    // A named number being typed (LN-1666): coloured as one from its `__`,
    // and left to `lane check` until it is whole.
    (
        "x := 5__;",
        ":==keyword.operator.assignment 5=constant.numeric.named __=entity.name.type.unit.separator \
         ;=punctuation.terminator.statement",
    ),
    (
        "x := 5__count + 2__count_;",
        ":==keyword.operator.assignment 5=constant.numeric.named __=entity.name.type.unit.separator \
         count=entity.name.type.unit +=keyword.operator.arithmetic 2=constant.numeric.named \
         __=entity.name.type.unit.separator count_=entity.name.type.unit ;=punctuation.terminator.statement",
    ),
    (
        "x := 12_345.678_9;",
        ":==keyword.operator.assignment 12_345.678_9=constant.numeric.decimal \
         ;=punctuation.terminator.statement",
    ),
    // A dimension's name and its size or position (R56).
    (
        "g[x: 0]",
        "[=punctuation.section.brackets :=punctuation.separator.dimension \
         0=constant.numeric.integer ]=punctuation.section.brackets",
    ),
    // There is no `++` or `+=` (LN-316).
    (
        "x++; y += 1;",
        "++=invalid.illegal.operator ;=punctuation.terminator.statement \
         +==invalid.illegal.operator 1=constant.numeric.integer \
         ;=punctuation.terminator.statement",
    ),
    (
        "x := 12_ + 3ab;",
        ":==keyword.operator.assignment 12_=invalid.illegal.numeric \
         +=keyword.operator.arithmetic 3ab=invalid.illegal.numeric \
         ;=punctuation.terminator.statement",
    ),
];

#[test]
fn textmate_colours_each_part_of_a_name() {
    let tm = TextMate::new(&textmate());
    for (text, expected) in NAME_EXAMPLES {
        let expected: Vec<(String, String)> = expected
            .split_whitespace()
            .map(|pair| {
                // Scopes never contain `=`; pieces may (`:=`).
                let (piece, scope) = pair.rsplit_once('=').unwrap();
                (piece.to_string(), format!("{scope}.lane"))
            })
            .collect();
        assert_eq!(tm.scopes(text), expected, "scopes for `{text}`");
    }
}

/// Enough of a TextMate engine for single lines: `match` rules with
/// captures, and `begin`/`end` rules treated as one token.
struct TextMate {
    rules: Vec<Rule>,
}

enum Rule {
    Match {
        re: Regex,
        name: Option<String>,
        captures: Vec<(usize, String)>,
    },
    BeginEnd {
        begin: Regex,
        end: Regex,
        name: Option<String>,
    },
}

impl TextMate {
    fn new(g: &Json) -> TextMate {
        let repo = g.get("repository").and_then(Json::as_object).unwrap();
        let mut rules = Vec::new();
        Self::collect(
            g.get("patterns").and_then(Json::as_array).unwrap(),
            repo,
            &mut rules,
        );
        TextMate { rules }
    }

    fn collect(patterns: &[Json], repo: &[(String, Json)], out: &mut Vec<Rule>) {
        for p in patterns {
            let name = p.get("name").and_then(Json::as_str).map(str::to_string);
            if let Some(target) = p.get("include").and_then(Json::as_str) {
                let key = target.trim_start_matches('#');
                let rule = &repo.iter().find(|(k, _)| k == key).unwrap().1;
                Self::collect(std::slice::from_ref(rule), repo, out);
            } else if let Some(src) = p.get("match").and_then(Json::as_str) {
                let mut captures: Vec<(usize, String)> = p
                    .get("captures")
                    .and_then(Json::as_object)
                    .map(|caps| {
                        caps.iter()
                            .map(|(n, c)| {
                                let scope = c.get("name").and_then(Json::as_str).unwrap();
                                (n.parse().unwrap(), scope.to_string())
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                captures.sort();
                out.push(Rule::Match {
                    re: Regex::new(src).unwrap(),
                    name,
                    captures,
                });
            } else if let Some(src) = p.get("begin").and_then(Json::as_str) {
                let end = p.get("end").and_then(Json::as_str).unwrap();
                out.push(Rule::BeginEnd {
                    begin: Regex::new(src).unwrap(),
                    end: Regex::new(end).unwrap(),
                    name,
                });
            } else if let Some(inner) = p.get("patterns").and_then(Json::as_array) {
                Self::collect(inner, repo, out);
            }
        }
    }

    /// The scoped pieces of `line`, innermost scope only; unscoped text is
    /// left out.
    fn scopes(&self, line: &str) -> Vec<(String, String)> {
        let text: Vec<char> = line.chars().collect();
        let piece = |a: usize, b: usize| text[a..b].iter().collect::<String>();
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < text.len() {
            // The earliest match wins; on a tie, the rule listed first.
            let mut best: Option<(usize, usize, Captures)> = None;
            for (i, rule) in self.rules.iter().enumerate() {
                let re = match rule {
                    Rule::Match { re, .. } => re,
                    Rule::BeginEnd { begin, .. } => begin,
                };
                if let Some(caps) = re.search(&text, pos) {
                    let start = caps[0].unwrap().0;
                    if best.as_ref().is_none_or(|b| start < b.0) {
                        best = Some((start, i, caps));
                    }
                }
            }
            let Some((_, i, caps)) = best else { break };
            let (start, mut end) = caps[0].unwrap();
            match &self.rules[i] {
                Rule::Match { name, captures, .. } => {
                    if captures.is_empty() {
                        if let Some(n) = name {
                            out.push((piece(start, end), n.clone()));
                        }
                    }
                    for (group, scope) in captures {
                        if let Some(Some((a, b))) = caps.get(*group) {
                            if a < b {
                                out.push((piece(*a, *b), scope.clone()));
                            }
                        }
                    }
                }
                Rule::BeginEnd {
                    end: end_re, name, ..
                } => {
                    end = end_re
                        .search(&text, end)
                        .map_or(text.len(), |c| c[0].unwrap().1);
                    if let Some(n) = name {
                        out.push((piece(start, end), n.clone()));
                    }
                }
            }
            pos = if end > start { end } else { start + 1 };
        }
        out
    }
}

// ---------------------------------------------------------------- Vim

#[test]
fn vim_keywords_match_shared_list() {
    let text = read_repo_file(VIM);
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if words.next() != Some("syn") || words.next() != Some("keyword") {
            continue;
        }
        let group = words.next().expect("group name").to_string();
        if group == "laneTodo" {
            continue;
        }
        let list = groups.entry(group).or_default();
        list.extend(
            words
                .filter(|w| !w.contains('=') && *w != "contained")
                .map(str::to_string),
        );
    }
    let keywords = shared_keywords();
    for kind in KINDS {
        let group = format!("lane{}{}", kind[..1].to_uppercase(), &kind[1..]);
        let mut found = groups.remove(&group).unwrap_or_default();
        found.sort();
        assert_eq!(found, words_of_kind(&keywords, kind), "Vim group {group}");
    }
    assert!(
        groups.is_empty(),
        "unexpected Vim keyword groups: {groups:?}"
    );
}

#[test]
fn vim_defines_every_name_part() {
    let text = read_repo_file(VIM);
    for group in [
        "laneDescription",
        "laneConstantDescription",
        "laneFunctionDescription",
        "laneUnitSep",
        "laneUnit",
        "laneRepSep",
        "laneNullSep",
        "laneNullable",
        "laneRep",
        "laneContextPrefix",
        "laneContextName",
    ] {
        assert!(
            text.contains(&format!("syn match {group} ")),
            "{VIM} lacks `syn match {group}`"
        );
    }
    for group in [
        "laneUnitSep",
        "laneUnit",
        "laneRepSep",
        "laneNullSep",
        "laneNullable",
        "laneRep",
    ] {
        assert!(
            text.contains(&format!("hi def link {group} ")),
            "{VIM} lacks a colour for {group}"
        );
    }
}

// ---------------------------------------------------------------- Notepad++

#[test]
fn notepad_keywords_match_shared_list() {
    let text = read_repo_file(NOTEPAD);
    check_xml_balanced(&text);
    let list = |name: &str| -> Vec<String> {
        let open = format!("<Keywords name=\"{name}\">");
        let start = text
            .find(&open)
            .unwrap_or_else(|| panic!("{NOTEPAD} lacks {name}"))
            + open.len();
        let end = start + text[start..].find("</Keywords>").unwrap();
        let mut words: Vec<String> = text[start..end]
            .split_whitespace()
            .map(str::to_string)
            .collect();
        words.sort();
        words
    };
    let keywords = shared_keywords();
    for (i, kind) in KINDS.iter().enumerate() {
        let group = format!("Keywords{}", i + 1);
        assert_eq!(
            list(&group),
            words_of_kind(&keywords, kind),
            "Notepad++ {group}"
        );
    }
    assert_eq!(
        list("Keywords8"),
        vec!["context_".to_string(), "loop_".to_string()]
    );
}

/// Every opened element is closed in order (comments and the declaration
/// are skipped). Enough to catch a broken edit.
fn check_xml_balanced(text: &str) {
    let mut stack: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        if rest.starts_with("<!--") {
            rest = &rest[rest.find("-->").expect("unclosed comment") + 3..];
            continue;
        }
        let end = rest.find('>').expect("unclosed tag");
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if tag.starts_with('?') || tag.ends_with('/') {
            continue;
        }
        let name = tag.split_whitespace().next().unwrap_or("");
        if let Some(closing) = name.strip_prefix('/') {
            assert_eq!(
                stack.pop().as_deref(),
                Some(closing),
                "mismatched </{closing}>"
            );
        } else {
            stack.push(name.to_string());
        }
    }
    assert!(stack.is_empty(), "unclosed elements: {stack:?}");
}

// ---------------------------------------------------------------- VS Code

#[test]
fn vscode_manifest_points_at_the_grammar() {
    let pkg = parse_json(&read_repo_file("editors/vscode/package.json")).unwrap();
    let contributes = pkg.get("contributes").unwrap();
    let lang = &contributes
        .get("languages")
        .and_then(Json::as_array)
        .unwrap()[0];
    assert_eq!(lang.get("id").and_then(Json::as_str), Some("lane"));
    let exts = lang.get("extensions").and_then(Json::as_array).unwrap();
    assert!(exts.iter().any(|e| e.as_str() == Some(".lane")));
    let grammar = &contributes
        .get("grammars")
        .and_then(Json::as_array)
        .unwrap()[0];
    assert_eq!(
        grammar.get("scopeName").and_then(Json::as_str),
        Some("source.lane")
    );
    assert_eq!(
        grammar.get("path").and_then(Json::as_str),
        Some("./syntaxes/lane.tmLanguage.json")
    );
    let config = parse_json(&read_repo_file(
        "editors/vscode/language-configuration.json",
    ))
    .unwrap();
    let comments = config.get("comments").unwrap();
    assert_eq!(
        comments.get("lineComment").and_then(Json::as_str),
        Some("//")
    );
}

// ---------------------------------------------------------------- JSON

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        self.as_object()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(a) => Some(a),
            _ => None,
        }
    }
    fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Object(o) => Some(o),
            _ => None,
        }
    }
}

/// Strict JSON (RFC 8259): no comments, no trailing commas, no duplicate keys.
fn parse_json(text: &str) -> Result<Json, String> {
    let mut p = JsonParser {
        b: text.as_bytes(),
        i: 0,
    };
    let value = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(p.err("trailing characters"));
    }
    Ok(value)
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl JsonParser<'_> {
    fn err(&self, msg: &str) -> String {
        let line = self.b[..self.i].iter().filter(|&&c| c == b'\n').count() + 1;
        format!("invalid JSON at line {line}: {msg}")
    }
    fn ws(&mut self) {
        while matches!(self.b.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> Result<(), String> {
        self.ws();
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.err(&format!("expected `{}`", c as char)))
        }
    }
    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        match self.b.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                let mut fields: Vec<(String, Json)> = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Json::Object(fields));
                }
                loop {
                    self.ws();
                    let key = self.string()?;
                    if fields.iter().any(|(k, _)| *k == key) {
                        return Err(self.err(&format!("duplicate key `{key}`")));
                    }
                    self.eat(b':')?;
                    fields.push((key, self.value()?));
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Json::Object(fields));
                        }
                        _ => return Err(self.err("expected `,` or `}`")),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Json::Array(items));
                }
                loop {
                    items.push(self.value()?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Json::Array(items));
                        }
                        _ => return Err(self.err("expected `,` or `]`")),
                    }
                }
            }
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.literal("true", Json::Bool(true)),
            Some(b'f') => self.literal("false", Json::Bool(false)),
            Some(b'n') => self.literal("null", Json::Null),
            Some(c) if *c == b'-' || c.is_ascii_digit() => {
                let start = self.i;
                while matches!(self.b.get(self.i), Some(c) if c.is_ascii_digit() || b"+-.eE".contains(c))
                {
                    self.i += 1;
                }
                let s = std::str::from_utf8(&self.b[start..self.i]).unwrap();
                s.parse()
                    .map(Json::Number)
                    .map_err(|_| self.err("bad number"))
            }
            _ => Err(self.err("expected a value")),
        }
    }
    fn literal(&mut self, word: &str, value: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(value)
        } else {
            Err(self.err("expected a value"))
        }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.b.get(self.i) != Some(&b'"') {
            return Err(self.err("expected a string"));
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(&c) = self.b.get(self.i) else {
                return Err(self.err("unterminated string"));
            };
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or_else(|| self.err("bad escape"))?;
                    self.i += 1;
                    out.push(match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let hex = self
                                .b
                                .get(self.i..self.i + 4)
                                .ok_or_else(|| self.err("bad \\u"))?;
                            let code = u32::from_str_radix(std::str::from_utf8(hex).unwrap(), 16)
                                .map_err(|_| self.err("bad \\u"))?;
                            self.i += 4;
                            char::from_u32(code).unwrap_or('\u{fffd}')
                        }
                        _ => return Err(self.err("bad escape")),
                    });
                }
                c if c < 0x20 => return Err(self.err("control character in string")),
                _ => {
                    // Copy one UTF-8 character.
                    let start = self.i - 1;
                    while self.b.get(self.i).is_some_and(|b| b & 0xC0 == 0x80) {
                        self.i += 1;
                    }
                    out.push_str(std::str::from_utf8(&self.b[start..self.i]).unwrap());
                }
            }
        }
    }
}

// ---------------------------------------------------------------- regex

/// A backtracking regex engine for the Oniguruma subset the grammar uses:
/// literals, `.`, classes, `\b \s \d \w`, groups `( )` `(?: )`, lookahead
/// `(?= )` `(?! )`, `|`, `* + ?` (and lazy `*? +? ??`), `^`, `$`.
/// Anything else is rejected, so the test notices grammar features it
/// cannot check.
struct Regex {
    root: Node,
    groups: usize,
}

type Captures = Vec<Option<(usize, usize)>>;

#[derive(Debug)]
enum Node {
    Char(char),
    Any,
    Class(Vec<(char, char)>, bool),
    Start,
    End,
    WordBoundary,
    Group(Box<Node>, Option<usize>),
    Look(Box<Node>, bool),
    Alt(Vec<Node>),
    Concat(Vec<Node>),
    Repeat(Box<Node>, usize, Option<usize>, bool),
}

impl Regex {
    fn new(src: &str) -> Result<Regex, String> {
        let mut p = RegexParser {
            c: src.chars().collect(),
            i: 0,
            groups: 0,
        };
        let node = p.alt()?;
        if p.i != p.c.len() {
            return Err(format!("unexpected `{}` at {}", p.c[p.i], p.i));
        }
        Ok(Regex {
            root: Node::Group(Box::new(node), Some(0)),
            groups: p.groups + 1,
        })
    }

    /// The first match starting at or after `from`. Group 0 is the whole match.
    fn search(&self, text: &[char], from: usize) -> Option<Captures> {
        let m = Matcher { text };
        (from..=text.len()).find_map(|start| {
            let mut caps: Captures = vec![None; self.groups];
            let mut result = None;
            if m.m(&self.root, start, &mut caps, &mut |_, c| {
                result = Some(c.clone());
                true
            }) {
                result
            } else {
                None
            }
        })
    }
}

struct RegexParser {
    c: Vec<char>,
    i: usize,
    groups: usize,
}

impl RegexParser {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }
    fn alt(&mut self) -> Result<Node, String> {
        let mut options = vec![self.concat()?];
        while self.peek() == Some('|') {
            self.i += 1;
            options.push(self.concat()?);
        }
        Ok(if options.len() == 1 {
            options.pop().unwrap()
        } else {
            Node::Alt(options)
        })
    }
    fn concat(&mut self) -> Result<Node, String> {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.atom()?;
            items.push(self.quantifier(atom)?);
        }
        Ok(Node::Concat(items))
    }
    fn quantifier(&mut self, atom: Node) -> Result<Node, String> {
        let (min, max) = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => return Err("`{n,m}` is not supported".into()),
            _ => return Ok(atom),
        };
        self.i += 1;
        let lazy = self.peek() == Some('?');
        if lazy {
            self.i += 1;
        }
        Ok(Node::Repeat(Box::new(atom), min, max, lazy))
    }
    fn atom(&mut self) -> Result<Node, String> {
        let c = self.peek().unwrap();
        self.i += 1;
        Ok(match c {
            '(' => {
                let node = if self.c[self.i..].starts_with(&['?', ':']) {
                    self.i += 2;
                    Node::Group(Box::new(self.alt()?), None)
                } else if self.c[self.i..].starts_with(&['?', '=']) {
                    self.i += 2;
                    Node::Look(Box::new(self.alt()?), false)
                } else if self.c[self.i..].starts_with(&['?', '!']) {
                    self.i += 2;
                    Node::Look(Box::new(self.alt()?), true)
                } else if self.peek() == Some('?') {
                    return Err("unsupported group kind".into());
                } else {
                    self.groups += 1;
                    let n = self.groups;
                    Node::Group(Box::new(self.alt()?), Some(n))
                };
                if self.peek() != Some(')') {
                    return Err("missing `)`".into());
                }
                self.i += 1;
                node
            }
            '[' => self.class()?,
            '.' => Node::Any,
            '^' => Node::Start,
            '$' => Node::End,
            '\\' => match self.escape()? {
                Escape::Char(c) => Node::Char(c),
                Escape::Set(r) => Node::Class(r, false),
                Escape::WordBoundary => Node::WordBoundary,
            },
            '*' | '+' | '?' | '{' | '}' | ')' => return Err(format!("unexpected `{c}`")),
            c => Node::Char(c),
        })
    }
    fn escape(&mut self) -> Result<Escape, String> {
        let c = self.peek().ok_or("trailing `\\`")?;
        self.i += 1;
        Ok(match c {
            'b' => Escape::WordBoundary,
            's' => Escape::Set(vec![(' ', ' '), ('\t', '\t'), ('\n', '\n'), ('\r', '\r')]),
            'd' => Escape::Set(vec![('0', '9')]),
            'w' => Escape::Set(vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')]),
            'n' => Escape::Char('\n'),
            't' => Escape::Char('\t'),
            c if c.is_ascii_alphanumeric() => return Err(format!("unsupported escape `\\{c}`")),
            c => Escape::Char(c),
        })
    }
    fn class(&mut self) -> Result<Node, String> {
        let negated = self.peek() == Some('^');
        if negated {
            self.i += 1;
        }
        let mut ranges = Vec::new();
        let mut first = true;
        loop {
            let c = self.peek().ok_or("unclosed `[`")?;
            self.i += 1;
            if c == ']' && !first {
                break;
            }
            first = false;
            let lo = if c == '\\' {
                match self.escape()? {
                    Escape::Char(c) => c,
                    Escape::Set(r) => {
                        ranges.extend(r);
                        continue;
                    }
                    Escape::WordBoundary => return Err("`\\b` in a class".into()),
                }
            } else if c == '[' {
                return Err("nested classes are not supported".into());
            } else {
                c
            };
            if self.peek() == Some('-') && self.c.get(self.i + 1).is_some_and(|&n| n != ']') {
                self.i += 1;
                let hi = self.peek().unwrap();
                self.i += 1;
                if hi == '\\' {
                    return Err("escaped range end is not supported".into());
                }
                ranges.push((lo, hi));
            } else {
                ranges.push((lo, lo));
            }
        }
        Ok(Node::Class(ranges, negated))
    }
}

enum Escape {
    Char(char),
    Set(Vec<(char, char)>),
    WordBoundary,
}

struct Matcher<'t> {
    text: &'t [char],
}

type Cont<'k> = &'k mut dyn FnMut(usize, &mut Captures) -> bool;

impl Matcher<'_> {
    fn is_word(&self, i: usize) -> bool {
        self.text
            .get(i)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
    }

    fn m(&self, node: &Node, i: usize, caps: &mut Captures, k: Cont) -> bool {
        let t = self.text;
        match node {
            Node::Char(c) => i < t.len() && t[i] == *c && k(i + 1, caps),
            Node::Any => i < t.len() && t[i] != '\n' && k(i + 1, caps),
            Node::Class(ranges, negated) => {
                i < t.len()
                    && ranges.iter().any(|&(lo, hi)| lo <= t[i] && t[i] <= hi) != *negated
                    && k(i + 1, caps)
            }
            Node::Start => i == 0 && k(i, caps),
            Node::End => (i == t.len() || t[i] == '\n') && k(i, caps),
            Node::WordBoundary => {
                let before = i > 0 && self.is_word(i - 1);
                before != self.is_word(i) && k(i, caps)
            }
            Node::Group(inner, index) => self.m(inner, i, caps, &mut |j, caps| match index {
                Some(g) => {
                    let old = caps[*g];
                    caps[*g] = Some((i, j));
                    if k(j, caps) {
                        return true;
                    }
                    caps[*g] = old;
                    false
                }
                None => k(j, caps),
            }),
            Node::Look(inner, negated) => {
                let mut scratch = caps.clone();
                let found = self.m(inner, i, &mut scratch, &mut |_, _| true);
                found != *negated && k(i, caps)
            }
            Node::Alt(options) => {
                for option in options {
                    if self.m(option, i, caps, &mut *k) {
                        return true;
                    }
                }
                false
            }
            Node::Concat(items) => self.seq(items, i, caps, k),
            Node::Repeat(inner, min, max, lazy) => {
                self.rep(inner, *min, *max, *lazy, 0, i, caps, k)
            }
        }
    }

    fn seq(&self, items: &[Node], i: usize, caps: &mut Captures, k: Cont) -> bool {
        match items.split_first() {
            None => k(i, caps),
            Some((first, rest)) => self.m(first, i, caps, &mut |j, caps| {
                self.seq(rest, j, caps, &mut *k)
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rep(
        &self,
        inner: &Node,
        min: usize,
        max: Option<usize>,
        lazy: bool,
        count: usize,
        i: usize,
        caps: &mut Captures,
        k: Cont,
    ) -> bool {
        let can_repeat = max.is_none_or(|m| count < m);
        if lazy && count >= min && k(i, caps) {
            return true;
        }
        // A repetition that matched nothing is not repeated again.
        if can_repeat
            && self.m(inner, i, caps, &mut |j, caps| {
                j != i && self.rep(inner, min, max, lazy, count + 1, j, caps, &mut *k)
            })
        {
            return true;
        }
        !lazy && count >= min && k(i, caps)
    }
}

#[test]
fn regex_engine_basics() {
    let find = |re: &str, text: &str| {
        let chars: Vec<char> = text.chars().collect();
        Regex::new(re).unwrap().search(&chars, 0).map(|c| {
            c.iter()
                .map(|g| g.map(|(a, b)| chars[a..b].iter().collect::<String>()))
                .collect::<Vec<_>>()
        })
    };
    let s = |x: &str| Some(x.to_string());
    assert_eq!(
        find("\\b(a+?)(b)", "xx aab"),
        Some(vec![s("aab"), s("aa"), s("b")])
    );
    assert_eq!(find("\\bend\\b", "end_x end"), Some(vec![s("end")]));
    assert_eq!(find("a(?=\\s*\\()", "a b a ("), Some(vec![s("a")]));
    assert_eq!(find("[^a-c]+", "abcxyz"), Some(vec![s("xyz")]));
    assert_eq!(
        find("x(?:(y)|(z))?$", "xz"),
        Some(vec![s("xz"), None, s("z")])
    );
    assert!(Regex::new("a{2}").is_err());
    assert!(Regex::new("(?<n>a)").is_err());
}
