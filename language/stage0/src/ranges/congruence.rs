//! Congruences (prover phase 2; design notes 5.2a): what a whole number
//! is modulo a stride, `x ≡ r (mod m)`, Granger's domain, as Frama-C's
//! EVA keeps beside its intervals. `m = 0` means `x = r` exactly; `m = 1`
//! means nothing is known.
//!
//! A local's congruence is the join over its stores (its initializer and
//! every assignment), reading itself as it stands, until it settles: `i :=
//! 0`, then `i := i + 2` gives `i ≡ 0 (mod 2)`. A parameter's is the join
//! over every call's argument, when every call is seen (as its sizes and
//! relations are). A constant's is its value.
//!
//! Used where a remainder is taken by a constant that divides the stride:
//! `x rem 2` of an even `x` at least 0 is `0`, so a check or a contract
//! that needs it (`-- requires (length rem 2) == 0`) is shown.

use std::collections::HashMap;

use super::{Dest, Fa};
use crate::ast::*;

/// `x ≡ r (mod m)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cong {
    pub m: i128,
    pub r: i128,
}

/// The greatest common divisor; `None` if it is 2^127, which no `i128`
/// holds (two 128-bit bounds' difference, LN-1403).
fn gcd(a: i128, b: i128) -> Option<i128> {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    i128::try_from(a).ok()
}

impl Cong {
    pub const TOP: Cong = Cong { m: 1, r: 0 };

    pub fn exact(k: i128) -> Cong {
        Cong { m: 0, r: k }
    }

    fn norm(self) -> Cong {
        if self.m == 0 {
            self
        } else {
            Cong {
                m: self.m,
                r: self.r.rem_euclid(self.m),
            }
        }
    }

    pub fn join(self, o: Cong) -> Cong {
        let m = gcd(self.m, o.m).and_then(|g| gcd(g, self.r.checked_sub(o.r)?));
        match m {
            Some(m) => Cong { m, r: self.r }.norm(),
            None => Cong::TOP,
        }
    }

    /// A sum beyond 128 bits says nothing.
    fn add(self, o: Cong) -> Cong {
        match (gcd(self.m, o.m), self.r.checked_add(o.r)) {
            (Some(m), Some(r)) => Cong { m, r }.norm(),
            _ => Cong::TOP,
        }
    }

    fn scale(self, k: i128) -> Cong {
        match (
            k.checked_abs().and_then(|a| self.m.checked_mul(a)),
            self.r.checked_mul(k),
        ) {
            (Some(m), Some(r)) => Cong { m, r }.norm(),
            _ => Cong::TOP,
        }
    }

    /// The remainder by `d > 0`, when the stride decides it.
    pub fn rem(self, d: i128) -> Option<i128> {
        if d <= 0 || (self.m != 0 && self.m % d != 0) {
            return None;
        }
        Some(self.r.rem_euclid(d))
    }
}

impl Fa<'_, '_> {
    /// The congruence of an expression, from its variables'.
    pub(super) fn cong_of(&self, e: &Expr) -> Cong {
        self.cong_or_none(e).unwrap_or(Cong::TOP)
    }

