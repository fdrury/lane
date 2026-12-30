//! The normative grammar (`language/docs/grammar.md`, LN-326), checked
//! mechanically. The test reads the EBNF out of the document and:
//!
//! - checks that it is well formed: every name defined once and used, every
//!   production reachable from a start symbol, and every one with a note;
//! - computes FIRST and FOLLOW sets for the syntax and reports every LL(1)
//!   conflict, of which there must be none (6.1);
//! - checks its keywords and symbols against the lexer's `KEYWORDS` table
//!   and tokens, using the lexer's own source;
//! - builds a table-driven LL(1) parser from it and parses every `.lane`,
//!   `.recipe`, `.liner`, and bakery file in `projects/` and the examples,
//!   tokenized by the real lexer, and a few sentences it must reject.
//!
//! No dependencies: the EBNF reader and the parser are small and here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

// The project folders, each published as its own repository: absent
// from the published `lane` repository, so skipped there.
#[allow(dead_code)]
#[path = "../src/test_projects.rs"]
mod test_projects;

// The real lexer, compiled into this test. It needs `crate::span` (used
// as is) and `crate::diag` (a stand-in with the calls it makes).
#[allow(dead_code)]
#[path = "../src/span.rs"]
mod span;

#[allow(dead_code)]
mod diag {
    use crate::span::Span;

    #[derive(Debug)]
    pub struct Diagnostic {
        pub code: &'static str,
        pub span: Span,
        pub message: String,
    }

    impl Diagnostic {
        pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Self {
            Diagnostic {
                code,
                span,
                message: message.into(),
            }
        }

        /// A keyword not in lower case (L1380, LN-1481).
        pub fn warning(code: &'static str, span: Span, message: impl Into<String>) -> Self {
            Diagnostic::error(code, span, message)
        }

        pub fn with_help(self, _help: impl Into<String>) -> Self {
            self
        }
    }

    pub mod exit {
        pub const USAGE: u8 = 64;
    }
}

#[allow(dead_code)]
#[path = "../src/lexer.rs"]
mod lexer;

use lexer::{Kw, Tok, KEYWORDS};

const GRAMMAR: &str = "language/docs/grammar.md";
const SYNTAX_STARTS: [&str; 4] = ["Program", "Recipe", "Spec", "Bakery"];
const LEXICAL_STARTS: [&str; 2] = ["source_text", "name_structure"];
/// The token classes: lexical productions the syntax uses as terminals.
const TOKEN_CLASSES: [&str; 7] = [
    "name",
    "whole_number",
    "decimal_number",
    "float_number",
    "bit_pattern",
    "text_literal",
    "proof_mark",
];
const END: &str = "$end";

/// The LL(1) conflicts the grammar is known to have (grammar.md 6.1), as
/// (production, the choice written in EBNF, token): none since a unit
/// conversion writes `*` between its factor and its units (LN-390).
const KNOWN_CONFLICTS: [(&str, &str, &str); 0] = [];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_repo_file(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
        .replace("\r\n", "\n")
}

// ------------------------------------------------------------- EBNF model

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Empty,
    /// A production's name.
    Name(String),
    /// A quoted terminal.
    Text(String),
    /// `? ... ?`: a character described in words (lexical only).
    Special(String),
    /// `"a" .. "z"` (lexical only).
    Range(String, String),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    Opt(Box<Node>),
    Rep(Box<Node>),
    /// `a - b` (lexical only).
    Except(Box<Node>, Box<Node>),
}

impl Node {
    /// The node in EBNF, for messages.
    fn show(&self) -> String {
        match self {
            Node::Empty => String::new(),
            Node::Name(n) => n.clone(),
            Node::Text(t) if t.contains('"') => format!("'{t}'"),
            Node::Text(t) => format!("\"{t}\""),
            Node::Special(s) => format!("? {s} ?"),
            Node::Range(a, b) => format!("\"{a}\" .. \"{b}\""),
            Node::Seq(v) => v
                .iter()
                .map(|n| match n {
                    Node::Alt(_) => format!("( {} )", n.show()),
                    _ => n.show(),
                })
                .collect::<Vec<_>>()
                .join(" "),
            Node::Alt(v) => v.iter().map(Node::show).collect::<Vec<_>>().join(" | "),
            Node::Opt(n) => format!("[ {} ]", n.show()),
            Node::Rep(n) => format!("{{ {} }}", n.show()),
            Node::Except(a, b) => format!("{} - {}", a.show(), b.show()),
        }
    }

    fn visit<'a>(&'a self, f: &mut impl FnMut(&'a Node)) {
        f(self);
        match self {
            Node::Seq(v) | Node::Alt(v) => v.iter().for_each(|n| n.visit(f)),
            Node::Opt(n) | Node::Rep(n) => n.visit(f),
            Node::Except(a, b) => {
                a.visit(f);
                b.visit(f);
            }
            _ => {}
        }
    }

    /// The names this node refers to.
    fn names(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.visit(&mut |n| {
            if let Node::Name(s) = n {
                out.push(s.as_str());
            }
        });
        out
    }

    /// The quoted terminals in this node.
    fn texts(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.visit(&mut |n| {
            if let Node::Text(s) = n {
                out.push(s.as_str());
            }
        });
        out
    }
}

#[derive(Debug)]
struct Production {
    name: String,
    body: Node,
    note: Option<String>,
    /// The line in grammar.md.
    line: usize,
}

fn is_syntactic(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
}

// ------------------------------------------------------------ EBNF reader

