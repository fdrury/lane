//! Relational facts (prover phase 2; design notes 5.2a, R110). The
//! intervals of `ranges.rs` know each value alone. These rules know how
//! values relate: `i < n`, `n <= line.capacity()`, `start + length <=
//! input.capacity()`, so a check that needs a relation between two values is
//! proved, as the octagons of Astrée and Frama-C's EVA do and as SPARK's
//! provers do through their verification conditions.
//!
//! **The domain.** A relation is a linear form over *terms* that is at
//! most 0: `Σ cᵢ·tᵢ + k <= 0`. A term is a local whole number (or a
//! parameter, or a constant), a context's `restarts()`, an array's
//! `.capacity()` or `.used()`, `argument(v).capacity()`, or `argument_count()`.
//! Difference bounds (`x - y <= c`, Miné's DBMs) are the common case and
//! octagons (`±x ± y <= c`) a special one; a relation of three terms, such
//! as a view's `start + length <= input.capacity()`, is kept too.
//!
//! **Where relations come from.** A condition or guard (`i < n` relates
//! `i` and `n` when `n` is a term), a declaration or assignment `x := e`
//! (with `e` linear in terms: `x = e`), a callee's `-- ensures` after its
//! call (LN-600), `find` and `index_of` (below the receiver's length), a
//! for-each's pass number (below its array's length), a loop's written
//! `-- invariant` (checked when its block starts), `-- requires` at entry,
//! and the relations every call of a function passes it (below).
//! A store into a variable ends every relation that reads it.
//!
//! **How a goal is shown.** To show `g <= m`, a relation `r` with a term
//! of `g` (same sign, whole multiple) is used to eliminate that term:
//! `g = (g - λr) + λr <= g - λr`, since `λ >= 0` and `r <= 0`. Elimination
//! repeats, up to a depth of 4 and a fixed number of steps (R110: the same
//! answer on every machine, as SPARK's `--steps`), and whatever terms are
//! left are bounded by their intervals. The proof is a sum of relations
//! with whole multipliers, Farkas's form, which is what the certificate
//! format's `sum(...)` step will hold (prover proposal 5.2). Closure à la
//! Floyd-Warshall (DBMs, octagons) finds the same chains of differences;
//! the bounded search also follows relations of three terms, and stays
//! cheap because each point has few facts.
//!
//! **Relations from callers.** The sizes of an array parameter already
//! come from every call (EVA's whole-program view). In the same way, for a
//! function every call of which is seen (not a module's public one, and
//! not named as a value), each relation between two of its whole-number
//! parameters, a parameter and an array parameter's length, or a parameter
//! and `argument_count()`, that holds at every call holds at its entry.

use std::collections::HashMap;
use std::rc::Rc;

use super::{
    show, shown, Big, Bound, ContractEntry, ContractKind, Fa, Fact, FnSig, Iv, LoopBound, PTerm,
    Rel, Report, Subject, UnboundedLoop, ARGUMENTS,
};

/// Relations keep `i128` coefficients and constants: one of `2^100` or
/// more in size is unbounded to them, as an interval's bound of `INF` is
/// to the intervals. A 128-bit value's bound beyond it is unbounded here,
/// so no relation is drawn from it (LN-1403).
pub(super) const INF: i128 = 1 << 100;

fn add_b(a: i128, b: i128) -> i128 {
    if a.unsigned_abs() >= INF as u128 {
        return a.signum() * INF;
    }
    if b.unsigned_abs() >= INF as u128 {
        return b.signum() * INF;
    }
    (a + b).clamp(-INF, INF)
}

fn mul_b(a: i128, b: i128) -> i128 {
    if a == 0 || b == 0 {
        return 0;
    }
    let sign = a.signum() * b.signum();
    if a.unsigned_abs() >= INF as u128 || b.unsigned_abs() >= INF as u128 {
        return sign * INF;
    }
    match a.checked_mul(b) {
        Some(p) => p.clamp(-INF, INF),
        None => sign * INF,
    }
}

/// An interval's bound as the relations hold it: `INF` in size if it is
/// that large or larger.
fn small(b: Big) -> i128 {
    match b.to_i128() {
        Some(v) if v.unsigned_abs() < INF as u128 => v,
        _ if b.is_negative() => -INF,
        _ => INF,
    }
}
use crate::ast::*;

/// A value a relation can name (see the module comment).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Term {
    /// A local whole number, parameter, or constant.
    Var(usize),
    /// A context's `restarts()`.
    Restarts(usize),
    /// A local array's (first) `.capacity()`; `ARGUMENTS`: `argument_count()`.
    Len(usize),
    /// A local array's `.used()`, at most its length.
    Size(usize),
    /// `argument(v).capacity()`, `v` a local whole number.
    ArgLen(usize),
}

impl Term {
    /// Does the term read a variable `stored` says was stored?
    pub(super) fn reads(self, stored: &dyn Fn(usize) -> bool) -> bool {
        match self {
            Term::Var(v) | Term::Len(v) | Term::Size(v) | Term::ArgLen(v) => {
                v != ARGUMENTS && stored(v)
            }
            Term::Restarts(_) => false,
        }
    }
}

/// `Σ cᵢ·tᵢ + k`, terms sorted, no zero coefficient.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(super) struct Lin {
    pub terms: Vec<(Term, i128)>,
    pub k: i128,
}

impl Lin {
    pub fn konst(k: i128) -> Lin {
        Lin {
            terms: Vec::new(),
            k,
        }
    }

    pub fn term(t: Term) -> Lin {
        Lin {
            terms: vec![(t, 1)],
            k: 0,
        }
    }

