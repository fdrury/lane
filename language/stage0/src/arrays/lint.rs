//! The lints that suggest an array operation for a loop that does one
//! (LN-597, LN-598): warnings, never errors, with the replacement written
//! from the loop's own names.
//!
//! - **L0927**, element by element: a counted loop, `start c if
//!   c.restarts() < N { a[first + c.restarts()] := ...; restart c; }`, whose
//!   one statement stores an element of an array from elements of arrays at
//!   the same position, single values, and the operators that work on
//!   arrays. It is `a[first .. first + N - 1__count_i] := ...;`, each array read as a view.
//! - **L0928**, a reduction: a for-each over an array (or nested ones over
//!   its rows), or a counted loop, whose one statement adds each element to
//!   a total, counts the elements equal to a value, keeps the largest or
//!   the smallest, or folds flags with `and` or `or`: `.sum()`,
//!   `.count_of(v)`, `.maximum()`, `.minimum()`, `.all_of(true)`,
//!   `.any_of(true)`.
//!
//! A loop is flagged only when the array form gives the same results:
//! nothing else in the body, no early exit, no element read at another
//! position, the counter used only as a position, and nothing but the
//! target (or total) changed. Counter variables (`i := i + 1__count_i;`) are not
//! read yet (LN-683).

use super::elementwise;
use crate::ast::*;
use crate::diag::Diagnostic;
use crate::typed::{elements, Table};
use crate::types::Type;
use crate::units::show;

/// The warnings for `program`, whose types are known.
pub fn lint(program: &Program) -> Vec<Diagnostic> {
    let mut l = Lint {
        table: &program.typed,
        diags: Vec::new(),
    };
    for item in &program.items {
        if let Item::Function(f) = item {
            l.block(&f.body);
        }
    }
    l.diags
}

struct Lint<'t> {
    table: &'t Table,
    diags: Vec<Diagnostic>,
}