#[derive(Debug, Clone, PartialEq)]
enum MetaTok {
    Ident(String),
    Text(String),
    Special(String),
    Comment(String),
    Sym(&'static str),
}

/// The ```ebnf blocks of the document, each with its first line number.
fn ebnf_blocks(doc: &str) -> Vec<(usize, String)> {
    let mut blocks = Vec::new();
    let mut current: Option<(usize, String)> = None;
    for (k, line) in doc.lines().enumerate() {
        let trimmed = line.trim();
        match &mut current {
            None if trimmed == "```ebnf" => current = Some((k + 2, String::new())),
            None => {}
            Some(_) if trimmed == "```" => blocks.push(current.take().unwrap()),
            Some((_, text)) => {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    assert!(current.is_none(), "an ```ebnf block is not closed");
    blocks
}

fn meta_lex(text: &str, first_line: usize) -> Result<Vec<(MetaTok, usize)>, String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = first_line;
    let until = |from: usize, end: &[u8], line: usize| -> Result<usize, String> {
        (from..bytes.len())
            .find(|&j| bytes[j..].starts_with(end))
            .ok_or_else(|| format!("line {line}: unclosed `{}`", String::from_utf8_lossy(end)))
    };
    while i < bytes.len() {
        let c = bytes[i];
        let at = line;
        if c == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let tok;
        if bytes[i..].starts_with(b"(*") {
            let end = until(i + 2, b"*)", at)?;
            let body = &text[i + 2..end];
            line += body.matches('\n').count();
            tok = MetaTok::Comment(body.split_whitespace().collect::<Vec<_>>().join(" "));
            i = end + 2;
        } else if c == b'"' || c == b'\'' {
            let end = until(i + 1, &[c], at)?;
            let body = &text[i + 1..end];
            if body.is_empty() || body.contains('\n') {
                return Err(format!("line {at}: bad terminal"));
            }
            tok = MetaTok::Text(body.to_string());
            i = end + 1;
        } else if c == b'?' {
            let end = until(i + 1, b"?", at)?;
            tok = MetaTok::Special(text[i + 1..end].trim().to_string());
            i = end + 1;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tok = MetaTok::Ident(text[start..i].to_string());
        } else if bytes[i..].starts_with(b"..") {
            tok = MetaTok::Sym("..");
            i += 2;
        } else {
            let sym = match c {
                b'=' => "=",
                b'|' => "|",
                b'(' => "(",
                b')' => ")",
                b'[' => "[",
                b']' => "]",
                b'{' => "{",
                b'}' => "}",
                b'.' => ".",
                b'-' => "-",
                _ => return Err(format!("line {at}: unexpected `{}`", c as char)),
            };
            tok = MetaTok::Sym(sym);
            i += 1;
        }
        out.push((tok, at));
    }
    Ok(out)
}

struct MetaParser {
    toks: Vec<(MetaTok, usize)>,
    pos: usize,
}

impl MetaParser {
    fn peek(&self) -> Option<&MetaTok> {
        self.toks.get(self.pos).map(|(t, _)| t)
    }

    fn line(&self) -> usize {
        self.toks
            .get(self.pos)
            .or(self.toks.last())
            .map_or(0, |(_, l)| *l)
    }

    fn sym(&mut self, s: &'static str) -> Result<(), String> {
        if self.peek() == Some(&MetaTok::Sym(s)) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!(
                "line {}: expected `{s}`, found {:?}",
                self.line(),
                self.peek()
            ))
        }
    }

    fn is_sym(&self, s: &str) -> bool {
        matches!(self.peek(), Some(MetaTok::Sym(t)) if *t == s)
    }

    fn expression(&mut self) -> Result<Node, String> {
        let mut alts = vec![self.term()?];
        while self.is_sym("|") {
            self.pos += 1;
            alts.push(self.term()?);
        }
        Ok(if alts.len() == 1 {
            alts.pop().unwrap()
        } else {
            Node::Alt(alts)
        })
    }

    fn term(&mut self) -> Result<Node, String> {
        let mut seq = Vec::new();
        while matches!(
            self.peek(),
            Some(MetaTok::Ident(_) | MetaTok::Text(_) | MetaTok::Special(_))
                | Some(MetaTok::Sym("(" | "[" | "{"))
        ) {
            seq.push(self.factor()?);
        }
        match seq.len() {
            0 => Err(format!("line {}: empty alternative", self.line())),
            1 => Ok(seq.pop().unwrap()),
            _ => Ok(Node::Seq(seq)),
        }
    }

    fn factor(&mut self) -> Result<Node, String> {
        let base = self.primary()?;
        if self.is_sym("-") {
            self.pos += 1;
            let except = self.primary()?;
            return Ok(Node::Except(Box::new(base), Box::new(except)));
        }
        Ok(base)
    }

    fn primary(&mut self) -> Result<Node, String> {
        let tok = self.peek().cloned();
        self.pos += 1;
        Ok(match tok {
            Some(MetaTok::Ident(n)) => Node::Name(n),
            Some(MetaTok::Special(s)) => Node::Special(s),
            Some(MetaTok::Text(a)) => {
                if self.is_sym("..") {
                    self.pos += 1;
                    match self.peek().cloned() {
                        Some(MetaTok::Text(b)) => {
                            self.pos += 1;
                            Node::Range(a, b)
                        }
                        other => {
                            return Err(format!("line {}: bad range end {other:?}", self.line()))
                        }
                    }
                } else {
                    Node::Text(a)
                }
            }
            Some(MetaTok::Sym("(")) => {
                let e = self.expression()?;
                self.sym(")")?;
                e
            }
            Some(MetaTok::Sym("[")) => {
                let e = self.expression()?;
                self.sym("]")?;
                Node::Opt(Box::new(e))
            }
            Some(MetaTok::Sym("{")) => {
                let e = self.expression()?;
                self.sym("}")?;
                Node::Rep(Box::new(e))
            }
            other => {
                self.pos -= 1;
                return Err(format!("line {}: unexpected {other:?}", self.line()));
            }
        })
    }
}

/// Every production in the document, in order.
fn read_grammar(doc: &str) -> Result<Vec<Production>, String> {
    let mut prods = Vec::new();
    for (first_line, text) in ebnf_blocks(doc) {
        let all = meta_lex(&text, first_line)?;
        // Comments before a production are its note; comments inside one
        // are dropped.
        let mut note: Option<String> = None;
        let mut body_toks = Vec::new();
        let mut k = 0;
        while k < all.len() {
            match &all[k].0 {
                MetaTok::Comment(c) => {
                    note = Some(match note.take() {
                        Some(n) => format!("{n} {c}"),
                        None => c.clone(),
                    });
                    k += 1;
                }
                MetaTok::Ident(name) => {
                    let line = all[k].1;
                    let name = name.clone();
                    k += 1;
                    body_toks.clear();
                    while k < all.len() && all[k].0 != MetaTok::Sym(".") {
                        if !matches!(all[k].0, MetaTok::Comment(_)) {
                            body_toks.push(all[k].clone());
                        }
                        k += 1;
                    }
                    if k == all.len() {
                        return Err(format!("line {line}: `{name}` has no closing `.`"));
                    }
                    k += 1;
                    let mut p = MetaParser {
                        toks: std::mem::take(&mut body_toks),
                        pos: 0,
                    };
                    p.sym("=")?;
                    let body = if p.peek().is_none() {
                        Node::Empty
                    } else {
                        p.expression()?
                    };
                    if p.peek().is_some() {
                        return Err(format!("line {}: unexpected {:?}", p.line(), p.peek()));
                    }
                    prods.push(Production {
                        name,
                        body,
                        note: note.take(),
                        line,
                    });
                }
                other => return Err(format!("line {}: unexpected {other:?}", all[k].1)),
            }
        }
    }
    Ok(prods)
}

struct Grammar {
    prods: Vec<Production>,
}

impl Grammar {
    fn load() -> Grammar {
        let doc = read_repo_file(GRAMMAR);
        let prods = read_grammar(&doc).unwrap_or_else(|e| panic!("{GRAMMAR}: {e}"));
        Grammar { prods }
    }

