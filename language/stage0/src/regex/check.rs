//! A pattern method's arguments, checked when compiling (LN-476): the
//! pattern is known (a literal, or a constant `resolve` put in its place),
//! valid in its syntax (L1220), free of back-references unless the search
//! backtracks (L1221), and small enough (L1222); a backtracking search's
//! budget is a constant in range (L1224).

use super::{compile, ErrorKind, Flavour, INSTRUCTIONS_MAX};
use crate::ast::{Expr, ExprKind};
use crate::builtins::Method;
use crate::diag::Diagnostic;
use crate::span::Span;

/// The most steps a backtracking search may be given: its stack holds one
/// entry per step, 16 bytes each natively, so 16 MiB of static memory.
pub const BUDGET_MAX: i128 = 1_048_576;

/// How many characters of source a pattern's byte takes in a text literal:
/// two for one written with an escape or a doubled brace.
fn width(b: u8) -> u32 {
    match b {
        b'\\' | b'"' | b'{' | b'}' | b'\n' | b'\t' | b'\r' | 7 | 8 | 27 | 12 | 11 => 2,
        _ => 1,
    }
}

/// Where byte `at` of `value` is, in the literal written at `lit`; the
/// whole literal when it can't be told (a literal over several lines).
pub fn caret(lit: Span, value: &[u8], at: usize) -> Span {
    let written: u32 = value.iter().map(|&b| width(b)).sum();
    if lit.line != lit.end_line || lit.end_col != lit.col + written + 2 {
        return lit;
    }
    let col = lit.col
        + 1
        + value[..at.min(value.len())]
            .iter()
            .map(|&b| width(b))
            .sum::<u32>();
    let w = value.get(at).map_or(1, |&b| width(b));
    Span {
        col,
        end_col: col + w,
        end_line: lit.line,
        ..lit
    }
}

/// The help every syntax error shares: how a pattern is written in a Lane
/// literal.
fn writing(flavour: Flavour) -> &'static str {
    match flavour {
        Flavour::Basic => {
            "POSIX basic syntax: `.` `[...]` `*` `^` `$` are special, `\\(...\\)` groups, \
             `\\{m,n\\}` repeats, and `\\` before a special character makes it plain. In a \
             Lane literal `\\` is written `\\\\` and a brace `{{`: `\"\\\\(ab\\\\)*\"`"
        }
        Flavour::Extended => {
            "POSIX extended syntax: `.` `[...]` `*` `+` `?` `{m,n}` `|` `(...)` `^` `$` are \
             special, and `\\` before one makes it plain. In a Lane literal `\\` is written \
             `\\\\` and a brace `{{`: `\"[0-9]{{3}}\"`"
        }
    }
}

/// L1227: a compiled search's pattern isn't a `compiled_pattern` (LN-1836).
pub fn not_compiled(m: Method, at: Span, found: &str) -> Diagnostic {
    Diagnostic::error(
        "L1227",
        at,
        format!(
            "`{}` searches with a `compiled_pattern`, and this is a {found}",
            m.name()
        ),
    )
    .with_help(
        "compile the pattern first: `compile_basic(p)` or `compile_extended(p)` gives a `pattern_result`, whose `COMPILED__PATTERN_RESULT` holds the `compiled__compiled_pattern` to search with; a pattern known when compiling is searched by `find_basic` or `find_extended` instead",
    )
}

/// The diagnostics for a call of pattern method `m`: `pattern` is its first
/// argument, and `budget` its second's place and folded value, if it has one.
pub fn check_call(
    m: Method,
    pattern: &Expr,
    budget: Option<(Span, Option<i128>)>,
) -> Vec<Diagnostic> {
    // A compiled pattern's search: only its budget is checked here.
    let (flavour, backtracking) = match (m.pattern(), m.compiled()) {
        (Some(p), _) => p,
        (None, Some(backtracking)) => (Flavour::Basic, backtracking),
        (None, None) => return Vec::new(),
    };
    let mut out = Vec::new();
    if backtracking {
        match budget {
            Some((_, Some(v))) if (1..=BUDGET_MAX).contains(&v) => {}
            Some((span, v)) => out.push(
                Diagnostic::error(
                    "L1224",
                    span,
                    match v {
                        Some(v) => format!(
                            "a backtracking search's budget is 1 to {BUDGET_MAX} steps, and this one is {v}"
                        ),
                        None => "a backtracking search's budget must be known when compiling".to_string(),
                    },
                )
                .with_help(
                    "the budget sizes the search's stack in static memory (R5): give a constant, `find_backtracking_basic(\"\\\\(a*\\\\)\\\\1\", 10_000__count_i)`",
                ),
            ),
            None => {}
        }
    }
    if m.compiled().is_some() {
        return out;
    }
    let ExprKind::Str(text) = &pattern.kind else {
        out.push(
            Diagnostic::error(
                "L1223",
                pattern.span,
                format!("`{}`'s pattern must be known when compiling", m.name()),
            )
            .with_help(
                "write the pattern as a text literal, or name a constant whose value is one (`constant WORD__TEXT := \"[a-z]*\";`), so it is checked when compiling and its automaton's size is known",
            ),
        );
        return out;
    };
    let bytes = text.as_bytes();
    let Err(e) = compile(bytes, flavour, backtracking, INSTRUCTIONS_MAX) else {
        return out;
    };
    let at = caret(pattern.span, bytes, e.at);
    out.push(match &e.kind {
        ErrorKind::Syntax(_, message) => Diagnostic::error(
            "L1220",
            at,
            format!("this pattern isn't valid POSIX {} syntax: {message}", flavour.name()),
        )
        .with_help(writing(flavour)),
        ErrorKind::BackReference => {
            let n = bytes.get(e.at + 1).map_or('1', |&b| b as char);
            let instead = match flavour {
                Flavour::Basic => "find_backtracking_basic",
                Flavour::Extended => "find_backtracking_extended",
            };
            Diagnostic::error(
                "L1221",
                at,
                format!(
                    "`\\{n}` is a back-reference, which `{}` can't match: it never backtracks",
                    m.name()
                ),
            )
            .with_help(format!(
                "a back-reference needs a backtracking search, whose time can grow exponentially, so it is asked for by name with a budget of steps: `{instead}(PATTERN, 10_000__count_i)` gives a `backtracked_match`, `BUDGET_SPENT__BACKTRACKED_MATCH` when the budget runs out"
            ))
        }
        ErrorKind::TooLarge { .. } => Diagnostic::error(
            "L1222",
            pattern.span,
            format!("this pattern is too large: {}", e.message()),
        )
        .with_help(
            "an interval writes out its part once per count (`(ab){3}` is `ababab`), so large counts, and intervals inside intervals, grow quickly: use `*` where any count will do",
        ),
    });
    out
}