/// What a reduction loop does with each element.
enum Fold {
    Sum,
    Count(String),
    Most(&'static str),
    All,
    Any,
}

impl Lint<'_> {
    fn block(&mut self, b: &Block) {
        for s in &b.stmts {
            self.stmt(s);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                ..
            } => {
                let flagged = match each {
                    Some(fe) => self.for_each(s, name, fe, default.as_ref()),
                    None => self.counted(s, name, arms, default.as_ref()),
                };
                if !flagged {
                    for arm in arms {
                        self.block(&arm.body);
                    }
                    if let Some(d) = default {
                        self.block(d);
                    }
                }
            }
            StmtKind::On { branches, .. } => {
                for b in branches {
                    self.block(&b.body);
                }
            }
            _ => {}
        }
    }

    /// `start c for item in array { <one fold of item>; restart c; } end
    /// c`, or for-eaches nested over the rows of an array.
    fn for_each(&mut self, s: &Stmt, c: &Name, fe: &ForEach, body: Option<&Block>) -> bool {
        let Some((elem, dims)) = elements(self.table.ty(&fe.array)) else {
            return false;
        };
        if mentions_restarts(body, &c.norm) {
            return false;
        }
        let Some(body) = body else { return false };
        let Some(one) = only_statement(body, c) else {
            return false;
        };
        // Nested for-eaches over each row's elements.
        let (item, one, depth) = match &one.kind {
            StmtKind::Context {
                name: inner,
                each: Some(inner_fe),
                default: Some(inner_body),
                arms,
                ..
            } if arms.is_empty()
                && matches!(&inner_fe.array.kind, ExprKind::Name(n) if n.norm == fe.item.norm) =>
            {
                match only_statement(inner_body, inner) {
                    Some(st) => (&inner_fe.item, st, 2),
                    None => return false,
                }
            }
            _ => (&fe.item, one, 1),
        };
        // Each item is one element, not a row.
        if dims.len() != depth {
            return false;
        }
        let Some((acc, fold)) = fold_of(one, &item.norm) else {
            return false;
        };
        let fits = match fold {
            Fold::Sum | Fold::Most(_) => elem == Type::Whole,
            Fold::All | Fold::Any => elem == Type::Flag,
            Fold::Count(ref v) => v != "true" || elem == Type::Flag,
        };
        if !fits {
            return false;
        }
        if acc.norm == fe.item.norm || mentions(&fe.array, &acc.norm) {
            return false;
        }
        self.reduction(s, &acc, fold, &show(&fe.array));
        true
    }

    /// `start c if c.restarts() < N { <one statement at first +
    /// c.restarts()>; restart c; } end c;`.
    fn counted(&mut self, s: &Stmt, c: &Name, arms: &[Branch], default: Option<&Block>) -> bool {
        let ([arm], None) = (arms, default) else {
            return false;
        };
        let ExprKind::Binary {
            op: BinOp::Lt,
            lhs,
            rhs,
        } = &arm.cond.kind
        else {
            return false;
        };
        if !matches!(&lhs.kind, ExprKind::Restarts(n) if n.norm == c.norm)
            || mentions_restarts_expr(rhs, &c.norm)
        {
            return false;
        }
        let Some(one) = only_statement(&arm.body, c) else {
            return false;
        };
        // After `first +`, a chain of `+` and `-` reads on (LN-1655,
        // LN-1691); only another operator is grouped.
        let count = match &rhs.kind {
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub,
                ..
            } => show(rhs),
            ExprKind::Binary { .. } => format!("({})", show(rhs)),
            _ => show(rhs),
        };
        let view = |a: &str| format!("{a}[first .. first + {count} - 1__count_i]");
        // A reduction of the elements at the counter.
        let table = self.table;
        let element = |e: &Expr| at_counter(e, &c.norm).filter(|_| elements(table.ty(e)).is_none());
        if let StmtKind::Assign { target, value } = &one.kind {
            if let (
                ExprKind::Name(acc),
                ExprKind::Binary {
                    op: BinOp::Add,
                    lhs: l,
                    rhs: r,
                },
            ) = (&target.kind, &value.kind)
            {
                let other = match (&l.kind, &r.kind) {
                    (ExprKind::Name(a), _) if a.norm == acc.norm => Some(&**r),
                    (_, ExprKind::Name(a)) if a.norm == acc.norm => Some(&**l),
                    _ => None,
                };
                if let Some(arr) = other.and_then(element) {
                    if !mentions(other.expect("found"), &acc.norm) {
                        self.reduction(s, acc, Fold::Sum, &view(&arr));
                        return true;
                    }
                }
            }
            // An element stored from elements at the same position.
            if let Some(arr) = element(target) {
                let mut ok = true;
                let rewritten = self.as_views(value, &c.norm, &arr, &count, &mut ok);
                if ok && rewritten.is_some() {
                    let line = format!("{} := {};", view(&arr), rewritten.expect("checked"));
                    self.diags.push(
                        Diagnostic::warning(
                            "L0927",
                            s.span,
                            format!(
                                "`{}` does the same to every element: it is one array operation (LN-597)",
                                c.text
                            ),
                            )
                        .with_help(format!("write `{line}` instead of the loop")),
                    );
                    return true;
                }
            }
        }
        false
    }

    /// The array form of `e`, each element at the counter read as a view
    /// (`None` if nothing is), or `ok` false if `e` can't be one: a call,
    /// `==`, the counter used otherwise, the target read at another place.
    fn as_views(
        &self,
        e: &Expr,
        c: &str,
        target: &str,
        count: &str,
        ok: &mut bool,
    ) -> Option<String> {
        if let Some(arr) = at_counter(e, c) {
            if elements(self.table.ty(e)).is_some() {
                *ok = false;
                return None;
            }
            return Some(format!("{arr}[first .. first + {count} - 1__count_i]"));
        }
        match &e.kind {
            ExprKind::Binary { op, lhs, rhs } => {
                if !elementwise(*op) {
                    *ok = false;
                    return None;
                }
                let l = self.as_views(lhs, c, target, count, ok);
                let r = self.as_views(rhs, c, target, count, ok);
                if l.is_none() && r.is_none() {
                    return None;
                }
                let side = |x: Option<String>, e: &Expr| {
                    let t = x.unwrap_or_else(|| show(e));
                    if matches!(e.kind, ExprKind::Binary { .. }) {
                        format!("({t})")
                    } else {
                        t
                    }
                };
                Some(format!("{} {} {}", side(l, lhs), op.symbol(), side(r, rhs)))
            }
            ExprKind::Unary { op, operand } => {
                let inner = self.as_views(operand, c, target, count, ok)?;
                let word = match op {
                    UnOp::Neg => "-",
                    UnOp::Not => "not ",
                };
                Some(format!("{word}{inner}"))
            }
            _ => {
                // A single value: no counter, no element of the target, no
                // call (a function applied to each element is `.each`).
                if mentions_restarts_expr(e, c) || mentions(e, target) || has_call(e) {
                    *ok = false;
                }
                None
            }
        }
    }

    fn reduction(&mut self, s: &Stmt, acc: &Name, fold: Fold, array: &str) {
        let a = &acc.text;
        let line = match fold {
            Fold::Sum => format!("{a} := {a} + {array}.sum();"),
            Fold::Count(v) => format!("{a} := {a} + {array}.count_of({v});"),
            Fold::Most(m) => format!("{a} := {m}({a}, {array}.{m}()) (a minimum or maximum is null for an empty array, LN-593)"),
            Fold::All => format!("{a} := {a} and {array}.all_of(true);"),
            Fold::Any => format!("{a} := {a} or {array}.any_of(true);"),
        };
        self.diags.push(
            Diagnostic::warning(
                "L0928",
                s.span,
                format!("this loop reduces `{array}` into `{a}`: it is one reduction (LN-598)"),
            )
            .with_help(format!("write `{line}` instead of the loop")),
        );
    }
}