    fn get(&self, name: &str) -> &Production {
        self.prods
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("{GRAMMAR} defines no `{name}`"))
    }

    fn syntactic(&self) -> Vec<&Production> {
        self.prods
            .iter()
            .filter(|p| is_syntactic(&p.name))
            .collect()
    }

    /// The terminals a production's alternatives list, following names:
    /// `keyword`'s words, including `reserved_word`'s.
    fn alternatives(&self, name: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let alts = match &self.get(name).body {
            Node::Alt(v) => v.clone(),
            other => vec![other.clone()],
        };
        for a in alts {
            match a {
                Node::Text(t) => {
                    out.insert(t);
                }
                Node::Name(n) => out.extend(self.alternatives(&n)),
                other => panic!("`{name}` lists {} (only terminals or names)", other.show()),
            }
        }
        out
    }

    /// The syntax's terminals: quoted words and symbols, and token classes.
    fn syntax_terminals(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for p in self.syntactic() {
            out.extend(p.body.texts().into_iter().map(str::to_string));
            out.extend(
                p.body
                    .names()
                    .into_iter()
                    .filter(|n| !is_syntactic(n))
                    .map(str::to_string),
            );
        }
        out
    }
}

// ----------------------------------------------------- well-formedness

#[test]
fn grammar_is_well_formed() {
    let g = Grammar::load();
    let mut problems = Vec::new();
    let mut defined: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &g.prods {
        if let Some(first) = defined.insert(&p.name, p.line) {
            problems.push(format!(
                "`{}` is defined twice (lines {first} and {})",
                p.name, p.line
            ));
        }
        match &p.note {
            Some(n) if n.len() >= 10 => {}
            _ => problems.push(format!(
                "`{}` (line {}) has no note: put a `(* ... *)` comment before it",
                p.name, p.line
            )),
        }
        for name in p.body.names() {
            if !g.prods.iter().any(|q| q.name == name) {
                problems.push(format!("`{name}` is used by `{}` but not defined", p.name));
            }
        }
        if is_syntactic(&p.name) {
            p.body.visit(&mut |n| match n {
                Node::Special(_) | Node::Range(..) | Node::Except(..) => problems.push(format!(
                    "`{}` uses `{}`, which only the lexical grammar may",
                    p.name,
                    n.show()
                )),
                Node::Name(name)
                    if !is_syntactic(name) && !TOKEN_CLASSES.contains(&name.as_str()) =>
                {
                    problems.push(format!(
                        "`{}` uses the lexical production `{name}`, which isn't a token class",
                        p.name
                    ))
                }
                _ => {}
            });
        } else {
            for name in p.body.names() {
                if is_syntactic(name) {
                    problems.push(format!(
                        "the lexical production `{}` uses the syntactic `{name}`",
                        p.name
                    ));
                }
            }
        }
    }
    // Every production reachable from a start symbol.
    let mut reached: BTreeSet<&str> = BTreeSet::new();
    let mut todo: Vec<&str> = SYNTAX_STARTS
        .iter()
        .chain(&LEXICAL_STARTS)
        .copied()
        .collect();
    while let Some(name) = todo.pop() {
        if !reached.insert(name) {
            continue;
        }
        if let Some(p) = g.prods.iter().find(|p| p.name == name) {
            todo.extend(p.body.names());
        }
    }
    for p in &g.prods {
        if !reached.contains(p.name.as_str()) {
            problems.push(format!(
                "`{}` (line {}) can't be reached from a start symbol",
                p.name, p.line
            ));
        }
    }
    // Every token class is a token.
    let tokens: Vec<String> = match &g.get("token").body {
        Node::Alt(v) => v.iter().map(Node::show).collect(),
        other => vec![other.show()],
    };
    for class in TOKEN_CLASSES {
        if !tokens.iter().any(|t| t == class) {
            problems.push(format!(
                "the token class `{class}` isn't an alternative of `token`"
            ));
        }
    }
    assert!(problems.is_empty(), "{GRAMMAR}:\n{}", problems.join("\n"));
    let syntax = g.syntactic().len();
    println!(
        "{GRAMMAR}: {} productions ({syntax} syntactic, {} lexical), {} syntax terminals",
        g.prods.len(),
        g.prods.len() - syntax,
        g.syntax_terminals().len()
    );
}

// ------------------------------------------------------- lexer agreement

/// The grammar's terminal for each of the lexer's tokens: a keyword, a
/// symbol, or a token class. `None` for the error token. The match has no
/// wildcard, so a new token fails to compile until it is placed here.
fn terminal(tok: &Tok) -> Option<String> {
    let s = match tok {
        Tok::Ident(_) => "name",
        Tok::Keyword(k) => return Some(keyword_word(*k).to_string()),
        Tok::Int(_) => "whole_number",
        Tok::Decimal(_) => "decimal_number",
        Tok::Float(_) => "float_number",
        Tok::Str(_) | Tok::Holes(_) => "text_literal",
        Tok::Bits(_) => "bit_pattern",
        Tok::Assign => ":=",
        Tok::Colon => ":",
        Tok::PathSep => "::",
        Tok::EqEq => "==",
        Tok::NotEq => "!=",
        Tok::Lt => "<",
        Tok::Le => "<=",
        Tok::Gt => ">",
        Tok::Ge => ">=",
        Tok::Plus => "+",
        Tok::Minus => "-",
        Tok::PlusPlus => "++",
        Tok::MinusMinus => "--",
        Tok::PlusAssign => "+=",
        Tok::MinusAssign => "-=",
        Tok::Dot => ".",
        Tok::DotDot => "..",
        Tok::Star => "*",
        Tok::Slash => "/",
        Tok::LParen => "(",
        Tok::RParen => ")",
        Tok::LBrace => "{",
        Tok::RBrace => "}",
        Tok::LBracket => "[",
        Tok::RBracket => "]",
        Tok::Comma => ",",
        Tok::Semi => ";",
        Tok::Question => "?",
        Tok::Percent => "%",
        Tok::ShiftLeft => "<<",
        Tok::ShiftRight => ">>",
        Tok::RotateLeft => "<<%",
        Tok::RotateRight => ">>%",
        Tok::WrapAdd => "+%",
        Tok::WrapSub => "-%",
        Tok::WrapMul => "*%",
        Tok::ProofMark => "proof_mark",
        Tok::Eof => END,
        Tok::Error => return None,
    };
    Some(s.to_string())
}

