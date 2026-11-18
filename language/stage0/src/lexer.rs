//! Lexer: ASCII source text to tokens. Newlines are insignificant except
//! that they end `//` comments (R40). Token spans keep line information so
//! layout rules can be checked later.

use crate::diag::Diagnostic;
use crate::span::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kw {
    Constant,
    Variable,
    Function,
    Procedure,
    Void,
    In,
    Out,
    Return,
    Start,
    End,
    Leave,
    Restart,
    If,
    Else,
    And,
    Or,
    Not,
    Requires,
    Ensures,
    All,
    For,
    Xor,
    Rem,
    Mod,
    True,
    False,
    // Reserved for constructs not yet implemented in stage 0.
    Compare,
    Use,
}

impl Kw {
    fn from_word(lower: &str) -> Option<Kw> {
        Some(match lower {
            "constant" => Kw::Constant,
            "variable" => Kw::Variable,
            "function" => Kw::Function,
            "procedure" => Kw::Procedure,
            "void" => Kw::Void,
            "in" => Kw::In,
            "out" => Kw::Out,
            "return" => Kw::Return,
            "start" => Kw::Start,
            "end" => Kw::End,
            "leave" => Kw::Leave,
            "restart" => Kw::Restart,
            "if" => Kw::If,
            "else" => Kw::Else,
            "and" => Kw::And,
            "or" => Kw::Or,
            "not" => Kw::Not,
            "requires" => Kw::Requires,
            "ensures" => Kw::Ensures,
            "all" => Kw::All,
            "xor" => Kw::Xor,
            "for" => Kw::For,
            "rem" => Kw::Rem,
            "mod" => Kw::Mod,
            "true" => Kw::True,
            "false" => Kw::False,
            "compare" => Kw::Compare,
            "use" => Kw::Use,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    Ident(String),
    Keyword(Kw),
    Int(String),
    Decimal(String),
    Str(String),
    Assign, // :=
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    PlusPlus,
    MinusMinus,
    PlusAssign,
    MinusAssign,
    Dot,
    Star,
    Slash,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    Percent,
    ShiftLeft,
    ShiftRight,
    RotateLeft,
    RotateRight,
    WrapAdd,
    WrapSub,
    WrapMul,
    Bits(u64),
    Eof,
}

impl Tok {
    pub fn describe(&self) -> String {
        match self {
            Tok::Ident(s) => format!("name `{s}`"),
            Tok::Keyword(k) => format!("keyword `{}`", format!("{k:?}").to_lowercase()),
            Tok::Int(s) | Tok::Decimal(s) => format!("number `{s}`"),
            Tok::Str(_) => "string".to_string(),
            Tok::Assign => "`:=`".into(),
            Tok::EqEq => "`==`".into(),
            Tok::NotEq => "`!=`".into(),
            Tok::Lt => "`<`".into(),
            Tok::Le => "`<=`".into(),
            Tok::Gt => "`>`".into(),
            Tok::Ge => "`>=`".into(),
            Tok::Plus => "`+`".into(),
            Tok::Minus => "`-`".into(),
            Tok::PlusPlus => "`++`".into(),
            Tok::PlusAssign => "`+=`".into(),
            Tok::MinusAssign => "`-=`".into(),
            Tok::Dot => "`.`".into(),
            Tok::MinusMinus => "`--`".into(),
            Tok::Star => "`*`".into(),
            Tok::Slash => "`/`".into(),
            Tok::LParen => "`(`".into(),
            Tok::RParen => "`)`".into(),
            Tok::LBrace => "`{`".into(),
            Tok::RBrace => "`}`".into(),
            Tok::LBracket => "`[`".into(),
            Tok::RBracket => "`]`".into(),
            Tok::Comma => "`,`".into(),
            Tok::Semi => "`;`".into(),
            Tok::Percent => "`%`".into(),
            Tok::ShiftLeft => "`<<`".into(),
            Tok::ShiftRight => "`>>`".into(),
            Tok::RotateLeft => "`<<%`".into(),
            Tok::RotateRight => "`>>%`".into(),
            Tok::WrapAdd => "`+%`".into(),
            Tok::WrapSub => "`-%`".into(),
            Tok::WrapMul => "`*%`".into(),
            Tok::Bits(v) => format!("bit pattern `0x{v:x}`"),
            Tok::Eof => "end of file".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
    line: u32,
    col: u32,
}

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
    fn peek2(&self) -> Option<u8> {
        self.bytes.get(self.pos + 1).copied()
    }
    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }
}

/// Tokenize `source`. Line numbers of `//` comments are appended to
/// `comment_lines` (used to require explanations in empty `else` arms).
pub fn lex(source: &str, diags: &mut Vec<Diagnostic>, comment_lines: &mut Vec<u32>) -> Vec<Token> {
    let mut c = Cursor {
        bytes: source.as_bytes(),
        pos: 0,
        line: 1,
        col: 1,
    };
    let mut out = Vec::new();

    // Report non-ASCII characters once per occurrence, with char-accurate columns.
    for (lineno, text) in source.lines().enumerate() {
        let mut col = 1u32;
        for ch in text.chars() {
            let bad = !ch.is_ascii() || (ch.is_ascii_control() && ch != '\t' && ch != '\r');
            if bad {
                let span = Span {
                    line: lineno as u32 + 1,
                    col,
                    end_line: lineno as u32 + 1,
                    end_col: col + 1,
                };
                diags.push(
                    Diagnostic::error("L0101", span, format!("invalid character {ch:?}"))
                        .with_help("Lane source is 7-bit ASCII"),
                );
            }
            col += 1;
        }
    }

    loop {
        // Skip whitespace and comments.
        loop {
            match c.peek() {
                Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n') => {
                    c.bump();
                }
                Some(b'/') if c.peek2() == Some(b'/') => {
                    comment_lines.push(c.line);
                    while let Some(b) = c.peek() {
                        if b == b'\n' {
                            break;
                        }
                        c.bump();
                    }
                }
                _ => break,
            }
        }

        let (line, col) = (c.line, c.col);
        let Some(b) = c.peek() else {
            out.push(Token {
                tok: Tok::Eof,
                span: Span {
                    line,
                    col,
                    end_line: line,
                    end_col: col,
                },
            });
            return out;
        };

        let make = |c: &Cursor, tok: Tok| Token {
            tok,
            span: Span {
                line,
                col,
                end_line: c.line,
                end_col: c.col,
            },
        };

        if b.is_ascii_alphabetic() {
            let start = c.pos;
            while let Some(b) = c.peek() {
                if b.is_ascii_alphanumeric() || b == b'_' {
                    c.bump();
                } else {
                    break;
                }
            }
            let text = &source[start..c.pos];
            let lower = text.to_ascii_lowercase();
            let tok = match Kw::from_word(&lower) {
                Some(k) => Tok::Keyword(k),
                None => Tok::Ident(text.to_string()),
            };
            out.push(make(&c, tok));
            continue;
        }

        if b == b'0' && matches!(c.peek2(), Some(b'x') | Some(b'b')) {
            let hex = c.peek2() == Some(b'x');
            c.bump();
            c.bump();
            let start = c.pos;
            while c
                .peek()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                c.bump();
            }
            let digits = &source[start..c.pos];
            let radix = if hex { 16 } else { 2 };
            let tok = match u64::from_str_radix(digits, radix) {
                Ok(v) if !digits.is_empty() => Tok::Bits(v),
                _ => {
                    let t = make(&c, Tok::Bits(0));
                    diags.push(
                        Diagnostic::error(
                            "L0106",
                            t.span,
                            format!(
                                "invalid {} literal (at most 64 bits)",
                                if hex { "hex" } else { "binary" }
                            ),
                        )
                        .with_help("write hex as `0x1f` and binary as `0b1011`"),
                    );
                    Tok::Bits(0)
                }
            };
            out.push(make(&c, tok));
            continue;
        }

        if b.is_ascii_digit() {
            let start = c.pos;
            while c.peek().is_some_and(|b| b.is_ascii_digit()) {
                c.bump();
            }
            let mut is_decimal = false;
            if c.peek() == Some(b'.') {
                is_decimal = true;
                c.bump();
                if !c.peek().is_some_and(|b| b.is_ascii_digit()) {
                    let t = make(&c, Tok::Int("0".into()));
                    diags.push(Diagnostic::error(
                        "L0106",
                        t.span,
                        "a decimal point must be followed by digits",
                    ));
                }
                while c.peek().is_some_and(|b| b.is_ascii_digit()) {
                    c.bump();
                }
            }
            // Letters or underscores glued to a number are an error (no suffixes).
            if c.peek()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
            {
                while c
                    .peek()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    c.bump();
                }
                let t = make(&c, Tok::Int("0".into()));
                diags.push(Diagnostic::error(
                    "L0106",
                    t.span,
                    "numbers cannot have suffixes; names must start with a letter",
                ));
            }
            let text = source[start..c.pos].to_string();
            let tok = if is_decimal {
                Tok::Decimal(text)
            } else {
                Tok::Int(text)
            };
            out.push(make(&c, tok));
            continue;
        }

        if b == b'"' {
            c.bump();
            let mut value = String::new();
            let mut closed = false;
            while let Some(b) = c.peek() {
                if b == b'\n' {
                    break;
                }
                c.bump();
                if b == b'"' {
                    closed = true;
                    break;
                }
                if b == b'\\' {
                    let esc_line = c.line;
                    let esc_col = c.col - 1;
                    match c.bump() {
                        Some(b'\\') => value.push('\\'),
                        Some(b'"') => value.push('"'),
                        Some(b'n') => value.push('\n'),
                        Some(b't') => value.push('\t'),
                        other => {
                            let span = Span {
                                line: esc_line,
                                col: esc_col,
                                end_line: esc_line,
                                end_col: esc_col + 2,
                            };
                            let shown = other.map(|o| (o as char).to_string()).unwrap_or_default();
                            diags.push(Diagnostic::error(
                                "L0103",
                                span,
                                format!("invalid escape sequence `\\{shown}`"),
                            ));
                        }
                    }
                    continue;
                }
                value.push(b as char);
            }
            let t = make(&c, Tok::Str(value));
            if !closed {
                diags.push(Diagnostic::error("L0102", t.span, "unterminated string"));
            }
            out.push(t);
            continue;
        }

        c.bump();
        let tok = match b {
            b':' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::Assign
                } else {
                    let t = make(&c, Tok::Assign);
                    diags.push(
                        Diagnostic::error("L0109", t.span, "expected `:=`")
                            .with_help("assignment is written `:=`"),
                    );
                    Tok::Assign
                }
            }
            b'=' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::EqEq
                } else {
                    let t = make(&c, Tok::EqEq);
                    diags.push(
                        Diagnostic::error("L0104", t.span, "a lone `=` is not an operator")
                            .with_help("use `:=` to assign or `==` to compare"),
                    );
                    Tok::Assign
                }
            }
            b'!' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::NotEq
                } else {
                    let t = make(&c, Tok::NotEq);
                    diags.push(
                        Diagnostic::error("L0105", t.span, "a lone `!` is not an operator")
                            .with_help("logical negation is written `not`"),
                    );
                    Tok::Keyword(Kw::Not)
                }
            }
            b'<' if c.peek() == Some(b'<') => {
                c.bump();
                if c.peek() == Some(b'%') {
                    c.bump();
                    Tok::RotateLeft
                } else {
                    Tok::ShiftLeft
                }
            }
            b'>' if c.peek() == Some(b'>') => {
                c.bump();
                if c.peek() == Some(b'%') {
                    c.bump();
                    Tok::RotateRight
                } else {
                    Tok::ShiftRight
                }
            }
            b'<' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::Le
                } else {
                    Tok::Lt
                }
            }
            b'>' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::Ge
                } else {
                    Tok::Gt
                }
            }
            b'%' => {
                let t = make(&c, Tok::Percent);
                diags.push(
                    Diagnostic::error("L0116", t.span, "Lane has no `%` operator")
                        .with_help("write `a mod b` (sign of b) or `a rem b` (sign of a)"),
                );
                Tok::Percent
            }
            b'/' => {
                if c.peek() == Some(b'*') {
                    c.bump();
                    let t = make(&c, Tok::Slash);
                    diags.push(
                        Diagnostic::error("L0108", t.span, "block comments are not supported")
                            .with_help("start every comment line with `//`"),
                    );
                    // Skip to end of line to limit the damage.
                    while c.peek().is_some_and(|b| b != b'\n') {
                        c.bump();
                    }
                    continue;
                }
                if c.peek() == Some(b'=') {
                    c.bump();
                    let t = make(&c, Tok::NotEq);
                    diags.push(
                        Diagnostic::error("L0110", t.span, "Lane has no `/=` operator").with_help(
                            "write `x := x / value;` (not-equal is `!=`, not Ada's `/=`)",
                        ),
                    );
                    Tok::Assign
                } else {
                    Tok::Slash
                }
            }
            b'+' if c.peek() == Some(b'=') => {
                c.bump();
                Tok::PlusAssign
            }
            b'-' if c.peek() == Some(b'=') => {
                c.bump();
                Tok::MinusAssign
            }
            b'*' if c.peek() == Some(b'=') => {
                c.bump();
                let t = make(&c, Tok::Assign);
                let op = b as char;
                diags.push(
                    Diagnostic::error("L0110", t.span, format!("Lane has no `{op}=` operator"))
                        .with_help(format!("write `x := x {op} value;`")),
                );
                Tok::Assign
            }
            b'+' if c.peek() == Some(b'%') => {
                c.bump();
                Tok::WrapAdd
            }
            b'-' if c.peek() == Some(b'%') => {
                c.bump();
                Tok::WrapSub
            }
            b'*' if c.peek() == Some(b'%') => {
                c.bump();
                Tok::WrapMul
            }
            b'+' if c.peek() == Some(b'+') => {
                c.bump();
                Tok::PlusPlus
            }
            b'-' if c.peek() == Some(b'-') => {
                c.bump();
                Tok::MinusMinus
            }
            b'+' => Tok::Plus,
            b'-' => Tok::Minus,
            b'*' => Tok::Star,
            b'(' => Tok::LParen,
            b')' => Tok::RParen,
            b'{' => Tok::LBrace,
            b'}' => Tok::RBrace,
            b'[' => Tok::LBracket,
            b']' => Tok::RBracket,
            b',' => Tok::Comma,
            b'.' => Tok::Dot,
            b';' => Tok::Semi,
            _ => {
                // Non-ASCII bytes were reported above; skip continuation bytes quietly.
                if b.is_ascii() && !b.is_ascii_control() {
                    let t = make(&c, Tok::Semi);
                    diags.push(Diagnostic::error(
                        "L0101",
                        t.span,
                        format!("unexpected character `{}`", b as char),
                    ));
                }
                continue;
            }
        };
        out.push(make(&c, tok));
    }
}