/// The one statement of a loop's body before its `restart c;`.
fn only_statement<'b>(body: &'b Block, c: &Name) -> Option<&'b Stmt> {
    match body.stmts.as_slice() {
        [one, Stmt {
            kind: StmtKind::Restart { target, cond: None },
            ..
        }] if target.norm == c.norm => Some(one),
        _ => None,
    }
}

/// `acc := acc + item;` and the other folds of one element `item`.
fn fold_of<'s>(s: &'s Stmt, item: &str) -> Option<(Name, Fold)> {
    let is_item = |e: &Expr| matches!(&e.kind, ExprKind::Name(n) if n.norm == item);
    match &s.kind {
        StmtKind::Assign { target, value } => {
            let ExprKind::Name(acc) = &target.kind else {
                return None;
            };
            let ExprKind::Binary { op, lhs, rhs } = &value.kind else {
                return None;
            };
            let is_acc = |e: &Expr| matches!(&e.kind, ExprKind::Name(n) if n.norm == acc.norm);
            let pair = (is_acc(lhs) && is_item(rhs)) || (is_item(lhs) && is_acc(rhs));
            if !pair {
                return None;
            }
            let fold = match op {
                BinOp::Add => Fold::Sum,
                BinOp::And => Fold::All,
                BinOp::Or => Fold::Any,
                _ => return None,
            };
            Some((acc.clone(), fold))
        }
        // `start t if <test of item> { <one store>; leave t; } end t;`.
        StmtKind::Context {
            name,
            each: None,
            arms,
            default: None,
            ..
        } => {
            let [arm] = arms.as_slice() else { return None };
            let [store, Stmt {
                kind: StmtKind::Leave { target, cond: None },
                ..
            }] = arm.body.stmts.as_slice()
            else {
                return None;
            };
            if target.norm != name.norm {
                return None;
            }
            let StmtKind::Assign {
                target: t,
                value: v,
            } = &store.kind
            else {
                return None;
            };
            let ExprKind::Name(acc) = &t.kind else {
                return None;
            };
            let is_acc = |e: &Expr| matches!(&e.kind, ExprKind::Name(n) if n.norm == acc.norm);
            // A count: `n := n + 1__count_i;` when the item equals a value.
            let counted = matches!(&v.kind, ExprKind::Binary { op: BinOp::Add, lhs, rhs }
                if is_acc(lhs) && matches!(&rhs.kind, ExprKind::Int(s) if s == "1"));
            if counted {
                let value = match &arm.cond.kind {
                    _ if is_item(&arm.cond) => "true".to_string(),
                    ExprKind::Binary {
                        op: BinOp::Eq,
                        lhs,
                        rhs,
                    } if is_item(lhs) && !mentions(rhs, item) && !mentions(rhs, &acc.norm) => {
                        show(rhs)
                    }
                    ExprKind::Binary {
                        op: BinOp::Eq,
                        lhs,
                        rhs,
                    } if is_item(rhs) && !mentions(lhs, item) && !mentions(lhs, &acc.norm) => {
                        show(lhs)
                    }
                    _ => return None,
                };
                return Some((acc.clone(), Fold::Count(value)));
            }
            // The largest or smallest: `best := item;` when it is beyond.
            if is_item(v) {
                if let ExprKind::Binary { op, lhs, rhs } = &arm.cond.kind {
                    let most = match (op, is_item(lhs) && is_acc(rhs), is_acc(lhs) && is_item(rhs))
                    {
                        (BinOp::Gt, true, _) | (BinOp::Lt, _, true) => "maximum",
                        (BinOp::Lt, true, _) | (BinOp::Gt, _, true) => "minimum",
                        _ => return None,
                    };
                    return Some((acc.clone(), Fold::Most(most)));
                }
            }
            None
        }
        _ => None,
    }
}

