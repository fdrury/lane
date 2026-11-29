//! R108: number literals appear only where a number is being named or
//! sized. They are allowed in
//! - a constant's initializer (`constant LETTERS__COUNT_I := 26;`, list
//!   items and record fields included);
//! - a range's bounds (`range 0 .. 255`);
//! - array, text, and collection sizes and capacities (`[1000]`), in
//!   declarations, parameters, and record fields;
//! - recipes (unit factors and offsets, sizes, ranges).
//!
//! Anywhere else in an expression only `0` and `1` are allowed, so `-1`
//! and `-0` too (a minus before an allowed literal). Every other number is
//! a named constant (L0851). Characters and text are not numbers and are
//! allowed anywhere. Decided edge cases (design notes 5.1):
//! - `requires` and `ensures` are expressions like any other: a bound in a
//!   contract restates a size or limit, so it names it;
//! - a view's start and length are expressions read when the program runs
//!   (`line__text[first + 6 .. first + 12]` names both), not declared sizes;
//! - `context_x.restarts() < 10` names its bound;
//! - bit-pattern literals are numbers written in hex or binary: a mask's
//!   meaning is what its name says (`LOW_BYTE__BITS32 := 0xFF`), so only
//!   the patterns 0 and 1 are allowed in an expression;
//! - `parse_integer()` takes no base (it reads decimal), so there is no
//!   base to exempt.

use crate::ast::*;
use crate::diag::Diagnostic;

/// Report every number literal outside the places R108 allows, in the
/// program's own items (recipes allow numbers throughout, and imported
/// items were checked in their modules).
pub fn check(items: &[Item]) -> Vec<Diagnostic> {
    let mut c = Checker {
        diags: Vec::new(),
        whole_init: false,
    };
    for item in items {
        match item {
            Item::Decl(d) => c.decl(d),
            Item::Function(f) => c.function(f),
            _ => {}
        }
    }
    c.diags
}

/// R108 in one expression: a view's end (LN-010), which the parser reads
/// and turns into the view's length, so the walk below never sees it.
pub fn in_expr(e: &Expr) -> Vec<Diagnostic> {
    let mut c = Checker {
        diags: Vec::new(),
        whole_init: false,
    };
    c.expr(e, None);
    c.diags
}

struct Checker {
    diags: Vec<Diagnostic>,
    /// Inside a whole-number variable's value (LN-994).
    whole_init: bool,
}

/// The unit and representation part a suggested constant takes from the
/// value beside the literal: `__METRES_I` beside `d__metres_i`.
fn suggested_suffix(near: Option<&Expr>) -> String {
    let from_name = |n: &Name| -> Option<String> {
        let (_, unit) = n.norm.split_once("__")?;
        let unit = unit.trim_end_matches("_queue").trim_end_matches("_set");
        if unit.ends_with("_i") || unit.starts_with("bits") {
            Some(unit.to_ascii_uppercase())
        } else {
            None
        }
    };
    let found = near.and_then(|e| match &e.kind {
        ExprKind::Name(n) => from_name(n),
        ExprKind::Index { base, .. } => from_name(base),
        ExprKind::Call { callee, .. } => from_name(callee),
        ExprKind::Field { field, .. } => from_name(field),
        _ => None,
    });
    found.unwrap_or_else(|| "COUNT_I".to_string())
}

/// `0xFF` as written in a message: hex, grouped by fours (R105).
fn show_bits(v: u64) -> String {
    let hex = format!("{v:X}");
    let mut groups: Vec<String> = Vec::new();
    let bytes = hex.as_bytes();
    let mut end = bytes.len();
    while end > 0 {
        let start = end.saturating_sub(4);
        groups.push(hex[start..end].to_string());
        end = start;
    }
    groups.reverse();
    format!("0x{}", groups.join("_"))
}

impl Checker {
    fn decl(&mut self, d: &Decl) {
        // Sizes and ranges allow numbers; so does a constant's whole
        // initializer, which is where a number gets its name.
        if let (false, Some(init)) = (d.is_const, &d.init) {
            // A whole-number variable's binary or hex value (LN-994) is
            // named as a whole-number constant of its unit.
            let name = Expr::new(ExprKind::Name(d.name.clone()), d.name.span);
            let whole =
                crate::names::unit(&d.name.norm).and_then(crate::names::letter) == Some('i');
            self.whole_init = whole;
            self.init(init, whole.then_some(&name));
            self.whole_init = false;
        }
    }

    fn function(&mut self, f: &Function) {
        for e in f.requires.iter().chain(&f.ensures).chain(&f.decreases) {
            self.expr(e, None);
        }
        // The depth of `-- recursion <= N;` names its number as a range's
        // bound does: it may be written.
        self.block(&f.body);
    }

    fn block(&mut self, b: &Block) {
        for p in &b.proofs {
            self.expr(&p.expr, None);
        }
        for s in &b.stmts {
            self.stmt(s);
        }
    }

