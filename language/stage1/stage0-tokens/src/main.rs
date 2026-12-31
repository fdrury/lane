//! `stage0-tokens FILE.lane`: print stage 0's token stream for one file,
//! one token per line, in the listing the stage 1 lexer
//! (`language/stage1/tokens.lane`) prints, so the two can be diffed.
//!
//! Stage 0 is a binary crate with no library, and it has no `lane tokens`
//! command (LN-1120), so this crate compiles stage 0's own `lexer.rs` and
//! `span.rs` in place, by path, unchanged. `lexer.rs` needs only
//! `Diagnostic::error`, `with_help`, and `exit::USAGE` from `diag.rs`; the
//! small `diag` module below stands in for them, so none of the rest of
//! stage 0 is pulled in.
//!
//! The listing, one line per token:
//!
//! ```text
//! LINE:COL-END_LINE:END_COL KIND [TEXT]
//! ```
//!
//! KIND and TEXT: `keyword WORD` (lowercase), `name TEXT`, `int DIGITS`,
//! `decimal DIGITS`, `float DIGITS` (no `_`, no `f`), each followed by a
//! space and its unit and letter when it is a named number (`int 5
//! metres_i`, a binary or hex one's digits in decimal), `text "VALUE"`,
//! `holes PART...`, `bits 0xHEX` (lowercase, no leading zeros), `symbol
//! SPELLING` (the token's kind, so `=` alone is `:=`), `proof`, `error`,
//! `eof`. A VALUE shows printable ASCII as it is, `\\` and `\"`, and every
//! other character as `\xHH`. A hole part is `{SEG@L:C.SEG@L:C}`, with
//! `:FORMAT@L:C` before the `}` when it names a format; a text part is
//! `"VALUE"`; a hole's call, element, or field of one (LN-1240) is
//! `{=TEXT@L:C}`, with `:FORMAT@L:C` before the `}` when it names a
//! format. After `eof`, `comment LINE` for each `//` comment.

#![allow(dead_code)]

#[path = "../../../stage0/src/span.rs"]
mod span;

#[path = "../../../stage0/src/lexer.rs"]
mod lexer;

/// What `lexer.rs` uses of stage 0's `diag.rs`.
mod diag {
    use crate::span::Span;

    pub struct Diagnostic {
        pub code: &'static str,
        pub span: Span,
        pub message: String,
        pub help: Option<String>,
    }

    impl Diagnostic {
        pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Self {
            Diagnostic {
                code,
                span,
                message: message.into(),
                help: None,
            }
        }

        pub fn warning(code: &'static str, span: Span, message: impl Into<String>) -> Self {
            Diagnostic::error(code, span, message)
        }

        pub fn with_help(mut self, help: impl Into<String>) -> Self {
            self.help = Some(help.into());
            self
        }
    }

    pub mod exit {
        pub const USAGE: u8 = 64;
    }
}

use lexer::{Kw, LexPart, Tok};
use span::Span;
use std::fmt::Write as _;

fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            ' '..='~' => out.push(ch),
            // Every other character the lexer puts in a value is one
            // source byte (`b as char`), so it fits two hex digits.
            _ => write!(out, "\\x{:02x}", ch as u32).unwrap(),
        }
    }
    out.push('"');
    out
}

fn keyword(k: Kw) -> &'static str {
    lexer::KEYWORDS
        .iter()
        .find(|e| e.token == Some(k))
        .map(|e| e.word)
        .expect("every keyword is listed")
}

fn segments(path: &[(String, Span)]) -> String {
    path.iter()
        .map(|(name, s)| format!("{name}@{}:{}", s.line, s.col))
        .collect::<Vec<_>>()
        .join(".")
}

fn symbol(tok: &Tok) -> Option<&'static str> {
    Some(match tok {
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
        _ => return None,
    })
}

/// A named number's unit and letter after its digits (LN-1144): `int 5
/// metres_i`; nothing for a bare one.
fn named(n: &lexer::Num) -> String {
    match &n.unit {
        Some(u) => format!(" {u}"),
        None => String::new(),
    }
}

fn describe(tok: &Tok) -> String {
    if let Some(s) = symbol(tok) {
        return format!("symbol {s}");
    }
    match tok {
        Tok::Ident(s) => format!("name {s}"),
        Tok::Keyword(k) => format!("keyword {}", keyword(*k)),
        Tok::Int(s) => format!("int {s}{}", named(s)),
        Tok::Decimal(s) => format!("decimal {s}{}", named(s)),
        Tok::Float(s) => format!("float {s}{}", named(s)),
        Tok::Str(s) => format!("text {}", quoted(s)),
        Tok::Holes(parts) => {
            let mut out = String::from("holes");
            for part in parts {
                out.push(' ');
                match part {
                    LexPart::Text(s) => out.push_str(&quoted(s)),
                    LexPart::Hole(path) => write!(out, "{{{}}}", segments(path)).unwrap(),
                    LexPart::Formatted(path, (f, s)) => {
                        write!(out, "{{{}:{f}@{}:{}}}", segments(path), s.line, s.col).unwrap()
                    }
                    // LN-1240: `{=TEXT@L:C}`, with `:FORMAT@L:C` before
                    // the `}` when it names a format.
                    LexPart::Expr(text, at, format) => {
                        write!(out, "{{={text}@{}:{}", at.line, at.col).unwrap();
                        if let Some((f, s)) = format {
                            write!(out, ":{f}@{}:{}", s.line, s.col).unwrap();
                        }
                        out.push('}');
                    }
                }
            }
            out
        }
        Tok::Bits(v) => format!("bits 0x{v:x}"),
        Tok::ProofMark => "proof".to_string(),
        Tok::Error => "error".to_string(),
        Tok::Eof => "eof".to_string(),
        _ => unreachable!("symbols are described above"),
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path] = args.as_slice() else {
        eprintln!("usage: stage0-tokens FILE.lane");
        return std::process::ExitCode::from(diag::exit::USAGE);
    };
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("stage0-tokens: {path}: {e}");
            return std::process::ExitCode::from(66);
        }
    };
    let mut diags = Vec::new();
    let mut comment_lines = Vec::new();
    let tokens = lexer::lex(&source, &mut diags, &mut comment_lines);
    let mut out = String::new();
    for t in &tokens {
        let s = t.span;
        writeln!(
            out,
            "{}:{}-{}:{} {}",
            s.line,
            s.col,
            s.end_line,
            s.end_col,
            describe(&t.tok)
        )
        .unwrap();
    }
    for line in comment_lines {
        writeln!(out, "comment {line}").unwrap();
    }
    print!("{out}");
    std::process::ExitCode::SUCCESS
}
