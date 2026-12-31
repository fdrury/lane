//! Recursive-descent parser for the stage 0 subset.
//!
//! The syntax it reads is `language/docs/grammar.md`, which is normative
//! (LN-326): change the grammar there first, and keep this parser in
//! agreement with it. `tests/grammar.rs` checks the grammar and parses
//! every project file with a table-driven parser built from it.
//!
//! The parser reads some forms outside the grammar only to explain them
//! (grammar.md section 7), and leaves a few rules the grammar states to
//! the checker: declarations first in a block (R97, L0627), `else` at the
//! end of an `else if` chain (R49, L0211), and a module-level variable's
//! value (R112, L0629). Where the grammar decides on one token, the parser
//! sometimes peeks at two (LN-395), and it keeps a flag (`no_record`)
//! where the grammar has header expressions (LN-391).

use crate::ast::*;
use crate::diag::{renamed_rounding, Diagnostic};
use crate::lexer::{Kw, LexPart, Tok, Token};
use crate::span::Span;

use crate::limits::{MAX_CHAIN, MAX_NESTING};

pub struct Parser<'a> {
    toks: &'a [Token],
    /// The source text, when known, for fix-its that quote the code.
    source: Option<&'a str>,
    pos: usize,
    /// In a `start` line's condition, where `name {` opens the block.
    no_record: bool,
    /// What `last` means here (R99), innermost last: inside an index or a
    /// view's start, the `.capacity()` of what is indexed; inside a view's
    /// length, `None` (`last` is a position, not a length). `first` is
    /// allowed where `last` is.
    last_of: Vec<Option<Expr>>,
    /// The level being parsed, the deepest the tree reached in the part
    /// being measured, the nesting limit (`MAX_NESTING`) and the operator
    /// limit (`MAX_CHAIN`), or the bakery's (LN-525, LN-582), and whether
    /// L0120 or L0121 was reported (once per file).
    depth: Height,
    peak: Height,
    max_nesting: usize,
    max_operators: usize,
    too_deep: bool,
    /// A unary `-` was just read, so a whole number straight after it may
    /// be 2^63, the least whole number's magnitude (LN-1343).
    negating: bool,
    /// A `,` ended the last index of an unnamed bracket, `grid[first + i,
    /// first + j]`: it is read as `][`, so the checker sees two indices and
    /// says how a named array is indexed (L0633, LN-1647).
    comma_index: bool,
    /// Each name qualified by its module in an expression,
    /// `parsing::line_length__count_i(x)` (LN-006): the module's path as
    /// written and the item. The item stands in the tree by its own name;
    /// `qualified::check` checks the path against the file's `use` lines.
    pub qualified: Vec<(Vec<Name>, Name)>,
    pub diags: Vec<Diagnostic>,
}

type PResult<T> = Result<T, ()>;

/// The proof lines read after a signature (LN-206).
#[derive(Default)]
struct RoutineProofs {
    requires: Vec<Expr>,
    ensures: Vec<Expr>,
    decreases: Vec<Expr>,
    recursion: Option<Expr>,
    derives: Vec<Derives>,
    /// Whether there was any (a `.liner` signature ends with its last).
    any: bool,
}

/// How deep the parser is, or how high a tree it built rises, measured
/// two ways: `nest` counts real nesting (L0120), where a chain of one
/// operator is one level (LN-474); `tree` counts every operator of a
/// chain too (L0121), since a chain is a tree leaning left as deep as it
/// is long, which every pass reads (in a loop, LN-758).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Height {
    nest: usize,
    tree: usize,
}

impl Height {
    fn max(self, other: Height) -> Height {
        Height {
            nest: self.nest.max(other.nest),
            tree: self.tree.max(other.tree),
        }
    }
}

impl std::ops::Add for Height {
    type Output = Height;
    fn add(self, other: Height) -> Height {
        Height {
            nest: self.nest + other.nest,
            tree: self.tree + other.tree,
        }
    }
}

/// One more level, both ways.
impl std::ops::Add<usize> for Height {
    type Output = Height;
    fn add(self, n: usize) -> Height {
        Height {
            nest: self.nest + n,
            tree: self.tree + n,
        }
    }
}

impl std::ops::Sub for Height {
    type Output = Height;
    fn sub(self, other: Height) -> Height {
        Height {
            nest: self.nest - other.nest,
            tree: self.tree - other.tree,
        }
    }
}

impl<'a> Parser<'a> {
    pub fn new(toks: &'a [Token]) -> Self {
        Parser {
            toks,
            source: None,
            pos: 0,
            no_record: false,
            last_of: Vec::new(),
            depth: Height::default(),
            peak: Height::default(),
            max_nesting: MAX_NESTING,
            max_operators: MAX_CHAIN,
            too_deep: false,
            negating: false,
            comma_index: false,
            qualified: Vec::new(),
            diags: Vec::new(),
        }
    }

    /// Allow nesting `levels` deep instead of `MAX_NESTING`: the bakery's
    /// `limits` block (`nesting: 64,`, LN-525).
    pub fn with_max_nesting(mut self, levels: usize) -> Self {
        self.max_nesting = levels;
        self
    }

    /// Allow `operators` operators in one expression instead of
    /// `MAX_CHAIN`: the bakery's `limits` block (`operators: 20_000,`,
    /// LN-582).
    pub fn with_max_operators(mut self, operators: usize) -> Self {
        self.max_operators = operators;
        self
    }

    /// The bakery's nesting and operator limits.
    pub fn with_limits(self, limits: &crate::limits::Limits) -> Self {
        self.with_max_nesting(limits.nesting)
            .with_max_operators(limits.operators)
    }

    /// The tree reaches `level` here: past a limit, L0120 or L0121
    /// (reported once) and the construct is abandoned, before anything
    /// recurses deeper.
    fn reach(&mut self, level: Height) -> PResult<()> {
        self.peak = self.peak.max(level);
        if level.nest <= self.max_nesting && level.tree <= self.max_operators {
            return Ok(());
        }
        if !self.too_deep {
            self.too_deep = true;
            let span = self.span();
            self.diags.push(if level.nest > self.max_nesting {
                Diagnostic::error(
                    "L0120",
                    span,
                    format!(
                        "this nests more than {} levels deep",
                        self.max_nesting
                    ),
                )
                .with_help(
                    "each pair of parentheses or brackets, call, list, and block is a level (a chain of one operator, `a + b + c`, is one): give an inner part its own name (a local constant or variable), or move a block into a procedure",
                )
            } else {
                Diagnostic::error(
                    "L0121",
                    span,
                    format!(
                        "this expression is more than {} operators deep",
                        self.max_operators
                    ),
                )
                .with_help(
                    "a chain of one operator nests one level, but its operators still count here, with those of the chains inside it: split a long chain into named partial results (local constants)",
                )
            });
        }
        Err(())
    }