/// The array `x` when `e` is `x[first + c.restarts()]`, a one-dimensional
/// element at the counter.
fn at_counter(e: &Expr, c: &str) -> Option<String> {
    let ExprKind::Index { base, indices } = &e.kind else {
        return None;
    };
    let [i] = indices.as_slice() else { return None };
    let ExprKind::Binary {
        op: BinOp::Add,
        lhs,
        rhs,
    } = &i.kind
    else {
        return None;
    };
    let at = matches!(lhs.kind, ExprKind::First)
        && matches!(&rhs.kind, ExprKind::Restarts(n) if n.norm == c);
    at.then(|| base.text.clone())
}

/// Whether `e` names `norm` anywhere.
fn mentions(e: &Expr, norm: &str) -> bool {
    let mut found = false;
    visit(e, &mut |x| match &x.kind {
        ExprKind::Name(n) | ExprKind::Index { base: n, .. } if n.norm == norm => found = true,
        _ => {}
    });
    found
}

fn mentions_restarts_expr(e: &Expr, c: &str) -> bool {
    let mut found = false;
    visit(e, &mut |x| {
        if matches!(&x.kind, ExprKind::Restarts(n) if n.norm == c) {
            found = true;
        }
    });
    found
}

fn mentions_restarts(b: Option<&Block>, c: &str) -> bool {
    let Some(b) = b else { return false };
    let mut found = false;
    for s in &b.stmts {
        if let StmtKind::Assign { target, value } = &s.kind {
            found |= mentions_restarts_expr(target, c) || mentions_restarts_expr(value, c);
        }
    }
    found
}

fn has_call(e: &Expr) -> bool {
    let mut found = false;
    visit(e, &mut |x| {
        if matches!(x.kind, ExprKind::Call { .. } | ExprKind::MethodCall { .. }) {
            found = true;
        }
    });
    found
}

/// Call `f` on `e` and every expression inside it.
fn visit(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match &e.kind {
        ExprKind::Index { indices, .. } => indices.iter().for_each(|i| visit(i, f)),
        ExprKind::Call { args, .. } => args.iter().for_each(|a| visit(a, f)),
        ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. }
        | ExprKind::Transposed { base, .. }
        | ExprKind::Field { base, .. }
        | ExprKind::Unary { operand: base, .. }
        | ExprKind::IsNull { value: base, .. }
        | ExprKind::Convert { value: base, .. }
        | ExprKind::RangeCheck { value: base, .. }
        | ExprKind::Last { length: base } => visit(base, f),
        ExprKind::Binary { lhs, rhs, .. } => {
            visit(lhs, f);
            visit(rhs, f);
        }
        ExprKind::Element { base, indices } => {
            visit(base, f);
            indices.iter().for_each(|i| visit(i, f));
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            visit(receiver, f);
            args.iter().for_each(|a| visit(a, f));
        }
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            visit(base, f);
            visit(start, f);
            if let Some(l) = length {
                visit(l, f);
            }
            for p in rest {
                visit(&p.start, f);
                if let Some(l) = p.count() {
                    visit(l, f);
                }
            }
        }
        ExprKind::Holes { parts, .. } => HolePart::values(parts).for_each(|h| visit(h, f)),
        _ => {}
    }
}