    /// `self + m·o`.
    pub fn plus(&self, o: &Lin, m: i128) -> Lin {
        let mut terms: Vec<(Term, i128)> = Vec::with_capacity(self.terms.len() + o.terms.len());
        let (mut i, mut j) = (0, 0);
        while i < self.terms.len() || j < o.terms.len() {
            let a = self.terms.get(i);
            let b = o.terms.get(j);
            match (a, b) {
                (Some(&(ta, ca)), Some(&(tb, cb))) if ta == tb => {
                    let c = add_b(ca, mul_b(m, cb));
                    if c != 0 {
                        terms.push((ta, c));
                    }
                    i += 1;
                    j += 1;
                }
                (Some(&(ta, ca)), Some(&(tb, _))) if ta < tb => {
                    terms.push((ta, ca));
                    i += 1;
                }
                (Some(&(ta, ca)), None) => {
                    terms.push((ta, ca));
                    i += 1;
                }
                (_, Some(&(tb, cb))) => {
                    let c = mul_b(m, cb);
                    if c != 0 {
                        terms.push((tb, c));
                    }
                    j += 1;
                }
                (None, None) => break,
            }
        }
        Lin {
            terms,
            k: add_b(self.k, mul_b(m, o.k)),
        }
    }

    pub fn scaled(&self, m: i128) -> Lin {
        Lin::default().plus(self, m)
    }

    fn usable(&self) -> bool {
        self.k.unsigned_abs() < INF as u128
            && self
                .terms
                .iter()
                .all(|(_, c)| c.unsigned_abs() < INF as u128)
    }
}

/// A relation `lin <= 0` known at a point, and where it comes from, in
/// words for the reports.
#[derive(Debug)]
pub(super) struct Relation {
    pub lin: Lin,
    pub why: String,
}

/// How deep and how long the search for a proof goes (R110: a count of
/// steps, not a time, so every machine gives the same answer).
const DEPTH: u32 = 4;
const STEPS: u32 = 600;

/// A linear value with what is left over as an interval: `lin + rest`.
pub(super) type Linear = (Lin, Iv);