    fn init(&mut self, init: &Init, near: Option<&Expr>) {
        match init {
            Init::Expr(e) => self.expr(e, near),
            Init::List { items, .. } => {
                for i in items {
                    self.init(i, near);
                }
            }
            Init::Fill { value, .. } => self.expr(value, near),
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => {
                self.expr(target, None);
                self.expr(value, Some(target));
            }
            StmtKind::AssignList { target, init } => {
                self.expr(target, None);
                self.init(init, Some(target));
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => self.expr(e, None),
            StmtKind::Return { value, cond } => {
                if let Some(e) = value {
                    self.expr(e, None);
                }
                if let Some(c) = cond {
                    self.expr(c, None);
                }
            }
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                if let Some(c) = cond {
                    self.expr(c, None);
                }
            }
            StmtKind::Context {
                each,
                arms,
                default,
                ..
            } => {
                if let Some(fe) = each {
                    self.expr(&fe.array, None);
                }
                for arm in arms {
                    self.expr(&arm.cond, None);
                    self.block(&arm.body);
                }
                if let Some(d) = default {
                    self.block(d);
                }
            }
            StmtKind::On {
                value, branches, ..
            } => {
                self.expr(value, None);
                for b in branches {
                    self.block(&b.body);
                }
            }
        }
    }

    fn literal(&mut self, e: &Expr, shown: String, near: Option<&Expr>) {
        let suffix = suggested_suffix(near);
        let suffix = if shown.starts_with("0x") && !suffix.starts_with("BITS") && !self.whole_init {
            "BITS32".to_string()
        } else {
            suffix
        };
        self.diags.push(
            Diagnostic::error(
                "L0851",
                e.span,
                format!("`{shown}` is a number in an expression: name it"),
            )
            .with_help(format!(
                "declare it once and use its name, e.g. `constant MEANING__{suffix} := {shown};`, named for what it means; only `0` and `1` are written in expressions (R108)"
            )),
        );
    }

    fn expr(&mut self, e: &Expr, near: Option<&Expr>) {
        match &e.kind {
            ExprKind::Int(s) => {
                if s != "0" && s != "1" {
                    self.literal(e, crate::lexer::show_int(s), near);
                }
            }
            ExprKind::Decimal(s) => {
                let value = s.trim_end_matches('0').trim_end_matches('.');
                if value != "0" && value != "1" && !value.is_empty() {
                    self.literal(e, s.clone(), near);
                }
            }
            // `0.0f` and `1.0f` are written anywhere; any other float is
            // named (R108).
            ExprKind::Float { digits: s, .. } => {
                let value = s.trim_end_matches('0').trim_end_matches('.');
                if value != "0" && value != "1" && !value.is_empty() {
                    self.literal(e, format!("{}f", crate::lexer::show_int(s)), near);
                }
            }
            ExprKind::Bits(v) => {
                if *v > 1 {
                    self.literal(e, show_bits(*v), near);
                }
            }
            ExprKind::Bool(_)
            | ExprKind::Str(_)
            | ExprKind::Holes { .. }
            | ExprKind::Name(_)
            | ExprKind::Restarts(_)
            | ExprKind::Stop { .. }
            | ExprKind::Null
            | ExprKind::First => {}
            ExprKind::Index { indices, .. } => {
                for i in indices {
                    self.expr(i, None);
                }
            }
            ExprKind::Call { args, .. } => {
                for a in args {
                    self.expr(a, None);
                }
            }
            ExprKind::Length { base, .. }
            | ExprKind::DimLength { base, .. }
            | ExprKind::Transposed { base, .. } => self.expr(base, None),
            ExprKind::Unary { operand, .. } => self.expr(operand, near),
            ExprKind::Binary { .. } => {
                // A chain's operands in order, in a loop (LN-758).
                let (base, nodes) = e.chain();
                let mut left = base;
                for (at, n) in nodes.into_iter().enumerate() {
                    let ExprKind::Binary { rhs, .. } = &n.kind else {
                        continue;
                    };
                    if at == 0 {
                        self.expr(base, Some(rhs));
                    }
                    self.expr(rhs, Some(left));
                    left = n;
                }
            }
            ExprKind::Field { base, .. } => self.expr(base, None),
            ExprKind::Element { base, indices } => {
                self.expr(base, None);
                for i in indices {
                    self.expr(i, None);
                }
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                self.expr(receiver, None);
                for a in args {
                    self.expr(a, None);
                }
            }
            ExprKind::RecordLit { fields, .. } => {
                for f in fields {
                    self.init(&f.init, None);
                }
            }
            ExprKind::IsNull { value, .. } => self.expr(value, None),
            // `last` holds the array's `.capacity()`, filled in by the parser.
            ExprKind::Last { .. } => {}
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                // A length is worked out from the view's start and end
                // (LN-010), whose numbers the parser checked (`in_expr`).
                let _ = length;
                self.expr(base, None);
                self.expr(start, None);
                for part in rest {
                    self.expr(&part.start, None);
                }
            }
            ExprKind::Named { base, parts } => {
                self.expr(base, None);
                for part in parts {
                    for e in part.exprs() {
                        self.expr(e, None);
                    }
                }
            }
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.expr(value, near)
            }
        }
    }
}