fn keyword_word(k: Kw) -> &'static str {
    KEYWORDS
        .iter()
        .find(|e| e.token == Some(k))
        .map(|e| e.word)
        .expect("every Kw is in KEYWORDS")
}

/// One token of every kind but keywords, numbered by an exhaustive match
/// so that a new kind must be added here too.
fn token_kinds() -> Vec<Tok> {
    fn ordinal(t: &Tok) -> usize {
        match t {
            Tok::Ident(_) => 0,
            Tok::Keyword(_) => 1,
            Tok::Int(_) => 2,
            Tok::Decimal(_) => 3,
            Tok::Str(_) => 4,
            Tok::Holes(_) => 5,
            Tok::Assign => 6,
            Tok::Colon => 7,
            Tok::EqEq => 8,
            Tok::NotEq => 9,
            Tok::Lt => 10,
            Tok::Le => 11,
            Tok::Gt => 12,
            Tok::Ge => 13,
            Tok::Plus => 14,
            Tok::Minus => 15,
            Tok::PlusPlus => 16,
            Tok::MinusMinus => 17,
            Tok::PlusAssign => 18,
            Tok::MinusAssign => 19,
            Tok::Dot => 20,
            Tok::Star => 21,
            Tok::Slash => 22,
            Tok::LParen => 23,
            Tok::RParen => 24,
            Tok::LBrace => 25,
            Tok::RBrace => 26,
            Tok::LBracket => 27,
            Tok::RBracket => 28,
            Tok::Comma => 29,
            Tok::Semi => 30,
            Tok::Question => 31,
            Tok::Percent => 32,
            Tok::ShiftLeft => 33,
            Tok::ShiftRight => 34,
            Tok::RotateLeft => 35,
            Tok::RotateRight => 36,
            Tok::WrapAdd => 37,
            Tok::WrapSub => 38,
            Tok::WrapMul => 39,
            Tok::Bits(_) => 40,
            Tok::Error => 41,
            Tok::Eof => 42,
            Tok::Float(_) => 43,
            Tok::ProofMark => 44,
            Tok::DotDot => 45,
            Tok::PathSep => 46,
        }
    }
    let kinds = vec![
        Tok::Ident("x".into()),
        Tok::Keyword(Kw::If),
        Tok::Int("1".into()),
        Tok::Decimal("1.5".into()),
        Tok::Str("a".into()),
        Tok::Holes(Vec::new()),
        Tok::Assign,
        Tok::Colon,
        Tok::EqEq,
        Tok::NotEq,
        Tok::Lt,
        Tok::Le,
        Tok::Gt,
        Tok::Ge,
        Tok::Plus,
        Tok::Minus,
        Tok::PlusPlus,
        Tok::MinusMinus,
        Tok::PlusAssign,
        Tok::MinusAssign,
        Tok::Dot,
        Tok::Star,
        Tok::Slash,
        Tok::LParen,
        Tok::RParen,
        Tok::LBrace,
        Tok::RBrace,
        Tok::LBracket,
        Tok::RBracket,
        Tok::Comma,
        Tok::Semi,
        Tok::Question,
        Tok::Percent,
        Tok::ShiftLeft,
        Tok::ShiftRight,
        Tok::RotateLeft,
        Tok::RotateRight,
        Tok::WrapAdd,
        Tok::WrapSub,
        Tok::WrapMul,
        Tok::Bits(1),
        Tok::Error,
        Tok::Eof,
        Tok::Float(String::new().into()),
        Tok::ProofMark,
        Tok::DotDot,
        Tok::PathSep,
    ];
    for (k, t) in kinds.iter().enumerate() {
        assert_eq!(ordinal(t), k, "token_kinds is out of order at {t:?}");
    }
    kinds
}

fn lex(source: &str) -> (Vec<lexer::Token>, Vec<diag::Diagnostic>) {
    let mut diags = Vec::new();
    let tokens = lexer::lex(source, &mut diags, &mut Vec::new());
    (tokens, diags)
}

