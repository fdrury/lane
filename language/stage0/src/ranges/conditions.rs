//! Conditions the checker proves always true or always false (R100,
//! LN-1488): L0728.
//!
//! Every condition that chooses a path is read where it is tested, with
//! what is known there: an arm's (`if`, `else if`, a loop's `start ...
//! if`, tested again on every pass), and a guard's (`leave`, `restart`,
//! `return ... if`). Each part of an `and` or `or` is read with the parts
//! before it known (true before an `and`'s next part, false before an
//! `or`'s), as they are when it runs. A part is constant when:
//!
//! - it is `true` or `false`;
//! - both sides are the same whole number, character, or text, written
//!   the same way with no call (`n__count_i == n__count_i`);
//! - it compares a remainder with its divisor (`x rem d` or `x mod d`
//!   against `d`, with `d` at least 1): the remainder is always below;
//! - the intervals of its sides (R98, 5.2a) can't overlap the way it
//!   asks, or must (`i > 20` with `i` 0 to 9); or the relations the
//!   ranges keep show it (`i < n` inside `if i < n`).
//!
//! Intervals hold for every pass of every loop: a context's
//! `restarts()` reaches one more than the most it has at a `restart`, so
//! `loop_x.restarts() < N` on a loop's own start line is never constant.
//!
//! A routine is read on its own: by its parameters' declared ranges, its
//! `-- requires`, and its body, not by what its callers happen to pass (an
//! array parameter's sizes, or a relation between parameters, found at
//! every call), as GNATprove reads a subprogram by its contract. A test
//! is then dead in every program that calls the routine, and its fix is
//! in the routine.
//!
//! A comparison that reads only constants and literals, with a named
//! constant among them (`if WIDTH__COUNT_I > 80__count_i`), is a choice of
//! configuration, not a test, and is left alone: it is what DO-178C calls
//! deactivated code rather than dead code, and GNAT likewise keeps quiet
//! about a test of a constant. A value from outside the program enters
//! with its raw range (R100), so the test that validates it is never
//! constant.

use std::collections::HashMap;

use super::relations::Term;
use super::{show_iv, shown, Bound, Fa, Fact};
use crate::ast::*;
use crate::diag::Diagnostic;
use crate::names;
use crate::units::show;