impl<'p> Fa<'p, '_> {
    /// `e` as a linear form over terms, with the parts that aren't terms
    /// (a call, a field, a product of two values) bounded by their
    /// intervals with what is known here.
    pub(super) fn lin_of(&self, e: &Expr, facts: &[Fact]) -> Option<Linear> {
        self.lin_depth(e, facts, 0)
    }

    fn lin_depth(&self, e: &Expr, facts: &[Fact], depth: u32) -> Option<Linear> {
        let opaque = |e: &Expr| self.eval(e, facts).map(|iv| (Lin::default(), iv));
        if depth > 12 {
            return opaque(e);
        }
        if let Some(k) = self.fold(e) {
            return Some((Lin::konst(k), Iv::point(0)));
        }
        match &e.kind {
            ExprKind::First => Some((Lin::default(), Iv::point(0))),
            ExprKind::Name(n) => match self.var_of(n) {
                Some(v) if self.term_var(v) => Some((Lin::term(Term::Var(v)), Iv::point(0))),
                _ => opaque(e),
            },
            ExprKind::Restarts(n) => match self.ctx_of(n) {
                Some(c) => Some((Lin::term(Term::Restarts(c)), Iv::point(0))),
                None => opaque(e),
            },
            ExprKind::Length { base, used } => {
                let term = self.len_term(base, *used);
                match term {
                    Some(t) => Some((Lin::term(t), Iv::point(0))),
                    None if !*used => self.len_lin(base, facts).or_else(|| opaque(e)),
                    None => opaque(e),
                }
            }
            ExprKind::Last { length } => {
                let (l, r) = self.lin_depth(length, facts, depth + 1)?;
                Some((l.plus(&Lin::konst(-1), 1), r))
            }
            ExprKind::Call { callee, args }
                if callee.norm == "argument_count" && args.is_empty() =>
            {
                Some((Lin::term(Term::Len(ARGUMENTS)), Iv::point(0)))
            }
            ExprKind::Binary {
                op: op @ (BinOp::Add | BinOp::Sub),
                lhs,
                rhs,
            } => {
                let (a, ra) = self.lin_depth(lhs, facts, depth + 1)?;
                let (b, rb) = self.lin_depth(rhs, facts, depth + 1)?;
                Some(if *op == BinOp::Add {
                    (a.plus(&b, 1), ra.add(rb))
                } else {
                    (a.plus(&b, -1), ra.sub(rb))
                })
            }
            ExprKind::Binary {
                op: BinOp::Mul,
                lhs,
                rhs,
            } => {
                let (k, x) = match (self.fold(lhs), self.fold(rhs)) {
                    (Some(k), _) => (k, rhs),
                    (_, Some(k)) => (k, lhs),
                    _ => return opaque(e),
                };
                let (l, r) = self.lin_depth(x, facts, depth + 1)?;
                if !r.bounded() && k != 0 {
                    return opaque(e);
                }
                Some((l.scaled(k), r.mul(Iv::point(k))))
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => {
                let (l, r) = self.lin_depth(operand, facts, depth + 1)?;
                Some((l.scaled(-1), r.neg()))
            }
            ExprKind::RangeCheck { value, .. } => self.lin_depth(value, facts, depth + 1),
            _ => opaque(e),
        }
    }

    /// Can a variable be a term: a whole number with a value of its own
    /// (not an array or a collection)?
    pub(super) fn term_var(&self, v: usize) -> bool {
        let var = &self.vars[v];
        var.rank == 0 && !var.coll && !matches!(var.kind, super::VarKind::Plain)
    }

    /// `a.capacity()` (or `.used()`, `used`) as a term: of a local array, or
    /// of `argument(v)`.
    fn len_term(&self, a: &Expr, used: bool) -> Option<Term> {
        match &a.kind {
            ExprKind::Name(n) => {
                // Text's capacity is not its length, and a text whose
                // stores change its length has no term (LN-195); a text
                // that keeps its length, `.used()`, is its length.
                if self.is_text_name(&n.norm) {
                    if !used || self.text_changes(&n.norm) {
                        return None;
                    }
                    return Some(Term::Len(self.var_of(n)?));
                }
                let v = self.var_of(n)?;
                let var = &self.vars[v];
                if var.coll || var.rank == 0 {
                    return None;
                }
                Some(if used { Term::Size(v) } else { Term::Len(v) })
            }
            ExprKind::Call { callee, args } if callee.norm == "argument" && !used => {
                match args.first().map(|x| &x.kind) {
                    Some(ExprKind::Name(n)) => {
                        let v = self.var_of(n)?;
                        self.term_var(v).then_some(Term::ArgLen(v))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The length of an array expression's first dimension, as a linear
    /// form: a local array's or an argument's `.capacity()`, a view's written
    /// length, or what is left after a view's start (`for all`).
    pub(super) fn len_lin(&self, a: &Expr, facts: &[Fact]) -> Option<Linear> {
        match &a.kind {
            ExprKind::Name(_) | ExprKind::Call { .. } => {
                // Text's length is its characters in use (LN-195).
                if let Some(t) = self.len_term(a, self.table.ty(a).is_text()) {
                    return Some((Lin::term(t), Iv::point(0)));
                }
                Some((Lin::default(), self.length(a, facts)))
            }
            ExprKind::Str(s) => Some((Lin::konst(s.len() as i128), Iv::point(0))),
            ExprKind::View {
                base,
                start,
                length,
                ..
            } => match length {
                Some(l) => self.lin_of(l, facts),
                None => {
                    let (whole, rw) = self.len_lin(base, facts)?;
                    let (s, rs) = self.lin_of(start, facts)?;
                    Some((whole.plus(&s, -1), rw.sub(rs)))
                }
            },
            _ => None,
        }
    }

    /// The interval of a term with what is known here.
    pub(super) fn term_iv(&self, t: Term, facts: &[Fact]) -> Iv {
        let full = Iv::full();
        match t {
            Term::Var(v) => self
                .var_iv(v)
                .and_then(|b| self.narrow(Subject::Var(v), b, facts))
                .unwrap_or(full),
            Term::Restarts(c) => self.restarts_iv(c, facts).unwrap_or(full),
            Term::Len(ARGUMENTS) => Iv::new(0, i32::MAX as i128 - 1),
            Term::Len(a) => match self.vars[a].dims.first() {
                Some(Some(n)) => Iv::point(*n),
                _ => self.len_iv(a, 0),
            },
            Term::Size(a) => {
                let len = self.term_iv(Term::Len(a), facts);
                Iv::new(0, len.hi)
            }
            Term::ArgLen(_) => Iv::new(0, crate::process::CHUNK as i128),
        }
    }

    /// A fact as relations `lin <= 0`.
    fn fact_relations(&self, f: &Fact, out: &mut Vec<Rc<Relation>>) {
        if f.stale {
            return;
        }
        let subject = match &f.subject {
            Subject::Var(v) if self.term_var(*v) => Term::Var(*v),
            Subject::Restarts(c) => Term::Restarts(*c),
            Subject::Rel => {
                if let Bound::Lin(r) = &f.bound {
                    out.push(Rc::clone(r));
                }
                return;
            }
            _ => return,
        };
        let (b, shift) = match &f.bound {
            Bound::Expr(b) => (*b, 0),
            Bound::Shifted(b, k) => (*b, *k),
            _ => return,
        };
        let Some((bl, rest)) = self.lin_of(b, &[]) else {
            return;
        };
        let rest = rest.add(Iv::point(shift));
        let s = Lin::term(subject);
        let why = || {
            let name = match subject {
                Term::Var(v) => self.vars[v].name.text.clone(),
                Term::Restarts(c) => format!("{}.restarts()", self.ctxs[c].name.text),
                _ => String::new(),
            };
            let rel = match f.rel {
                Rel::Lt => "<",
                Rel::Le => "<=",
                Rel::Gt => ">",
                Rel::Ge => ">=",
                Rel::Eq => "==",
            };
            let off = match shift {
                0 => String::new(),
                k if k > 0 => format!(" + {k}"),
                k => format!(" - {}", -k),
            };
            format!("`{name} {rel} {}{off}`", show(b))
        };
        // subject - bound <= -gap, or bound - subject <= -gap.
        let mut push = |upper: bool, gap: i128| {
            let lin = if upper {
                if small(rest.hi) >= INF {
                    return;
                }
                s.plus(&bl, -1)
                    .plus(&Lin::konst(add_b(gap, -small(rest.hi))), 1)
            } else {
                if small(rest.lo) <= -INF {
                    return;
                }
                bl.plus(&s, -1)
                    .plus(&Lin::konst(add_b(gap, small(rest.lo))), 1)
            };
            if lin.terms.is_empty() || !lin.usable() {
                return;
            }
            out.push(Rc::new(Relation { lin, why: why() }));
        };
        match f.rel {
            Rel::Lt => push(true, 1),
            Rel::Le => push(true, 0),
            Rel::Gt => push(false, 1),
            Rel::Ge => push(false, 0),
            Rel::Eq => {
                push(true, 0);
                push(false, 0);
            }
        }
    }

    /// Every relation known here, with the ones every term implies: a
    /// `.used()` is at most its `.capacity()`, and a for-each's pass number
    /// is below its array's length.
    fn relations_here(&self, facts: &[Fact], goal: &Lin) -> Vec<Rc<Relation>> {
        let mut out = Vec::new();
        for f in facts {
            self.fact_relations(f, &mut out);
        }
        let mut terms: Vec<Term> = goal.terms.iter().map(|(t, _)| *t).collect();
        for r in &out {
            terms.extend(r.lin.terms.iter().map(|(t, _)| *t));
        }
        terms.sort();
        terms.dedup();
        for t in terms {
            match t {
                Term::Size(a) => out.push(Rc::new(Relation {
                    lin: Lin::term(Term::Size(a)).plus(&Lin::term(Term::Len(a)), -1),
                    why: format!("`{}.used()` is at most its length", self.vars[a].name.text),
                })),
                Term::Restarts(c) => {
                    if let Some(len) = &self.ctxs[c].each_len {
                        out.push(Rc::new(Relation {
                            lin: Lin::term(t).plus(len, -1).plus(&Lin::konst(1), 1),
                            why: format!(
                                "a for-each's `{}.restarts()` is below its array's length",
                                self.ctxs[c].name.text
                            ),
                        }));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The least upper bound the relations show for `goal` (stopping once
    /// it is at most `want`), and the relations used.
    pub(super) fn rel_ub(
        &self,
        goal: &Lin,
        want: i128,
        facts: &[Fact],
    ) -> (i128, Vec<Rc<Relation>>) {
        let rels = self.relations_here(facts, goal);
        self.rel_ub_with(&rels, goal, want, facts)
    }

    /// `rel_ub` with the relations already gathered.
    fn rel_ub_with(
        &self,
        rels: &[Rc<Relation>],
        goal: &Lin,
        want: i128,
        facts: &[Fact],
    ) -> (i128, Vec<Rc<Relation>>) {
        let mut s = Search {
            fa: self,
            facts,
            rels,
            ivs: HashMap::new(),
            steps: 0,
        };
        let mut best = s.interval_ub(goal);
        let mut used: Vec<usize> = Vec::new();
        if best <= want || rels.is_empty() {
            return (best, Vec::new());
        }
        // Shallow proofs first (iterative deepening).
        for depth in 1..=DEPTH {
            let mut u = Vec::new();
            let b = s.search(goal, depth, want, &mut u);
            if b < best {
                best = b;
                used = u;
            }
            if best <= want || s.steps >= STEPS {
                break;
            }
        }
        let used = used.into_iter().map(|i| Rc::clone(&rels[i])).collect();
        (best, used)
    }

    /// Show `value <= limit` by the relations, with a reason, or `None`.
    pub(super) fn rel_le(&self, value: &Linear, limit: i128, facts: &[Fact]) -> Option<String> {
        let (lin, rest) = value;
        if small(rest.hi) >= INF || lin.terms.is_empty() {
            return None;
        }
        let want = add_b(limit, -small(rest.hi));
        let (ub, used) = self.rel_ub(lin, want, facts);
        if ub > want || used.is_empty() {
            return None;
        }
        let whys: Vec<&str> = used.iter().map(|r| r.why.as_str()).collect();
        Some(format!("by {}", dedup_join(&whys)))
    }
}

fn dedup_join(whys: &[&str]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for w in whys {
        if !seen.contains(w) {
            seen.push(w);
        }
    }
    match seen.len() {
        0 => String::new(),
        1 => seen[0].to_string(),
        n => format!("{}, and {}", seen[..n - 1].join(", "), seen[n - 1]),
    }
}

struct Search<'s, 'p, 'g> {
    fa: &'s Fa<'p, 'g>,
    facts: &'s [Fact<'p>],
    rels: &'s [Rc<Relation>],
    ivs: HashMap<Term, Iv>,
    steps: u32,
}

impl Search<'_, '_, '_> {
    fn iv(&mut self, t: Term) -> Iv {
        if let Some(iv) = self.ivs.get(&t) {
            return *iv;
        }
        let iv = self.fa.term_iv(t, self.facts);
        self.ivs.insert(t, iv);
        iv
    }

    /// The goal's bound from its terms' intervals alone.
    fn interval_ub(&mut self, goal: &Lin) -> i128 {
        let mut ub = goal.k;
        for &(t, c) in &goal.terms {
            let iv = self.iv(t);
            let b = if c > 0 { small(iv.hi) } else { small(iv.lo) };
            if b.unsigned_abs() >= INF as u128 {
                return INF;
            }
            ub = add_b(ub, mul_b(c, b));
        }
        ub
    }

    fn search(&mut self, goal: &Lin, depth: u32, want: i128, used: &mut Vec<usize>) -> i128 {
        let mut best = self.interval_ub(goal);
        if best <= want || depth == 0 {
            return best;
        }
        for &(t, c) in &goal.terms {
            for (ri, r) in self.rels.iter().enumerate() {
                let Some(&(_, d)) = r.lin.terms.iter().find(|(u, _)| *u == t) else {
                    continue;
                };
                if (c > 0) != (d > 0) || c % d != 0 {
                    continue;
                }
                self.steps += 1;
                if self.steps > STEPS {
                    return best;
                }
                let next = goal.plus(&r.lin, -(c / d));
                if !next.usable() {
                    continue;
                }
                let mut u = Vec::new();
                let b = self.search(&next, depth - 1, want, &mut u);
                if b < best {
                    best = b;
                    used.clear();
                    used.push(ri);
                    used.extend(u);
                    if best <= want {
                        return best;
                    }
                }
            }
        }
        best
    }
}

impl<'p> Fa<'p, '_> {
    /// Before `x := x + e` (`e` not reading `x`, its unknown part bounded
    /// by its interval): each relation known about `x`, carried across the
    /// store with the old `x` written as the new `x` less `e`. Sound since
    /// nothing else `e` reads is stored; read only by the decision
    /// procedure (`Bound::Moved`), so the fixed rules don't change.
    pub(super) fn moved_relations(
        &self,
        v: usize,
        e: &'p Expr,
        facts: &[Fact<'p>],
    ) -> Vec<Fact<'p>> {
        if !self.term_var(v) || !self.mentions(e, v) {
            return Vec::new();
        }
        let Some((value, rest)) = self.lin_of(e, facts) else {
            return Vec::new();
        };
        let x = Term::Var(v);
        if value.terms.iter().find(|(t, _)| *t == x).map(|(_, c)| *c) != Some(1) || !rest.bounded()
        {
            return Vec::new();
        }
        // `e` without `x`: what the store adds.
        let added = value.plus(&Lin::term(x), -1);
        let name = self.vars[v].name.text.clone();
        let mut rels = Vec::new();
        for f in facts {
            self.fact_relations(f, &mut rels);
        }
        let mut out = Vec::new();
        for r in rels {
            let Some(&(_, c)) = r.lin.terms.iter().find(|(t, _)| *t == x) else {
                continue;
            };
            // c·x_old = c·x_new - c·added - c·r, and -c·r is at least m.
            let m = if c > 0 {
                mul_b(-c, small(rest.hi))
            } else {
                mul_b(-c, small(rest.lo))
            };
            let lin = r.lin.plus(&added, -c).plus(&Lin::konst(m), 1);
            if !lin.usable() || lin.terms.is_empty() {
                continue;
            }
            out.push(Fact {
                subject: Subject::Rel,
                rel: Rel::Le,
                bound: Bound::Moved(Rc::new(Relation {
                    lin,
                    why: format!("{} before `{name} := {}`", r.why, show(e)),
                })),
                stale: false,
            });
        }
        out
    }

    /// The relations a store gives: `x := e`, read right after it. `e`
    /// linear in terms gives `x = e`; a call of a function with an
    /// `-- ensures` about its result gives that line with the arguments
    /// put in (LN-600: a development build checks it at the callee's
    /// `return`, a proven build proves it there); `t.find(p)` gives
    /// `x + p's length <= t.capacity()`.
    pub(super) fn value_facts(&self, v: usize, e: &'p Expr, facts: &mut Vec<Fact<'p>>) {
        if !self.term_var(v) || self.mentions(e, v) {
            return;
        }
        let x = Lin::term(Term::Var(v));
        let name = self.vars[v].name.text.clone();
        let mut out: Vec<Relation> = Vec::new();
        if let Some((l, r)) = self.lin_of(e, facts) {
            if !l.terms.is_empty() {
                let why = format!("`{name} = {}`", show(e));
                if small(r.hi) < INF {
                    out.push(Relation {
                        lin: x.plus(&l, -1).plus(&Lin::konst(-small(r.hi)), 1),
                        why: why.clone(),
                    });
                }
                if small(r.lo) > -INF {
                    out.push(Relation {
                        lin: l.plus(&x, -1).plus(&Lin::konst(small(r.lo)), 1),
                        why,
                    });
                }
            }
        }
        let (callee, args): (&Name, Vec<&Expr>) = match &e.kind {
            ExprKind::Call { callee, args } => (callee, args.iter().collect()),
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => match crate::builtins::Method::find(&method.norm) {
                Some(crate::builtins::Method::Find | crate::builtins::Method::FindLast) => {
                    // The match lies inside the receiver: `x + p <= t.capacity()`
                    // for a pattern of `p` characters (`collections::find`).
                    if let Some((len, r)) = self.len_lin(receiver, facts) {
                        let p = match args.first().map(|a| &a.kind) {
                            Some(ExprKind::Str(s)) => s.len() as i128,
                            _ => 0,
                        };
                        if small(r.lo) > -INF {
                            out.push(Relation {
                                lin: x
                                    .plus(&len, -1)
                                    .plus(&Lin::konst(add_b(p, -small(r.lo))), 1),
                                why: format!(
                                    "`{name}` is where `{}` is found in `{}`, so it ends inside",
                                    args.first().map(show).unwrap_or_default(),
                                    show(receiver)
                                ),
                            });
                        }
                    }
                    (method, Vec::new())
                }
                Some(_) => (method, Vec::new()),
                None => {
                    let mut all: Vec<&Expr> = vec![receiver];
                    all.extend(args.iter());
                    (method, all)
                }
            },
            _ => {
                self.push_relations(out, facts);
                return;
            }
        };
        if let Some((params, Some(result), lines)) = self.g.ensures.get(&callee.norm) {
            let sub: HashMap<&str, &Expr> = params
                .iter()
                .map(|p| p.as_str())
                .zip(args.iter().copied())
                .collect();
            let mut conds: Vec<&Expr> = Vec::new();
            for c in lines {
                split_and(c, &mut conds);
            }
            for c in conds {
                let ExprKind::Binary { op, lhs, rhs } = &c.kind else {
                    continue;
                };
                let Some(rel) = Rel::of(*op) else { continue };
                let is_result =
                    |x: &Expr| matches!(&x.kind, ExprKind::Name(n) if n.norm == *result);
                let (rel, other) = if is_result(lhs) {
                    (rel, &**rhs)
                } else if is_result(rhs) {
                    (rel.flip(), &**lhs)
                } else {
                    continue;
                };
                let Some((l, r)) = self.lin_sub(other, &sub, result, facts, 0) else {
                    continue;
                };
                if l.terms.is_empty() {
                    continue;
                }
                let why = format!("`{}`'s `-- ensures {}` (LN-600)", callee.text, show(c));
                let upper = |gap: i128| Relation {
                    lin: x
                        .plus(&l, -1)
                        .plus(&Lin::konst(add_b(gap, -small(r.hi))), 1),
                    why: why.clone(),
                };
                let lower = |gap: i128| Relation {
                    lin: l.plus(&x, -1).plus(&Lin::konst(add_b(gap, small(r.lo))), 1),
                    why: why.clone(),
                };
                match rel {
                    Rel::Lt if small(r.hi) < INF => out.push(upper(1)),
                    Rel::Le if small(r.hi) < INF => out.push(upper(0)),
                    Rel::Gt if small(r.lo) > -INF => out.push(lower(1)),
                    Rel::Ge if small(r.lo) > -INF => out.push(lower(0)),
                    Rel::Eq if small(r.hi) < INF && small(r.lo) > -INF => {
                        out.push(upper(0));
                        out.push(lower(0));
                    }
                    _ => {}
                }
            }
        }
        self.push_relations(out, facts);
    }

    fn push_relations(&self, out: Vec<Relation>, facts: &mut Vec<Fact<'p>>) {
        for r in out {
            if r.lin.terms.is_empty() || !r.lin.usable() {
                continue;
            }
            facts.push(Fact {
                subject: Subject::Rel,
                rel: Rel::Le,
                bound: Bound::Lin(Rc::new(r)),
                stale: false,
            });
        }
    }

    /// Relations `lin <= 0` as facts, from outside the body (a function's
    /// callers).
    pub(super) fn add_relations(&self, rels: Vec<Relation>, facts: &mut Vec<Fact<'p>>) {
        self.push_relations(rels, facts);
    }

    /// `e`, a proof line's expression over a callee's parameters, as a
    /// linear form over the caller's terms, each parameter standing for
    /// its argument (`sub`); `result` is never read.
    pub(super) fn lin_sub(
        &self,
        e: &Expr,
        sub: &HashMap<&str, &Expr>,
        result: &str,
        facts: &[Fact],
        depth: u32,
    ) -> Option<Linear> {
        if depth > 12 {
            return None;
        }
        match &e.kind {
            ExprKind::Name(n) if n.norm == result => None,
            ExprKind::Name(n) => match sub.get(n.norm.as_str()) {
                Some(a) => self.lin_of(a, facts),
                // A name of the routine being analysed (a parameter, in an
                // `-- ensures` at its `return`), or a constant.
                None if self.var_of(n).is_some() => self.lin_of(e, facts),
                None => self
                    .g
                    .consts
                    .get(&n.norm)
                    .and_then(|k| k.to_i128())
                    .map(|k| (Lin::konst(k), Iv::point(0))),
            },
            ExprKind::Int(_) => self.fold(e).map(|k| (Lin::konst(k), Iv::point(0))),
            ExprKind::Length { base, used } => {
                let ExprKind::Name(n) = &base.kind else {
                    return None;
                };
                let Some(a) = sub.get(n.norm.as_str()) else {
                    return self.var_of(n).and_then(|_| self.lin_of(e, facts));
                };
                // Text's `.used()` is its length (LN-195), a view's too.
                if *used && !self.table.ty(a).is_text() {
                    match self.len_term(a, true) {
                        Some(t) => Some((Lin::term(t), Iv::point(0))),
                        None => Some((Lin::default(), Iv::new(0, self.length(a, facts).hi))),
                    }
                } else {
                    self.len_lin(a, facts)
                }
            }
            ExprKind::Binary {
                op: op @ (BinOp::Add | BinOp::Sub),
                lhs,
                rhs,
            } => {
                let (a, ra) = self.lin_sub(lhs, sub, result, facts, depth + 1)?;
                let (b, rb) = self.lin_sub(rhs, sub, result, facts, depth + 1)?;
                Some(if *op == BinOp::Add {
                    (a.plus(&b, 1), ra.add(rb))
                } else {
                    (a.plus(&b, -1), ra.sub(rb))
                })
            }
            ExprKind::Binary {
                op: BinOp::Mul,
                lhs,
                rhs,
            } => {
                let fold = |x: &Expr| match &x.kind {
                    ExprKind::Int(_) => self.fold(x),
                    ExprKind::Name(n) if !sub.contains_key(n.norm.as_str()) => {
                        self.g.consts.get(&n.norm).and_then(|k| k.to_i128())
                    }
                    _ => None,
                };
                let (k, x) = match (fold(lhs), fold(rhs)) {
                    (Some(k), _) => (k, rhs),
                    (_, Some(k)) => (k, lhs),
                    _ => return None,
                };
                let (l, r) = self.lin_sub(x, sub, result, facts, depth + 1)?;
                if !r.bounded() && k != 0 {
                    return None;
                }
                Some((l.scaled(k), r.mul(Iv::point(k))))
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => {
                let (l, r) = self.lin_sub(operand, sub, result, facts, depth + 1)?;
                Some((l.scaled(-1), r.neg()))
            }
            _ => None,
        }
    }
}

/// The conditions joined by `and` in `c`.
fn split_and<'e>(c: &'e Expr, out: &mut Vec<&'e Expr>) {
    match &c.kind {
        // The operands of a chain, in a loop (LN-758).
        ExprKind::Binary { op: BinOp::And, .. } => {
            for o in c.operands() {
                split_and(o, out);
            }
        }
        _ => out.push(c),
    }
}

impl<'p> Fa<'p, '_> {
    /// The relations a call passes its callee (see the module comment):
    /// for each whole-number parameter, its least bound against each
    /// other parameter, each array parameter's length, and
    /// `argument_count()`, as `x - y <= c`.
    pub(super) fn call_relations(
        &self,
        sig: &FnSig,
        args: &[&'p Expr],
        facts: &[Fact<'p>],
    ) -> Vec<(PTerm, PTerm, i128)> {
        let mut sides: Vec<(PTerm, Linear)> = Vec::new();
        for (k, (p, a)) in sig.params.iter().zip(args).enumerate() {
            if p.whole && p.rank == 0 {
                if let Some(l) = self.lin_of(a, facts) {
                    sides.push((PTerm::Param(k), l));
                }
            } else if p.rank > 0 && p.aggregate {
                if let Some(l) = self.len_lin(a, facts) {
                    sides.push((PTerm::Len(k), l));
                }
            }
        }
        sides.push((
            PTerm::Arguments,
            (Lin::term(Term::Len(ARGUMENTS)), Iv::point(0)),
        ));
        // Only relations that involve a term: an interval alone the
        // callee knows from its declared ranges.
        let mut all = Lin::default();
        for (_, (l, _)) in &sides {
            all = all.plus(l, 1);
        }
        let rels = self.relations_here(facts, &all);
        let mut out = Vec::new();
        for (i, (x, (lx, rx))) in sides.iter().enumerate() {
            if !matches!(x, PTerm::Param(_)) {
                continue;
            }
            for (j, (y, (ly, ry))) in sides.iter().enumerate() {
                if i == j {
                    continue;
                }
                for (a, b, la, lb, ra, rb) in [(*x, *y, lx, ly, rx, ry), (*y, *x, ly, lx, ry, rx)] {
                    if matches!(a, PTerm::Param(_)) && matches!(b, PTerm::Param(_)) && j < i {
                        // Both directions of two parameters, once.
                        continue;
                    }
                    if la.terms.is_empty() && lb.terms.is_empty() {
                        continue;
                    }
                    let goal = la.plus(lb, -1);
                    let extra = add_b(small(ra.hi), -small(rb.lo));
                    if extra.unsigned_abs() >= INF as u128 {
                        continue;
                    }
                    let ub = if goal.terms.is_empty() {
                        goal.k
                    } else {
                        self.rel_ub_with(&rels, &goal, -1, facts).0
                    };
                    let c = add_b(ub, extra);
                    if c.unsigned_abs() < INF as u128 {
                        out.push((a, b, c));
                    }
                }
            }
        }
        out
    }
}

impl Fa<'_, '_> {
    /// `lhs op rhs` by the relations, each name in `sub` standing for its
    /// expression (a contract at a call or at a `return`).
    pub(super) fn rel_compare(
        &self,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        sub: &HashMap<String, &Expr>,
        facts: &[Fact],
    ) -> Option<String> {
        let sub: HashMap<&str, &Expr> = sub.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let (la, ra) = self.lin_sub(lhs, &sub, "", facts, 0)?;
        let (lb, rb) = self.lin_sub(rhs, &sub, "", facts, 0)?;
        let diff = (la.plus(&lb, -1), ra.sub(rb));
        let neg = (diff.0.scaled(-1), diff.1.neg());
        match op {
            BinOp::Lt => self.rel_le(&diff, -1, facts),
            BinOp::Le => self.rel_le(&diff, 0, facts),
            BinOp::Gt => self.rel_le(&neg, -1, facts),
            BinOp::Ge => self.rel_le(&neg, 0, facts),
            BinOp::Eq => {
                let a = self.rel_le(&diff, 0, facts)?;
                let b = self.rel_le(&neg, 0, facts)?;
                Some(format!("{a}; {b}"))
            }
            _ => None,
        }
    }
}

impl Fa<'_, '_> {
    /// A value stored into a range its interval doesn't fit: shown inside
    /// by the relations, on each side the interval doesn't show?
    pub(super) fn rel_store(
        &self,
        value: &Expr,
        facts: &[Fact],
        j: Iv,
        range: Iv,
    ) -> Option<String> {
        let v = self.lin_of(value, facts)?;
        let mut whys = Vec::new();
        if j.hi > range.hi {
            whys.push(self.rel_le(&v, small(range.hi), facts)?);
        }
        if j.lo < range.lo {
            let neg = (v.0.scaled(-1), v.1.neg());
            whys.push(self.rel_le(&neg, small(-range.lo), facts)?);
        }
        (!whys.is_empty()).then(|| whys.join("; "))
    }
}

impl<'p> Fa<'p, '_> {
    /// `lhs rel rhs`, both linear in terms, as relations.
    pub(super) fn cond_relations(&self, lhs: &Expr, rhs: &Expr, rel: Rel, out: &mut Vec<Fact<'p>>) {
        let (Some((la, ra)), Some((lb, rb))) = (self.lin_of(lhs, &[]), self.lin_of(rhs, &[]))
        else {
            return;
        };
        // lhs - rhs rel 0.
        let d = la.plus(&lb, -1);
        let r = ra.sub(rb);
        if d.terms.is_empty() {
            return;
        }
        let why = format!("`{} {} {}`", show(lhs), rel_word(rel), show(rhs));
        let mut rels = Vec::new();
        let mut upper = |gap: i128| {
            if small(r.lo) > -INF {
                // d + r <= -gap, with r at least r.lo: d + r.lo + gap <= 0.
                rels.push(Relation {
                    lin: d.plus(&Lin::konst(add_b(small(r.lo), gap)), 1),
                    why: why.clone(),
                });
            }
        };
        match rel {
            Rel::Lt => upper(1),
            Rel::Le | Rel::Eq => upper(0),
            _ => {}
        }
        match rel {
            Rel::Gt | Rel::Ge | Rel::Eq if small(r.hi) < INF => {
                let gap = if rel == Rel::Gt { 1 } else { 0 };
                rels.push(Relation {
                    lin: d.scaled(-1).plus(&Lin::konst(add_b(gap, -small(r.hi))), 1),
                    why: why.clone(),
                });
            }
            _ => {}
        }
        self.push_relations(rels, out);
    }
}

fn rel_word(rel: Rel) -> &'static str {
    match rel {
        Rel::Lt => "<",
        Rel::Le => "<=",
        Rel::Gt => ">",
        Rel::Ge => ">=",
        Rel::Eq => "==",
    }
}

impl Fa<'_, '_> {
    /// Loops and their measures (LN-012, LN-548): a loop that restarts and
    /// isn't bounded by construction (a for-each, `restarts() < N`, or a
    /// counter, design notes 5.2) needs a `-- decreases` line; each line
    /// written is proved here when it can be.
    pub(super) fn decide_loops(&self, report: &mut Report) {
        let fname = self
            .title
            .split_once(' ')
            .map_or(self.title.clone(), |(_, n)| n.to_string());
        for (c, ctx) in self.ctxs.iter().enumerate() {
            if ctx.each.is_some() || !ctx.restarts.is_empty() {
                report.loops.push(self.loop_bound(c));
            }
            if ctx.each.is_some() || ctx.restarts.is_empty() {
                continue;
            }
            let measure = ctx
                .blocks
                .iter()
                .flat_map(|b| b.loop_proofs())
                .find(|p| p.kind == ProofKind::Decreases);
            match measure {
                // A loop of several blocks can't carry the line yet
                // (L0910, LN-604).
                None if self.ctx_ub(c) < INF || ctx.blocks.len() != 1 => {}
                None => report.unbounded.push(UnboundedLoop {
                    span: ctx.name.span,
                    name: ctx.name.text.clone(),
                }),
                Some(p) => {
                    let (proof, why) = match self.measure_proof(c, &p.expr) {
                        Ok(s) => (Some(s), String::new()),
                        Err(w) => (None, w),
                    };
                    report.contracts.push(ContractEntry {
                        span: p.span,
                        kind: ContractKind::Decreases,
                        function: fname.clone(),
                        text: shown(&p.expr),
                        proof,
                        why,
                        certificate: None,
                    });
                }
            }
        }
    }

    /// Context `c`'s bound on its restarts, for timing analysis (section
    /// 4.1 of the concurrency proposal): by construction (a for-each,
    /// `.restarts() < N`, a counter), or by its `-- decreases` measure,
    /// at least 0 as each pass starts and smaller at each `restart`, so
    /// the loop restarts at most as often as the most it starts at. A
    /// measure not proved here is checked as the loop runs (L1024), so
    /// the bound holds on every run that doesn't stop.
    fn loop_bound(&self, c: usize) -> LoopBound {
        let ctx = &self.ctxs[c];
        let built = small(self.ctx_ub(c));
        let measured = ctx
            .blocks
            .iter()
            .flat_map(|b| b.loop_proofs())
            .find(|p| p.kind == ProofKind::Decreases)
            .and_then(|p| {
                let start = ctx.start.as_ref()?;
                let iv = self.eval(&p.expr, start)?;
                (small(iv.hi) < INF).then(|| (small(iv.hi).max(0), shown(&p.expr)))
            });
        let (restarts, how) = match (built < INF, measured) {
            (true, Some((m, e))) if m < built => {
                (Some(m), format!("its measure `{e}` starts at most {m}"))
            }
            (true, _) if ctx.each.is_some() => (Some(built), "a for-each".to_string()),
            (true, _) => (Some(built), "bounded by construction".to_string()),
            (false, Some((m, e))) => (Some(m), format!("its measure `{e}` starts at most {m}")),
            (false, None) => (
                None,
                "no for-each, `.restarts() < N`, counter, or `-- decreases` measure the ranges bound".to_string(),
            ),
        };
        LoopBound {
            span: ctx.name.span,
            name: ctx.name.text.clone(),
            restarts: restarts.map(|r| r.max(0) as u128),
            how,
        }
    }

    /// A loop's measure `e`, proved: at least 0 where the block starts
    /// (its condition and written invariants known), and smaller at each
    /// `restart`, because it is linear in variables each of whose stores
    /// in the loop moves it down or not at all (`x := x - d`, `d >= 0`,
    /// for a term `+x`), and one of which moves it down by at least 1 on
    /// every pass (a counter, `counter`). Gives the reason, with the pass
    /// bound it implies for timing analysis.
    fn measure_proof(&self, c: usize, e: &Expr) -> Result<String, String> {
        let ctx = &self.ctxs[c];
        let Some(start) = &ctx.start else {
            return Err("the loop has more than one block".into());
        };
        let at = self.eval(e, start);
        let nonneg = at.is_some_and(|iv| iv.lo >= 0) || self.rel_nonneg(e, start).is_some();
        if !nonneg {
            return Err(format!(
                "`{}` isn't shown to be at least 0 where the block starts: it may be {}",
                show(e),
                at.map_or("anything".into(), |iv| iv.show())
            ));
        }
        let Some((m, rest)) = self.lin_of(e, &[]) else {
            return Err(format!("`{}` has no range the ranges know", show(e)));
        };
        if rest.lo != rest.hi {
            return Err(format!(
                "`{}` isn't a sum of variables and constants, which is what stage 0 proves smaller",
                show(e)
            ));
        }
        let mut strict: Option<String> = None;
        for &(t, k) in &m.terms {
            let Term::Var(v) = t else {
                return Err(format!(
                    "`{}` reads a value other than a variable, which stage 0 can't follow from pass to pass",
                    show(e)
                ));
            };
            let name = &self.vars[v].name.text;
            let sites: Vec<usize> = self.vars[v]
                .sites
                .iter()
                .copied()
                .filter(|&s| self.sites[s].ctxs.contains(&c))
                .collect();
            for s in &sites {
                let site = &self.sites[*s];
                let Some(d) = self.step(site.value, v, &site.facts) else {
                    return Err(format!(
                        "`{}` (line {}) stores into `{name}` other than as a step, `{name} + d` or `{name} - d`",
                        show(site.value),
                        site.value.span.line
                    ));
                };
                let ok = if k > 0 { d.hi <= 0 } else { d.lo >= 0 };
                if !ok {
                    return Err(format!(
                        "`{}` (line {}) may move `{}` up: its step is {}",
                        show(site.value),
                        site.value.span.line,
                        show(e),
                        d.show()
                    ));
                }
            }
            if !sites.is_empty() && strict.is_none() && self.counter(c, v, k < 0) {
                strict = Some(name.clone());
            }
        }
        let Some(by) = strict else {
            return Err(format!(
                "no variable of `{}` moves it down by at least 1 before every `restart`",
                show(e)
            ));
        };
        let passes = at
            .filter(|iv| small(iv.hi) < INF)
            .map_or(String::new(), |iv| {
                format!(
                    ", so the loop makes at most {} passes",
                    add_b(small(iv.hi), 1)
                )
            });
        Ok(format!(
            "`{}` is at least 0 where the block starts, and `{by}` moves it down on every pass{passes}",
            show(e)
        ))
    }
}

impl Fa<'_, '_> {
    /// `e` as `x + d` for variable `x`, its step `d`'s interval: `x`
    /// appears once in a sum with coefficient 1.
    pub(super) fn lin_step(&self, e: &Expr, var: usize, facts: &[Fact]) -> Option<Iv> {
        let (l, r) = self.lin_of(e, facts)?;
        let x = Term::Var(var);
        if l.terms.iter().find(|(t, _)| *t == x).map(|(_, c)| *c) != Some(1)
            || self.opaque_reads(e, var)
        {
            return None;
        }
        let rest = l.plus(&Lin::term(x), -1);
        let mut iv = r.add(Iv::point(rest.k));
        for (t, k) in rest.terms {
            iv = iv.add(self.term_iv(t, facts).mul(Iv::point(k)));
        }
        Some(iv)
    }

    /// Does `e` read `var` other than as a term of its sum (inside a call
    /// or a product)?
    fn opaque_reads(&self, e: &Expr, var: usize) -> bool {
        match &e.kind {
            // (Only a chain of `+` is one: `-` is not chained.)
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub,
                ..
            } => e.operands().into_iter().any(|o| self.opaque_reads(o, var)),
            ExprKind::Name(_) => false,
            _ => self.mentions(e, var),
        }
    }
}