#[test]
fn terminals_match_the_lexer() {
    let g = Grammar::load();
    let syntax = g.syntax_terminals();
    let keywords = g.alternatives("keyword");
    let reserved = g.alternatives("reserved_word");
    let operators = g.alternatives("operator");
    let errors = g.alternatives("error_token");
    let mut problems = Vec::new();

    // `keyword` is exactly the lexer's table of current keywords.
    let table: BTreeSet<String> = KEYWORDS
        .iter()
        .filter(|e| e.token.is_some())
        .map(|e| e.word.to_string())
        .collect();
    for w in table.symmetric_difference(&keywords) {
        problems.push(format!(
            "`{w}` is in {} but not in {}",
            if table.contains(w) {
                "KEYWORDS"
            } else {
                "the grammar's `keyword`"
            },
            if table.contains(w) {
                "the grammar's `keyword`"
            } else {
                "KEYWORDS"
            }
        ));
    }
    // The syntax uses every keyword but the reserved ones, and no other
    // words.
    let words: BTreeSet<String> = syntax
        .iter()
        .filter(|t| {
            t.chars().all(|c| c.is_ascii_lowercase()) && !TOKEN_CLASSES.contains(&t.as_str())
        })
        .cloned()
        .collect();
    let used: BTreeSet<String> = keywords.difference(&reserved).cloned().collect();
    for w in words.symmetric_difference(&used) {
        problems.push(if words.contains(w) {
            format!("the syntax uses `{w}`, which isn't a keyword")
        } else {
            format!("no syntax uses the keyword `{w}`: use it, or list it in `reserved_word`")
        });
    }
    // The syntax's symbols are exactly `operator`'s.
    let symbols: BTreeSet<String> = syntax
        .iter()
        .filter(|t| !t.chars().any(|c| c.is_ascii_alphabetic()))
        .cloned()
        .collect();
    for s in symbols.symmetric_difference(&operators) {
        problems.push(if symbols.contains(s) {
            format!("the syntax uses `{s}`, which `operator` doesn't list")
        } else {
            format!("`operator` lists `{s}`, which no syntax uses")
        });
    }
    for s in errors.intersection(&syntax) {
        problems.push(format!("the error token `{s}` is used by the syntax"));
    }

    // Every token the lexer makes is a terminal, an error token, or a
    // reserved word; and every one of those is a token the lexer makes.
    let mut from_lexer: BTreeSet<String> = token_kinds()
        .iter()
        .filter_map(terminal)
        .filter(|t| t != END)
        .collect();
    from_lexer.remove(keyword_word(Kw::If));
    from_lexer.extend(table.iter().cloned());
    let grammar_side: BTreeSet<String> = syntax
        .iter()
        .chain(&errors)
        .chain(&reserved)
        .cloned()
        .collect();
    for t in from_lexer.symmetric_difference(&grammar_side) {
        problems.push(if from_lexer.contains(t) {
            format!("the lexer makes `{t}`, which the grammar doesn't have")
        } else {
            format!("the grammar has `{t}`, which the lexer doesn't make")
        });
    }

    // Each keyword, symbol, and error token, lexed alone, is that one
    // token: its spelling in the grammar is the lexer's. A proof keyword
    // is one only in a proof line (K11), so it is lexed after `-- `, and
    // alone it is a name.
    // A declarations keyword is one only where types are declared, so
    // it is lexed as a recipe is, and alone in a program it is a name.
    let proof = g.alternatives("proof_keyword");
    let declarations = g.alternatives("declarations_keyword");
    let in_place = |text: &str, proof_word: bool, declarations_word: bool| -> Vec<Option<String>> {
        if proof_word {
            let (tokens, _) = lex(&format!("-- {text}"));
            tokens[1..].iter().map(|t| terminal(&t.tok)).collect()
        } else if declarations_word {
            let tokens = lexer::lex_declarations(text, &mut Vec::new(), &mut Vec::new());
            tokens.iter().map(|t| terminal(&t.tok)).collect()
        } else {
            let (tokens, _) = lex(text);
            tokens.iter().map(|t| terminal(&t.tok)).collect()
        }
    };
    for spelling in keywords.iter().chain(&operators).chain(&errors) {
        let proof_word = proof.contains(spelling);
        let declarations_word = declarations.contains(spelling);
        let got = in_place(spelling, proof_word, declarations_word);
        if got != vec![Some(spelling.clone()), Some(END.to_string())] {
            problems.push(format!("`{spelling}` lexes as {got:?}"));
        }
        if proof_word || declarations_word {
            let (tokens, _) = lex(spelling);
            if terminal(&tokens[0].tok).as_deref() != Some("name") {
                problems.push(format!(
                    "`{spelling}` outside its own kind of text isn't a name"
                ));
            }
        }
        // Keywords ignore case (R28).
        if keywords.contains(spelling) {
            let got = in_place(
                &spelling.to_ascii_uppercase(),
                proof_word,
                declarations_word,
            );
            if got[0].as_deref() != Some(spelling) {
                problems.push(format!(
                    "`{}` isn't the keyword `{spelling}`",
                    spelling.to_ascii_uppercase()
                ));
            }
        }
    }
    // The token classes, from examples.
    for (class, sample) in [
        ("name", "line_length__count_i"),
        ("whole_number", "4_294_967_295"),
        ("decimal_number", "0.000_25"),
        ("float_number", "10_000.000_25f"),
        ("whole_number", "5__metres_i"),
        ("whole_number", "0b1111_1111_1111__kilopascals_i"),
        ("decimal_number", "2.5__volts_q"),
        ("decimal_number", "5__volts_q"),
        ("float_number", "6.022e+23__count_f"),
        ("bit_pattern", "0xFFFF_FFFF"),
        ("text_literal", "\"a {x} \\n\""),
        ("text_literal", "\"total {total__cents_i:money}\""),
        ("proof_mark", "-- "),
    ] {
        let (tokens, diags) = lex(sample);
        if terminal(&tokens[0].tok).as_deref() != Some(class)
            || tokens.len() != 2
            || !diags.is_empty()
        {
            problems.push(format!("`{sample}` isn't one `{class}`"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

// ---------------------------------------------------------------- LL(1)

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Sym {
    T(String),
    N(String),
}

#[derive(Debug)]
struct Rule {
    lhs: String,
    rhs: Vec<Sym>,
}

/// The syntax as plain BNF: every `[ ]`, `{ }`, and inner `( | )` becomes
/// a helper non-terminal `Owner#k`, whose origin says what it was.
struct Bnf {
    rules: Vec<Rule>,
    by_lhs: BTreeMap<String, Vec<usize>>,
    origin: BTreeMap<String, (String, String)>,
    counters: BTreeMap<String, usize>,
}

impl Bnf {
    fn new(g: &Grammar) -> Bnf {
        let mut bnf = Bnf {
            rules: Vec::new(),
            by_lhs: BTreeMap::new(),
            origin: BTreeMap::new(),
            counters: BTreeMap::new(),
        };
        for p in g.syntactic() {
            bnf.origin
                .insert(p.name.clone(), (p.name.clone(), p.body.show()));
            let alts = match &p.body {
                Node::Alt(v) => v.clone(),
                other => vec![other.clone()],
            };
            for a in alts {
                let rhs = bnf.seq(&p.name, &a);
                bnf.add(&p.name, rhs);
            }
        }
        bnf
    }

    fn add(&mut self, lhs: &str, rhs: Vec<Sym>) {
        self.by_lhs
            .entry(lhs.to_string())
            .or_default()
            .push(self.rules.len());
        self.rules.push(Rule {
            lhs: lhs.to_string(),
            rhs,
        });
    }

    fn helper(&mut self, owner: &str, node: &Node) -> String {
        let k = self.counters.entry(owner.to_string()).or_insert(0);
        *k += 1;
        let name = format!("{owner}#{k}");
        self.origin
            .insert(name.clone(), (owner.to_string(), node.show()));
        name
    }

    fn seq(&mut self, owner: &str, node: &Node) -> Vec<Sym> {
        match node {
            Node::Empty => Vec::new(),
            Node::Name(n) if is_syntactic(n) => vec![Sym::N(n.clone())],
            Node::Name(n) | Node::Text(n) => vec![Sym::T(n.clone())],
            Node::Seq(v) => v.iter().flat_map(|x| self.seq(owner, x)).collect(),
            Node::Alt(v) => {
                let h = self.helper(owner, node);
                for a in v {
                    let rhs = self.seq(owner, a);
                    self.add(&h, rhs);
                }
                vec![Sym::N(h)]
            }
            Node::Opt(x) => {
                let h = self.helper(owner, node);
                let rhs = self.seq(owner, x);
                self.add(&h, rhs);
                self.add(&h, Vec::new());
                vec![Sym::N(h)]
            }
            Node::Rep(x) => {
                let h = self.helper(owner, node);
                let mut rhs = self.seq(owner, x);
                rhs.push(Sym::N(h.clone()));
                self.add(&h, rhs);
                self.add(&h, Vec::new());
                vec![Sym::N(h)]
            }
            other => panic!("`{owner}` uses `{}` in the syntax", other.show()),
        }
    }
}

struct Analysis {
    nullable: BTreeSet<String>,
    first: BTreeMap<String, BTreeSet<String>>,
    follow: BTreeMap<String, BTreeSet<String>>,
}

impl Analysis {
    fn new(bnf: &Bnf, starts: &[&str]) -> Analysis {
        let mut a = Analysis {
            nullable: BTreeSet::new(),
            first: bnf
                .by_lhs
                .keys()
                .map(|k| (k.clone(), BTreeSet::new()))
                .collect(),
            follow: bnf
                .by_lhs
                .keys()
                .map(|k| (k.clone(), BTreeSet::new()))
                .collect(),
        };
        loop {
            let mut changed = false;
            for r in &bnf.rules {
                let (first, nullable) = a.first_of(&r.rhs);
                if nullable && a.nullable.insert(r.lhs.clone()) {
                    changed = true;
                }
                let set = a.first.get_mut(&r.lhs).unwrap();
                let before = set.len();
                set.extend(first);
                changed |= set.len() != before;
            }
            if !changed {
                break;
            }
        }
        for s in starts {
            a.follow.get_mut(*s).unwrap().insert(END.to_string());
        }
        loop {
            let mut changed = false;
            for r in &bnf.rules {
                for (k, sym) in r.rhs.iter().enumerate() {
                    let Sym::N(n) = sym else { continue };
                    let (mut add, nullable) = a.first_of(&r.rhs[k + 1..]);
                    if nullable {
                        add.extend(a.follow[&r.lhs].iter().cloned());
                    }
                    let set = a.follow.get_mut(n).unwrap();
                    let before = set.len();
                    set.extend(add);
                    changed |= set.len() != before;
                }
            }
            if !changed {
                break;
            }
        }
        a
    }

    /// FIRST of a sequence, and whether it can be empty.
    fn first_of(&self, seq: &[Sym]) -> (BTreeSet<String>, bool) {
        let mut out = BTreeSet::new();
        for sym in seq {
            match sym {
                Sym::T(t) => {
                    out.insert(t.clone());
                    return (out, false);
                }
                Sym::N(n) => {
                    out.extend(self.first[n].iter().cloned());
                    if !self.nullable.contains(n) {
                        return (out, false);
                    }
                }
            }
        }
        (out, true)
    }

    /// The tokens that choose `rule`: its FIRST, and its lhs's FOLLOW if
    /// it can be empty.
    fn predict(&self, rule: &Rule) -> BTreeSet<String> {
        let (mut set, nullable) = self.first_of(&rule.rhs);
        if nullable {
            set.extend(self.follow[&rule.lhs].iter().cloned());
        }
        set
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Conflict {
    production: String,
    choice: String,
    token: String,
}

fn conflicts(bnf: &Bnf, a: &Analysis) -> Vec<Conflict> {
    let mut out = BTreeSet::new();
    for (lhs, rules) in &bnf.by_lhs {
        for (i, &r1) in rules.iter().enumerate() {
            for &r2 in &rules[i + 1..] {
                let p1 = a.predict(&bnf.rules[r1]);
                let p2 = a.predict(&bnf.rules[r2]);
                for t in p1.intersection(&p2) {
                    let (production, choice) = bnf.origin[lhs].clone();
                    out.insert(Conflict {
                        production,
                        choice,
                        token: t.clone(),
                    });
                }
            }
        }
    }
    out.into_iter().collect()
}

struct Table {
    bnf: Bnf,
    entries: BTreeMap<(String, String), usize>,
}

impl Table {
    /// The LL(1) table. At a conflict the rule whose own FIRST holds the
    /// token wins over one chosen only by FOLLOW (the longer match, as the
    /// recursive-descent parser does), and otherwise the earlier rule.
    fn new(g: &Grammar) -> Table {
        let bnf = Bnf::new(g);
        let a = Analysis::new(&bnf, &SYNTAX_STARTS);
        let mut entries: BTreeMap<(String, String), usize> = BTreeMap::new();
        for (k, rule) in bnf.rules.iter().enumerate() {
            let (first, _) = a.first_of(&rule.rhs);
            for t in a.predict(rule) {
                let key = (rule.lhs.clone(), t.clone());
                match entries.get(&key) {
                    None => {
                        entries.insert(key, k);
                    }
                    Some(&old) => {
                        let (old_first, _) = a.first_of(&bnf.rules[old].rhs);
                        if !old_first.contains(&t) && first.contains(&t) {
                            entries.insert(key, k);
                        }
                    }
                }
            }
        }
        Table { bnf, entries }
    }

    /// Parse `tokens` (terminal, line, column) from `start` with an
    /// explicit stack, recording which rules were used.
    fn parse(
        &self,
        start: &str,
        tokens: &[(String, u32, u32)],
        used: &mut BTreeSet<usize>,
    ) -> Result<(), String> {
        let mut stack = vec![Sym::T(END.to_string()), Sym::N(start.to_string())];
        let mut pos = 0;
        while let Some(top) = stack.pop() {
            let (look, line, col) = &tokens[pos.min(tokens.len() - 1)];
            match top {
                Sym::T(t) => {
                    if &t != look {
                        return Err(format!("{line}:{col}: expected `{t}`, found `{look}`"));
                    }
                    pos += 1;
                }
                Sym::N(n) => match self.entries.get(&(n.clone(), look.clone())) {
                    Some(&r) => {
                        used.insert(r);
                        stack.extend(self.bnf.rules[r].rhs.iter().rev().cloned());
                    }
                    None => {
                        let expected: Vec<&str> = self
                            .entries
                            .keys()
                            .filter(|(lhs, _)| *lhs == n)
                            .map(|(_, t)| t.as_str())
                            .collect();
                        let (owner, _) = &self.bnf.origin[&n];
                        return Err(format!(
                            "{line}:{col}: in `{owner}`, expected one of {expected:?}, found `{look}`"
                        ));
                    }
                },
            }
        }
        Ok(())
    }
}

#[test]
fn grammar_is_ll1() {
    let g = Grammar::load();
    let bnf = Bnf::new(&g);
    let a = Analysis::new(&bnf, &SYNTAX_STARTS);
    let found = conflicts(&bnf, &a);
    for c in &found {
        println!(
            "LL(1) conflict in `{}`: `{}` on `{}`",
            c.production, c.choice, c.token
        );
    }
    let known: Vec<Conflict> = KNOWN_CONFLICTS
        .iter()
        .map(|(p, c, t)| Conflict {
            production: p.to_string(),
            choice: c.to_string(),
            token: t.to_string(),
        })
        .collect();
    assert_eq!(
        found, known,
        "the grammar's LL(1) conflicts changed: list each new one in grammar.md 6.1 and the register, or remove it"
    );
    println!(
        "{} BNF rules, {} non-terminals, {} conflicts",
        bnf.rules.len(),
        bnf.by_lhs.len(),
        found.len()
    );
}

// ------------------------------------------------ parsing real programs

fn terminals_of(source: &str) -> Result<Vec<(String, u32, u32)>, String> {
    terminals_in(source, false)
}

/// `terminals_of` for a file that declares types (`declarations`: a
/// recipe or a spec), where `ordered` is a keyword (K11).
fn terminals_in(source: &str, declarations: bool) -> Result<Vec<(String, u32, u32)>, String> {
    let (tokens, diags) = if declarations {
        let mut diags = Vec::new();
        let tokens = lexer::lex_declarations(source, &mut diags, &mut Vec::new());
        (tokens, diags)
    } else {
        lex(source)
    };
    // A bakery's program path may name a folder by plain digits, `2015::day01`
    // (LN-666): the bakery drops what the lexer says of such a number (a
    // four-digit one is ungrouped, LN-1402), and so does this.
    let path_digits = |d: &diag::Diagnostic| {
        tokens.iter().enumerate().any(|(k, t)| {
            let sep_at = |j: usize, col: u32| {
                tokens.get(j).is_some_and(|c| {
                    c.tok == Tok::PathSep && c.span.line == t.span.line && c.span.col == col
                })
            };
            t.span == d.span
                && matches!(&t.tok, Tok::Int(_))
                && (sep_at(k + 1, t.span.end_col)
                    || (k >= 1 && sep_at(k - 1, t.span.col.saturating_sub(2))))
        })
    };
    let diags: Vec<_> = diags.into_iter().filter(|d| !path_digits(d)).collect();
    if let Some(d) = diags.first() {
        return Err(format!(
            "{}:{}: the lexer reports {}: {}",
            d.span.line, d.span.col, d.code, d.message
        ));
    }
    tokens
        .iter()
        .map(|t| match terminal(&t.tok) {
            Some(s) => Ok((s, t.span.line, t.span.col)),
            None => Err(format!(
                "{}:{}: an invalid character",
                t.span.line, t.span.col
            )),
        })
        .collect()
}

/// The start symbol for a file, by its name.
fn start_for(path: &Path) -> Option<&'static str> {
    if path.file_name().is_some_and(|n| n == "lane.bakery") {
        return Some("Bakery");
    }
    match path.extension()?.to_str()? {
        "lane" => Some("Program"),
        "recipe" => Some("Recipe"),
        "liner" => Some("Spec"),
        _ => None,
    }
}

fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            source_files(&p, out);
        } else if start_for(&p).is_some() {
            out.push(p);
        }
    }
}

#[test]
fn real_programs_parse_with_the_grammar() {
    let g = Grammar::load();
    let table = Table::new(&g);
    let root = repo_root();
    let mut files = Vec::new();
    let projects = test_projects::all_present(&test_projects::PROJECTS);
    if root.join("projects").is_dir() {
        source_files(&root.join("projects"), &mut files);
    }
    source_files(&root.join("language/examples"), &mut files);
    // Deliberately broken, to show the diagnostics.
    files.retain(|p| !p.ends_with("examples/mistakes.lane"));
    let mut used = BTreeSet::new();
    let mut failures = Vec::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for path in &files {
        let start = start_for(path).unwrap();
        *counts.entry(start).or_default() += 1;
        let source = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        let shown = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .display()
            .to_string();
        let declarations = matches!(start, "Recipe" | "Spec");
        let result = terminals_in(&source, declarations)
            .and_then(|toks| table.parse(start, &toks, &mut used));
        if let Err(e) = result {
            failures.push(format!("{shown}:{e}"));
        }
    }
    if projects {
        assert!(files.len() > 90, "found only {} files", files.len());
        for name in ["advent-of-code", "coreutils"] {
            let dir = test_projects::project_dir(name).unwrap();
            assert!(
                files.iter().any(|p| p.starts_with(&dir)),
                "no files under projects/{name}"
            );
        }
    }
    assert!(!files.is_empty(), "found no files");
    assert!(
        failures.is_empty(),
        "{} of {} files don't parse with the grammar:\n{}",
        failures.len(),
        files.len(),
        failures.join("\n")
    );
    // Which productions the real code never uses (for information).
    let used_names: BTreeSet<&str> = used
        .iter()
        .map(|&r| table.bnf.origin[&table.bnf.rules[r].lhs].0.as_str())
        .collect();
    let unused: Vec<&str> = g
        .syntactic()
        .iter()
        .map(|p| p.name.as_str())
        .filter(|n| !used_names.contains(n))
        .collect();
    println!(
        "parsed {} files ({counts:?}); productions no file uses: {unused:?}",
        files.len()
    );
}

/// Sentences the grammar accepts and rejects, for forms the real code
/// doesn't show and for rules the grammar states that the parser leaves
/// to the checker.
#[test]
fn grammar_accepts_and_rejects_samples() {
    let g = Grammar::load();
    let table = Table::new(&g);
    let parses = |start: &str, source: &str| -> Result<(), String> {
        let toks = terminals_of(source)?;
        table.parse(start, &toks, &mut BTreeSet::new())
    };
    let accepted: &[(&str, &str)] = &[
        ("Program", "use lib maths::trig { sine__turns_q };"),
        ("Program", "constant RIGHT_OF__HEADING[heading] := {\n    NORTH__HEADING := EAST__HEADING,\n    EAST__HEADING := SOUTH__HEADING,\n};"),
        ("Program", "variable grid__flag[x: 10__count_i][y: 10__count_i] := { all := false };"),
        ("Program", "procedure p(void) { null := f__count_i(g__count_i[y is row][x is column]); return; } end p;"),
        ("Program", "variable seen__count_i_set[8__count_i] order (descending) := {};"),
        ("Program", "procedure p(a__count_i range 0 .. 9__count_i, b__flag[x:][y:]) {\n    variable n__count_i range ?;\n    null := f__count_i(a__count_i);\n    n__count_i := g__flag[x: first + 1__count_i .. last][y: first].used();\n    start context_a if (point { x__count_i := 0, }) == p__point {\n        leave context_a;\n    } end context_a;\n    return;\n} end p;"),
        ("Recipe", "unit celsius is reading of kelvin offset 27_315/100;\nunit feet equals 381/1_250 * metres;\noutcome r { A__R gives (a__byte[4__count_i], n__count_i range 0 .. 4__count_i), B__R, }"),
        ("Spec", "function f__count_i(void) range 0 .. 1__count_i;\nprocedure p(x__flag)\n-- requires x__flag;"),
        ("Recipe", "encoding g bus {\n    A__G := 0b0,\n    B__G := 0x1,\n}\nencoding g exit_code {\n    A__G := 0,\n    B__G := 1,\n}"),
        ("Spec", "unit nautical_miles;\nrecord fix { north__nautical_miles_i range 0 .. 9__nautical_miles_i; }\nfunction north__nautical_miles_i(at__fix) range 0 .. 9__nautical_miles_i;"),
        ("Program", "function f__count_i(a__count_i range 0 .. 9__count_i, b__flag) range 0 .. 9__count_i\n-- requires a__count_i < 9__count_i;\n-- ensures f__count_i >= a__count_i;\n-- derives f__count_i from (a__count_i,\n--     b__flag);\n{\n    variable n__count_i range 0 .. 9__count_i := a__count_i;\n    -- invariant n__count_i >= 0;\n    start loop_n if n__count_i < 9__count_i {\n        -- decreases 9__count_i - n__count_i;\n        -- invariant n__count_i < 9__count_i;\n        n__count_i := n__count_i + 1__count_i;\n        restart loop_n;\n    } end loop_n;\n    return n__count_i;\n} end f__count_i;"),
        ("Program", "function g__count_i(d__count_i range 0 .. 9__count_i) range 0 .. 9__count_i\n-- recursion <= 9__count_i;\n-- decreases d__count_i;\n-- derives g__count_i from (void);\n{\n    return 0;\n} end g__count_i;"),
        ("Program", "constant A__COUNT_I := B__COUNT_I + C__COUNT_I - D__COUNT_I;"),
        ("Program", "constant A__COUNT_I := B__COUNT_I - C__COUNT_I - D__COUNT_I + E__COUNT_I;"),
        ("Program", "constant A__FLAG := ((not B__FLAG) and C__FLAG) or (not (D__FLAG or E__FLAG));"),
        ("Program", "constant A__FLAG := (not B__FLAG) xor C__FLAG xor not D__FLAG;"),
        ("Program", "procedure p(void) { start context_a if (not b__flag) and c__flag { leave context_a; } end context_a; } end p;"),
        ("Bakery", ""),
        ("Bakery", "project p {
    version: \"1.0.0\",
}
program tools::report {
    main: report__report_status,
}
program true {
    main: true__true_status,
}
format distance {
    unit: feet,
    places: 1,
    grouped: true,
}
limits {
    operators: 20_000,
}"),
    ];
    let rejected: &[(&str, &str, &str)] = &[
        ("Program", "procedure p(void) { x__count_i++; } end p;", "no `++` (LN-316)"),
        ("Program", "procedure p(void) { x__count_i := 1__count_i; variable y__count_i := 0; } end p;", "declarations first (R97)"),
        ("Program", "procedure p(void) { start context_a if a__flag { leave context_a; } else if b__flag { leave context_a; } end context_a; } end p;", "an `else if` chain ends in `else` (R49)"),
        ("Program", "constant A__COUNT_I := B__COUNT_I + C__COUNT_I * D__COUNT_I;", "no precedence (R14)"),
        ("Program", "constant A__COUNT_I := B__COUNT_I - C__COUNT_I * D__COUNT_I;", "no precedence (R14)"),
        ("Program", "constant A__COUNT_I := B__COUNT_I / C__COUNT_I / D__COUNT_I;", "`/` doesn't chain (R14)"),
        ("Program", "constant A__FLAG := not B__FLAG and C__FLAG;", "no binding order for `not` (LN-007)"),
        ("Program", "constant A__FLAG := B__FLAG or not C__FLAG;", "no binding order for `not` (LN-007)"),
        ("Program", "procedure p(void) { start context_a if not b__flag and c__flag { leave context_a; } end context_a; } end p;", "no binding order for `not` in a header (LN-007)"),
        ("Program", "constant A__COUNT_I;", "a constant has its value"),
        ("Program", "variable a__count_i range 0 .. 9__count_i;", "a module-level variable has its value (R112)"),
        ("Program", "constant A__COUNT_I := g__count_i[first, first];", "one index per bracket"),
        ("Program", "procedure p(void) { x__text.trim(); } end p;", "no statement `x.f();` (R85)"),
        ("Program", "procedure p(void) { start context_a if point { x__count_i := 0, } { leave context_a; } end context_a; } end p;", "no record literal in a start line"),
        ("Program", "record r { a__flag; }", "records go in recipes"),
        ("Recipe", "choice c {\n    A__C,\n    B__C\n}", "a trailing comma on every member"),
        ("Program", "use local a::b { c__flag, };", "no trailing comma in a use list"),
        ("Program", "procedure p(a__flag,) { return; } end p;", "no trailing comma in parameters (LN-394)"),
        ("Program", "procedure p(void) { f(a__flag,); } end p;", "no trailing comma in arguments (LN-394)"),
        ("Recipe", "unit feet equals 381/1_250 metres;", "a `*` between the factor and the units (LN-390)"),
        ("Recipe", "unit feet equals 2 - metres;", "a factor is an operand or a fraction (LN-390)"),
        ("Bakery", "format money {
    places := 2,
}", "`key: value`, not `:=` (LN-520)"),
        ("Bakery", "limits {
    nesting: 1 + 2,
}", "no expressions in the bakery (R34)"),
        ("Bakery", "format money {
    places: 2
}", "a comma after every pair"),
        ("Bakery", "program tools.report {
    main: s,
}", "a program's path is joined by `::` (LN-527)"),
        ("Program", "procedure p(x__flag)\nrequires x__flag;\n{ return; } end p;", "a contract is a proof line (LN-206)"),
        ("Program", "procedure p(void) { return; }", "a routine ends `end name;` (LN-1653)"),
        ("Program", "procedure p(void) { return; } end p", "a routine's end takes a `;` (LN-1653)"),
        ("Program", "constant A__COUNT_I := g__count_i[x: first, y: first];", "one bracket per named dimension (LN-1656)"),
        ("Program", "variable g__count_i[x: 2__count_i, y: 2__count_i] range 0 .. 9__count_i := { all := 0 };", "a declaration names one dimension per bracket (LN-1656)"),
        ("Program", "procedure p(g__count_i[x:, y:] range 0 .. 9__count_i) { return; } end p;", "a parameter names one dimension per bracket (LN-1656)"),
        ("Program", "procedure p(void) {\n    leave context_a;\n    -- invariant true;\n} end p;", "a proof line in a block is first in it, or after a declaration"),
        ("Program", "procedure p(void)\n-- invariant true;\n{ return; } end p;", "`-- invariant` is not a routine's proof line"),
        ("Program", "procedure p(void)\n-- derives x from ();\n{ return; } end p;", "no inputs is `(void)`"),
    ];
    let mut problems = Vec::new();
    for (start, source) in accepted {
        if let Err(e) = parses(start, source) {
            problems.push(format!("rejected {start} `{source}`: {e}"));
        }
    }
    for (start, source, why) in rejected {
        if parses(start, source).is_ok() {
            problems.push(format!("accepted {start} `{source}`, against: {why}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