thread_local! {
    static ALLOWED_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Let conditions the checker proves constant through on this thread: for
/// the random programs, which test that the engines agree, and whose
/// conditions are random (`fuzz::oracle`).
#[cfg(test)]
pub fn allow_constant_conditions_here(on: bool) {
    ALLOWED_HERE.with(|a| a.set(on));
}

impl<'p> Fa<'p, '_> {
    /// L0728 for each condition, or part of one, that is always true or
    /// always false where it is tested.
    pub(super) fn decide_conditions(&mut self) -> Vec<Diagnostic> {
        if self.conds.is_empty() || ALLOWED_HERE.with(|a| a.get()) {
            return Vec::new();
        }
        // What the routine itself states, not what its callers pass: an
        // array parameter's sizes, and relations between parameters, found
        // at every call, are left out (see the module comment). The
        // `range ?` locals are calculated again without its callers'
        // sizes, and put back after.
        let saved = (
            self.r.clone(),
            self.frozen.clone(),
            self.notes.clone(),
            self.failures.len(),
            self.diags.len(),
        );
        let sized = self.vars.iter().any(|v| v.is_param && v.rank > 0);
        self.modular.set(true);
        self.ub_cache.borrow_mut().clear();
        if sized {
            for v in self.calc_vars() {
                self.r[v] = None;
            }
            self.solve();
        }
        let conds = std::mem::take(&mut self.conds);
        let mut out = Vec::new();
        for (cond, facts) in &conds {
            // A narrowing's compares (`narrow.rs`) are the compiler's,
            // made with the value's span, and its outcome's every member
            // has a branch (R81): an impossible one is no dead test.
            if matches!(&cond.kind, ExprKind::Binary { lhs, .. } if lhs.span == cond.span) {
                continue;
            }
            let own: Vec<Fact<'p>> = facts
                .iter()
                .filter(|f| match &f.bound {
                    // A relation about a nullable value (`t.find(p)`'s
                    // result ends inside `t`) holds only once the value
                    // is present, which this reading doesn't track: it
                    // is left out, so `t.used() == 0` before the null
                    // test isn't read as always false.
                    Bound::Lin(r) | Bound::Moved(r) => {
                        !r.why.contains("at every call")
                            && !r.lin.terms.iter().any(|(t, _)| match t {
                                Term::Var(v) => names::unit(&self.vars[*v].name.norm)
                                    .and_then(names::nullable_base)
                                    .is_some(),
                                _ => false,
                            })
                    }
                    _ => true,
                })
                .cloned()
                .collect();
            self.condition(cond, &own, &mut out);
        }
        self.conds = conds;
        self.modular.set(false);
        let (r, frozen, notes, failures, diags) = saved;
        self.r = r;
        self.frozen = frozen;
        self.notes = notes;
        self.failures.truncate(failures);
        self.diags.truncate(diags);
        self.ub_cache.borrow_mut().clear();
        out.sort_by_key(|d| (d.span.file, d.span.line, d.span.col));
        out.dedup_by_key(|d| (d.span.file, d.span.line, d.span.col));
        out
    }

    /// Reports the constant parts of `c`, each read with what is known
    /// where it runs.
    fn condition(&self, c: &'p Expr, facts: &[Fact<'p>], out: &mut Vec<Diagnostic>) {
        match &c.kind {
            ExprKind::Binary {
                op: op @ (BinOp::And | BinOp::Or),
                ..
            } => {
                let and = *op == BinOp::And;
                let mut at = facts.to_vec();
                for o in c.operands() {
                    self.condition(o, &at, out);
                    let mut new = Vec::new();
                    self.facts_of(o, and, &mut new);
                    self.add_facts(new, &mut at);
                }
            }
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => self.condition(operand, facts, out),
            _ => {
                if let Some((value, why)) = self.truth(c, facts) {
                    let word = if value { "true" } else { "false" };
                    let help = if value {
                        "a test that always passes is dead code (R100): remove it and keep what it guards, or correct it if it was meant to test something else"
                    } else {
                        "a test that never passes is dead code (R100): remove it and what only it reaches, or correct it if it was meant to test something else"
                    };
                    out.push(
                        Diagnostic::error(
                            "L0728",
                            c.span,
                            format!("`{}` is always {word} here: {why}", shown(c)),
                        )
                        .with_help(help),
                    );
                }
            }
        }
    }

    /// Whether `c`, a condition with no `and`, `or`, or `not` at its top,
    /// is always true or always false here, and why.
    fn truth(&self, c: &Expr, facts: &[Fact<'p>]) -> Option<(bool, String)> {
        match &c.kind {
            ExprKind::Bool(b) => Some((*b, format!("it is the literal `{b}`"))),
            ExprKind::Binary { op, lhs, rhs }
                if matches!(
                    op,
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne
                ) =>
            {
                self.compared(*op, lhs, rhs, facts)
            }
            _ => None,
        }
    }

    fn compared(
        &self,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        facts: &[Fact<'p>],
    ) -> Option<(bool, String)> {
        // A choice of configuration (see the module comment).
        let mut named = false;
        if self.configured(lhs, &mut named) && self.configured(rhs, &mut named) && named {
            return None;
        }
        // The same value on both sides.
        if show(lhs) == show(rhs) && !has_call(lhs) && self.plain_value(lhs, facts) {
            let value = matches!(op, BinOp::Eq | BinOp::Le | BinOp::Ge);
            return Some((value, format!("both sides are `{}`", show(lhs))));
        }
        // A remainder against its divisor: always below it. With the
        // remainder on the left, `<`, `<=`, and `!=` hold and `>`, `>=`,
        // and `==` never do; mirrored with it on the right.
        for (r, d, left) in [(lhs, rhs, true), (rhs, lhs, false)] {
            if let Some(why) = self.remainder_below(r, d, facts) {
                let value = match op {
                    BinOp::Ne => true,
                    BinOp::Lt | BinOp::Le => left,
                    BinOp::Gt | BinOp::Ge => !left,
                    _ => false,
                };
                return Some((value, why));
            }
        }
        // The intervals.
        if let (Some(a), Some(b)) = (self.eval(lhs, facts), self.eval(rhs, facts)) {
            let apart = a.hi < b.lo || b.hi < a.lo;
            let one = a.lo == a.hi && b.lo == b.hi && a.lo == b.lo;
            let verdict = match op {
                BinOp::Lt if a.hi < b.lo => Some(true),
                BinOp::Lt if a.lo >= b.hi => Some(false),
                BinOp::Le if a.hi <= b.lo => Some(true),
                BinOp::Le if a.lo > b.hi => Some(false),
                BinOp::Gt if a.lo > b.hi => Some(true),
                BinOp::Gt if a.hi <= b.lo => Some(false),
                BinOp::Ge if a.lo >= b.hi => Some(true),
                BinOp::Ge if a.hi < b.lo => Some(false),
                BinOp::Eq if one => Some(true),
                BinOp::Eq if apart => Some(false),
                BinOp::Ne if apart => Some(true),
                BinOp::Ne if one => Some(false),
                _ => None,
            };
            if let Some(value) = verdict {
                let side = |e: &Expr, iv| {
                    if matches!(e.kind, ExprKind::Int(_)) {
                        None
                    } else {
                        Some(format!("`{}` is {}", show(e), show_iv(iv)))
                    }
                };
                let parts: Vec<String> =
                    [side(lhs, a), side(rhs, b)].into_iter().flatten().collect();
                let why = if parts.is_empty() {
                    "both sides are numbers".to_string()
                } else {
                    parts.join(" and ")
                };
                return Some((value, why));
            }
        }
        // The relations (`i < n` inside `if i < n`).
        let none = HashMap::new();
        let rel = |op: BinOp| self.rel_compare(op, lhs, rhs, &none, facts);
        let (yes, no) = match op {
            BinOp::Lt => (rel(BinOp::Lt), rel(BinOp::Ge)),
            BinOp::Le => (rel(BinOp::Le), rel(BinOp::Gt)),
            BinOp::Gt => (rel(BinOp::Gt), rel(BinOp::Le)),
            BinOp::Ge => (rel(BinOp::Ge), rel(BinOp::Lt)),
            BinOp::Eq => (rel(BinOp::Eq), rel(BinOp::Lt).or_else(|| rel(BinOp::Gt))),
            _ => (rel(BinOp::Lt).or_else(|| rel(BinOp::Gt)), rel(BinOp::Eq)),
        };
        if let Some(why) = yes {
            return Some((true, why));
        }
        no.map(|why| (false, why))
    }

    /// `r` is `x rem d` or `x mod d` with `d` written as `divisor` is, and
    /// `d` is at least 1 here: the remainder is always below `d`. Why, if
    /// so.
    fn remainder_below(&self, r: &Expr, divisor: &Expr, facts: &[Fact<'p>]) -> Option<String> {
        let ExprKind::Binary {
            op: BinOp::Rem | BinOp::Mod,
            rhs: d,
            ..
        } = &r.kind
        else {
            return None;
        };
        if show(d) != show(divisor) || has_call(d) {
            return None;
        }
        let iv = self.eval(d, facts)?;
        if iv.lo < 1 {
            return None;
        }
        let value = if matches!(d.kind, ExprKind::Int(_)) {
            String::new()
        } else {
            format!(" ({})", show_iv(iv))
        };
        Some(format!(
            "`{}` is always below `{}`{value}: a remainder is smaller than its divisor",
            shown(r),
            show(d),
        ))
    }

    /// Does `e` read only constants and literals (a constant array's
    /// capacity included)? `named` is set when it reads a named constant.
    fn configured(&self, e: &Expr, named: &mut bool) -> bool {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) => true,
            ExprKind::Name(n) => {
                let constant = match self.var_of(n) {
                    Some(v) => self.vars[v].is_const && self.const_of(n).is_some(),
                    None => !self.g.mutable(&n.norm) && self.const_of(n).is_some(),
                };
                *named |= constant;
                constant
            }
            ExprKind::Length { .. } | ExprKind::DimLength { .. } => {
                let fixed = self.eval(e, &[]).is_some_and(|iv| iv.lo == iv.hi);
                *named |= fixed;
                fixed
            }
            ExprKind::Unary { operand, .. } => self.configured(operand, named),
            ExprKind::Binary { .. } => e.operands().iter().all(|o| self.configured(o, named)),
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.configured(value, named)
            }
            _ => false,
        }
    }

    /// Is `e` a value equal to itself whenever it is read twice: a whole
    /// number, a character, or text (not a float, which may be NaN)?
    fn plain_value(&self, e: &Expr, facts: &[Fact<'p>]) -> bool {
        if self.eval(e, facts).is_some() {
            return true;
        }
        let name = match &e.kind {
            ExprKind::Name(n) | ExprKind::Index { base: n, .. } => n,
            _ => return false,
        };
        matches!(names::unit(&name.norm), Some("character" | "text"))
    }
}

/// Does `e` call anything (whose result may differ from one call to the
/// next)?
fn has_call(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call { .. } | ExprKind::MethodCall { .. } => true,
        ExprKind::Unary { operand, .. } => has_call(operand),
        ExprKind::Binary { lhs, rhs, .. } => has_call(lhs) || has_call(rhs),
        ExprKind::Index { indices, .. } => indices.iter().any(has_call),
        ExprKind::Element { base, indices } => has_call(base) || indices.iter().any(has_call),
        ExprKind::Field { base, .. }
        | ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. } => has_call(base),
        ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => has_call(value),
        _ => false,
    }
}