    /// Parse one level deeper with `f`.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        let outer = self.depth;
        self.depth = outer + 1;
        let r = match self.reach(self.depth) {
            Ok(()) => f(self),
            Err(()) => Err(()),
        };
        self.depth = outer;
        r
    }

    /// Parse with `f`, giving its result and how high the tree it built
    /// rises above the current level.
    fn measured<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<(T, Height)> {
        let saved = self.peak;
        self.peak = self.depth;
        let r = f(self);
        let height = self.peak - self.depth;
        self.peak = saved.max(self.peak);
        r.map(|v| (v, height))
    }

    /// Quote the source in fix-its.
    pub fn with_source(mut self, source: &'a str) -> Self {
        self.source = Some(source);
        self
    }

    /// The source text of a span (on one line, as written; across lines,
    /// joined with single spaces), or `...` if the source isn't known.
    fn text_of(&self, span: Span) -> String {
        let Some(src) = self.source else {
            return "...".to_string();
        };
        let lines: Vec<&str> = src
            .lines()
            .skip(span.line.saturating_sub(1) as usize)
            .take((span.end_line - span.line + 1) as usize)
            .collect();
        let mut parts = Vec::new();
        for (k, line) in lines.iter().enumerate() {
            let from = if k == 0 { span.col as usize - 1 } else { 0 };
            let to = if k + 1 == lines.len() {
                (span.end_col as usize - 1).min(line.len())
            } else {
                line.len()
            };
            parts.push(line.get(from..to).unwrap_or("").trim());
        }
        parts.join(" ")
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }

    fn span(&self) -> Span {
        self.toks[self.pos].span
    }

    fn peek_at_span(&self, n: usize) -> Span {
        let i = (self.pos + n).min(self.toks.len() - 1);
        self.toks[i].span
    }

    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }

    fn bump(&mut self) -> &Token {
        let t = &self.toks[self.pos];
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn at_kw(&self, k: Kw) -> bool {
        *self.peek() == Tok::Keyword(k)
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.bump();
            true
        } else if *t == Tok::Assign && self.colon_for_assign() {
            true
        } else {
            false
        }
    }

    /// A lone `:` where `:=` belongs: L0109, and it is read as `:=`.
    fn colon_for_assign(&mut self) -> bool {
        if *self.peek() != Tok::Colon {
            return false;
        }
        let span = self.bump().span;
        self.diags.push(
            Diagnostic::error("L0109", span, "expected `:=`")
                .with_help("assignment is written `:=`"),
        );
        true
    }

    fn eat_kw(&mut self, k: Kw) -> bool {
        self.eat(&Tok::Keyword(k))
    }

    fn error_expected(&mut self, what: &str) {
        // The lexer reported the bad character; its statement is dropped
        // without a second error (LN-358).
        if *self.peek() == Tok::Error {
            return;
        }
        let found = self.peek().describe();
        let span = self.span();
        let d = Diagnostic::error("L0201", span, format!("expected {what}, found {found}"));
        // Operators from other languages (LN-1480).
        let prev = &self.toks[self.pos.saturating_sub(1)].tok;
        let help = match (prev, self.peek()) {
            (Tok::Star, Tok::Star) => Some(
                "Lane has no power operator `**`: multiply, `(x * x) * x`",
            ),
            (Tok::Lt, Tok::Gt) => Some("Lane writes `!=` for differ"),
            (_, Tok::Question) => Some(
                "Lane has no `? :`: choose in a context, `start context_x if c {` with one assignment in each arm, then `} else {`, each arm ending `leave context_x;`",
            ),
            (_, Tok::DotDot) if what == "`{`" => Some(
                "a `for` takes an array or a collection; to count, write `start loop_i if loop_i.restarts() < 10__count_i {`, where `loop_i.restarts()` counts the passes from 0, and end the body with `restart loop_i;`",
            ),
            _ => None,
        };
        self.diags.push(match help {
            Some(h) => d.with_help(h),
            None => d,
        });
    }

    fn expect(&mut self, t: Tok, what: &str) -> PResult<Span> {
        if *self.peek() == t {
            Ok(self.bump().span)
        } else if t == Tok::Assign && self.colon_for_assign() {
            Ok(self.prev_span())
        } else if t == Tok::Semi && self.span().line > self.prev_span().end_line {
            // Report a missing `;` where it belongs (end of the previous
            // line), and carry on as if it were there to avoid cascades.
            let prev = self.prev_span();
            let at = Span {
                line: prev.end_line,
                col: prev.end_col,
                end_line: prev.end_line,
                end_col: prev.end_col + 1,
                file: prev.file,
            };
            // `a // b;` is code cut short by a comment (LN-1490).
            let cut = self.source.and_then(|src| {
                let line = src.lines().nth(prev.end_line.saturating_sub(1) as usize)?;
                let rest = line.get(prev.end_col.saturating_sub(1) as usize..)?;
                let comment = rest.trim_start().strip_prefix("//")?;
                comment.trim_end().ends_with(';').then_some(())
            });
            let help = if cut.is_some() {
                "`//` starts a comment, so the rest of this line isn't code: whole-number division is `(a / b).round_toward_negative()`, as Python's `//` is (L0717)"
            } else {
                "every statement ends with `;`"
            };
            self.diags.push(
                Diagnostic::error("L0213", at, "missing `;` at the end of this line")
                    .with_help(help),
            );
            Ok(at)
        } else {
            self.error_expected(what);
            Err(())
        }
    }

    fn expect_kw(&mut self, k: Kw, what: &str) -> PResult<Span> {
        self.expect(Tok::Keyword(k), what)
    }

    /// Words from other languages that newcomers type, with Lane's equivalent.
    fn foreign_hint(word: &str) -> Option<(&'static str, &'static str)> {
        Some(match word {
            "while" | "loop" | "do" => (
                "Lane has no `while`: loops are contexts",
                "start loop_name if condition { ...; restart loop_name; } end loop_name; (count passes with loop_name.restarts())",
            ),
            "foreach" => (
                "Lane writes `for` on a context's start line",
                "start loop_each for item__unit in array { ...; restart loop_each; } end loop_each;",
            ),
            "break" => (
                "Lane has no `break`",
                "write `leave loop_name;`, naming the loop to leave (a loop is `start loop_name ... end loop_name;`)",
            ),
            "continue" => (
                "Lane has no `continue`",
                "write `restart loop_name;`, naming the loop to run again",
            ),
            // LN-1493: types live in recipes, and imports are `use`.
            "struct" | "class" | "union" | "interface" | "typedef" => (
                "Lane declares records in a `.recipe` file, not in a `.lane` file",
                "write `record point {` in a recipe, then one field per line, `x__count_i range 0 .. 99__count_i;`, then `}`; a value of it is named `here__point`",
            ),
            "enum" => (
                "Lane declares an enumeration as a `choice`, in a `.recipe` file",
                "write `choice heading {` in a recipe, then one member per line, `NORTH__HEADING,`, then `}`",
            ),
            "import" | "include" | "require" | "from" | "using" => (
                "Lane imports with `use`",
                "write `use local module_name { item__unit };` at the top of the file, listing what you use; a path is written with `::`, `use local common::parsing { ... };`",
            ),
            "elif" | "elsif" | "elseif" => (
                "Lane writes `else if`",
                "start context_name if a { ... } else if b { ... } else { ... } end context_name;",
            ),
            "switch" | "case" | "match" => (
                "Lane has no `switch`: use the arms of a context",
                "start context_name if a { ... } else if b { ... } else { ... } end context_name;",
            ),
            "def" | "fn" | "func" | "fun" | "sub" => (
                "Lane declares functions with `function` or `procedure`",
                "function name__unit(parameter__unit) { ... } end name__unit; or procedure name(void) { ... } end name;",
            ),
            "var" | "let" | "int" | "bool" | "float" | "double" | "char" | "auto" | "long"
            | "short" | "unsigned" | "signed" | "string" => (
                "Lane declares variables with `variable` (the type and unit come from the name)",
                "variable name__unit := starting_value;",
            ),
            "goto" => ("Lane has no `goto`", "use `leave`/`restart` of a named context"),
            _ => return None,
        })
    }

    /// If the current token is a foreign keyword used as such, report it.
    fn check_foreign(&mut self) -> bool {
        if let Tok::Ident(text) = self.peek().clone() {
            let next = self.peek_at(1).clone();
            let lower = text.to_ascii_lowercase();
            // `break;` and `continue;` are the words themselves (LN-1492).
            let used_as_name = matches!(
                next,
                Tok::Assign | Tok::LParen | Tok::LBracket | Tok::PlusPlus | Tok::MinusMinus
            ) || (next == Tok::Semi
                && !matches!(lower.as_str(), "break" | "continue"));
            if let (Some((msg, help)), false) = (Self::foreign_hint(&lower), used_as_name) {
                let span = self.span();
                self.diags.push(
                    Diagnostic::error("L0212", span, format!("{msg} (found `{text}`)"))
                        .with_help(help),
                );
                return true;
            }
        }
        false
    }

    /// A loop's name for a help: a context that restarts is `loop_`.
    fn loop_name_of(name: &Name) -> String {
        match name.text.get(..8) {
            Some(head) if head.eq_ignore_ascii_case("context_") => {
                format!("loop_{}", &name.text[8..])
            }
            _ => name.text.clone(),
        }
    }

    /// A number as a help writes it: a bare whole number named a count
    /// (`3` is `3__count_i`, only `0` is bare, LN-1144), anything else as
    /// written.
    fn count_text(&self, e: &Expr) -> String {
        match &e.kind {
            ExprKind::Int(k) if k.unit.is_none() && k.parse::<i128>() != Ok(0) => {
                Num::named(k.digits.clone(), "count_i").written(false)
            }
            _ => self.text_of(e.span),
        }
    }

    /// The value of a whole number written as one, for a help's count.
    fn whole_value(e: &Expr) -> Option<i128> {
        match &e.kind {
            ExprKind::Int(k) => k.parse::<i128>().ok(),
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => Self::whole_value(operand).map(|v| -v),
            _ => None,
        }
    }

    /// The help for counting in a for-each (LN-1644): a loop whose guard
    /// counts its passes, `from` plus the pass number as the value, and
    /// `passes` passes, built from the program's own names.
    fn counting_help(&self, name: &Name, item: &Name, from: &Expr, passes: String) -> String {
        let looped = Self::loop_name_of(name);
        let from_text = self.count_text(from);
        let value = if Self::whole_value(from) == Some(0) {
            format!("{looped}.restarts()")
        } else {
            format!("{from_text} + {looped}.restarts()")
        };
        let constant = item.text.to_ascii_uppercase();
        format!(
            "a `for` goes through an array or a collection, not a range of numbers; to count, write `start {looped} if {looped}.restarts() < {passes} {{` and end the body with `restart {looped};`. The passes count from 0, so the value is `{value}`: name it first in the body, `constant {constant} := {value};`, since the start line declares no `{}`",
            item.text
        )
    }

    /// The passes from `from` to `to`, both included: a number when both
    /// are numbers, else `(to - from + 1__count_i)`.
    fn passes_text(&self, from: &Expr, to: &Expr, inclusive: bool) -> String {
        let one = i128::from(inclusive);
        match (Self::whole_value(from), Self::whole_value(to)) {
            (Some(a), Some(b)) => {
                Num::named((b - a + one).max(0).to_string(), "count_i").written(false)
            }
            _ if Self::whole_value(from) == Some(0) && !inclusive => self.count_text(to),
            _ => {
                let plus = if inclusive { " + 1__count_i" } else { "" };
                format!(
                    "({} - {}{plus})",
                    self.count_text(to),
                    self.count_text(from)
                )
            }
        }
    }

    /// `start loop_k for i in 3 .. 7 {`: L0201 at the `..`, whose help
    /// writes the counting loop from the line (LN-1644).
    fn counted_for(&mut self, name: &Name, item: &Name, from: &Expr) {
        let dots = self.bump().span;
        let to = self.header_expr().ok();
        let passes = match &to {
            Some(to) => self.passes_text(from, to, true),
            None => "N__count_i".to_string(),
        };
        // `..` includes both its ends in Lane, as in a range.
        let help = format!(
            "{} (`..` includes both ends, as a range does)",
            self.counting_help(name, item, from, passes)
        );
        self.diags
            .push(Diagnostic::error("L0201", dots, "expected `{`, found `..`").with_help(help));
    }

    /// `start loop_k for i in range(10) {`, as in Python: L0201, whose help
    /// writes the counting loop from the line (LN-1644). Python's
    /// `range(a, b)` stops before `b`.
    fn python_range(&mut self, name: &Name, item: &Name) {
        let at = self.bump().span;
        self.bump();
        let mut args = Vec::new();
        while !matches!(self.peek(), Tok::RParen | Tok::Eof | Tok::LBrace) {
            match self.expr() {
                Ok(e) => args.push(e),
                Err(()) => break,
            }
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        let zero = Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Int("0".into()),
            span: at,
        };
        let (from, passes) = match args.as_slice() {
            [n] => (zero.clone(), self.passes_text(&zero, n, false)),
            [a, b, ..] => (a.clone(), self.passes_text(a, b, false)),
            [] => (zero.clone(), "N__count_i".to_string()),
        };
        let help = self.counting_help(name, item, &from, passes);
        self.diags.push(
            Diagnostic::error(
                "L0201",
                at,
                "expected an expression, found keyword `range`: Lane has no `range()`",
            )
            .with_help(help),
        );
    }

    /// `start loop_x while c {`: L0212, as a bare `while` is, with the
    /// loop written from the line (LN-1643). `until c` is `if not (c)`.
    fn start_while(&mut self, name: &Name) {
        let word = self.peek().describe();
        let at = self.bump().span;
        let until = matches!(&self.toks[self.pos - 1].tok, Tok::Ident(w) if w.eq_ignore_ascii_case("until"));
        let cond = self
            .header_expr()
            .map(|c| self.text_of(c.span))
            .unwrap_or_else(|()| "condition".to_string());
        let cond = if until { format!("not ({cond})") } else { cond };
        let looped = Self::loop_name_of(name);
        let shown = word.trim_start_matches("name ");
        self.diags.push(
            Diagnostic::error(
                "L0212",
                at,
                format!("Lane has no `while`: a loop is a context that restarts (found {shown})"),
            )
            .with_help(format!(
                "write `start {looped} if {cond} {{`, and end the body with `restart {looped};`: the context runs again at each `restart` while its condition holds"
            )),
        );
    }

    /// A statement that starts with a word close to `restart`, `leave` or
    /// `return` (`repeat loop_x;`, `restrat loop_x;`, `retrun x;`): one
    /// error naming the keyword meant (LN-1645). A statement never starts
    /// with two names, so the second word says it is one.
    fn near_jump(&mut self) -> bool {
        let Tok::Ident(word) = self.peek().clone() else {
            return false;
        };
        let lower = word.to_ascii_lowercase();
        let context = matches!(self.peek_at(1), Tok::Ident(n)
            if crate::names::context_prefix(&n.to_ascii_lowercase()).is_some());
        // Words of other languages for the two jumps.
        let foreign = match lower.as_str() {
            "repeat" | "continue" | "next" | "redo" | "again" | "iterate" | "cycle" => {
                Some("restart")
            }
            "break" | "exit" | "last" | "quit" => Some("leave"),
            _ => None,
        };
        let misspelt = || {
            ["restart", "leave", "return"].into_iter().find(|k| {
                let d = crate::names::edit_distance(&lower, k);
                d > 0 && d <= if lower.len() <= 4 { 1 } else { 2 }
            })
        };
        let meant = match (foreign, context) {
            (Some(k), true) => k,
            (None, true) => match misspelt() {
                Some(k) => k,
                None => return false,
            },
            // `retrun x;`: a value after it.
            (_, false) => match (misspelt(), self.peek_at(1)) {
                (Some("return"), Tok::Ident(_) | Tok::Int(_) | Tok::Semi) => "return",
                _ => return false,
            },
        };
        // The rest of the statement, to its `;` on this line.
        let line = self.span().line;
        let mut end = self.pos;
        while end + 1 < self.toks.len()
            && self.toks[end + 1].span.line == line
            && !matches!(self.toks[end + 1].tok, Tok::Semi | Tok::LBrace | Tok::Eof)
        {
            end += 1;
        }
        let rest = if end > self.pos {
            format!(
                " {}",
                self.text_of(self.peek_at_span(1).to(self.toks[end].span))
            )
        } else {
            String::new()
        };
        let what = match meant {
            "restart" => "runs the loop it names again",
            "leave" => "leaves the context it names",
            _ => "returns from the routine",
        };
        let span = self.span();
        let d = if foreign.is_some() {
            Diagnostic::error(
                "L0212",
                span,
                format!("Lane has no `{word}`: `{meant}` {what} (found `{word}`)"),
            )
        } else {
            Diagnostic::error(
                "L0201",
                span,
                format!("`{word}` is not a word of Lane: did you mean `{meant}`?"),
            )
        };
        self.diags
            .push(d.with_help(format!("write `{meant}{rest};`")));
        true
    }

    fn name(&mut self, what: &str) -> PResult<Name> {
        if let Tok::Ident(text) = self.peek().clone() {
            let span = self.bump().span;
            Ok(Name {
                id: crate::ast::NodeId::NONE,
                norm: text.to_ascii_lowercase(),
                text,
                span,
            })
        } else {
            self.error_expected(what);
            Err(())
        }
    }

    /// Skip to just after the next `;`, or to a `}` / EOF (not consumed).
    fn sync_stmt(&mut self) {
        loop {
            match self.peek() {
                Tok::Semi => {
                    self.bump();
                    return;
                }
                Tok::RBrace | Tok::Eof => return,
                Tok::LBrace => {
                    self.skip_braced();
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn skip_braced(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Tok::LBrace => depth += 1,
                Tok::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        self.bump();
                        return;
                    }
                }
                Tok::Eof => return,
                _ => {}
            }
            self.bump();
        }
    }

    /// Skip to the next top-level item keyword.
    fn sync_item(&mut self) {
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Keyword(Kw::Constant)
                | Tok::Keyword(Kw::Variable)
                | Tok::Keyword(Kw::Function)
                | Tok::Keyword(Kw::Procedure)
                | Tok::Keyword(Kw::Record)
                | Tok::Keyword(Kw::Choice)
                | Tok::Keyword(Kw::Ordered)
                | Tok::Keyword(Kw::Type)
                | Tok::Keyword(Kw::Unit)
                | Tok::Keyword(Kw::Outcome)
                | Tok::Keyword(Kw::Encoding)
                | Tok::Keyword(Kw::Use)
                    if self.span().col == 1 =>
                {
                    return
                }
                Tok::LBrace => self.skip_braced(),
                _ => {
                    self.bump();
                }
            }
        }
    }

    pub fn parse_program(&mut self) -> Program {
        let mut program = Program::default();
        let mut prev_end_line = 0u32;
        // `use` lines come first (R26).
        while self.at_kw(Kw::Use) {
            match self.use_line() {
                Ok(u) => {
                    prev_end_line = u.span.end_line;
                    program.uses.push(u);
                }
                Err(()) => {
                    self.bump();
                    self.sync_item();
                }
            }
        }
        while *self.peek() != Tok::Eof {
            let start = self.span();
            if start.line == prev_end_line {
                self.diags.push(Diagnostic::error(
                    "L0904",
                    start,
                    "each declaration goes on its own line",
                ));
            }
            let item = match self.peek() {
                Tok::Keyword(Kw::Constant) | Tok::Keyword(Kw::Variable) => {
                    self.decl().map(Item::Decl)
                }
                Tok::Keyword(Kw::Function) | Tok::Keyword(Kw::Procedure) => {
                    self.function().map(Item::Function)
                }
                Tok::Keyword(Kw::Record)
                | Tok::Keyword(Kw::Choice)
                | Tok::Keyword(Kw::Type)
                | Tok::Keyword(Kw::Unit)
                | Tok::Keyword(Kw::Outcome)
                | Tok::Keyword(Kw::Encoding) => {
                    // Parsed anyway, so uses of the type don't cascade.
                    let span = self.span();
                    self.diags.push(
                        Diagnostic::error(
                            "L0802",
                            span,
                            "records, choices, outcomes, encodings, named text types, and units are declared in a `.recipe` file",
                        )
                        .with_help(
                            "move this declaration to a `.recipe` file in the program's folder",
                        ),
                    );
                    if self.at_kw(Kw::Type) {
                        self.text_type_decl()
                    } else if self.at_kw(Kw::Unit) {
                        self.unit_decl()
                    } else if self.at_kw(Kw::Outcome) {
                        self.outcome_decl()
                    } else if self.at_kw(Kw::Encoding) {
                        self.encoding_decl()
                    } else {
                        self.type_decl()
                    }
                }
                Tok::Keyword(Kw::Use) => {
                    let span = self.span();
                    self.diags.push(misplaced_use(span));
                    Err(())
                }
                Tok::Keyword(Kw::Compare) => {
                    let span = self.span();
                    self.diags.push(Diagnostic::error(
                        "L0202",
                        span,
                        "this construct is not implemented in stage 0",
                    ));
                    Err(())
                }
                _ => {
                    if !self.check_foreign() {
                        self.error_expected("`constant`, `variable`, `function`, or `procedure`");
                    }
                    Err(())
                }
            };
            match item {
                Ok(item) => {
                    prev_end_line = self.prev_span().end_line;
                    program.items.push(item);
                }
                Err(()) => {
                    self.bump();
                    self.sync_item();
                    prev_end_line = 0;
                }
            }
        }
        program
    }

    /// A `.recipe` file: `record`, `choice`, `type`, and `unit`
    /// declarations only (for now).
    pub fn parse_recipe(&mut self) -> Vec<Item> {
        let mut items = Vec::new();
        while *self.peek() != Tok::Eof {
            let item = match self.peek() {
                Tok::Keyword(Kw::Record | Kw::Choice | Kw::Ordered) => self.type_decl(),
                Tok::Keyword(Kw::Type) => self.text_type_decl(),
                Tok::Keyword(Kw::Unit) => self.unit_decl(),
                Tok::Keyword(Kw::Outcome) => self.outcome_decl(),
                Tok::Keyword(Kw::Encoding) => self.encoding_decl(),
                _ => {
                    let span = self.span();
                    self.diags.push(
                        Diagnostic::error(
                            "L0801",
                            span,
                            "a recipe holds only `record`, `choice`, `outcome`, `encoding`, `type`, and `unit` declarations",
                        )
                        .with_help("constants, variables, and functions go in `.lane` files"),
                    );
                    Err(())
                }
            };
            match item {
                Ok(item) => items.push(item),
                Err(()) => {
                    self.bump();
                    self.sync_item();
                }
            }
        }
        items
    }

    /// `unit metres;`, `unit metres_per_second is metres / seconds;` (R96),
    /// or `unit feet equals 381/1_250 * metres;` (R25). The definition and the
    /// factor are ordinary expressions, so `*`, `/`, and parentheses follow
    /// R14; the checker allows only units in a definition and an exact
    /// positive number in a factor. `unit celsius is reading of kelvin
    /// offset 27_315/100;` declares a reading scale (R101); `reading`, `of`,
    /// and `offset` are keywords, reserved everywhere (R93).
    fn unit_decl(&mut self) -> PResult<Item> {
        let start = self.bump().span; // `unit`
        let name = self.name("a unit name, such as `metres`")?;
        let mut factor = None;
        let (mut reading_of, mut offset) = (None, None);
        let old_point = matches!(self.peek_at(1), Tok::Ident(s) if s.eq_ignore_ascii_case("point"))
            && matches!(self.peek_at(2), Tok::Keyword(Kw::Of));
        if self.at_kw(Kw::Is) && old_point {
            // The reading scale's keyword was `point` before R101 settled
            // on `reading`; say what to write.
            let span = self.peek_at_span(1);
            self.diags.push(
                Diagnostic::error(
                    "L0850",
                    span,
                    "a reading scale is declared with `reading`, not `point`",
                )
                .with_help(format!(
                    "write `unit {} is reading of ...;` (R101)",
                    name.text
                )),
            );
            self.bump();
            self.bump();
            self.bump();
            reading_of = Some(self.name("the difference unit of the reading, such as `kelvin`")?);
            if self.eat_kw(Kw::Offset) {
                offset = Some(self.expr()?);
            }
        }
        let definition = if reading_of.is_some() {
            None
        } else if self.at_kw(Kw::Is) && matches!(self.peek_at(1), Tok::Keyword(Kw::Reading)) {
            self.bump();
            self.bump();
            self.expect_kw(
                Kw::Of,
                "`of` and the difference unit (a reading scale is `unit celsius is reading of kelvin offset 27_315/100;`)",
            )?;
            reading_of = Some(self.name("the difference unit of the reading, such as `kelvin`")?);
            if self.eat_kw(Kw::Offset) {
                offset = Some(self.expr()?);
            }
            None
        } else if self.eat_kw(Kw::Is) {
            Some(self.expr()?)
        } else if self.eat_kw(Kw::Equals) {
            // `381/1_250 * metres` (LN-390): the factor, one operand or a
            // fraction of two, then `*` and the units, so a factor never
            // runs into its units (`2 - metres`).
            factor = Some(self.nested(Self::factor)?);
            if self.peek() == &Tok::Semi {
                // No units after the factor; the checker explains.
                None
            } else {
                self.expect(
                    Tok::Star,
                    "`*` and the units (a conversion is `unit feet equals 381/1_250 * metres;`)",
                )?;
                Some(self.expr()?)
            }
        } else {
            None
        };
        // `float 32` (LN-620): the width of every float in this unit. `float`
        // is a word here only, so it needs no keyword.
        let float_bits = if matches!(self.peek(), Tok::Ident(s) if s.eq_ignore_ascii_case("float"))
        {
            self.bump();
            let span = self.span();
            let Tok::Int(digits) = self.peek().clone() else {
                self.error_expected(
                    "`32` or `64`, the width of the unit's floats in bits (`unit volts float 32;`)",
                );
                return Err(());
            };
            self.bump();
            Some((digits.replace('_', "").parse().unwrap_or(0), span))
        } else {
            None
        };
        let end = self.expect(
            Tok::Semi,
            "`;` (a unit is `unit metres;`, `unit metres_per_second is metres / seconds;`, `unit feet equals 381/1_250 * metres;`, or `unit celsius is reading of kelvin offset 27_315/100;`, each with `float 32` before the `;` if its floats are binary32)",
        )?;
        Ok(Item::Unit(UnitDecl {
            name,
            definition,
            factor,
            reading_of,
            offset,
            float_bits,
            file: None,
            span: start.to(end),
        }))
    }

    /// A conversion's factor (LN-390): an operand, or a fraction of two
    /// (`381/1_250`), which a `*` and the units follow. The checker says
    /// whether it is an exact positive number.
    fn factor(&mut self) -> PResult<Expr> {
        let numerator = self.operand()?;
        if *self.peek() != Tok::Slash {
            return Ok(numerator);
        }
        self.bump();
        let denominator = self.operand()?;
        let span = numerator.span.to(denominator.span);
        Ok(Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Binary {
                op: BinOp::Div(Rounding::Exact),
                lhs: Box::new(numerator),
                rhs: Box::new(denominator),
            },
            span,
        })
    }

    /// `type wire_name is text[2];` (R95).
    fn text_type_decl(&mut self) -> PResult<Item> {
        let start = self.bump().span; // `type`
        let name = self.name("a type name, such as `wire_name`")?;
        self.expect_kw(
            Kw::Is,
            "`is` (a named text type is `type wire_name is text[2__count_i];`)",
        )?;
        let base = self.name("`text`")?;
        self.expect(Tok::LBracket, "`[` and the number of characters")?;
        let size = self.expr()?;
        self.expect(Tok::RBracket, "`]`")?;
        let end = self.expect(Tok::Semi, "`;`")?;
        Ok(Item::TextType(TextTypeDecl {
            name,
            base,
            size,
            file: None,
            span: start.to(end),
        }))
    }

    /// An encoding (R80, R122, LN-301), one line each, every line ending
    /// with `,`: the type first, then the boundary (K5). Of a choice:
    /// `encoding head_status exit_code { SUCCESS__HEAD_STATUS := 0, ... }`,
    /// and `null := 3__count_i,` for a code that decodes to `null`. Of a record, a
    /// bit layout (LN-207): `byte[8],`, the byte order and bit numbering
    /// as bare names, then `speed__count_i := bits[first + 3 .. first +
    /// 14],` per field (with an optional signedness and `offset`), and
    /// `unused := bits[...],`. The checker decides what each line may say
    /// (`check.rs`, `bitpack.rs`); the parser only reads them.
    fn encoding_decl(&mut self) -> PResult<Item> {
        let start = self.bump().span; // `encoding`
        let first = self.name("the choice or record it encodes, such as `head_status`")?;
        let (target, of) = if self.at_kw(Kw::Of) {
            // The order before K5: `encoding exit_code of head_status`.
            self.bump();
            let of = self.name("the choice or record it encodes, such as `head_status`")?;
            self.diags.push(
                Diagnostic::error(
                    "L0235",
                    first.span.to(of.span),
                    "an encoding names its type first, with no `of`",
                )
                .with_help(format!(
                    "write `encoding {} {} {{ ... }}` (K5); `of` belongs to a reading scale only",
                    of.text, first.text
                )),
            );
            (first, of)
        } else {
            let target = self.name("what the encoding is for, such as `exit_code`")?;
            (target, first)
        };
        let open = self.expect(Tok::LBrace, "`{`")?;
        let mut prev_line = open.line;
        let mut enc = EncodingDecl {
            target,
            of,
            members: Vec::new(),
            nulls: Vec::new(),
            frame: Vec::new(),
            fields: Vec::new(),
            file: None,
            span: start,
        };
        let mut lines = 0;
        while !matches!(self.peek(), Tok::RBrace | Tok::Eof) {
            let first = self.span();
            if first.line == prev_line {
                self.diags.push(Diagnostic::error(
                    "L0603",
                    first,
                    "each line of an encoding goes on its own line",
                ));
            }
            self.encoding_line(&mut enc)?;
            lines += 1;
            let last = self.prev_span();
            prev_line = last.end_line;
            if !self.eat(&Tok::Comma) {
                if *self.peek() == Tok::RBrace {
                    self.diags.push(
                        Diagnostic::error("L0602", last, "missing trailing comma").with_help(
                            "every line of an encoding ends with `,`, including the last",
                        ),
                    );
                } else {
                    self.error_expected("`,` at the end of the line");
                    return Err(());
                }
            }
        }
        let close = self.expect(Tok::RBrace, "`}`")?;
        if close.line == prev_line && lines > 0 {
            self.diags.push(Diagnostic::error(
                "L0603",
                close,
                "the closing `}` goes on its own line",
            ));
        }
        enc.span = start.to(close);
        Ok(Item::Encoding(enc))
    }

    /// `:=` in an encoding's line; `is`, its spelling before LN-301, is
    /// reported and read as `:=`.
    fn encoding_assign(&mut self, example: &str) -> PResult<()> {
        if self.at_kw(Kw::Is) {
            let span = self.bump().span;
            self.diags.push(
                Diagnostic::error(
                    "L0836",
                    span,
                    "an encoding's line gives its value with `:=`",
                )
                .with_help(format!("write `{example}`, as a keyed list does (LN-301)")),
            );
            return Ok(());
        }
        self.expect(Tok::Assign, &format!("`:=` and the value: `{example}`"))?;
        Ok(())
    }

    /// A whole number written in an encoding: its value (`None` beyond 128
    /// bits) and where.
    fn encoding_number(&mut self, what: &str) -> PResult<(Option<i128>, Span)> {
        let span = self.span();
        let Tok::Int(digits) = self.peek().clone() else {
            self.error_expected(what);
            return Err(());
        };
        self.bump();
        Ok((digits.replace('_', "").parse().ok(), span))
    }

    /// A code written in an encoding: a raw code in binary or hex
    /// (`0b11`, `0x3`), or an exit code in decimal (LN-985). Its value,
    /// where, and whether it is decimal; the checker says which one the
    /// boundary takes (L0837).
    fn encoding_code(&mut self, what: &str) -> PResult<(Option<i128>, Span, bool)> {
        if let Tok::Bits(v) = self.peek().clone() {
            let span = self.span();
            self.bump();
            return Ok((Some(i128::from(v)), span, false));
        }
        let (value, span) = self.encoding_number(what)?;
        Ok((value, span, true))
    }

    /// One line of an encoding, without its comma.
    fn encoding_line(&mut self, enc: &mut EncodingDecl) -> PResult<()> {
        let start = self.span();
        if self.eat_kw(Kw::Null) {
            self.encoding_assign("null := 0b11,")?;
            let (value, value_span, decimal) =
                self.encoding_code("the raw code that means `null`, in binary such as `0b11`")?;
            enc.nulls.push(EncodedNull {
                span: start,
                value,
                value_span,
                decimal,
            });
            return Ok(());
        }
        if self.eat_kw(Kw::Unused) {
            self.encoding_assign("unused := bits[first + 15 .. last],")?;
            let place = self.bit_place()?;
            enc.fields.push(PlacedField {
                name: None,
                place,
                signedness: None,
                offset: None,
                span: start.to(self.prev_span()),
            });
            return Ok(());
        }
        let name = self.name(
            "a member, a field, `null`, `unused`, or a word about the frame such as `byte[8]`",
        )?;
        if self.eat(&Tok::LBracket) {
            let size = self.encoding_number("the frame's size in bytes, such as `8`")?;
            self.expect(Tok::RBracket, "`]`")?;
            enc.frame.push(FrameWord {
                name,
                size: Some(size),
            });
            return Ok(());
        }
        if matches!(self.peek(), Tok::Comma | Tok::RBrace) {
            enc.frame.push(FrameWord { name, size: None });
            return Ok(());
        }
        self.encoding_assign("PARK__GEAR_STATE := 0b00,")?;
        if let Tok::Int(_) | Tok::Bits(_) = self.peek() {
            let (value, value_span, decimal) =
                self.encoding_code("a code (recipes have no constants)")?;
            enc.members.push(EncodedMember {
                name,
                value,
                value_span,
                decimal,
            });
            return Ok(());
        }
        let place = self.bit_place()?;
        let signedness = match self.peek() {
            Tok::Ident(_) => Some(self.name("a signedness")?),
            _ => None,
        };
        let offset = if self.eat_kw(Kw::Offset) {
            let negative = self.eat(&Tok::Minus);
            let (value, span) = self.encoding_number("the offset, a whole number such as `1`")?;
            let value = if negative { value.map(|v| -v) } else { value };
            Some((value, span))
        } else {
            None
        };
        enc.fields.push(PlacedField {
            name: Some(name),
            place,
            signedness,
            offset,
            span: start.to(self.prev_span()),
        });
        Ok(())
    }

    /// `bits[first + 3 .. first + 14]`, `bits[last]`, `bits[first + 15 ..
    /// last]` (LN-010): an anchor (R99) and an optional count after `+` or
    /// `-`, then optionally `..` and the run's last bit, written the same
    /// way, all as numbers (recipes have no constants). The form before
    /// LN-010, `for 12` or `for all`, is L0231.
    fn bit_place(&mut self) -> PResult<BitPlace> {
        let start = self.span();
        let word =
            self.name("`bits[...]`, where the field's bits are: `bits[first + 3 .. first + 14]`")?;
        if word.norm != "bits" {
            self.diags.push(
                Diagnostic::error(
                    "L0891",
                    word.span,
                    format!("expected `bits[...]`, found `{}`", word.text),
                )
                .with_help("a field's line says where its bits are: `speed__count_i := bits[first + 3 .. first + 14],`"),
            );
            return Err(());
        }
        self.expect(Tok::LBracket, "`[` after `bits`")?;
        let (from_last, plus) = self.bit_position()?;
        let end = if self.at_kw(Kw::For) {
            let for_span = self.bump().span;
            let end = if self.eat_kw(Kw::All) {
                (true, 0)
            } else {
                let (value, _) = self.encoding_number("the run's length in bits, or `all`")?;
                (
                    from_last,
                    plus.saturating_add(value.unwrap_or(i128::MAX)) - 1,
                )
            };
            let show = |(last, k): (bool, i128)| {
                let anchor = if last { "last" } else { "first" };
                match k {
                    0 => anchor.to_string(),
                    k if k > 0 => format!("{anchor} + {k}"),
                    k => format!("{anchor} - {}", -k),
                }
            };
            self.diags.push(
                Diagnostic::error("L0231", for_span, "a run of bits is written `bits[first .. last]`")
                    .with_help(format!(
                        "write `bits[{} .. {}]` (LN-010): both ends are positions, and the last bit is in the run",
                        show((from_last, plus)),
                        show(end)
                    )),
            );
            Some(end)
        } else if self.eat(&Tok::DotDot) {
            Some(self.bit_position()?)
        } else {
            None
        };
        let close = self.expect(Tok::RBracket, "`]`")?;
        Ok(BitPlace {
            from_last,
            plus,
            end,
            span: start.to(close),
        })
    }

    /// One end of a run of bits: `first` or `last`, then optionally `+` or
    /// `-` and a number. A number too long for 128 bits reads as the
    /// largest.
    fn bit_position(&mut self) -> PResult<(bool, i128)> {
        let from_last = if self.eat_kw(Kw::Last) {
            true
        } else {
            self.expect_kw(
                Kw::First,
                "`first` or `last`: a position is written from an anchor (R99)",
            )?;
            false
        };
        let sign = if self.eat(&Tok::Plus) {
            Some(1)
        } else if self.eat(&Tok::Minus) {
            Some(-1)
        } else {
            None
        };
        let mut plus = 0;
        if let Some(sign) = sign {
            let (value, _) = self.encoding_number("a whole number, the count from the anchor")?;
            plus = sign * value.unwrap_or(i128::MAX);
        }
        Ok((from_last, plus))
    }

    /// `record Name { field; ... }` or `choice Name { MEMBER__NAME, ... }`.
    fn type_decl(&mut self) -> PResult<Item> {
        // `ordered choice gear { ... }` (LN-300): the members are in order.
        let ordered = self.at_kw(Kw::Ordered).then(|| self.bump().span);
        let is_record = self.at_kw(Kw::Record);
        if ordered.is_some() && !is_record && !self.at_kw(Kw::Choice) {
            self.error_expected("`choice` after `ordered`");
            return Err(());
        }
        let start = self.bump().span;
        if let (Some(at), true) = (ordered, is_record) {
            self.diags.push(
                Diagnostic::error("L0251", at, "only a choice is `ordered`")
                    .with_help("a record's fields have no order to compare by: leave out `ordered`, or compare the fields one at a time"),
            );
        }
        let start = ordered.unwrap_or(start);
        let name = self.name("a type name, such as `wheel_state`")?;
        let open = self.expect(Tok::LBrace, "`{`")?;
        let mut prev_line = open.line;
        if is_record {
            let mut fields = Vec::new();
            while !matches!(self.peek(), Tok::RBrace | Tok::Eof) {
                let fstart = self.span();
                if fstart.line == prev_line {
                    self.diags.push(Diagnostic::error(
                        "L0603",
                        fstart,
                        "each field goes on its own line",
                    ));
                }
                let fname = self.name("a field name")?;
                let (dims, names) = self.sizes(&fname)?;
                let range = self.opt_range()?;
                let delta = self.opt_delta()?;
                let end = self.expect(Tok::Semi, "`;` after the field")?;
                prev_line = end.end_line;
                fields.push(FieldDecl {
                    name: fname,
                    dims,
                    names,
                    range,
                    delta,
                    span: fstart.to(end),
                });
            }
            let close = self.expect(Tok::RBrace, "`}`")?;
            if close.line == prev_line && !fields.is_empty() {
                self.diags.push(Diagnostic::error(
                    "L0603",
                    close,
                    "the closing `}` goes on its own line",
                ));
            }
            return Ok(Item::Record(RecordDecl {
                name,
                fields,
                file: None,
                span: start.to(close),
            }));
        }
        let mut members = Vec::new();
        while !matches!(self.peek(), Tok::RBrace | Tok::Eof) {
            let member = self.name("a choice member, such as `AND__GATE`")?;
            if member.span.line == prev_line {
                self.diags.push(Diagnostic::error(
                    "L0603",
                    member.span,
                    "each member goes on its own line",
                ));
            }
            prev_line = member.span.end_line;
            if !self.eat(&Tok::Comma) {
                if *self.peek() == Tok::RBrace {
                    self.diags.push(
                        Diagnostic::error("L0602", member.span, "missing trailing comma")
                            .with_help("every member ends with `,`, including the last"),
                    );
                } else {
                    self.error_expected("`,` (members have no values: they are numbered in order)");
                    return Err(());
                }
            }
            members.push(member);
        }
        let close = self.expect(Tok::RBrace, "`}`")?;
        if close.line == prev_line && !members.is_empty() {
            self.diags.push(Diagnostic::error(
                "L0603",
                close,
                "the closing `}` goes on its own line",
            ));
        }
        Ok(Item::Choice(ChoiceDecl {
            name,
            members,
            ordered: ordered.is_some(),
            file: None,
            span: start.to(close),
        }))
    }

    /// `use local common::parsing { line_length__count_i, digit_value__count_i };`
    /// (R26). Every item is listed: there are no wildcards.
    fn use_line(&mut self) -> PResult<Use> {
        let start = self.bump().span; // `use`
        let kind = if self.eat_kw(Kw::Local) {
            UseKind::Local
        } else if self.eat_kw(Kw::Lib) {
            UseKind::Lib
        } else {
            let span = self.span();
            self.diags.push(
                Diagnostic::error(
                    "L0840",
                    span,
                    "`use` is followed by `local` (a module of this project) or `lib` (a library)",
                )
                .with_help("e.g. `use local common::parsing { line_length__count_i };`"),
            );
            return Err(());
        };
        let mut path = vec![self.name("a module path, such as `common::parsing`")?];
        // R26, LN-006: a module path joins its names with `::`, two colons
        // with no space between them, as the bakery writes a program's
        // path. `.` was the earlier spelling; it is read on, so the
        // error's help can give the whole path.
        let (mut dotted, mut split) = (None, None);
        loop {
            if *self.peek() == Tok::PathSep {
                self.bump();
            } else if *self.peek() == Tok::Colon && *self.peek_at(1) == Tok::Colon {
                // `: :`, a space inside (the lexer reads `::` as one).
                let (a, b) = (self.span(), self.peek_at_span(1));
                split.get_or_insert(a.to(b));
                self.bump();
                self.bump();
            } else if *self.peek() == Tok::Dot && matches!(self.peek_at(1), Tok::Ident(_)) {
                dotted.get_or_insert(self.span());
                self.bump();
            } else {
                break;
            }
            path.push(self.name("the next name of the module path, after `::`")?);
        }
        let written = path
            .iter()
            .map(|n| n.text.as_str())
            .collect::<Vec<_>>()
            .join("::");
        let word = match kind {
            UseKind::Local => "local",
            UseKind::Lib => "lib",
        };
        for (at, msg) in [
            (dotted, "a module path joins its names with `::`, not `.`"),
            (
                split,
                "the two colons of `::` are written with no space between them",
            ),
        ] {
            if let Some(at) = at {
                self.diags.push(
                    Diagnostic::error("L0300", at, msg)
                        .with_help(format!("write `use {word} {written} {{ ... }};`")),
                );
            }
        }
        if *self.peek() != Tok::LBrace {
            let span = self.span();
            self.diags.push(
                Diagnostic::error(
                    "L0840",
                    span,
                    "a `use` line lists every item it imports, in braces",
                )
                .with_help(
                    "there are no wildcards: write `use local common::parsing { line_length__count_i, digit_value__count_i };`",
                ),
            );
            return Err(());
        }
        self.bump();
        let mut items = Vec::new();
        let mut aliases = Vec::new();
        loop {
            if let Tok::Star = self.peek() {
                let span = self.span();
                self.diags.push(
                    Diagnostic::error(
                        "L0840",
                        span,
                        "every imported item is listed: there are no wildcards",
                    )
                    .with_help("name each function, procedure, or constant you use"),
                );
                return Err(());
            }
            items.push(self.name("the name of an imported function, procedure, or constant")?);
            // R119, LN-668: `item as new_name`, the item's only name in
            // this file.
            aliases.push(if self.eat_kw(Kw::As) {
                Some(self.name("the item's new name in this file, after `as`")?)
            } else {
                None
            });
            if self.eat(&Tok::Comma) {
                if *self.peek() == Tok::RBrace {
                    let span = self.prev_span();
                    self.diags.push(
                        Diagnostic::error("L0840", span, "a `use` list has no trailing comma")
                            .with_help("separate the items with commas: `{ a__count_i, b__flag }`"),
                    );
                    self.bump();
                    break;
                }
                continue;
            }
            self.expect(Tok::RBrace, "`,` or `}`")?;
            break;
        }
        let end = self.expect(Tok::Semi, "`;`")?;
        Ok(Use {
            kind,
            path,
            items,
            aliases,
            span: start.to(end),
        })
    }

    /// A `.liner` file, a module's spec (R43): its public constants (with
    /// their values) and the signatures of its public functions and
    /// procedures, each with its contracts. A signature without contracts
    /// ends with `;`; with contracts, the last contract's `;` ends it. It
    /// may also declare the records, choices, outcomes, text types, and
    /// units its signatures use, as a recipe does (LN-664); importers list
    /// them in their `use` lines. A choice it declares may have its
    /// encoding there too, which goes with the choice (LN-1161).
    pub fn parse_spec(&mut self) -> Vec<Item> {
        let mut items = Vec::new();
        while *self.peek() != Tok::Eof {
            let item = match self.peek() {
                Tok::Keyword(Kw::Constant) => self.decl().map(Item::Decl),
                Tok::Keyword(Kw::Function) | Tok::Keyword(Kw::Procedure) => {
                    self.function_with(true).map(Item::Function)
                }
                Tok::Keyword(Kw::Record | Kw::Choice | Kw::Ordered) => self.type_decl(),
                Tok::Keyword(Kw::Type) => self.text_type_decl(),
                Tok::Keyword(Kw::Unit) => self.unit_decl(),
                Tok::Keyword(Kw::Outcome) => self.outcome_decl(),
                Tok::Keyword(Kw::Encoding) => self.encoding_decl(),
                _ => {
                    let span = self.span();
                    self.diags.push(
                        Diagnostic::error(
                            "L0848",
                            span,
                            "a `.liner` holds only public constants, the signatures of public functions and procedures, the types and units they use, and the encodings of its choices",
                        )
                        .with_help(
                            "e.g. `constant LIMIT__COUNT_I := 64__count_i;`, `function digit_value__count_i(symbol__character);`, or `unit nautical_miles;`; bodies go in the `.lane` file",
                        ),
                    );
                    Err(())
                }
            };
            match item {
                Ok(item) => items.push(item),
                Err(()) => {
                    self.bump();
                    self.sync_item();
                }
            }
        }
        items
    }

    /// `outcome parsed_line { WIRE__PARSED_LINE gives instruction__instruction,
    /// MALFORMED__PARSED_LINE, }` (R38): one member per line, each with zero
    /// or one payload value, and a trailing comma.
    fn outcome_decl(&mut self) -> PResult<Item> {
        let start = self.bump().span; // `outcome`
        let name = self.name("an outcome name, such as `parsed_line`")?;
        let open = self.expect(Tok::LBrace, "`{`")?;
        let mut prev_line = open.line;
        let mut members = Vec::new();
        while !matches!(self.peek(), Tok::RBrace | Tok::Eof) {
            let member = self.name("an outcome member, such as `MALFORMED__PARSED_LINE`")?;
            if member.span.line == prev_line {
                self.diags.push(Diagnostic::error(
                    "L0603",
                    member.span,
                    "each member goes on its own line",
                ));
            }
            prev_line = member.span.end_line;
            let mut payloads = Vec::new();
            if self.eat_kw(Kw::Gives) {
                // One payload, or several in parentheses.
                let several = self.eat(&Tok::LParen);
                loop {
                    let p = self.name("the payload's name, such as `instruction__instruction`")?;
                    let (dims, names) = self.sizes(&p)?;
                    let range = self.opt_range()?;
                    let delta = self.opt_delta()?;
                    prev_line = self.prev_span().end_line;
                    payloads.push(Payload {
                        name: p,
                        dims,
                        names,
                        range,
                        delta,
                    });
                    if !several || !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                if several {
                    prev_line = self
                        .expect(Tok::RParen, "`,` or `)` after a payload")?
                        .end_line;
                }
            }
            if !self.eat(&Tok::Comma) {
                if *self.peek() == Tok::RBrace {
                    self.diags.push(
                        Diagnostic::error("L0602", member.span, "missing trailing comma")
                            .with_help("every member ends with `,`, including the last"),
                    );
                } else {
                    self.error_expected(
                        "`,` or `gives` (`NAME__OUTCOME gives value__unit,`, or several values in parentheses: `NAME__OUTCOME gives (a__unit, b__unit),`)",
                    );
                    return Err(());
                }
            }
            members.push(OutcomeMember {
                name: member,
                payloads,
            });
        }
        let close = self.expect(Tok::RBrace, "`}`")?;
        if close.line == prev_line && !members.is_empty() {
            self.diags.push(Diagnostic::error(
                "L0603",
                close,
                "the closing `}` goes on its own line",
            ));
        }
        Ok(Item::Outcome(OutcomeDecl {
            name,
            members,
            file: None,
            span: start.to(close),
        }))
    }

    fn decl(&mut self) -> PResult<Decl> {
        let start = self.span();
        let is_const = self.at_kw(Kw::Constant);
        self.bump();
        let name = self.name("a name")?;
        let (dims, names) = self.sizes(&name)?;
        let range = self.opt_range()?;
        if range.is_some() && *self.peek() == Tok::LBracket {
            let span = self.span();
            self.diags.push(
                Diagnostic::error("L0722", span, "array sizes come before the range").with_help(
                    "write `variable grid__count_i[x: 10__count_i][y: 10__count_i] range 0 .. 9__count_i := { all := 0 };`",
                ),
            );
            return Err(());
        }
        let delta = self.opt_delta()?;
        let order = self.opt_order()?;
        // R112: a variable may be declared with no value; the checker
        // proves it is assigned before it is read, and says where a
        // constant or a module-level variable needs one (L0629).
        let init = if *self.peek() == Tok::Semi {
            if is_const {
                let span = self.span();
                self.diags.push(
                    Diagnostic::error(
                        "L0629",
                        name.span.to(span),
                        format!("constant `{}` needs its value", name.text),
                    )
                    .with_help(format!(
                        "write `constant {} := ...;`; only a variable may be declared with no value and assigned later (R112)",
                        name.text
                    )),
                );
                return Err(());
            }
            None
        } else {
            if !self.eat(&Tok::Assign) {
                self.error_expected(if is_const {
                    "`:=` (a constant needs its value)"
                } else {
                    "`:=` and a value, or `;` for a variable assigned later"
                });
                return Err(());
            }
            Some(self.init()?)
        };
        let end = self.expect(Tok::Semi, "`;`")?;
        let mut init = init;
        if dims.is_empty() {
            self.whole_from_bits(is_const, &name, &mut init);
        }
        Ok(Decl {
            is_const,
            name,
            dims,
            names,
            range,
            delta,
            order,
            init,
            no_value: false,
            holds_view: false,
            copy_room: None,
            span: start.to(end),
        })
    }

    /// LN-994: a whole-number constant or variable (`_i`) may take a
    /// binary or hex literal as its whole value, a raw code its sender
    /// reserves: `constant OIL_NOT_AVAILABLE__KILOPASCALS_I :=
    /// 0b1111_1111_1111;`. The literal is the number its bits are, so
    /// everything after the parser sees a whole number. Anywhere else a
    /// binary or hex literal stays a bit pattern (R61), and a bit pattern
    /// is never written in decimal (LN-985). One beyond 2^63 - 1 has no
    /// whole number (L0106).
    fn whole_from_bits(&mut self, is_const: bool, name: &Name, init: &mut Option<Init>) {
        let Some(Init::Expr(e)) = init else {
            return;
        };
        let ExprKind::Bits(v) = e.kind else {
            return;
        };
        if crate::names::unit(&name.norm).and_then(crate::names::letter) != Some('i') {
            return;
        }
        let _ = is_const;
        match i64::try_from(v) {
            // A bare one other than 0 stays as written, so L0311 shows it
            // as written, `0xFF`, and names it `0xFF__count_i` (LN-1459).
            Ok(_) if v != 0 => {}
            Ok(n) => e.kind = ExprKind::Int(n.to_string().into()),
            Err(_) => self.diags.push(
                Diagnostic::error(
                    "L0106",
                    e.span,
                    format!(
                        "`{}` is beyond the largest whole number, so `{}` can't hold it",
                        crate::lexer::show_hex(v)
                            .to_uppercase()
                            .replacen("0X", "0x", 1),
                        name.text
                    ),
                )
                .with_help(
                    "a whole number is at most 2^63 - 1 (`0x7FFF_FFFF_FFFF_FFFF`); a 64-bit raw code belongs in a bit pattern (`_bits64`) (LN-994)",
                ),
            ),
        }
    }

    /// `order (count__count_i descending, letter__character ascending)` or
    /// `order (descending)` (R103), if the next word is `order`. Each key
    /// is a field and a direction, or a direction alone; the checker says
    /// which a set needs, and reports a missing direction.
    fn opt_order(&mut self) -> PResult<Option<OrderSpec>> {
        if !self.at_kw(Kw::Order) {
            return Ok(None);
        }
        let start = self.bump().span;
        self.expect(
            Tok::LParen,
            "`(` (an order is written `order (field__unit descending, ...)`, or `order (descending)`)",
        )?;
        let mut keys = Vec::new();
        loop {
            let key_start = self.span();
            let field = match self.peek() {
                Tok::Ident(_) => Some(self.name("a field")?),
                _ => None,
            };
            let descending = if self.eat_kw(Kw::Descending) {
                Some(true)
            } else if self.eat_kw(Kw::Ascending) {
                Some(false)
            } else {
                None
            };
            if field.is_none() && descending.is_none() {
                self.error_expected("a field, or `ascending` or `descending`");
                return Err(());
            }
            keys.push(OrderKey {
                field,
                descending,
                span: key_start.to(self.prev_span()),
            });
            if self.eat(&Tok::Comma) {
                continue;
            }
            let end = self.expect(Tok::RParen, "`,` or `)`")?;
            return Ok(Some(OrderSpec {
                keys,
                span: start.to(end),
            }));
        }
    }

    /// `range LOW .. HIGH` (LN-010) or `range ?` (R22, R98), if the next word is
    /// `range`. The bounds are constant expressions, which the range
    /// checker folds; a record literal is not recognized in them, so a
    /// result's range may be followed directly by the body's `{`.
    fn opt_range(&mut self) -> PResult<Option<RangeSpec>> {
        if !self.at_kw(Kw::Range) {
            return Ok(None);
        }
        let start = self.bump().span;
        if *self.peek() == Tok::Question {
            let end = self.bump().span;
            return Ok(Some(RangeSpec::Calculated {
                span: start.to(end),
            }));
        }
        let low = self.header_expr()?;
        if self.at_kw(Kw::To) {
            // `range LOW to HIGH`, the form before LN-010.
            let to = self.bump().span;
            let high = self.header_expr()?;
            self.diags.push(
                Diagnostic::error("L0230", to, "a range is written `LOW .. HIGH`")
                    .with_help(format!(
                        "write `range {} .. {}` (LN-010); `to` is the word of `narrow(raw to dest)` only",
                        crate::units::show(&low),
                        crate::units::show(&high)
                    )),
            );
            return Ok(Some(RangeSpec::Bounds {
                span: start.to(high.span),
                low,
                high,
                wrapping: None,
                denominator: None,
            }));
        }
        self.expect(
            Tok::DotDot,
            "`..` (a range is written `range LOW .. HIGH`, or `range ?` for a calculated one)",
        )?;
        let high = self.header_expr()?;
        // A wrapping range (LN-028): `range 0 .. 359__degrees_i wrapping`.
        let wrapping = self.at_kw(Kw::Wrapping).then(|| self.bump().span);
        // A bounded fraction's denominator (LN-066): `range 0 ..
        // 10__ratio_r denominator 1_000`.
        let denominator = if self.at_kw(Kw::Denominator) {
            self.bump();
            Some(Box::new(self.header_expr()?))
        } else {
            None
        };
        let end = denominator
            .as_ref()
            .map(|d| d.span)
            .or(wrapping)
            .unwrap_or(high.span);
        Ok(Some(RangeSpec::Bounds {
            span: start.to(end),
            low,
            high,
            wrapping,
            denominator,
        }))
    }

    /// `delta 0.01` or `delta 1/256` (LN-108), if the next word is
    /// `delta`: a fixed-point value's step, a header expression as a
    /// range's bounds are. The unit checker says whether it is a delta.
    fn opt_delta(&mut self) -> PResult<Option<Delta>> {
        if !self.at_kw(Kw::Delta) {
            return Ok(None);
        }
        let start = self.bump().span;
        let value = self.header_expr()?;
        if self.at_kw(Kw::Wrapping) {
            // `wrapping` belongs to the range (LN-028).
            let at = self.bump().span;
            self.diags.push(
                Diagnostic::error("L1289", at, "`wrapping` goes right after the range's bounds")
                    .with_help(format!(
                        "write `range LOW .. HIGH wrapping delta {}`: it says the range is a circle, and the delta its step",
                        crate::units::show(&value)
                    )),
            );
        }
        Ok(Some(Delta {
            span: start.to(value.span),
            value,
        }))
    }

    fn init(&mut self) -> PResult<Init> {
        if *self.peek() != Tok::LBrace {
            return Ok(Init::Expr(self.expr()?));
        }
        self.nested(Self::init_list)
    }

    /// `{ all := value }` (LN-482), `{ item, item, }`, or, for an array
    /// indexed by a choice (R102), `{ MEMBER := value, ... }`, which may
    /// start with `all := value,` for the members it doesn't name. That
    /// `all` is kept as the first key, named `all`, until
    /// `check::lower_choice_arrays` fills in the members it stands for.
    fn init_list(&mut self) -> PResult<Init> {
        let open = self.bump().span;
        let mut items = Vec::new();
        let mut keys: Vec<Name> = Vec::new();
        if self.at_kw(Kw::All) {
            let all = self.bump().span;
            if !self.eat(&Tok::Assign) {
                // `{ all value }`, the fill before LN-482.
                let value = self.expr()?;
                self.diags.push(
                    Diagnostic::error("L0233", all, "a fill is written `{ all := value }`")
                        .with_help(format!(
                            "write `{{ all := {} }}` (LN-482): `all` is a key, the rest of the positions",
                            crate::units::show(&value)
                        )),
                );
                let close = self.expect(Tok::RBrace, "`}`")?;
                return Ok(Init::Fill {
                    value,
                    span: open.to(close),
                });
            }
            let value = self.expr()?;
            if !self.eat(&Tok::Comma) {
                let close = self.expect(Tok::RBrace, "`,` or `}`")?;
                return Ok(Init::Fill {
                    value,
                    span: open.to(close),
                });
            }
            if *self.peek() == Tok::RBrace {
                // `{ all := value, }`: one way to write a fill.
                let close = self.bump().span;
                self.diags.push(
                    Diagnostic::error(
                        "L0234",
                        open.to(close),
                        "a fill alone has no comma: `{ all := value }`",
                    )
                    .with_help(format!(
                        "write `{{ all := {} }}`; `all := value,` is followed by the members it doesn't cover, one per line",
                        crate::units::show(&value)
                    )),
                );
                return Ok(Init::Fill {
                    value,
                    span: open.to(close),
                });
            }
            keys.push(Name {
                id: crate::ast::NodeId::NONE,
                text: "all".into(),
                norm: "all".into(),
                span: all,
            });
            items.push(Init::Expr(value));
        }
        // R102: `{ NORTH__HEADING := EAST__HEADING, ... }` names each item's
        // choice member; then every item does.
        loop {
            if *self.peek() == Tok::RBrace {
                break;
            }
            if self.at_kw(Kw::All) && *self.peek_at(1) == Tok::Assign {
                let span = self.span();
                self.diags.push(
                    Diagnostic::error(
                        "L0234",
                        span,
                        "`all` comes first in a list, before the members it doesn't cover",
                    )
                    .with_help(
                        "move `all := value,` to the first line: `{ all := 0, NORTH__HEADING := 5__count_i, }` gives every member 0 but `NORTH__HEADING` (LN-482)",
                    ),
                );
                return Err(());
            }
            let keyed = matches!(self.peek(), Tok::Ident(_)) && *self.peek_at(1) == Tok::Assign;
            if !items.is_empty() && keyed == keys.is_empty() {
                let span = self.span();
                self.diags.push(
                    Diagnostic::error(
                        "L0828",
                        span,
                        "either every item of a list names its choice member, or none does",
                    )
                    .with_help(
                        "an array indexed by a choice lists `MEMBER__CHOICE := value,` for each member (R102); other arrays list plain items",
                    ),
                );
                return Err(());
            }
            if keyed {
                keys.push(self.name("a choice member")?);
                self.bump();
            }
            let item = self.init()?;
            if !self.eat(&Tok::Comma) {
                if *self.peek() == Tok::RBrace {
                    self.diags.push(
                        Diagnostic::error("L0602", item.span(), "missing trailing comma")
                            .with_help("every item ends with `,`, including the last"),
                    );
                    items.push(item);
                    break;
                }
                self.error_expected("`,`");
                return Err(());
            }
            items.push(item);
        }
        let close = self.expect(Tok::RBrace, "`}`")?;
        Ok(Init::List {
            items,
            keys,
            open,
            close,
        })
    }

    fn function(&mut self) -> PResult<Function> {
        self.function_with(false)
    }

    /// A function or procedure; in a `.liner` (`spec`), its signature only.
    fn function_with(&mut self, spec: bool) -> PResult<Function> {
        let is_procedure = self.at_kw(Kw::Procedure);
        let start = self.bump().span; // `function` or `procedure`
        let result = if is_procedure {
            None
        } else if self.at_kw(Kw::Void) {
            let span = self.bump().span;
            self.diags.push(
                Diagnostic::error(
                    "L0208",
                    span,
                    "a function without a result is a `procedure`",
                )
                .with_help("write `procedure name(...)` instead of `function void name(...)`"),
            );
            None
        } else {
            None
        };
        let name = self.name("a function name")?;
        // R66: a function's name is also its result's name, and carries the
        // result's unit (`ground_speed__knots`). A procedure gives a result
        // when its name carries a unit too (`read_word__text`, R37); one
        // with no unit gives nothing.
        let result = if is_procedure && !name.norm.contains("__") {
            result
        } else {
            Some(name.clone())
        };
        if let Tok::Ident(_) = self.peek() {
            let span = self.span();
            self.diags.push(
                Diagnostic::error(
                    "L0407",
                    span,
                    "a function has one name, which carries its result's unit",
                )
                .with_help(
                    "write `function name__unit(...)`, e.g. `function ground_speed__knots(...)`",
                ),
            );
            return Err(());
        }
        self.expect(Tok::LParen, "`(`")?;
        let mut params = Vec::new();
        if self.eat_kw(Kw::Void) {
            self.expect(Tok::RParen, "`)` after `void`")?;
        } else if *self.peek() == Tok::RParen {
            let span = self.span();
            self.diags.push(
                Diagnostic::error("L0201", span, "an empty parameter list is written `(void)`")
                    .with_help("write `(void)` to declare no parameters"),
            );
            self.bump();
        } else {
            loop {
                // `in` and `out` before a parameter (K6): `out` is no
                // keyword, so it is the word `out` before a name.
                let is_out = |t: &Tok| matches!(t, Tok::Ident(s) if s.eq_ignore_ascii_case("out"));
                let out_first = is_out(self.peek()) && matches!(self.peek_at(1), Tok::Ident(_));
                if self.at_kw(Kw::In) || out_first {
                    let span = self.span();
                    self.diags.push(
                        Diagnostic::error("L0624", span, "parameters are always passed by value")
                            .with_help("remove `in`/`out`; return a value (or a record) instead"),
                    );
                    self.bump();
                    if is_out(self.peek()) && matches!(self.peek_at(1), Tok::Ident(_)) {
                        self.bump();
                    }
                }
                let pname = self.name("a parameter name")?;
                let mut dims = Vec::new();
                let mut names = Vec::new();
                let named = self.at_named_bracket();
                if named {
                    let (d, n) = self.parameter_names(&pname)?;
                    dims = d;
                    names = n;
                }
                let positional_at = self.span();
                while self.eat(&Tok::LBracket) {
                    if self.eat(&Tok::RBracket) {
                        dims.push(None);
                    } else {
                        // R75: parameters take any length; a required size
                        // is a precondition, not a second syntax.
                        let size = self.expr()?;
                        self.expect(Tok::RBracket, "`]`")?;
                        self.diags.push(
                            Diagnostic::error(
                                "L0413",
                                size.span,
                                "array parameters take any length: write `name[]`",
                            )
                            .with_help(format!(
                                "if a size is required, add `-- requires {}.capacity() == ...;`",
                                pname.text
                            )),
                        );
                        dims.push(None);
                    }
                }
                if dims.len() > 1 && !named {
                    // R56: a multi-dimensional parameter names its
                    // dimensions, as its arguments do.
                    let span = positional_at.to(self.prev_span());
                    let example: Vec<String> = DIMENSION_EXAMPLES
                        .iter()
                        .take(dims.len())
                        .map(|n| format!("{n}:"))
                        .collect();
                    self.diags.push(
                        Diagnostic::error(
                            "L0633",
                            span,
                            format!(
                                "`{}` has {} dimensions, so it names them (R56)",
                                pname.text,
                                dims.len()
                            ),
                        )
                        .with_help(format!(
                            "write `{}{}`, with the names its arguments' dimensions have, in their order",
                            pname.text,
                            example.iter().map(|e| format!("[{e}]")).collect::<String>()
                        )),
                    );
                } else if named && dims.len() > names.len() && !names.is_empty() {
                    let span = positional_at.to(self.prev_span());
                    self.diags.push(
                        Diagnostic::error(
                            "L0633",
                            span,
                            "a named array parameter names the dimension in each bracket (R56)",
                        )
                        .with_help(format!(
                            "write `{}{}[name:]`, naming every dimension",
                            pname.text,
                            names
                                .iter()
                                .map(|n| format!("[{}:]", n.text))
                                .collect::<String>()
                        )),
                    );
                }
                let range = self.opt_range()?;
                let delta = self.opt_delta()?;
                let order = self.opt_order()?;
                params.push(Param {
                    name: pname,
                    dims,
                    names,
                    range,
                    delta,
                    order,
                });
                if self.eat(&Tok::Comma) {
                    if *self.peek() == Tok::RParen {
                        self.no_trailing_comma("parameters");
                        self.bump();
                        break;
                    }
                    continue;
                }
                self.expect(Tok::RParen, "`,` or `)`")?;
                break;
            }
        }
        let result_range = self.opt_range()?;
        let result_delta = self.opt_delta()?;
        let result_order = self.opt_order()?;
        let mut lines = RoutineProofs::default();
        let no_contracts = spec && *self.peek() == Tok::Semi;
        if no_contracts {
            self.bump();
        }
        if !no_contracts {
            self.routine_proofs(&mut lines)?;
        }
        let RoutineProofs {
            requires,
            ensures,
            decreases,
            recursion,
            derives,
            any,
        } = lines;
        if spec {
            if *self.peek() == Tok::LBrace {
                let span = self.span();
                self.diags.push(
                    Diagnostic::error("L0848", span, "a `.liner` holds signatures, not bodies")
                        .with_help("put the body in the module's `.lane` file, and end the signature with `;` (or with its last contract)"),
                );
                self.skip_braced();
                return Err(());
            }
            if !any && !no_contracts {
                self.error_expected(
                    "`;` after the signature, or its proof lines (`-- requires ...;`)",
                );
                return Err(());
            }
            let end = self.prev_span();
            return Ok(Function {
                is_procedure,
                result,
                name,
                params,
                result_range,
                result_delta,
                result_order,
                requires,
                ensures,
                decreases,
                recursion,
                derives,
                body: Block {
                    stmts: Vec::new(),
                    open: end,
                    close: end,
                    proofs: Vec::new(),
                },
                span: start.to(end),
                result_dims: None,
                result_names: Vec::new(),
                generated: None,
                contract_fns: Vec::new(),
            });
        }
        let body = self.block()?;
        let end = self.routine_end(&name, is_procedure, body.close);
        let span = start.to(end);
        Ok(Function {
            is_procedure,
            result,
            name,
            params,
            result_range,
            result_delta,
            result_order,
            requires,
            ensures,
            decreases,
            recursion,
            derives,
            body,
            span,
            result_dims: None,
            result_names: Vec::new(),
            generated: None,
            contract_fns: Vec::new(),
        })
    }

    fn block(&mut self) -> PResult<Block> {
        self.nested(Self::block_inner)
    }

    fn block_inner(&mut self) -> PResult<Block> {
        let open = self.expect(Tok::LBrace, "`{`")?;
        let mut stmts: Vec<Stmt> = Vec::new();
        let mut proofs: Vec<Proof> = Vec::new();
        let mut prev_end_line = open.line;
        // A loop's proof lines come first in its block (LN-206).
        while *self.peek() == Tok::ProofMark {
            match self.block_proof(None) {
                Ok(p) => proofs.push(p),
                Err(()) => self.sync_stmt(),
            }
            prev_end_line = self.prev_span().end_line;
        }
        loop {
            match self.peek() {
                Tok::RBrace => break,
                Tok::Eof => {
                    self.error_expected("`}`");
                    return Err(());
                }
                _ => {}
            }
            let start = self.span();
            if start.line == prev_end_line {
                self.diags.push(
                    Diagnostic::error("L0904", start, "each statement goes on its own line")
                        .with_help("put a line break before this statement"),
                );
            }
            if *self.peek() == Tok::ProofMark {
                // A proof line among the statements: only a variable's
                // predicate, right after its declaration (LN-546).
                let of = match stmts.last() {
                    Some(Stmt {
                        kind: StmtKind::Decl(d),
                        ..
                    }) if !d.is_const => Some(d.name.clone()),
                    _ => None,
                };
                match self.block_proof(Some(of)) {
                    Ok(p) => proofs.push(p),
                    Err(()) => self.sync_stmt(),
                }
                prev_end_line = self.prev_span().end_line;
                continue;
            }
            match self.stmt() {
                Ok(s) => {
                    prev_end_line = self.prev_span().end_line;
                    stmts.push(s);
                }
                Err(()) => {
                    self.sync_stmt();
                    prev_end_line = self.prev_span().end_line;
                }
            }
        }
        let close = self.bump().span;
        Ok(Block {
            stmts,
            open,
            close,
            proofs,
        })
    }

    /// The proof lines after a signature (LN-206): `-- requires`,
    /// `-- ensures`, `-- decreases`, `-- recursion <= N;`, and
    /// `-- derives x from (a, b);`, in any order. A contract written
    /// the old way, with no `-- `, is L0217.
    fn routine_proofs(&mut self, lines: &mut RoutineProofs) -> PResult<()> {
        loop {
            let start = self.span();
            // Outside a proof line `requires` and `ensures` are words, not
            // keywords (K11); before `-- ` they are a contract written the
            // old way.
            let old = match self.peek() {
                Tok::Ident(s) if s.eq_ignore_ascii_case("requires") => Some(Kw::Requires),
                Tok::Ident(s) if s.eq_ignore_ascii_case("ensures") => Some(Kw::Ensures),
                _ => None,
            };
            if let Some(kw) = old {
                let word = if kw == Kw::Requires {
                    "requires"
                } else {
                    "ensures"
                };
                self.diags.push(
                    Diagnostic::error(
                        "L0217",
                        start,
                        format!("a contract is a proof line: write `-- {word} ...;`"),
                    )
                    .with_help(format!(
                        "start the line with `-- ` (LN-206): `-- {word} condition;`, so proof material reads apart from the code"
                    )),
                );
            } else if !self.eat(&Tok::ProofMark) {
                return Ok(());
            }
            lines.any = true;
            let tok = match old {
                Some(kw) => Tok::Keyword(kw),
                None => self.peek().clone(),
            };
            match tok {
                Tok::Keyword(Kw::Requires) => {
                    self.bump();
                    lines.requires.push(self.expr()?);
                }
                Tok::Keyword(Kw::Ensures) => {
                    self.bump();
                    lines.ensures.push(self.expr()?);
                }
                Tok::Keyword(Kw::Decreases) => {
                    self.bump();
                    // One measure, or a list compared in order (LN-773).
                    let mut list = vec![self.expr()?];
                    while self.eat(&Tok::Comma) {
                        list.push(self.expr()?);
                    }
                    let end = list.last().map_or(start, |e| e.span);
                    if !lines.decreases.is_empty() {
                        self.diags.push(
                            Diagnostic::error(
                                "L0218",
                                start.to(end),
                                "a second `-- decreases` line",
                            )
                            .with_help("a routine has one measure line: write one expression, or several compared in order on one line, `-- decreases m__count_i, n__count_i;`"),
                        );
                    }
                    lines.decreases = list;
                }
                Tok::Keyword(Kw::Recursion) => {
                    self.bump();
                    self.expect(
                        Tok::Le,
                        "`<=` and the greatest depth, as in `-- recursion <= MAX_DEPTH__COUNT_I;`",
                    )?;
                    let e = self.expr()?;
                    if lines.recursion.is_some() {
                        self.diags.push(
                            Diagnostic::error(
                                "L0218",
                                start.to(e.span),
                                "a second `-- recursion` line",
                            )
                            .with_help("a function states one greatest depth"),
                        );
                    }
                    lines.recursion = Some(e);
                }
                Tok::Keyword(Kw::Derives) => {
                    self.bump();
                    let d = self.derives(start)?;
                    lines.derives.push(d);
                }
                Tok::Keyword(Kw::Invariant) => {
                    let span = self.span();
                    self.diags.push(
                        Diagnostic::error(
                            "L0218",
                            span,
                            "`-- invariant` goes first in a loop's block, or right after a declaration",
                        )
                        .with_help(
                            "what a function needs and gives are its `-- requires` and `-- ensures` lines",
                        ),
                    );
                    return Err(());
                }
                _ => {
                    self.error_expected(
                        "`requires`, `ensures`, `decreases`, `recursion`, or `derives` after `-- `",
                    );
                    return Err(());
                }
            }
            self.expect(Tok::Semi, "`;` at the end of the proof line")?;
        }
    }

    /// `derives x from (a, b)` or `derives x from (void)`, after `-- `.
    fn derives(&mut self, start: Span) -> PResult<Derives> {
        let output = self.proof_path("the result, or one of its fields, after `derives`")?;
        self.expect_kw(Kw::From, "`from` and the inputs in parentheses")?;
        self.expect(Tok::LParen, "`(`")?;
        let mut inputs = Vec::new();
        if !self.eat_kw(Kw::Void) {
            loop {
                inputs.push(self.proof_path("a parameter, or one of its fields")?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
        }
        let close = self.expect(Tok::RParen, "`,` or `)`")?;
        Ok(Derives {
            output,
            inputs,
            span: start.to(close),
        })
    }

    /// A name, or a name and one field: `x__brake_state.force__newtons_i`.
    fn proof_path(&mut self, what: &str) -> PResult<ProofPath> {
        let base = self.name(what)?;
        let field = if self.eat(&Tok::Dot) {
            Some(self.name("a field name")?)
        } else {
            None
        };
        Ok(ProofPath { base, field })
    }

    /// A proof line in a block, from its `-- ` to its `;`. First in the
    /// block (`of` is `None`): `-- decreases` or `-- invariant`. After a
    /// statement (`of` is `Some`): only `-- invariant`, and only right
    /// after a variable's declaration, whose name `of` holds (L0218).
    fn block_proof(&mut self, of: Option<Option<Name>>) -> PResult<Proof> {
        let start = self.bump().span; // `-- `
        let kind = match self.peek() {
            Tok::Keyword(Kw::Decreases) => ProofKind::Decreases,
            Tok::Keyword(Kw::Invariant) => ProofKind::Invariant,
            Tok::Keyword(Kw::Requires | Kw::Ensures | Kw::Recursion | Kw::Derives) => {
                let span = self.span();
                self.diags.push(
                    Diagnostic::error(
                        "L0218",
                        span,
                        "this proof line goes after a function's signature, before its `{`",
                    )
                    .with_help("in a block, a proof line is a loop's `-- decreases` or `-- invariant`, first in its block, or a variable's `-- invariant`, right after its declaration"),
                );
                return Err(());
            }
            _ => {
                self.error_expected("`decreases` or `invariant` after `-- `");
                return Err(());
            }
        };
        let kw = self.bump().span;
        let of = match of {
            None => None,
            Some(Some(name)) if kind == ProofKind::Invariant => Some(name),
            Some(_) => {
                self.diags.push(
                    Diagnostic::error(
                        "L0218",
                        start.to(kw),
                        "a proof line in a block goes first in a loop's block, or right after a variable's declaration",
                    )
                    .with_help("a loop's `-- decreases` and `-- invariant` come before its declarations; a variable's `-- invariant` (its predicate) follows its declaration"),
                );
                return Err(());
            }
        };
        let expr = self.expr()?;
        let end = if kind == ProofKind::Decreases {
            // A list compared in order is a recursion's (LN-773, LN-990).
            self.expect(
                Tok::Semi,
                "`;` at the end of the proof line (a loop's measure is one whole number; a list compared in order is a recursive routine's)",
            )?
        } else {
            self.expect(Tok::Semi, "`;` at the end of the proof line")?
        };
        Ok(Proof {
            kind,
            expr,
            span: start.to(end),
            of,
        })
    }

    /// A context's `end`, its name, and its `;`, after its last block
    /// (R39, LN-1515). A missing `end` names the context it closes
    /// (LN-1533), and a missing `;` is one error (L0219).
    fn context_end(&mut self, name: &Name) -> PResult<Name> {
        if !self.at_kw(Kw::End) {
            // The lexer reported a bad character already (LN-358).
            if *self.peek() != Tok::Error {
                let found = self.peek().describe();
                self.diags.push(
                    Diagnostic::error(
                        "L0201",
                        self.span(),
                        format!("expected `end {};` after its last `}}`, found {found}", name.text),
                    )
                    .with_help(format!(
                        "the `}}` before this closes `{0}`, so `end {0};` follows it: `}} end {0};`; if these lines belong inside `{0}`, move its `}}` below them",
                        name.text
                    )),
                );
            }
            return Err(());
        }
        self.bump();
        let end_name = self.name("the context name after `end`")?;
        // A context's end takes a `;`, as every statement does (LN-1515,
        // as Ada's `end loop;`). A missing one is one error, and the
        // statement is read as if it were there.
        if !self.eat(&Tok::Semi) {
            let at = Span {
                line: end_name.span.end_line,
                col: end_name.span.end_col,
                end_line: end_name.span.end_line,
                end_col: end_name.span.end_col + 1,
                file: end_name.span.file,
            };
            self.diags.push(
                Diagnostic::error(
                    "L0219",
                    at,
                    format!("`end {}` ends with `;`", end_name.text),
                )
                .with_help(format!(
                    "write `}} end {};`: a context's end is a statement, and takes a `;` as every statement does (LN-1515)",
                    end_name.text
                )),
            );
        }
        Ok(end_name)
    }

    /// `end name;` after a routine's body (LN-1653), as a context ends
    /// (R39) and as Ada ends a subprogram, `end Solve;`: the name is the
    /// routine's own. A body ending in a bare `}` is one error, L0220; a
    /// different name, L0404; a missing `;`, L0219. Each is read as if
    /// it were right, so nothing cascades. Gives the span of the end's
    /// last token.
    fn routine_end(&mut self, name: &Name, is_procedure: bool, close: Span) -> Span {
        let kind = if is_procedure {
            "procedure"
        } else {
            "function"
        };
        if !self.at_kw(Kw::End) {
            // The lexer reported a bad character already (LN-358).
            if *self.peek() != Tok::Error {
                self.diags.push(
                    Diagnostic::error(
                        "L0220",
                        close,
                        format!("the {kind} `{}` ends with `end {};`", name.text, name.text),
                    )
                    .with_help(format!(
                        "write `}} end {};`: a function or procedure ends with its name, as a context does (LN-1653)",
                        name.text
                    )),
                );
            }
            return close;
        }
        self.bump();
        let Ok(end_name) = self.name("the routine's name after `end`") else {
            return self.prev_span();
        };
        if end_name.norm != name.norm {
            self.diags.push(
                Diagnostic::error(
                    "L0404",
                    end_name.span,
                    format!(
                        "`end {}` does not match `{kind} {}`",
                        end_name.text, name.text
                    ),
                )
                .with_help(format!(
                    "the `}}` before it closes the {kind} `{0}`, so it ends `}} end {0};`",
                    name.text
                )),
            );
        }
        if !self.eat(&Tok::Semi) {
            let at = Span {
                line: end_name.span.end_line,
                col: end_name.span.end_col,
                end_line: end_name.span.end_line,
                end_col: end_name.span.end_col + 1,
                file: end_name.span.file,
            };
            self.diags.push(
                Diagnostic::error("L0219", at, format!("`end {}` ends with `;`", end_name.text))
                    .with_help(format!(
                        "write `}} end {};`: a {kind}'s end takes a `;`, as a context's does (LN-1515, LN-1653)",
                        name.text
                    )),
            );
        }
        self.prev_span()
    }

    fn opt_if(&mut self) -> PResult<Option<Expr>> {
        if self.eat_kw(Kw::If) {
            Ok(Some(self.expr()?))
        } else {
            Ok(None)
        }
    }

    fn stmt(&mut self) -> PResult<Stmt> {
        let start = self.span();
        match self.peek().clone() {
            Tok::Keyword(Kw::Constant) | Tok::Keyword(Kw::Variable) => {
                let d = self.decl()?;
                let span = d.span;
                Ok(Stmt {
                    kind: StmtKind::Decl(d),
                    span,
                })
            }
            Tok::Keyword(Kw::Start) => {
                self.bump();
                let name = self.name("a context name")?;
                let mut arms = Vec::new();
                let mut default = None;
                let mut each = None;
                if self.eat_kw(Kw::For) {
                    let item = self.name("the name of each item")?;
                    self.expect_kw(Kw::In, "`in`")?;
                    // `for i in range(10)`, as in Python (LN-1644).
                    if self.at_kw(Kw::Range) && *self.peek_at(1) == Tok::LParen {
                        self.python_range(&name, &item);
                        return Err(());
                    }
                    let array = self.header_expr()?;
                    // `for i in 3 .. 7`, as in Rust or Ada (LN-1644).
                    if *self.peek() == Tok::DotDot {
                        self.counted_for(&name, &item, &array);
                        return Err(());
                    }
                    each = Some(ForEach { item, array });
                    default = Some(self.block()?);
                } else if self.eat_kw(Kw::On) {
                    let compare = self.at_kw(Kw::Compare);
                    let value = if compare {
                        self.compare_head()?
                    } else if self.at_kw(Kw::Narrow) {
                        self.narrow_head()?
                    } else {
                        self.header_expr()?
                    };
                    let mut branches = self.on_branches()?;
                    if compare {
                        compare_labels(&mut branches);
                    }
                    let end_name = self.context_end(&name)?;
                    let span = start.to(end_name.span);
                    return Ok(Stmt {
                        kind: StmtKind::On {
                            name,
                            value,
                            branches,
                            end_name,
                        },
                        span,
                    });
                } else if matches!(self.peek(), Tok::Ident(w)
                    if w.eq_ignore_ascii_case("while") || w.eq_ignore_ascii_case("until"))
                {
                    // `start loop_x while c {` (LN-1643).
                    self.start_while(&name);
                    return Err(());
                } else if self.eat_kw(Kw::If) {
                    let cond = self.header_expr()?;
                    let body = self.block()?;
                    arms.push(Branch { cond, body });
                    while self.eat_kw(Kw::Else) {
                        if self.eat_kw(Kw::If) {
                            let cond = self.header_expr()?;
                            let body = self.block()?;
                            arms.push(Branch { cond, body });
                        } else {
                            default = Some(self.block()?);
                            break;
                        }
                    }
                } else {
                    default = Some(self.block()?);
                }
                let end_name = self.context_end(&name)?;
                let span = start.to(end_name.span);
                Ok(Stmt {
                    kind: StmtKind::Context {
                        name,
                        each,
                        arms,
                        default,
                        end_name,
                    },
                    span,
                })
            }
            Tok::Keyword(Kw::For) => {
                self.diags.push(
                    Diagnostic::error("L0212", start, "`for` goes on a context's start line")
                        .with_help("start loop_each for item__unit in array { ...; restart loop_each; } end loop_each;"),
                );
                Err(())
            }
            Tok::Keyword(Kw::If) => {
                self.diags.push(
                    Diagnostic::error("L0209", start, "a condition must belong to a named context")
                        .with_help(
                            "write `start context_name if condition { ... } end context_name;`",
                        ),
                );
                Err(())
            }
            Tok::Keyword(Kw::Else) => {
                self.diags.push(Diagnostic::error(
                    "L0207",
                    start,
                    "`else` must directly follow the `}` of an `if` arm in a `start` line",
                ));
                self.bump();
                let _ = self.block();
                Err(())
            }
            Tok::Keyword(Kw::Leave) | Tok::Keyword(Kw::Restart) => {
                let is_leave = self.at_kw(Kw::Leave);
                self.bump();
                let target = self.name("the name of the context")?;
                let cond = self.opt_if()?;
                let end = self.expect(Tok::Semi, "`;`")?;
                let kind = if is_leave {
                    StmtKind::Leave { target, cond }
                } else {
                    StmtKind::Restart { target, cond }
                };
                Ok(Stmt {
                    kind,
                    span: start.to(end),
                })
            }
            Tok::Keyword(Kw::Return) => {
                self.bump();
                let value = if matches!(self.peek(), Tok::Semi | Tok::Keyword(Kw::If)) {
                    None
                } else {
                    Some(self.expr()?)
                };
                // `return null if x is null;`: a guard, like `leave ... if`.
                let cond = self.opt_if()?;
                let end = self.expect(Tok::Semi, "`;`")?;
                Ok(Stmt {
                    kind: StmtKind::Return { value, cond },
                    span: start.to(end),
                })
            }
            Tok::Keyword(Kw::Use) => {
                self.diags.push(misplaced_use(start));
                Err(())
            }
            Tok::Keyword(Kw::Compare) => {
                self.diags.push(
                    Diagnostic::error("L0202", start, "`compare` goes on a context's start line")
                        .with_help("start context_x on compare(a, b) { above { ... } overlap { ... } below { ... } } end context_x;"),
                );
                Err(())
            }
            Tok::Keyword(Kw::Null) if *self.peek_at(1) == Tok::Assign => {
                // `null := f(...);` deliberately ignores a function's result.
                self.bump();
                self.bump();
                let value = self.expr()?;
                let end = self.expect(Tok::Semi, "`;`")?;
                Ok(Stmt {
                    kind: StmtKind::Discard(value),
                    span: start.to(end),
                })
            }
            Tok::Ident(_) if self.near_jump() || self.check_foreign() => Err(()),
            Tok::PlusPlus | Tok::MinusMinus => {
                // `++x;`: there is no `++` at all (LN-316).
                let sign = if *self.peek() == Tok::PlusPlus {
                    "+"
                } else {
                    "-"
                };
                self.bump();
                let place = if matches!(self.peek(), Tok::Ident(_)) {
                    self.primary().ok().map(|p| self.text_of(p.span))
                } else {
                    None
                };
                let place = place.unwrap_or_else(|| "x".to_string());
                self.diags.push(no_increment(start, sign, &place));
                Err(())
            }
            Tok::Ident(_) => {
                let place = self.primary()?;
                if matches!(self.peek(), Tok::PlusPlus | Tok::MinusMinus) {
                    // `x++;` and `x--;` were removed (LN-316): a change is
                    // an assignment, `x := x + 1__count_i;`. It is read as that, so
                    // nothing cascades from it.
                    let (op, sign) = if *self.peek() == Tok::PlusPlus {
                        (BinOp::Add, "+")
                    } else {
                        (BinOp::Sub, "-")
                    };
                    let at = self.bump().span;
                    let shown = self.text_of(place.span);
                    self.diags.push(no_increment(at, sign, &shown));
                    let end = self.expect(Tok::Semi, "`;`")?;
                    // The `1` carries the place's name (LN-1144).
                    let unit = one_unit(&shown);
                    let one = Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: match crate::names::letter(&unit) {
                            Some('q') => ExprKind::Decimal(Num::named("1", unit)),
                            Some('f') => ExprKind::Float {
                                digits: Num::named("1.0", unit),
                                single: false,
                            },
                            _ => ExprKind::Int(Num::named("1", unit)),
                        },
                        span: at,
                    };
                    let value = Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Binary {
                            op,
                            lhs: Box::new(place.clone()),
                            rhs: Box::new(one),
                        },
                        span: place.span,
                    };
                    return Ok(Stmt {
                        kind: StmtKind::Assign {
                            target: place,
                            value,
                        },
                        span: start.to(end),
                    });
                }
                if matches!(self.peek(), Tok::PlusAssign | Tok::MinusAssign) {
                    // `x += term;` and `x -= term;` were removed (LN-316):
                    // `x := x + term;`. Read as that, so nothing cascades.
                    let (op, sign) = if *self.peek() == Tok::PlusAssign {
                        (BinOp::Add, "+")
                    } else {
                        (BinOp::Sub, "-")
                    };
                    let at = self.bump().span;
                    let rhs = self.expr()?;
                    let shown = self.text_of(place.span);
                    let term = self.text_of(rhs.span);
                    let grouped = match &rhs.kind {
                        ExprKind::Binary { op: inner, .. }
                            if !(op == BinOp::Add && *inner == BinOp::Add) =>
                        {
                            format!("({term})")
                        }
                        _ => term,
                    };
                    self.diags.push(
                        Diagnostic::error(
                            "L0110",
                            at,
                            format!("Lane has no `{sign}=`: a change is an assignment (LN-316)"),
                        )
                        .with_help(format!("write `{shown} := {shown} {sign} {grouped};`")),
                    );
                    let end = self.expect(Tok::Semi, "`;`")?;
                    let value = Expr {
                        id: crate::ast::NodeId::NONE,
                        span: place.span.to(rhs.span),
                        kind: ExprKind::Binary {
                            op,
                            lhs: Box::new(place.clone()),
                            rhs: Box::new(rhs),
                        },
                    };
                    return Ok(Stmt {
                        kind: StmtKind::Assign {
                            target: place,
                            value,
                        },
                        span: start.to(end),
                    });
                }
                if self.eat(&Tok::Assign) {
                    if !matches!(
                        place.kind,
                        ExprKind::Name(_)
                            | ExprKind::Index { .. }
                            | ExprKind::Field { .. }
                            | ExprKind::Element { .. }
                            // Rejected by the checker with a clearer message.
                            | ExprKind::View { .. }
                            | ExprKind::Named { .. }
                    ) {
                        self.diags.push(Diagnostic::error(
                            "L0201",
                            place.span,
                            "only a variable, an array element, or a field can be assigned",
                        ));
                    }
                    if *self.peek() == Tok::LBrace {
                        // R113: `grid := { all := 0 };` or a list, as in a
                        // declaration.
                        let init = self.init()?;
                        let end = self.expect(Tok::Semi, "`;`")?;
                        return Ok(Stmt {
                            kind: StmtKind::AssignList {
                                target: place,
                                init,
                            },
                            span: start.to(end),
                        });
                    }
                    let value = self.expr()?;
                    let end = self.expect(Tok::Semi, "`;`")?;
                    return Ok(Stmt {
                        kind: StmtKind::Assign {
                            target: place,
                            value,
                        },
                        span: start.to(end),
                    });
                }
                if matches!(place.kind, ExprKind::Call { .. }) {
                    let end = self.expect(Tok::Semi, "`;`")?;
                    return Ok(Stmt {
                        kind: StmtKind::Call(place),
                        span: start.to(end),
                    });
                }
                if let ExprKind::MethodCall {
                    receiver, method, ..
                } = &place.kind
                {
                    // There is no statement form `x.f(args);`: a change is
                    // always an assignment, `x := x.f(args);` (R37, R85).
                    // The statement is skipped up to its `;`.
                    let x = self.text_of(receiver.span);
                    let call = self.text_of(place.span);
                    let lang = crate::builtins::Method::find(&method.norm);
                    let d = match crate::builtins::replaced_method(&method.norm, &x) {
                        Some(msg) => Diagnostic::error("L0822", method.span, msg),
                        // `s.contains(x);` only reads.
                        None if lang.is_some_and(|m| !m.gives_collection()) => {
                            Diagnostic::error(
                                "L0612",
                                place.span,
                                format!("the result of `{}` is discarded", method.text),
                            )
                            .with_help("assign the result to a variable")
                        }
                        None => Diagnostic::error(
                            "L0809",
                            place.span,
                            format!(
                                "`{call};` would change `{x}` out of sight: a change is an assignment (R37, R85)"
                            ),
                        )
                        .with_help(if lang.is_some() {
                            format!("write `{x} := {call};`")
                        } else {
                            format!(
                                "write `{x} := {call};` (a procedure is called directly: `{}({x}, ...);`)",
                                method.text
                            )
                        }),
                    };
                    self.diags.push(d);
                    return Err(());
                }
                self.error_expected("`:=` or a function call");
                Err(())
            }
            _ => {
                self.error_expected("a statement");
                Err(())
            }
        }
    }

    fn binop(&self) -> Option<BinOp> {
        Some(match self.peek() {
            Tok::Plus => BinOp::Add,
            Tok::Minus => BinOp::Sub,
            Tok::Star => BinOp::Mul,
            Tok::Slash => BinOp::Div(Rounding::Exact),
            Tok::EqEq => BinOp::Eq,
            Tok::NotEq => BinOp::Ne,
            Tok::Lt => BinOp::Lt,
            Tok::Le => BinOp::Le,
            Tok::Gt => BinOp::Gt,
            Tok::Ge => BinOp::Ge,
            Tok::Keyword(Kw::And) => BinOp::And,
            Tok::Keyword(Kw::Or) => BinOp::Or,
            Tok::Keyword(Kw::Xor) => BinOp::Xor,
            Tok::ShiftLeft => BinOp::ShiftLeft,
            Tok::ShiftRight => BinOp::ShiftRight,
            Tok::RotateLeft => BinOp::RotateLeft,
            Tok::RotateRight => BinOp::RotateRight,
            Tok::WrapAdd => BinOp::WrapAdd,
            Tok::WrapSub => BinOp::WrapSub,
            Tok::WrapMul => BinOp::WrapMul,
            Tok::Percent => BinOp::Mod,
            Tok::Keyword(Kw::Rem) => BinOp::Rem,
            Tok::Keyword(Kw::Mod) => BinOp::Mod,
            _ => return None,
        })
    }

    /// Expressions have no precedence (R14): a chain may repeat only one
    /// associative operator. Anything else needs parentheses.
    pub fn expr(&mut self) -> PResult<Expr> {
        self.nested(Self::chain)
    }

    /// Operands joined by operators. A chain of one associative operator
    /// is flat (LN-474): however long, it is one level of nesting, so its
    /// nesting (L0120) is its deepest operand's. It is read in a loop. The
    /// tree it builds leans left: of n operands, the first sits n - 1
    /// levels down and the k-th (k >= 2) n - k + 1, which counts toward
    /// L0121 (`MAX_CHAIN`), since every pass reads it (in a loop, LN-758).
    fn chain(&mut self) -> PResult<Expr> {
        // An operand that starts with `not`, by where its `not` is: `not`
        // has no binding order, so it never stands bare in a chain of
        // `and` or `or` (LN-007).
        let mut nots: Vec<Span> = Vec::new();
        if matches!(self.peek(), Tok::Keyword(Kw::Not)) {
            nots.push(self.span());
        }
        let (first, height) = self.measured(Self::operand)?;
        let first = self.missing_is(first);
        let mut heights = vec![height];
        let first = self.no_null_default(first)?;
        let mut operands = vec![first];
        let mut ops: Vec<(BinOp, Span)> = Vec::new();
        if matches!(self.peek(), Tok::PlusPlus | Tok::MinusMinus) {
            let span = self.span();
            let sign = if *self.peek() == Tok::PlusPlus {
                "+"
            } else {
                "-"
            };
            let place = self.text_of(operands[0].span);
            self.diags.push(no_increment(span, sign, &place));
            return Err(());
        }
        while let Some(op) = self.binop() {
            let span = self.bump().span;
            ops.push((op, span));
            // Stop a chain too long before it grows further.
            self.reach(
                self.depth
                    + Height {
                        nest: 0,
                        tree: ops.len(),
                    },
            )?;
            if matches!(self.peek(), Tok::Keyword(Kw::Not)) {
                nots.push(self.span());
            }
            let (operand, height) = self.measured(Self::operand)?;
            let operand = self.missing_is(operand);
            heights.push(height);
            operands.push(operand);
        }
        let n = operands.len();
        // A chain of `+` and `-` (LN-1655) is read in a loop for each run of
        // one operator, so each change between them is one level more of
        // nesting: the passes recurse there.
        let turns = ops.windows(2).filter(|w| w[0].0 != w[1].0).count();
        let height = Height {
            nest: heights.iter().map(|h| h.nest).max().unwrap_or(0) + turns,
            tree: heights
                .iter()
                .enumerate()
                .map(|(k, h)| h.tree + if k == 0 { n - 1 } else { n - k })
                .max()
                .unwrap_or(0),
        };
        self.reach(self.depth + height)?;
        if let Some(last) = operands.pop() {
            let last = self.no_null_default(last)?;
            operands.push(last);
        }
        let mixed = ops.len() > 1 && ops.iter().any(|(o, _)| *o != ops[0].0);
        if let (Some((op @ (BinOp::And | BinOp::Or), _)), Some(at), false) =
            (ops.first(), nots.first(), mixed)
        {
            let word = op.symbol();
            self.diags.push(
                Diagnostic::error(
                    "L0301",
                    *at,
                    format!("`not` and `{word}` are mixed without parentheses"),
                )
                .with_help(format!(
                    "`not` has no binding order: write `(not p) {word} q`, or `not (p {word} q)`"
                )),
            );
        }
        // A chain of `+` and `-` alone, in any mix, reads left to right
        // (LN-1655): `a - b - c` is `(a - b) - c`.
        let additive = ops
            .iter()
            .all(|(o, _)| matches!(o, BinOp::Add | BinOp::Sub));
        if ops.len() > 1 && !additive {
            let first_op = ops[0].0;
            let additive = |o: BinOp| matches!(o, BinOp::Add | BinOp::Sub);
            let goes_with = |o: BinOp| o == first_op || (additive(o) && additive(first_op));
            // The two groupings around the operator at `k`, for the help:
            // `(a + b) * c` and `a + (b * c)`.
            let text = |from: usize, to: usize| -> String {
                self.text_of(operands[from].span.to(operands[to].span))
            };
            let groupings = |k: usize| -> (String, String) {
                let (before, op, after) =
                    (ops[k - 1].0.symbol(), ops[k].0.symbol(), text(k + 1, k + 1));
                let tail = if n > k + 2 { " ..." } else { "" };
                let left = format!("({}) {op} {after}{tail}", text(0, k));
                let right = format!(
                    "{} {before} ({} {op} {after}){tail}",
                    text(0, k - 1),
                    text(k, k)
                );
                (left, right)
            };
            if let Some(k) = ops.iter().position(|(o, _)| !goes_with(*o)) {
                let (left, right) = groupings(k);
                self.diags.push(
                    Diagnostic::error(
                        "L0301",
                        ops[k].1,
                        format!(
                            "`{}` and `{}` are mixed without parentheses",
                            ops[k - 1].0.symbol(),
                            ops[k].0.symbol()
                        ),
                    )
                    .with_help(format!(
                        "Lane has no operator precedence: write `{left}` or `{right}`, whichever is meant; only a chain of `+` and `-` alone needs none (R14)"
                    )),
                );
            } else if !first_op.is_associative() {
                let span = ops[1].1;
                let (left, right) = groupings(1);
                let help = if first_op.is_comparison() {
                    let (a, b, c) = (text(0, 0), text(1, 1), text(2, 2));
                    let (o1, o2) = (ops[0].0.symbol(), ops[1].0.symbol());
                    format!(
                        "to test both, write `({a} {o1} {b}) and ({b} {o2} {c})`: a comparison gives a flag, which isn't compared again"
                    )
                } else {
                    format!(
                        "write `{left}` or `{right}`, whichever is meant: the grouping changes the value"
                    )
                };
                self.diags.push(
                    Diagnostic::error(
                        "L0302",
                        span,
                        format!("`{}` cannot be chained", first_op.symbol()),
                    )
                    .with_help(help),
                );
            }
        }
        let mut iter = operands.into_iter();
        let mut acc = iter.next().unwrap();
        for ((op, _), rhs) in ops.into_iter().zip(iter) {
            let span = acc.span.to(rhs.span);
            acc = Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(acc),
                    rhs: Box::new(rhs),
                },
                span,
            };
        }
        Ok(acc)
    }

    /// `x not null` or `x null`, written without `is` (R94, LN-1521): one
    /// error, and read on as the test it means, so nothing after it is
    /// lost.
    fn missing_is(&mut self, value: Expr) -> Expr {
        let same_line = self.span().line == value.span.end_line;
        let negated = match (self.peek(), self.peek_at(1)) {
            (Tok::Keyword(Kw::Not), Tok::Keyword(Kw::Null)) if same_line => true,
            (Tok::Keyword(Kw::Null), _) if same_line => false,
            _ => return value,
        };
        let shown = self.text_of(value.span);
        let test = if negated { "is not null" } else { "is null" };
        let written = if negated { "not null" } else { "null" };
        let at = self.span();
        if negated {
            self.bump();
        }
        let end = self.bump().span;
        self.diags.push(
            Diagnostic::error(
                "L0814",
                at.to(end),
                format!("a null test is written `{shown} {test}`, with `is`"),
            )
            .with_help(format!(
                "write `{shown} {test}` (R94): `{written}` after a value is not a test without `is`, as in `start context_x if {shown} {test} {{`"
            )),
        );
        let span = value.span.to(end);
        Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::IsNull {
                value: Box::new(value),
                negated,
            },
            span,
        }
    }

    /// There is no null default (R91): `otherwise` is not a word of Lane any
    /// more, so in `x otherwise 0` it is a name where an operator or `;`
    /// belongs. Say how to handle the null case instead.
    fn no_null_default(&mut self, value: Expr) -> PResult<Expr> {
        // C#'s and JavaScript's `??`, Kotlin's `?:` (LN-1521).
        let foreign = match (self.peek(), self.peek_at(1)) {
            (Tok::Question, Tok::Question) => Some("??"),
            (Tok::Question, Tok::Colon) => Some("?:"),
            (Tok::Ident(word), _) if word.eq_ignore_ascii_case("otherwise") => None,
            _ => return Ok(value),
        };
        let span = self.span();
        let shown = self.text_of(value.span);
        // A map's lookup with a plain key is checked as a name is (LN-1520).
        let lookup = matches!(&value.kind, ExprKind::Index { base, indices }
            if indices.len() == 1
                && matches!(crate::names::collection_of(&base.norm), Some((crate::names::CollKind::Map, _)))
                && matches!(indices[0].kind, ExprKind::Name(_) | ExprKind::Field { .. }
                    | ExprKind::Int(_) | ExprKind::Str(_)));
        let named = matches!(&value.kind, ExprKind::Name(_) | ExprKind::Field { .. });
        let checked = if (named || lookup) && self.source.is_some() {
            shown.clone()
        } else {
            "x".to_string()
        };
        let mut help = String::new();
        if checked != shown && self.source.is_some() {
            help.push_str(&format!(
                "`{shown}` is not a name: copy it into a constant first (`constant X__COUNT_I_N := {shown};`), then handle that\n"
            ));
        }
        // The default, written where a reader sees it: a variable given
        // its value when it is null, which is present after (LN-1522).
        let variable = match &value.kind {
            ExprKind::Name(n) if !n.text.chars().any(|c| c.is_ascii_uppercase()) => n.text.clone(),
            _ => "value__count_i_n".to_string(),
        };
        help.push_str(&format!(
            "handle the null case in one of three ways:\n\
             - act on both cases: `start context_x on {checked} {{ null {{ ... }} not null {{ ... }} }} end context_x;`;\n\
             - or give a variable its default where it is null: `start context_x if {variable} is null {{ {variable} := 0; leave context_x; }} end context_x;`, after which `{variable}` is present;\n\
             - or guard it: `leave context_x if {checked} is null;` (or `restart`, or `return ... if` in a function); after it, `{checked}` is known present for the rest of the block"
        ));
        let message = match foreign {
            Some(op) => format!("there is no null default: Lane has no `{op}` (R91)"),
            None => "there is no null default: `otherwise` was removed (R91)".to_string(),
        };
        self.diags
            .push(Diagnostic::error("L0825", span, message).with_help(help));
        // The statement is kept, with the default as its value (LN-1737):
        // a declaration still declares its name, and only this error is
        // reported, as the default fits where the value goes, which the
        // nullable value doesn't.
        self.bump();
        if foreign.is_some() {
            self.bump();
        }
        self.expr()
    }

    /// A start line's condition, `on` value, or `for` array: `name {`
    /// opens the block here, not a record literal.
    fn header_expr(&mut self) -> PResult<Expr> {
        let saved = self.no_record;
        self.no_record = true;
        let e = self.expr();
        self.no_record = saved;
        e
    }

    /// An expression inside brackets, where record literals are allowed
    /// again.
    fn inner_expr(&mut self) -> PResult<Expr> {
        let saved = self.no_record;
        self.no_record = false;
        let e = self.expr();
        self.no_record = saved;
        e
    }

    /// A unary expression, optionally tested with `is null` or
    /// `is not null` (R94).
    fn operand(&mut self) -> PResult<Expr> {
        let (value, height) = self.measured(Self::unary)?;
        if !self.eat_kw(Kw::Is) {
            return Ok(value);
        }
        self.reach(self.depth + height + 1)?;
        let negated = self.eat_kw(Kw::Not);
        let end = self.expect_kw(Kw::Null, "`null` (the test is `is null` or `is not null`)")?;
        let span = value.span.to(end);
        Ok(Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::IsNull {
                value: Box::new(value),
                negated,
            },
            span,
        })
    }

    /// The branches of `start context_x on value { ... }` (R81).
    /// `compare(a, b)` after `on` (R20, LN-008): a call of the built-in
    /// `compare`, which only this head may write (`compare` is a keyword).
    fn compare_head(&mut self) -> PResult<Expr> {
        let start = self.span();
        self.bump();
        let callee = Name {
            text: "compare".to_string(),
            norm: "compare".to_string(),
            span: start,
            id: crate::ast::NodeId::NONE,
        };
        self.expect(Tok::LParen, "`(` after `compare`")?;
        let a = self.expr()?;
        self.expect(Tok::Comma, "`,` between the two values `compare` compares")?;
        let b = self.expr()?;
        let end = self.expect(Tok::RParen, "`)`")?;
        Ok(Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Call {
                callee,
                args: vec![a, b],
            },
            span: start.to(end),
        })
    }

    /// `narrow(raw to dest)` after `on` (LN-547): a call of `narrow` with
    /// the value and the destination's name, which `narrow::lower` turns
    /// into the compares and the store it stands for.
    fn narrow_head(&mut self) -> PResult<Expr> {
        let start = self.span();
        self.bump();
        let callee = Name {
            text: crate::narrow::CALLEE.to_string(),
            norm: crate::narrow::CALLEE.to_string(),
            span: start,
            id: crate::ast::NodeId::NONE,
        };
        self.expect(Tok::LParen, "`(` after `narrow`")?;
        let raw = self.expr()?;
        self.expect_kw(
            Kw::To,
            "`to` between the value and its destination: `narrow(raw to dest)`",
        )?;
        let dest = self.name("the destination's name")?;
        let end = self.expect(Tok::RParen, "`)`")?;
        let dest = Expr {
            id: crate::ast::NodeId::NONE,
            span: dest.span,
            kind: ExprKind::Name(dest),
        };
        Ok(Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Call {
                callee,
                args: vec![raw, dest],
            },
            span: start.to(end),
        })
    }

    fn on_branches(&mut self) -> PResult<Vec<OnBranch>> {
        self.expect(Tok::LBrace, "`{`")?;
        let mut branches = Vec::new();
        while !matches!(self.peek(), Tok::RBrace | Tok::Eof) {
            let mut labels = Vec::new();
            loop {
                let span = self.span();
                if self.eat_kw(Kw::Null) {
                    labels.push(OnLabel::Null(span));
                } else if self.eat_kw(Kw::Not) {
                    let end = self.expect_kw(Kw::Null, "`null` (the branch is `not null`)")?;
                    labels.push(OnLabel::NotNull(span.to(end)));
                } else if self.at_kw(Kw::Else) {
                    self.diags.push(
                        Diagnostic::error(
                            "L0811",
                            span,
                            "`on` has no `else`: every case is listed",
                        )
                        .with_help(
                            "name the remaining members, e.g. `OR__GATE, NOT__GATE { ... }`",
                        ),
                    );
                    return Err(());
                } else {
                    let member = self.name("a choice member, `null`, or `not null`")?;
                    // `value not null {`: the value is named on the start
                    // line, and a branch only by its case (LN-1521).
                    let negated = match (self.peek(), self.peek_at(1)) {
                        (Tok::Keyword(Kw::Not), Tok::Keyword(Kw::Null)) => Some(true),
                        (Tok::Keyword(Kw::Null), _) => Some(false),
                        _ => None,
                    };
                    match negated {
                        Some(negated) => {
                            if negated {
                                self.bump();
                            }
                            let end = self.bump().span;
                            let case = if negated { "not null" } else { "null" };
                            self.diags.push(
                                Diagnostic::error(
                                    "L0201",
                                    member.span.to(end),
                                    format!(
                                        "an `on` branch is labelled `{case}`, not `{} {case}`",
                                        member.text
                                    ),
                                )
                                .with_help(format!(
                                    "`on` names its value on the start line, `start context_x on {} {{`, and each branch only its case: `null {{ ... }}` and `not null {{ ... }}`; inside `not null`, the value is present",
                                    member.text
                                )),
                            );
                            labels.push(if negated {
                                OnLabel::NotNull(member.span.to(end))
                            } else {
                                OnLabel::Null(member.span.to(end))
                            });
                        }
                        None => labels.push(OnLabel::Member(member)),
                    }
                }
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            let body = self.block()?;
            branches.push(OnBranch { labels, body });
        }
        self.expect(Tok::RBrace, "`}`")?;
        Ok(branches)
    }

    fn unary(&mut self) -> PResult<Expr> {
        let start = self.span();
        if matches!(self.peek(), Tok::PlusPlus | Tok::MinusMinus) {
            let sign = if *self.peek() == Tok::PlusPlus {
                "+"
            } else {
                "-"
            };
            self.bump();
            let place = match self.peek() {
                Tok::Ident(s) => s.clone(),
                _ => "x".to_string(),
            };
            self.diags.push(no_increment(start, sign, &place));
            return Err(());
        }
        let op = match self.peek() {
            Tok::Minus => Some(UnOp::Neg),
            Tok::Keyword(Kw::Not) => Some(UnOp::Not),
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            self.negating = op == UnOp::Neg;
            let operand = self.measured(Self::primary);
            self.negating = false;
            let (operand, height) = operand?;
            self.reach(self.depth + height + 1)?;
            let span = start.to(operand.span);
            return Ok(Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
                span,
            });
        }
        self.primary()
    }

    /// A primary expression followed by any `.capacity()` / `.used()` (R58):
    /// `.capacity()` is the fixed capacity (no parentheses: it never changes),
    /// `.used()` is how much is currently in it (used length of text).
    fn primary(&mut self) -> PResult<Expr> {
        let (mut e, mut height) = self.measured(Self::primary_base)?;
        loop {
            // Each step (`[i]`, `.f`, `.m()`) wraps what came before.
            if matches!(self.peek(), Tok::LBracket | Tok::Dot) {
                height = height + 1;
                self.reach(self.depth + height)?;
            }
            if self.at_named_bracket() {
                e = self.named_bracket(e)?;
                continue;
            }
            if *self.peek() == Tok::LBracket {
                e = self.element_step(e)?;
                continue;
            }
            if *self.peek() != Tok::Dot {
                break;
            }
            e = self.member_step(e)?;
        }
        Ok(e)
    }
    /// The element of an array that is not a plain name, indexed or viewed
    /// (split out of `primary`, so a nested expression costs the recursion a
    /// small frame in a debug build).
    #[inline(never)]
    fn element_step(&mut self, mut e: Expr) -> PResult<Expr> {
        // An element of an array that is not a plain name, such
        // as an array field (`cities.names__character[3__count_i]`).
        let mut indices: Vec<Expr> = Vec::new();
        let mut view = None;
        while *self.peek() == Tok::LBracket || self.comma_index {
            let of = if indices.is_empty() {
                e.clone()
            } else {
                Expr {
                    id: crate::ast::NodeId::NONE,
                    span: e.span.to(self.prev_span()),
                    kind: ExprKind::Element {
                        base: Box::new(e.clone()),
                        indices: indices.clone(),
                    },
                }
            };
            let (index, tail) = self.bracket(of)?;
            if tail.is_some() {
                let base = e.clone();
                let rows = indices.clone();
                let rest = self.view_rest(&|ix| {
                    let mut all = rows.clone();
                    all.extend(ix);
                    Expr {
                        id: crate::ast::NodeId::NONE,
                        span: base.span,
                        kind: ExprKind::Element {
                            base: Box::new(base.clone()),
                            indices: all,
                        },
                    }
                })?;
                view = Some((index, tail, rest));
                break;
            }
            indices.push(index);
        }
        if !indices.is_empty() {
            let span = e.span.to(self.prev_span());
            e = Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Element {
                    base: Box::new(e),
                    indices,
                },
                span,
            };
        }
        if let Some((start, tail, rest)) = view {
            e = self.make_view(e, start, tail, rest);
        }
        Ok(e)
    }

    /// `.member` after `e`: a field, a method call, `length`, `size()`, or
    /// `restarts()` (split out of `primary`, as `element_step` is).
    #[inline(never)]
    fn member_step(&mut self, mut e: Expr) -> PResult<Expr> {
        self.bump();
        let member = if self.at_kw(Kw::Last) || self.at_kw(Kw::First) {
            // `q.first()` and `q.last()`, a collection's first and last
            // items (R92): after `.` they are methods' names, not the
            // position keywords (R99).
            let word = if self.at_kw(Kw::First) {
                "first"
            } else {
                "last"
            };
            let span = self.bump().span;
            Name {
                id: crate::ast::NodeId::NONE,
                text: word.to_string(),
                norm: word.to_string(),
                span,
            }
        } else {
            self.name("a field, a function, `capacity()`, `used()`, or `restarts()` after `.`")?
        };
        let has_parens = *self.peek() == Tok::LParen;
        // A context's name followed by any other member: one error naming
        // `.restarts()`, read as it so nothing cascades (LN-1538).
        if member.norm != "restarts" {
            if let ExprKind::Name(ctx) = &e.kind {
                if (ctx.norm.starts_with("loop_") || ctx.norm.starts_with("context_"))
                    && !ctx.norm.contains("__")
                {
                    let ctx = ctx.clone();
                    self.diags.push(
                        Diagnostic::error(
                            "L0249",
                            member.span,
                            format!(
                                "`{}` is a context, whose one method is `.restarts()`, not `.{}`",
                                ctx.text, member.text
                            ),
                        )
                        .with_help(format!(
                            "write `{}.restarts()`: the number of times it has restarted, from 0",
                            ctx.text
                        )),
                    );
                    if has_parens {
                        self.bump();
                        let mut depth = 1usize;
                        while depth > 0 && *self.peek() != Tok::Eof {
                            match self.peek() {
                                Tok::LParen => depth += 1,
                                Tok::RParen => depth -= 1,
                                _ => {}
                            }
                            self.bump();
                        }
                    }
                    let span = e.span.to(self.prev_span());
                    return Ok(Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Restarts(ctx),
                        span,
                    });
                }
            }
        }
        if member.norm == "restarts" {
            let ExprKind::Name(ctx) = e.kind.clone() else {
                self.diags.push(Diagnostic::error(
                    "L0202",
                    member.span,
                    "`.restarts()` belongs to a context name",
                ));
                return Err(());
            };
            self.expect(Tok::LParen, "`(` (it is `.restarts()`)")?;
            self.expect(Tok::RParen, "`)`")?;
            let span = e.span.to(self.prev_span());
            e = Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Restarts(ctx),
                span,
            };
            return Ok(e);
        }
        // `.capacity()` and `.used()` (LN-006, LN-231). The spellings
        // before them, `.capacity()` and `.used()`, are errors whose help
        // writes the new one (L0240, L0241); the value is read as the new
        // spelling's, so nothing cascades.
        let used = match (member.norm.as_str(), has_parens) {
            ("capacity", true) => false,
            ("used", true) => true,
            ("length", false) => {
                self.diags.push(
                    Diagnostic::error(
                        "L0240",
                        member.span,
                        "`.length` is now written `.capacity()`",
                    )
                    .with_help(format!(
                        "write `{}.capacity()`: the fixed capacity, an array's length (LN-006)",
                        crate::units::show(&e)
                    )),
                );
                false
            }
            ("size", true) => {
                self.diags.push(
                    Diagnostic::error(
                        "L0241",
                        member.span,
                        "`.size()` is now written `.used()`",
                    )
                    .with_help(format!(
                        "write `{}.used()`: how much is in use, a text's characters or a collection's items (LN-006)",
                        crate::units::show(&e)
                    )),
                );
                true
            }
            ("capacity", false) | ("used", false) | ("length", true) | ("size", false) => {
                self.diags.push(
                    Diagnostic::error(
                        "L0215",
                        member.span,
                        "use `.capacity()` or `.used()`, each with parentheses",
                    )
                    .with_help(
                        "`.capacity()` is the fixed capacity; `.used()` is how much is in use",
                    ),
                );
                return Err(());
            }
            (_, true) => {
                // `x.f(args)` means `f(x, args)` (R85).
                self.bump();
                let args = self.call_args()?;
                let span = e.span.to(self.prev_span());
                // `(a / b).round_toward_zero()`: the division says how it
                // rounds (R104), so the method belongs to the `/`. (After
                // anything else, it is a conversion's rounding, R25.)
                // A division of floats is rounded to the nearest float,
                // and the method makes a whole number of its result
                // (LN-202), as after any float.
                let rounding = Rounding::from_method(&member.norm)
                    .filter(|_| !crate::floats::written_float(&e));
                if let (
                    Some(rounding),
                    true,
                    ExprKind::Binary {
                        op: BinOp::Div(Rounding::Exact),
                        ..
                    },
                ) = (rounding, args.is_empty(), &e.kind)
                {
                    if Rounding::renamed(&member.norm).is_some() {
                        self.diags.push(renamed_rounding(&member));
                    }
                    let ExprKind::Binary { op, .. } = &mut e.kind else {
                        unreachable!("matched above")
                    };
                    *op = BinOp::Div(rounding);
                    e.id = crate::ast::NodeId::NONE;
                    e.span = span;
                    return Ok(e);
                }
                e = Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::MethodCall {
                        receiver: Box::new(e),
                        method: member,
                        args,
                    },
                    span,
                };
                return Ok(e);
            }
            (_, false) => {
                let span = e.span.to(member.span);
                e = Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Field {
                        base: Box::new(e),
                        field: member,
                    },
                    span,
                };
                return Ok(e);
            }
        };
        if has_parens {
            self.bump();
            self.expect(Tok::RParen, "`)`")?;
        }
        let span = e.span.to(self.prev_span());
        e = Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Length {
                base: Box::new(e),
                used,
            },
            span,
        };
        Ok(e)
    }

    /// A text literal, joined with the literals right after it (LN-343):
    /// `"line one\n"` and `"line two\n"` on the next line are one literal,
    /// as in C, so a long text is written over several lines. Each part is
    /// lexed on its own, so a hole is inside one part, and holes work in
    /// every part. Parts on one line are L0117: that is one literal.
    fn joined_literal(&mut self) -> (Tok, Span) {
        let first = self.bump().clone();
        let mut span = first.span;
        let mut tok = first.tok;
        while matches!(self.peek(), Tok::Str(_) | Tok::Holes(_)) {
            let next = self.bump().clone();
            if next.span.line == span.end_line {
                self.diags.push(
                    Diagnostic::error(
                        "L0117",
                        next.span,
                        "two text literals on one line: write them as one",
                    )
                    .with_help(
                        "adjacent literals are joined so that a long text can go over several lines, one part on each",
                    ),
                );
            }
            span = span.to(next.span);
            tok = match (tok, next.tok) {
                (Tok::Str(a), Tok::Str(b)) => Tok::Str(a + &b),
                (a, b) => {
                    let parts = |t: Tok| match t {
                        Tok::Str(s) => vec![LexPart::Text(s)],
                        Tok::Holes(p) => p,
                        _ => Vec::new(),
                    };
                    let mut joined: Vec<LexPart> = Vec::new();
                    for part in parts(a).into_iter().chain(parts(b)) {
                        match (joined.last_mut(), part) {
                            (Some(LexPart::Text(t)), LexPart::Text(more)) => t.push_str(&more),
                            (_, part) => joined.push(part),
                        }
                    }
                    Tok::Holes(joined)
                }
            };
        }
        (tok, span)
    }

    /// Whether a bracket naming a dimension starts here: `[x: ...` (R56).
    fn at_named_bracket(&self) -> bool {
        *self.peek() == Tok::LBracket
            && matches!(self.peek_at(1), Tok::Ident(_) | Tok::Keyword(_))
            && (*self.peek_at(2) == Tok::Colon
                || (*self.peek_at(2) == Tok::Keyword(Kw::Is)
                    && matches!(self.peek_at(3), Tok::Ident(_))))
    }

    /// A dimension's name (R56): a plain word, such as `x` or `row`, never
    /// a value's name with a unit or a keyword (L0634).
    fn dimension_name(&mut self) -> PResult<Name> {
        if let Tok::Keyword(k) = self.peek().clone() {
            let span = self.bump().span;
            let word = format!("{k:?}").to_lowercase();
            self.diags.push(
                Diagnostic::error(
                    "L0634",
                    span,
                    format!("`{word}` is a keyword, so it can't name a dimension (R56)"),
                )
                .with_help("name the dimension with another word for what it runs along, such as `x`, `row`, or `column`"),
            );
            return Ok(Name {
                id: crate::ast::NodeId::NONE,
                norm: word.clone(),
                text: word,
                span,
            });
        }
        let name = self.name("a dimension's name, such as `x`")?;
        if name.norm.contains("__") {
            self.diags.push(
                Diagnostic::error(
                    "L0634",
                    name.span,
                    format!(
                        "`{}` names a value, not a dimension: a dimension's name is a plain word (R56)",
                        name.text
                    ),
                )
                .with_help("name the dimension for what it runs along, such as `x`, `y`, `row`, or `column`"),
            );
        }
        Ok(name)
    }

    /// L0635 for a dimension named twice, keeping the first.
    fn unique_names(&mut self, names: &mut Vec<Name>) {
        let mut seen: Vec<Name> = Vec::new();
        for n in names.iter() {
            if let Some(first) = seen.iter().find(|s| s.norm == n.norm) {
                self.diags.push(
                    Diagnostic::error(
                        "L0635",
                        n.span,
                        format!("the dimension `{}` is named twice (R56)", n.text),
                    )
                    .with_help(format!(
                        "each dimension has its own name; `{}` was named first at line {}",
                        first.text, first.span.line
                    )),
                );
            } else {
                seen.push(n.clone());
            }
        }
        if seen.len() != names.len() {
            // The array's names aren't known; nothing else is checked
            // against them.
            names.clear();
        }
    }

    /// An array's sizes after its name (R56): none, one bracket `[n]` (an
    /// array of one dimension, which has no name), or every dimension
    /// named, one bracket each, `[x: 140][y: 140]` (LN-1656). The names
    /// are empty when they are missing or wrong (an error here), so
    /// nothing else is checked against them. The form before LN-1656,
    /// every dimension in one bracket with commas, is L0221, read as if
    /// each `,` were `][`.
    fn sizes(&mut self, name: &Name) -> PResult<(Vec<Expr>, Vec<Name>)> {
        let mut dims = Vec::new();
        let mut names = Vec::new();
        if self.at_named_bracket() {
            let mut complete = true;
            // Each dimension as written, `x: 140`, for L0221's help.
            let mut written: Vec<String> = Vec::new();
            let mut comma: Option<Span> = None;
            let mut after_comma = false;
            loop {
                if !after_comma && !self.eat(&Tok::LBracket) {
                    break;
                }
                after_comma = false;
                if matches!(self.peek(), Tok::Ident(_) | Tok::Keyword(_))
                    && *self.peek_at(1) == Tok::Colon
                {
                    let n = self.dimension_name()?;
                    self.bump();
                    let size = self.expr()?;
                    written.push(format!("{}: {}", n.text, self.text_of(size.span)));
                    names.push(n);
                    dims.push(size);
                } else {
                    let size = self.expr()?;
                    self.diags.push(
                        Diagnostic::error(
                            "L0633",
                            size.span,
                            format!(
                                "every dimension of `{}` is named, and this one isn't (R56)",
                                name.text
                            ),
                        )
                        .with_help(format!(
                            "write `[name: {}]`, naming what it runs along",
                            self.text_of(size.span)
                        )),
                    );
                    complete = false;
                    written.push(format!("name: {}", self.text_of(size.span)));
                    dims.push(size);
                }
                if *self.peek() == Tok::Comma {
                    let at = self.bump().span;
                    comma.get_or_insert(at);
                    after_comma = true;
                    continue;
                }
                self.expect(
                    Tok::RBracket,
                    "`]` (each dimension is in its own bracket, `[name: size]`)",
                )?;
                if *self.peek() != Tok::LBracket {
                    break;
                }
            }
            if let Some(at) = comma {
                self.diags.push(one_bracket_each(at, &name.text, &written));
            }
            self.unique_names(&mut names);
            if !complete {
                names.clear();
            }
            if dims.len() == 1 && !names.is_empty() {
                self.diags
                    .push(one_dimension_named(name, &names[0], &dims[0], self));
                names.clear();
            }
            return Ok((dims, names));
        }
        let open = self.span();
        // `[same as xs__count_i]`: a local the shape of an array parameter
        // (LN-058), sized by `same_as::lower`.
        if *self.peek() == Tok::LBracket
            && matches!(self.peek_at(1), Tok::Ident(w) if w == "same")
            && *self.peek_at(2) == Tok::Keyword(Kw::As)
        {
            let at = self.bump().span;
            self.bump();
            self.bump();
            let of = self.name("the parameter whose shape it takes")?;
            let close = self.expect(Tok::RBracket, "`]`")?;
            dims.push(crate::same_as::marker(of, at.to(close)));
            return Ok((dims, names));
        }
        while self.eat(&Tok::LBracket) {
            dims.push(self.expr()?);
            while self.eat(&Tok::Comma) {
                dims.push(self.expr()?);
            }
            self.expect(Tok::RBracket, "`]`")?;
            if self.at_named_bracket() {
                // `grid[3][x: 4]`: the rest are named, so this one is too.
                let (more, _) = self.sizes(name)?;
                dims.extend(more);
            }
        }
        // A collection has one capacity, which the checker says (L0820).
        if dims.len() > 1 && crate::names::collection_of(&name.norm).is_none() {
            // `grid[H][W]` is rows, then columns, as C writes it: the last
            // bracket runs along `x` (LN-1464).
            let sizes: Vec<String> = dims
                .iter()
                .rev()
                .zip(DIMENSION_EXAMPLES)
                .map(|(d, n)| format!("{n}: {}", self.text_of(d.span)))
                .collect();
            self.diags.push(
                Diagnostic::error(
                    "L0633",
                    open.to(self.prev_span()),
                    format!(
                        "`{}` has {} dimensions, so it names them (R56)",
                        name.text,
                        dims.len()
                    ),
                )
                .with_help(format!(
                    "write `{}{}`, naming each dimension for what it runs along, one bracket each",
                    name.text,
                    sizes.iter().map(|s| format!("[{s}]")).collect::<String>()
                )),
            );
        }
        Ok((dims, names))
    }

    /// A parameter's named dimensions, `grid__flag[x:][y:]` (R56,
    /// LN-1656): each takes any length (R75). The form before LN-1656,
    /// every dimension in one bracket with commas, is L0221, read as if each `,` were `][`.
    fn parameter_names(&mut self, pname: &Name) -> PResult<(Vec<Option<Expr>>, Vec<Name>)> {
        let mut dims = Vec::new();
        let mut names = Vec::new();
        let mut comma: Option<Span> = None;
        let mut after_comma = false;
        loop {
            if !after_comma {
                if !self.at_named_bracket() {
                    break;
                }
                self.bump();
            }
            after_comma = false;
            let n = self.dimension_name()?;
            self.expect(Tok::Colon, "`:` after the dimension's name")?;
            if !matches!(self.peek(), Tok::Comma | Tok::RBracket) {
                let size = self.expr()?;
                self.diags.push(
                    Diagnostic::error(
                        "L0413",
                        size.span,
                        format!(
                            "array parameters take any length: write `{}:` with no size",
                            n.text
                        ),
                    )
                    .with_help(format!(
                        "if a size is required, add `-- requires {}.{}.capacity() == ...;`",
                        pname.text, n.text
                    )),
                );
            }
            names.push(n);
            dims.push(None);
            if *self.peek() == Tok::Comma {
                let at = self.bump().span;
                comma.get_or_insert(at);
                after_comma = true;
                continue;
            }
            self.expect(
                Tok::RBracket,
                "`]` (each dimension is in its own bracket, `[name:]`)",
            )?;
        }
        if let Some(at) = comma {
            let written: Vec<String> = names.iter().map(|n| format!("{}:", n.text)).collect();
            self.diags.push(one_bracket_each(at, &pname.text, &written));
        }
        self.unique_names(&mut names);
        if dims.len() == 1 && !names.is_empty() {
            let n = names[0].clone();
            self.diags.push(
                Diagnostic::error(
                    "L0638",
                    n.span,
                    format!(
                        "`{}` has one dimension, which has no name (R56)",
                        pname.text
                    ),
                )
                .with_help(format!("write `{}[]`", pname.text)),
            );
            names.clear();
        }
        Ok((dims, names))
    }

    /// `base[x: first + 3__count_i][y: first]`: the dimensions an index
    /// fixes or narrows, one bracket each, every one named (R56, LN-1656),
    /// in any order (LN-2600), as written. `dims::resolve` checks the names,
    /// puts them in declaration order, and fills in the dimensions not
    /// named, whole. Inside a part, `last` is that dimension's last position,
    /// filled in there. The form before LN-1656, every dimension in one
    /// bracket with commas, is L0221, read as if each `,` were `][`.
    fn named_bracket(&mut self, base: Expr) -> PResult<Expr> {
        let mut parts = Vec::new();
        let mut comma: Option<Span> = None;
        let mut after_comma = false;
        loop {
            if !after_comma {
                self.expect(Tok::LBracket, "`[`")?;
            }
            after_comma = false;
            let name = self.dimension_name()?;
            if self.eat_kw(Kw::Is) {
                // `x is row` (LN-475): the dimension under the parameter's
                // name; `dims.rs` checks where it may stand.
                let to = self.dimension_name()?;
                let span = name.span.to(to.span);
                parts.push(NamedPart {
                    name,
                    kind: NamedKind::Rename(to),
                    span,
                });
            } else {
                self.expect(Tok::Colon, "`:` after the dimension's name")?;
                let kind = if self.at_kw(Kw::All)
                    && matches!(self.peek_at(1), Tok::Comma | Tok::RBracket)
                {
                    NamedKind::All(self.bump().span)
                } else {
                    let placeholder = Expr {
                        id: crate::ast::NodeId::NONE,
                        span: name.span,
                        kind: ExprKind::Name(Name {
                            id: crate::ast::NodeId::NONE,
                            text: DIMENSION_PLACEHOLDER.to_string(),
                            norm: DIMENSION_PLACEHOLDER.to_string(),
                            span: name.span,
                        }),
                    };
                    self.last_of.push(Some(placeholder.clone()));
                    let index = self.inner_expr();
                    self.last_of.pop();
                    let index = index?;
                    let whole = format!("{}: first .. last", name.text);
                    match self.range_tail(&index, placeholder, &whole)? {
                        Some(length) => NamedKind::Range(index, length),
                        None => NamedKind::Index(index),
                    }
                };
                let span = name.span.to(self.prev_span());
                parts.push(NamedPart { name, kind, span });
            }
            if *self.peek() == Tok::Comma {
                let at = self.bump().span;
                comma.get_or_insert(at);
                after_comma = true;
                continue;
            }
            self.expect(
                Tok::RBracket,
                "`]` (each dimension is in its own bracket, `[name: position]`)",
            )?;
            if !self.at_named_bracket() {
                break;
            }
        }
        if let Some(at) = comma {
            // Written with commas: the whole dimensions are left out, as
            // `dims::resolve` would say again (L0823), and the help writes
            // the brackets so (LN-2600).
            if !parts.iter().all(|p| matches!(p.kind, NamedKind::All(_))) {
                parts.retain(|p| !matches!(p.kind, NamedKind::All(_)));
            }
            let written: Vec<String> = parts.iter().map(crate::dims::show_part).collect();
            self.diags
                .push(one_bracket_each(at, &crate::units::show(&base), &written));
        }
        let span = base.span.to(self.prev_span());
        if *self.peek() == Tok::LBracket {
            // `grid[y: first + i][first + j]`: a bracket without its name.
            let at = self.bump().span;
            let index = self.inner_expr()?;
            self.expect(Tok::RBracket, "`]`")?;
            self.diags.push(
                Diagnostic::error(
                    "L0633",
                    at.to(self.prev_span()),
                    "a named array names the dimension in each bracket (R56)",
                )
                .with_help(format!(
                    "write `[name: {}]`, with the name of the dimension it runs along",
                    self.text_of(index.span)
                )),
            );
            return Err(());
        }
        Ok(Expr {
            id: crate::ast::NodeId::NONE,
            span,
            kind: ExprKind::Named {
                base: Box::new(base),
                parts,
            },
        })
    }

    /// One `[...]` of `of`: an index, or a view's start and length (R84):
    /// `[first + 6__count_i .. first + 12__count_i]` gives `Some(Some(7))`, `[first + 6 ..
    /// last]` gives `Some(None)`, and `[all]` is read as `[first ..
    /// last]`, the whole dimension, which the checker refuses (L0823): a
    /// dimension an index doesn't write is whole (LN-254, LN-2600).
    /// Inside the index and both ends, `last` is `of`'s last position
    /// (R99).
    #[allow(clippy::type_complexity)]
    fn bracket(&mut self, of: Expr) -> PResult<(Expr, Option<Option<Expr>>)> {
        if self.comma_index {
            self.comma_index = false;
        } else {
            self.expect(Tok::LBracket, "`[`")?;
        }
        if self.at_kw(Kw::All) && *self.peek_at(1) == Tok::RBracket {
            let all = self.bump().span;
            self.bump();
            let first = Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::First,
                span: all,
            };
            return Ok((first, Some(None)));
        }
        let length = Expr {
            id: crate::ast::NodeId::NONE,
            span: of.span,
            kind: ExprKind::Length {
                base: Box::new(of),
                used: false,
            },
        };
        self.last_of.push(Some(length.clone()));
        let index = self.inner_expr();
        self.last_of.pop();
        let index = index?;
        let tail = self.range_tail(&index, length, "first .. last")?;
        if tail.is_none() && *self.peek() == Tok::Comma {
            // `grid[first + i, first + j]`: the dimensions of a named
            // array are named (R56), which the checker says with the
            // names (L0633, LN-1647); the `,` is read as `][`.
            self.bump();
            self.comma_index = true;
            return Ok((index, tail));
        }
        self.expect(Tok::RBracket, "`]` (a view is written `[start .. end]`)")?;
        Ok((index, tail))
    }

    /// After a view's start, `index`: `.. end` (LN-010), which gives the
    /// view's length (`None` for one to the end, `view_ends`), or nothing,
    /// for an index. `last_of` is what `last` is the last position of, and
    /// `whole` the bracket `[first .. last]` as written, for L0823. The form
    /// before LN-010, `for length` or `for all`, is L0231, whose help gives
    /// the end; it is still read, so nothing else is reported.
    #[allow(clippy::option_option)]
    fn range_tail(
        &mut self,
        index: &Expr,
        last_of: Expr,
        whole: &str,
    ) -> PResult<Option<Option<Expr>>> {
        if self.at_kw(Kw::For) {
            let word = self.bump().span;
            let count = if self.at_kw(Kw::All) {
                self.bump();
                None
            } else {
                self.last_of.push(None);
                let count = self.inner_expr();
                self.last_of.pop();
                Some(count?)
            };
            let end = crate::view_ends::end_text(index, count.as_ref());
            self.diags.push(
                Diagnostic::error("L0231", word, "a view is written `[start .. end]`").with_help(
                    format!(
                        "write `[{} .. {end}]` (LN-010): both ends are positions, and the end is in the view",
                        crate::units::show(index)
                    ),
                ),
            );
            return Ok(Some(count));
        }
        if *self.peek() != Tok::DotDot {
            return Ok(None);
        }
        let dots = self.bump().span;
        self.last_of.push(Some(last_of));
        let end = self.inner_expr();
        self.last_of.pop();
        let end = end?;
        self.diags.extend(crate::literals::in_expr(&end));
        if matches!(index.kind, ExprKind::First) && matches!(end.kind, ExprKind::Last { .. }) {
            // One way to write each view: a whole dimension is left out
            // (LN-2600).
            self.diags.push(
                Diagnostic::error(
                    "L0823",
                    index.span.to(end.span),
                    format!("a whole dimension is left out, not written `[{whole}]`"),
                )
                .with_help(
                    "drop the bracket: a dimension an index doesn't write is whole; `first + i .. last` runs from `first + i` to the end",
                ),
            );
        }
        match crate::view_ends::length(index, &end) {
            Ok(length) => Ok(Some(length)),
            Err(e) => {
                let shown = crate::units::show(&end);
                let (code, message, help) = match e {
                    crate::view_ends::EndError::Unanchored => (
                        "L0827",
                        format!("`{shown}` is a view's end, so it is written from an anchor (R99)"),
                        "the anchors are `first` and `last`, plus or minus counts: `[first + i .. first + i + n - 1__count_i]`".to_string(),
                    ),
                    crate::view_ends::EndError::Twice => (
                        "L0826",
                        format!("the view's end `{shown}` counts from an anchor twice, or subtracts one"),
                        "write one anchor, then the counts after it: `[first + i .. first + w - 1__count_i]`".to_string(),
                    ),
                    crate::view_ends::EndError::BeforeStart(by) => (
                        "L0232",
                        format!(
                            "the view's end is {by} position(s) before its start; an empty view ends one before it starts"
                        ),
                        format!(
                            "the end is in the view: `[{0} .. {0}]` is one element, and `{0} - 1__count_i` the least end, for an empty view",
                            crate::units::show(index)
                        ),
                    ),
                };
                self.diags
                    .push(Diagnostic::error(code, dots.to(end.span), message).with_help(help));
                // A length of one, so nothing else follows from the error.
                Ok(Some(Some(Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Int("1".into()),
                    span: end.span,
                })))
            }
        }
    }

    fn make_view(
        &mut self,
        base: Expr,
        start: Expr,
        tail: Option<Option<Expr>>,
        rest: Vec<ViewPart>,
    ) -> Expr {
        let span = base.span.to(self.prev_span());
        Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::View {
                base: Box::new(base),
                start: Box::new(start),
                length: tail.flatten().map(Box::new),
                rest,
            },
            span,
        }
    }

    /// The brackets of a view after its first range, one per following
    /// dimension (R84): an index drops the dimension, a range keeps it.
    /// `row(ix)` is a row of the viewed array, `ix.len()` dimensions past
    /// the first range; its `.capacity()` is what `last` means in the next
    /// bracket (R99). Every row of a dimension has the same length, so the
    /// first is used.
    fn view_rest(&mut self, row: &dyn Fn(Vec<Expr>) -> Expr) -> PResult<Vec<ViewPart>> {
        let mut rest = Vec::new();
        while *self.peek() == Tok::LBracket || self.comma_index {
            let span = self.prev_span();
            let ix: Vec<Expr> = (0..=rest.len())
                .map(|_| Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::First,
                    span,
                })
                .collect();
            let (start, length) = self.bracket(row(ix))?;
            rest.push(ViewPart { start, length });
        }
        Ok(rest)
    }

    /// Arguments after `(`, up to and including `)`.
    fn call_args(&mut self) -> PResult<Vec<Expr>> {
        let mut args = Vec::new();
        if !self.eat(&Tok::RParen) {
            loop {
                args.push(self.inner_expr()?);
                if self.eat(&Tok::Comma) {
                    if *self.peek() == Tok::RParen {
                        self.no_trailing_comma("arguments");
                        self.bump();
                        break;
                    }
                    continue;
                }
                self.expect(Tok::RParen, "`,` or `)`")?;
                break;
            }
        }
        Ok(args)
    }

    /// L0216: parameters and arguments separate their items with commas
    /// and end at `)`, as a `use` list does (LN-394): one spelling of each
    /// call. Reported at the comma, which was just read; parsing goes on.
    fn no_trailing_comma(&mut self, what: &str) {
        let span = self.prev_span();
        self.diags.push(
            Diagnostic::error(
                "L0216",
                span,
                format!("a list of {what} has no trailing comma"),
            )
            .with_help("remove the comma before `)`: `f(a, b)`"),
        );
    }

    /// `Type { field := value, ... }` after the type name (R87).
    fn record_literal(&mut self, ty: Name) -> PResult<Expr> {
        self.expect(Tok::LBrace, "`{`")?;
        let saved = self.no_record;
        self.no_record = false;
        let mut fields = Vec::new();
        while !matches!(self.peek(), Tok::RBrace | Tok::Eof) {
            let name = match self.name("a field name") {
                Ok(n) => n,
                Err(()) => {
                    self.no_record = saved;
                    return Err(());
                }
            };
            if self
                .expect(Tok::Assign, "`:=` after the field name")
                .is_err()
            {
                self.no_record = saved;
                return Err(());
            }
            let init = match self.init() {
                Ok(i) => i,
                Err(()) => {
                    self.no_record = saved;
                    return Err(());
                }
            };
            let span = name.span.to(init.span());
            if !self.eat(&Tok::Comma) {
                if *self.peek() == Tok::RBrace {
                    self.diags.push(
                        Diagnostic::error("L0602", init.span(), "missing trailing comma")
                            .with_help("every field ends with `,`, including the last"),
                    );
                } else {
                    self.no_record = saved;
                    self.error_expected("`,`");
                    return Err(());
                }
            }
            fields.push(FieldInit { name, init, span });
        }
        self.no_record = saved;
        let close = self.expect(Tok::RBrace, "`}`")?;
        Ok(Expr {
            id: crate::ast::NodeId::NONE,
            span: ty.span.to(close),
            kind: ExprKind::RecordLit { ty, fields, close },
        })
    }

    fn primary_base(&mut self) -> PResult<Expr> {
        let start = self.span();
        let negated = std::mem::take(&mut self.negating);
        match self.peek().clone() {
            Tok::Keyword(Kw::Null) => {
                self.bump();
                Ok(Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Null,
                    span: start,
                })
            }
            Tok::Int(s) => {
                self.bump();
                let s = self.whole_literal(s, negated, start);
                Ok(Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Int(s),
                    span: start,
                })
            }
            Tok::Keyword(Kw::First) => self.first_position(start),
            Tok::Keyword(Kw::Last) => self.last_position(start),
            Tok::Keyword(Kw::True) | Tok::Keyword(Kw::False) => {
                let value = self.at_kw(Kw::True);
                self.bump();
                Ok(Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Bool(value),
                    span: start,
                })
            }
            Tok::Bits(v) => {
                self.bump();
                Ok(Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Bits(v),
                    span: start,
                })
            }
            Tok::Decimal(s) => {
                self.bump();
                Ok(Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Decimal(s),
                    span: start,
                })
            }
            Tok::Float(s) => self.float_literal(start, s),
            Tok::Str(_) | Tok::Holes(_) => self.text_literal(),
            Tok::LParen => {
                self.bump();
                let mut inner = self.inner_expr()?;
                let end = self.expect(Tok::RParen, "`)`")?;
                Ok(Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: std::mem::replace(&mut inner.kind, ExprKind::Null),
                    span: start.to(end),
                })
            }
            Tok::Ident(_) => self.identifier(start),
            _ => {
                self.error_expected("an expression");
                Err(())
            }
        }
    }

    /// (Split out of `primary_base`, so a nested expression costs the
    /// recursion a small frame in a debug build.)
    #[inline(never)]
    fn first_position(&mut self, start: Span) -> PResult<Expr> {
        self.bump();
        match self.last_of.last() {
            Some(Some(_)) => Ok(Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::First,
                span: start,
            }),
            Some(None) => {
                self.diags.push(
                    Diagnostic::error(
                        "L0826",
                        start,
                        "`first` is a position, so it can't be a view's length",
                    )
                    .with_help(
                        "use it in the view's start; the length is a count: `x[first + at__count_i .. first + at__count_i + (WIDTH__COUNT_I - 1__count_i)]`",
                    ),
                );
                Err(())
            }
            // LN-1013: `first` is the first position of every array, an
            // `index`, so it stands anywhere a position does: `at__index_i
            // - first` is how far a position is from it, a count, and
            // `first + k__count_i` the position k after it.
            None => Ok(Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::First,
                span: start,
            }),
        }
    }

    /// (Split out of `primary_base`, so a nested expression costs the
    /// recursion a small frame in a debug build.)
    #[inline(never)]
    fn last_position(&mut self, start: Span) -> PResult<Expr> {
        self.bump();
        match self.last_of.last() {
            Some(Some(length)) => Ok(Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Last {
                    length: Box::new(length.clone()),
                },
                span: start,
            }),
            Some(None) => {
                self.diags.push(
                    Diagnostic::error(
                        "L0826",
                        start,
                        "`last` is a position, so it can't be a view's length",
                    )
                    .with_help(
                        "use it in the view's start, `x[last - 3__count_i .. last]`, or run to the end with `x[first + i .. last]`",
                    ),
                );
                Err(())
            }
            None => {
                self.diags.push(
                    Diagnostic::error(
                        "L0826",
                        start,
                        "`last` is used only inside an index or a view's start",
                    )
                    .with_help(
                        "write it in the brackets of the array it belongs to, `x[last]` or `x[last - 1__count_i]`; elsewhere, the last position is `x.capacity() - 1`",
                    ),
                );
                Err(())
            }
        }
    }

    /// LN-1343, LN-1403: a whole number written in decimal is at most
    /// 2^127 - 1, or 2^127 straight after a unary `-` (the least whole
    /// number); one beyond 64 bits is a 128-bit one. One beyond 128 bits
    /// is L0106 when checking, never a stop when the program runs; it is
    /// read as `0` so nothing else reports it.
    fn whole_literal(&mut self, digits: Num, negated: bool, span: Span) -> Num {
        const LEAST: u128 = 1 << 127;
        let plain = digits.replace('_', "");
        // Not digits alone (`1f`): the lexer has reported it already.
        if !plain.bytes().all(|b| b.is_ascii_digit()) {
            return digits;
        }
        let fits = match plain.parse::<u128>() {
            Ok(v) => v < LEAST || (negated && v == LEAST),
            Err(_) => false,
        };
        if fits {
            return digits;
        }
        self.diags.push(
            Diagnostic::error(
                "L0106",
                span,
                format!(
                    "`{}` is beyond the largest whole number",
                    crate::lexer::grouped(&digits.replace('_', ""), 3)
                ),
            )
            .with_help(
                "a whole number is at most 128 bits: -170_141_183_460_469_231_731_687_303_715_884_105_728 to 170_141_183_460_469_231_731_687_303_715_884_105_727 (LN-1343, LN-1403); a larger quantity needs a larger unit (`kilometres` for `metres`), or a float (`_f`)",
            ),
        );
        Num {
            digits: "0".to_string(),
            unit: digits.unit,
        }
    }

    /// (Split out of `primary_base`, so a nested expression costs the
    /// recursion a small frame in a debug build.)
    #[inline(never)]
    fn float_literal(&mut self, start: Span, mut s: Num) -> PResult<Expr> {
        self.bump();
        if crate::floats::literal(&s).is_none() {
            self.diags.push(
                Diagnostic::error(
                    "L0106",
                    start,
                    "this float literal has no binary64 value: it is too large, or so near zero that it would become 0",
                )
                .with_help("a float is at most about 1.8 * 10^308 in size, and the smallest that isn't zero is about 4.9 * 10^-324"),
            );
            s.digits = "0.0".to_string();
        }
        Ok(Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Float {
                digits: s,
                single: false,
            },
            span: start,
        })
    }

    /// A hole's call, element, or field of one (LN-1240), `text` as written
    /// at `at`: lexed and parsed as an expression on its own, its places
    /// moved to where it stands in the literal.
    fn hole_expr(&mut self, text: &str, at: Span, file: u16) -> PResult<Expr> {
        let mut diags = Vec::new();
        let mut toks = crate::lexer::lex(text, &mut diags, &mut Vec::new());
        let place = |s: &mut Span| {
            s.col += at.col - 1;
            s.end_col += at.col - 1;
            s.line = at.line;
            s.end_line = at.line;
            s.file = file;
        };
        for t in &mut toks {
            place(&mut t.span);
        }
        for d in &mut diags {
            place(&mut d.span);
        }
        let mut sub = Parser::new(&toks);
        sub.max_nesting = self.max_nesting;
        sub.max_operators = self.max_operators;
        let parsed = sub.expr();
        let leftover = parsed.is_ok() && !matches!(sub.peek(), Tok::Eof);
        diags.append(&mut sub.diags);
        self.qualified.append(&mut sub.qualified);
        // A diagnostic that leaves an expression (L0301) is reported, and
        // the expression goes on to the checker, as anywhere else.
        let failed = leftover;
        self.diags.append(&mut diags);
        if leftover {
            self.diags.push(Diagnostic::error(
                "L0115",
                at,
                format!("`{{{text}}}` is not a name, a field, an element, or a call"),
            ));
        }
        match parsed {
            Ok(e) if !failed => Ok(e),
            _ => Err(()),
        }
    }

    /// (Split out of `primary_base`, so a nested expression costs the
    /// recursion a small frame in a debug build.)
    #[inline(never)]
    fn text_literal(&mut self) -> PResult<Expr> {
        let (literal, span) = self.joined_literal();
        let start = span;
        let pieces = match literal {
            Tok::Str(s) => {
                return Ok(Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Str(s),
                    span,
                })
            }
            Tok::Holes(pieces) => pieces,
            _ => unreachable!("a text literal"),
        };
        // Each hole is a name, or a field path over one (LN-253), with the
        // name of a bakery format after a colon (LN-484).
        let file = start.file;
        let path = |segments: Vec<(String, Span)>| -> Expr {
            let mut value: Option<Expr> = None;
            for (text, mut span) in segments {
                span.file = file;
                let name = Name {
                    id: crate::ast::NodeId::NONE,
                    norm: text.to_ascii_lowercase(),
                    text,
                    span,
                };
                value = Some(match value {
                    None => Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Name(name),
                        span,
                    },
                    Some(base) => Expr {
                        id: crate::ast::NodeId::NONE,
                        span: base.span.to(span),
                        kind: ExprKind::Field {
                            base: Box::new(base),
                            field: name,
                        },
                    },
                });
            }
            value.expect("a hole has a name")
        };
        let format_of = |text: String, mut span: Span| {
            span.file = file;
            Box::new(crate::ast::HoleFormat {
                name: Name {
                    id: crate::ast::NodeId::NONE,
                    norm: text.to_ascii_lowercase(),
                    text,
                    span,
                },
                format: None,
                convert: None,
            })
        };
        let mut parts = Vec::new();
        for piece in pieces {
            parts.push(match piece {
                LexPart::Text(t) => HolePart::Text(t),
                // `{xs__count_i.length}` is a length, not a field (LN-1240), in the
                // spelling before LN-006, which then says so (L0240).
                LexPart::Hole(segments)
                    if segments
                        .iter()
                        .skip(1)
                        .any(|(t, _)| t.eq_ignore_ascii_case("length")) =>
                {
                    let at = segments[0].1;
                    let text = segments
                        .iter()
                        .map(|(t, _)| t.as_str())
                        .collect::<Vec<_>>()
                        .join(".");
                    HolePart::Value(self.hole_expr(&text, at, file)?)
                }
                LexPart::Hole(segments) => HolePart::Value(path(segments)),
                LexPart::Formatted(segments, (text, span)) => {
                    HolePart::Formatted(path(segments), format_of(text, span))
                }
                LexPart::Expr(text, at, format) => {
                    let value = self.hole_expr(&text, at, file)?;
                    match format {
                        Some((name, span)) => HolePart::Formatted(value, format_of(name, span)),
                        None => HolePart::Value(value),
                    }
                }
            });
        }
        Ok(Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Holes { parts, cap: None },
            span: start,
        })
    }

    /// (Split out of `primary_base`, so a nested expression costs the
    /// recursion a small frame in a debug build.)
    #[inline(never)]
    fn identifier(&mut self, start: Span) -> PResult<Expr> {
        let mut name = self.name("a name")?;
        // `parsing::f(x)`: a name qualified by its module (LN-006).
        if *self.peek() == Tok::PathSep {
            let mut path = vec![name];
            while self.eat(&Tok::PathSep) {
                path.push(self.name("the name of an imported item, after `::`")?);
            }
            name = path.pop().expect("an item after `::`");
            self.qualified.push((path, name.clone()));
        }
        if *self.peek() == Tok::LBrace && !self.no_record {
            return self.record_literal(name);
        }
        if self.eat(&Tok::LParen) {
            let args = self.call_args()?;
            let end = self.prev_span();
            return Ok(Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Call { callee: name, args },
                span: start.to(end),
            });
        }
        if self.at_named_bracket() {
            let base = Expr {
                id: crate::ast::NodeId::NONE,
                span: name.span,
                kind: ExprKind::Name(name),
            };
            return self.named_bracket(base);
        }
        if *self.peek() == Tok::LBracket {
            let mut indices: Vec<Expr> = Vec::new();
            let mut view = None;
            while *self.peek() == Tok::LBracket || self.comma_index {
                let of = if indices.is_empty() {
                    Expr {
                        id: crate::ast::NodeId::NONE,
                        span: name.span,
                        kind: ExprKind::Name(name.clone()),
                    }
                } else {
                    Expr {
                        id: crate::ast::NodeId::NONE,
                        span: start.to(self.prev_span()),
                        kind: ExprKind::Index {
                            base: name.clone(),
                            indices: indices.clone(),
                        },
                    }
                };
                let (index, tail) = self.bracket(of)?;
                if tail.is_some() {
                    let rows = indices.clone();
                    let array = name.clone();
                    let rest = self.view_rest(&|ix| {
                        let mut all = rows.clone();
                        all.extend(ix);
                        Expr {
                            id: crate::ast::NodeId::NONE,
                            span: array.span,
                            kind: ExprKind::Index {
                                base: array.clone(),
                                indices: all,
                            },
                        }
                    })?;
                    view = Some((index, tail, rest));
                    break;
                }
                indices.push(index);
            }
            let end = self.prev_span();
            let base = if indices.is_empty() {
                Expr {
                    id: crate::ast::NodeId::NONE,
                    span: name.span,
                    kind: ExprKind::Name(name),
                }
            } else {
                Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Index {
                        base: name,
                        indices,
                    },
                    span: start.to(end),
                }
            };
            return Ok(match view {
                Some((first, tail, rest)) => self.make_view(base, first, tail, rest),
                None => base,
            });
        }
        Ok(Expr {
            id: crate::ast::NodeId::NONE,
            span: name.span,
            kind: ExprKind::Name(name),
        })
    }

    #[allow(dead_code)]
    fn lookahead_is(&self, n: usize, t: &Tok) -> bool {
        self.peek_at(n) == t
    }
}