    /// `None` while a variable it reads has no store counted yet (the
    /// bottom of the fixed point).
    fn cong_or_none(&self, e: &Expr) -> Option<Cong> {
        if let Some(k) = self.fold(e) {
            return Some(Cong::exact(k));
        }
        Some(match &e.kind {
            ExprKind::Name(n) => match self.var_of(n) {
                Some(v) => return self.congs.get(v).copied().unwrap_or(Some(Cong::TOP)),
                None => Cong::TOP,
            },
            ExprKind::Binary { op, lhs, rhs } => match op {
                // A chain from the highest of its nodes that folds (or its
                // left end), in a loop (LN-758).
                BinOp::Add => {
                    let (base, nodes) = e.chain();
                    let folds = self
                        .folding_prefix(base, &nodes)
                        .filter(|&i| i + 1 < nodes.len());
                    let (mut acc, from) = match folds {
                        Some(i) => (self.cong_or_none(nodes[i])?, i + 1),
                        None => (self.cong_or_none(base)?, 0),
                    };
                    for n in &nodes[from..] {
                        if let ExprKind::Binary { rhs, .. } = &n.kind {
                            acc = acc.add(self.cong_or_none(rhs)?);
                        }
                    }
                    acc
                }
                BinOp::Sub => self
                    .cong_or_none(lhs)?
                    .add(self.cong_or_none(rhs)?.scale(-1)),
                BinOp::Mul => match (self.fold(lhs), self.fold(rhs)) {
                    (Some(k), _) => self.cong_or_none(rhs)?.scale(k),
                    (_, Some(k)) => self.cong_or_none(lhs)?.scale(k),
                    _ => Cong::TOP,
                },
                _ => Cong::TOP,
            },
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => self.cong_or_none(operand)?.scale(-1),
            ExprKind::RangeCheck { value, .. } => return self.cong_or_none(value),
            _ => Cong::TOP,
        })
    }

    /// Every local's congruence, from its stores, to a fixed point: from
    /// nothing upward, each store's congruence joined in, reading the
    /// current ones. Joins only make a stride smaller, so it settles; one
    /// still moving after a few rounds is given up (nothing known).
    pub(super) fn solve_congruences(&mut self) {
        let n = self.vars.len();
        let mut stores: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (s, site) in self.sites.iter().enumerate() {
            if let Dest::Var(v) = site.dest {
                if !site.aggregate && self.vars[v].rank == 0 {
                    stores[v].push(s);
                }
            }
        }
        self.congs = vec![None; n];
        for v in 0..n {
            if self.vars[v].is_param {
                self.congs[v] = Some(self.param_cong(v));
            } else if stores[v].is_empty() || !self.term_var(v) {
                self.congs[v] = Some(Cong::TOP);
            }
        }
        for _ in 0..8 {
            let mut changed = false;
            for v in 0..n {
                if self.vars[v].is_param || stores[v].is_empty() || !self.term_var(v) {
                    continue;
                }
                let mut acc: Option<Cong> = None;
                for &s in &stores[v] {
                    if let Some(c) = self.cong_or_none(self.sites[s].value) {
                        acc = Some(acc.map_or(c, |a| a.join(c)));
                    }
                }
                if acc != self.congs[v] {
                    self.congs[v] = acc;
                    changed = true;
                }
            }
            if !changed {
                // A store never counted (it reads only what has none):
                // nothing is known.
                for c in &mut self.congs {
                    c.get_or_insert(Cong::TOP);
                }
                return;
            }
        }
        // Not settled: nothing is known of the locals stored.
        for v in 0..n {
            if !self.vars[v].is_param && !stores[v].is_empty() {
                self.congs[v] = Some(Cong::TOP);
            }
        }
    }

    /// A parameter's congruence, from every call (`Globals::param_congs`).
    fn param_cong(&self, v: usize) -> Cong {
        self.g
            .param_congs
            .get(&self.fnorm)
            .and_then(|ps| ps.get(v).copied().flatten())
            .unwrap_or(Cong::TOP)
    }

    /// The congruence of a proof line's expression, each name in `sub`
    /// standing for its expression here.
    pub(super) fn sub_cong(&self, e: &Expr, sub: &HashMap<String, &Expr>) -> Cong {
        match &e.kind {
            ExprKind::Name(n) => match sub.get(&n.norm) {
                Some(a) => self.cong_of(a),
                None if self.var_of(n).is_some() => self.cong_of(e),
                None => self
                    .g
                    .consts
                    .get(&n.norm)
                    .and_then(|k| k.to_i128())
                    .map_or(Cong::TOP, Cong::exact),
            },
            _ if sub.is_empty() => self.cong_of(e),
            _ => Cong::TOP,
        }
    }
}