/// L0111: Lane has no `++` or `--` (LN-316); `place` is what it changes.
fn no_increment(at: Span, sign: &str, place: &str) -> Diagnostic {
    Diagnostic::error(
        "L0111",
        at,
        format!("Lane has no `{sign}{sign}`: a change is an assignment (LN-316)"),
    )
    .with_help(format!(
        "write `{place} := {place} {sign} 1__{};`",
        one_unit(place)
    ))
}

/// The unit and letter a `1` added to `place` carries (LN-1144): the
/// place's own, `count_i` where its name says none, `count_i` for a
/// position (it moves by a count, LN-1013).
fn one_unit(place: &str) -> String {
    let base = place.split('[').next().unwrap_or(place);
    let name = base.rsplit('.').next().unwrap_or(base);
    let norm = name.to_ascii_lowercase();
    let unit = crate::names::unit(&norm).unwrap_or("");
    let plain = unit.strip_suffix("_n").unwrap_or(unit);
    match crate::names::number_unit(plain) {
        Some("index") | None => "count_i".to_string(),
        Some(_) => plain.to_string(),
    }
}

/// Dimension names for fix-its, when the program gives none (R56).
const DIMENSION_EXAMPLES: [&str; 7] = ["x", "y", "z", "t", "u", "v", "w"];

/// L0638: a one-dimensional array's dimension has no name (R56).
/// L0221: dimensions written in one bracket with commas, the form before
/// LN-1656; the help writes them one bracket each, as `parts` gives them
/// (`x: 140`, `y: first + j`, `x:`).
fn one_bracket_each(at: Span, array: &str, parts: &[String]) -> Diagnostic {
    let brackets: String = parts.iter().map(|p| format!("[{p}]")).collect();
    Diagnostic::error(
        "L0221",
        at,
        "each dimension is written in its own bracket (R56, LN-1656)",
    )
    .with_help(format!(
        "write `{array}{brackets}`: one bracket per dimension, each named"
    ))
}

fn one_dimension_named(array: &Name, dim: &Name, size: &Expr, p: &Parser) -> Diagnostic {
    Diagnostic::error(
        "L0638",
        dim.span,
        format!(
            "`{}` has one dimension, which has no name (R56)",
            array.text
        ),
    )
    .with_help(format!(
        "write `{}[{}]`; only arrays of two or more dimensions name them",
        array.text,
        p.text_of(size.span)
    ))
}

/// `use` anywhere but the top of a file (R26).
/// The arms of `on compare(a, b)`, `above`, `overlap` and `below`, are
/// the members of the language's `compare_outcome` (`process::RECIPE`):
/// each keeps its text as written, for messages, and names its member.
/// Anything else is left as written, for the checker to report (L0880).
fn compare_labels(branches: &mut [OnBranch]) {
    for b in branches {
        for l in &mut b.labels {
            if let OnLabel::Member(m) = l {
                if COMPARE_ARMS.contains(&m.norm.as_str()) {
                    m.norm = format!("{}__compare_outcome", m.norm);
                }
            }
        }
    }
}

/// The arms of `on compare(a, b)`, in the order of `compare_outcome`.
pub const COMPARE_ARMS: [&str; 3] = ["above", "overlap", "below"];

fn misplaced_use(span: Span) -> Diagnostic {
    Diagnostic::error(
        "L0840",
        span,
        "`use` lines come first in a file, before everything else",
    )
    .with_help("move this line to the top of the file; there are no conditional imports")
}
