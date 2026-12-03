//! Lane's own decision procedure (prover phase 3; prover proposal 3.2,
//! design notes 5.2a, LN-540).
//!
//! The ranges (`ranges.rs`) prove most obligations by fixed rules:
//! intervals, then relations found by a bounded search. What those rules
//! leave open (a callee's `-- requires` at a call, an `-- ensures` at a
//! `return`, a loop's written `-- invariant`, a variable's predicate)
//! comes here, as a refutation problem: the facts known at the point and
//! the goal denied, over *atoms*. If the facts and the denied goal can't
//! all hold, the goal holds. This module knows nothing of Lane: an atom is
//! a number naming a whole-number value the caller chose (a variable, a
//! length, a call of a pure function, a record's field, a product of two
//! values, a flag as 0 or 1), and the caller writes what it knows of each.
//!
//! **What it decides.** Clauses: each hypothesis is a disjunction of
//! linear constraints `Σ cᵢ·aᵢ + k <= 0` with whole coefficients. An
//! equality is two constraints; `x != y` is the clause `x - y + 1 <= 0 or
//! y - x + 1 <= 0` (whole numbers). Formulas built with `and`, `or`, and
//! `not` are put into clauses first (`cnf`), within a size limit.
//!
//! **How.** A case split over the clauses that have more than one
//! constraint (a tree, depth-first, in the order given), and at each node
//! Fourier–Motzkin elimination over the constraints of that branch, with
//! integer tightening after every step: a constraint whose coefficients
//! share a factor `g` is divided by it and its constant rounded up
//! (Chvátal–Gomory). Elimination combines each upper bound of an atom with
//! each lower bound, with the least whole multipliers that cancel it.
//! Reaching a constraint `k <= 0` with `k > 0` refutes the branch.
//!
//! **Compared.** Z3 decides linear integer arithmetic with a simplex over
//! the rationals, then branch-and-bound, cuts, and GCD tests; Alt-Ergo
//! uses a simplex too, with Fourier–Motzkin for bounds; the Omega test
//! (Pugh) is Fourier–Motzkin made exact for whole numbers by its dark
//! shadow and splinters; Why3 hands each condition to such provers, and
//! SPARK's proof levels (`--level=0` to `4`) set which provers run and for
//! how many steps. Fourier–Motzkin with tightening is the smallest of
//! these that gives a short proof a reader can replay: each derived
//! constraint is a sum of earlier ones with whole multipliers (Farkas) or
//! a tightening, which are the certificate's `sum` and `cut` steps
//! (prover proposal 5.2). It is complete over the rationals and sound over
//! whole numbers; where only the dark shadow or a splinter would refute a
//! branch, the procedure answers "not shown", never a wrong "shown".
//! Elimination is exact for whole numbers whenever the atom eliminated has
//! a coefficient of 1 in its bounds, the common case in programs.
//!
//! **Pure calls and arrays.** Atoms with equal arguments are the same atom
//! (the caller names them by their text, hash-consing). Two calls of one
//! function with different arguments get Ackermann's clause (`congruence`):
//! some argument differs, or the results are equal; that is what
//! congruence closure (Z3's E-graph, Alt-Ergo's CC(X)) gives, made into
//! clauses the case split decides. A read after a store gets the
//! read-over-write clauses (`read_over_write`).
//!
//! **Same answer everywhere (R110).** Every limit is a count of steps,
//! never a time, as SPARK's `--steps`: combinations made, branches
//! explored, constraints kept. The order of everything is fixed: atoms by
//! number, constraints by their terms. A problem over a limit is "not
//! shown", the same on every machine. Arithmetic is exact in 128 bits;
//! a combination that would overflow is left out, which can only lose a
//! proof, never make a wrong one.
//!
//! **Only gates (R110, LN-542).** The answer never changes the code a
//! development build makes; it decides whether a proven build may be
//! built, and the proof goes into the certificate (`lane proof`), where
//! `proofcheck.rs` replays it with its own arithmetic.

use std::collections::BTreeMap;

/// An atom: a whole-number value the caller names.
pub type Atom = u32;

/// `Σ cᵢ·aᵢ + k`, terms sorted by atom, no zero coefficient. As a
/// constraint it means `lin <= 0`.
#[derive(Clone, Debug, PartialEq, Eq, Default, PartialOrd, Ord, Hash)]
pub struct Lin {
    pub terms: Vec<(Atom, i128)>,
    pub k: i128,
}

/// Coefficients and constants stay below this, so every sum and product
/// the procedure makes fits 128 bits with room to spare.
const BIG: i128 = 1 << 96;

fn small(x: i128) -> Option<i128> {
    (x.unsigned_abs() < BIG as u128).then_some(x)
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Lin {
    pub fn konst(k: i128) -> Lin {
        Lin {
            terms: Vec::new(),
            k,
        }
    }

    pub fn atom(a: Atom) -> Lin {
        Lin {
            terms: vec![(a, 1)],
            k: 0,
        }
    }

    /// `self + m·o`, or `None` past the procedure's number size.
    pub fn plus(&self, o: &Lin, m: i128) -> Option<Lin> {
        let mut terms = Vec::with_capacity(self.terms.len() + o.terms.len());
        let (mut i, mut j) = (0, 0);
        while i < self.terms.len() || j < o.terms.len() {
            match (self.terms.get(i), o.terms.get(j)) {
                (Some(&(a, c)), Some(&(b, d))) if a == b => {
                    let x = small(c.checked_add(m.checked_mul(d)?)?)?;
                    if x != 0 {
                        terms.push((a, x));
                    }
                    i += 1;
                    j += 1;
                }
                (Some(&(a, c)), Some(&(b, _))) if a < b => {
                    terms.push((a, c));
                    i += 1;
                }
                (Some(&(a, c)), None) => {
                    terms.push((a, c));
                    i += 1;
                }
                (_, Some(&(b, d))) => {
                    let x = small(m.checked_mul(d)?)?;
                    if x != 0 {
                        terms.push((b, x));
                    }
                    j += 1;
                }
                (None, None) => break,
            }
        }
        let k = small(self.k.checked_add(m.checked_mul(o.k)?)?)?;
        Some(Lin { terms, k })
    }

    pub fn scaled(&self, m: i128) -> Option<Lin> {
        Lin::default().plus(self, m)
    }

    /// `not (self <= 0)`, over whole numbers: `-self + 1 <= 0`.
    pub fn denied(&self) -> Option<Lin> {
        self.scaled(-1)?.plus(&Lin::konst(1), 1)
    }

    /// The coefficient of `a`.
    pub fn coeff(&self, a: Atom) -> i128 {
        self.terms
            .iter()
            .find(|(b, _)| *b == a)
            .map_or(0, |(_, c)| *c)
    }

    /// The constraint as the certificate writes it: `2*a1 -1*a3 +5 <= 0`.
    pub fn show(&self) -> String {
        let mut out = String::new();
        for (a, c) in &self.terms {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&format!("{c:+}*a{a}"));
        }
        if self.k != 0 || out.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&format!("{:+}", self.k));
        }
        out.push_str(" <= 0");
        out
    }
}

/// A formula over constraints, as a caller builds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Formula {
    True,
    False,
    /// `lin <= 0`.
    Le(Lin),
    And(Vec<Formula>),
    Or(Vec<Formula>),
}

impl Formula {
    /// `lin <= 0`, decided at once when it has no terms.
    pub fn le(lin: Lin) -> Formula {
        if lin.terms.is_empty() {
            return if lin.k <= 0 {
                Formula::True
            } else {
                Formula::False
            };
        }
        Formula::Le(lin)
    }

    /// `lin == 0`.
    pub fn eq(lin: Lin) -> Option<Formula> {
        let neg = lin.scaled(-1)?;
        Some(Formula::And(vec![Formula::le(lin), Formula::le(neg)]))
    }

    /// `lin != 0`: below or above, over whole numbers.
    pub fn ne(lin: Lin) -> Option<Formula> {
        let below = lin.plus(&Lin::konst(1), 1)?;
        let above = lin.scaled(-1)?.plus(&Lin::konst(1), 1)?;
        Some(Formula::Or(vec![Formula::le(below), Formula::le(above)]))
    }

    /// `not self`, pushed down to the constraints.
    pub fn not(&self) -> Option<Formula> {
        Some(match self {
            Formula::True => Formula::False,
            Formula::False => Formula::True,
            Formula::Le(l) => Formula::le(l.denied()?),
            Formula::And(fs) => Formula::Or(fs.iter().map(Formula::not).collect::<Option<_>>()?),
            Formula::Or(fs) => Formula::And(fs.iter().map(Formula::not).collect::<Option<_>>()?),
        })
    }
}

/// A disjunction of constraints. Empty: false.
pub type Clause = Vec<Lin>;

/// The formula as clauses, or `None` when it would need more than `cap`
/// clauses or literals (distributing `or` over `and` can grow fast).
pub fn cnf(f: &Formula, cap: usize) -> Option<Vec<Clause>> {
    let out = match f {
        Formula::True => Vec::new(),
        Formula::False => vec![Vec::new()],
        Formula::Le(l) => vec![vec![l.clone()]],
        Formula::And(fs) => {
            let mut out = Vec::new();
            for f in fs {
                out.extend(cnf(f, cap)?);
                if out.len() > cap {
                    return None;
                }
            }
            out
        }
        Formula::Or(fs) => {
            let mut out: Vec<Clause> = vec![Vec::new()];
            for f in fs {
                let part = cnf(f, cap)?;
                let mut next = Vec::new();
                for a in &out {
                    for b in &part {
                        let mut c = a.clone();
                        for l in b {
                            if !c.contains(l) {
                                c.push(l.clone());
                            }
                        }
                        if c.len() > cap {
                            return None;
                        }
                        next.push(c);
                    }
                }
                if next.len() > cap {
                    return None;
                }
                out = next;
            }
            out
        }
    };
    Some(out)
}

/// Ackermann's clauses for two calls of one pure function: if every
/// argument is equal, so are the results. `x` and `y` are the results,
/// `args` the pairs of arguments.
pub fn congruence(x: Atom, y: Atom, args: &[(Lin, Lin)]) -> Option<Vec<Clause>> {
    let mut differ: Clause = Vec::new();
    for (a, b) in args {
        let d = a.plus(b, -1)?;
        differ.push(d.plus(&Lin::konst(1), 1)?);
        differ.push(d.scaled(-1)?.plus(&Lin::konst(1), 1)?);
    }
    let same = Lin::atom(x).plus(&Lin::atom(y), -1)?;
    let mut up = differ.clone();
    up.push(same.clone());
    let mut down = differ;
    down.push(same.scaled(-1)?);
    Some(vec![up, down])
}

/// The read-over-write clauses for `read`, the element at `i` of an array
/// after `v` was stored at `j`, and `old`, the element at `i` before the
/// store: at the same position the stored value, elsewhere the old one.
#[allow(dead_code)] // The ranges end an array's facts at a store (LN-861).
pub fn read_over_write(read: Atom, i: &Lin, j: &Lin, v: &Lin, old: Atom) -> Option<Vec<Clause>> {
    let d = i.plus(j, -1)?;
    let lt = d.plus(&Lin::konst(1), 1)?;
    let gt = d.scaled(-1)?.plus(&Lin::konst(1), 1)?;
    let to_v = Lin::atom(read).plus(v, -1)?;
    let to_old = Lin::atom(read).plus(&Lin::atom(old), -1)?;
    Some(vec![
        // i == j implies read == v.
        vec![lt.clone(), gt.clone(), to_v.clone()],
        vec![lt.clone(), gt.clone(), to_v.scaled(-1)?],
        // i != j implies read == old.
        vec![d.clone(), to_old.clone()],
        vec![d.clone(), to_old.scaled(-1)?],
        vec![d.scaled(-1)?, to_old.clone()],
        vec![d.scaled(-1)?, to_old.scaled(-1)?],
    ])
}

/// A hypothesis: a clause, where it comes from (for the certificate's
/// reader), and whether it is the goal denied.
#[derive(Clone, Debug)]
pub struct Hyp {
    pub clause: Clause,
    pub why: String,
    pub goal: bool,
}

/// Where a constraint in a proof comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Src {
    /// A hypothesis of one constraint.
    Hyp(usize),
    /// Constraint `j` of hypothesis `i`, the case the branch is in.
    Case(usize, usize),
    /// An earlier step of the same leaf.
    Step(usize),
}

/// A step of a leaf's proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// `Σ mᵢ·srcᵢ`, each `mᵢ > 0`.
    Sum(Vec<(Src, i128)>),
    /// The constraint divided by `d`, which divides every coefficient, with
    /// its constant rounded up.
    Cut(Src, i128),
}

/// A refutation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    /// Steps ending in a constraint `k <= 0` with `k > 0`.
    Leaf { steps: Vec<Step>, last: Src },
    /// One case for each constraint of hypothesis `hyp`.
    Split { hyp: usize, cases: Vec<Proof> },
}

/// The step limits (R110: counts, never time).
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Combinations and tightenings, over the whole search.
    pub steps: u32,
    /// Eliminations tried by the case split (each node, and each case
    /// tried against a node).
    pub leaves: u32,
    /// Constraints kept at once by an elimination.
    pub rows: usize,
}

/// The limits the compiler uses: generous for what contracts produce
/// (a few atoms, a few clauses), small enough to keep every problem in
/// milliseconds.
pub const LIMITS: Limits = Limits {
    steps: 40_000,
    leaves: 600,
    rows: 400,
};

/// How many pending clauses a node of the case split tries.
const TRIED: usize = 24;

/// Refute the hypotheses (the goal denied among them): a proof, or why
/// not. Hypotheses that share no atom with the goal, directly or through
/// others, are left out first.
pub fn refute(hyps: &[Hyp], lim: &Limits) -> Result<Proof, String> {
    // Relevance: the atoms reachable from the goal's.
    let mut reach: std::collections::BTreeSet<Atom> = std::collections::BTreeSet::new();
    let mut used = vec![false; hyps.len()];
    let atoms_of = |h: &Hyp| -> Vec<Atom> {
        h.clause
            .iter()
            .flat_map(|l| l.terms.iter().map(|(a, _)| *a))
            .collect()
    };
    for (i, h) in hyps.iter().enumerate() {
        if h.goal || h.clause.iter().all(|l| l.terms.is_empty()) {
            used[i] = true;
            reach.extend(atoms_of(h));
        }
    }
    loop {
        let mut grew = false;
        for (i, h) in hyps.iter().enumerate() {
            if !used[i] && atoms_of(h).iter().any(|a| reach.contains(a)) {
                used[i] = true;
                reach.extend(atoms_of(h));
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    let mut units = Vec::new();
    let mut pending = Vec::new();
    for (i, h) in hyps.iter().enumerate() {
        if !used[i] {
            continue;
        }
        match h.clause.len() {
            0 => {
                return Ok(Proof::Leaf {
                    steps: Vec::new(),
                    last: Src::Hyp(i),
                })
            }
            1 => units.push((h.clause[0].clone(), Src::Hyp(i))),
            _ => pending.push(i),
        }
    }
    // The goal's clauses first: they are the ones a proof splits on.
    pending.sort_by_key(|&i| !hyps[i].goal);
    let mut s = Search {
        hyps,
        lim: *lim,
        steps: 0,
        leaves: 0,
    };
    match s.search(&units, &pending) {
        Some(p) => Ok(p),
        None if s.steps > lim.steps => Err(format!(
            "the decision procedure stopped at its limit of {} steps",
            lim.steps
        )),
        None if s.leaves > lim.leaves => Err(format!(
            "the decision procedure stopped at its limit of {} cases",
            lim.leaves
        )),
        None => Err("the facts known here don't imply it".into()),
    }
}

struct Search<'h> {
    hyps: &'h [Hyp],
    lim: Limits,
    steps: u32,
    leaves: u32,
}

/// An empty clause is false: its leaf needs no step. A constraint with no
/// terms and `k > 0` is refuted already.
fn refuted(l: &Lin) -> bool {
    l.terms.is_empty() && l.k > 0
}

impl Search<'_> {
    /// The case split, as DPLL does it with the arithmetic as its theory:
    /// at each node, each pending clause's constraints are tried against
    /// the branch; a clause all of whose cases are refuted refutes the
    /// node, and otherwise the clause with fewest cases left is split
    /// (one left: it holds, unit propagation).
    fn search(&mut self, units: &[(Lin, Src)], pending: &[usize]) -> Option<Proof> {
        self.leaves += 1;
        if self.leaves > self.lim.leaves || self.steps > self.lim.steps {
            return None;
        }
        if let Some(leaf) = self.eliminate(units) {
            return Some(leaf);
        }
        let mut best: Option<(usize, Vec<Option<Proof>>, usize)> = None;
        for (pi, &i) in pending.iter().enumerate().take(TRIED) {
            let mut cases = Vec::new();
            for (j, lit) in self.hyps[i].clause.iter().enumerate() {
                let mut next = units.to_vec();
                next.push((lit.clone(), Src::Case(i, j)));
                self.leaves += 1;
                if self.leaves > self.lim.leaves {
                    return None;
                }
                cases.push(self.eliminate(&next));
            }
            let open = cases.iter().filter(|c| c.is_none()).count();
            if open == 0 {
                return Some(Proof::Split {
                    hyp: i,
                    cases: cases.into_iter().flatten().collect(),
                });
            }
            if best.as_ref().map_or(true, |b| open < b.2) {
                best = Some((pi, cases, open));
            }
            if open == 1 {
                break;
            }
        }
        let (pi, cases, _) = best?;
        let i = pending[pi];
        let rest: Vec<usize> = pending
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != pi)
            .map(|(_, &h)| h)
            .collect();
        let mut done = Vec::new();
        for (j, case) in cases.into_iter().enumerate() {
            done.push(match case {
                Some(p) => p,
                None => {
                    let mut next = units.to_vec();
                    next.push((self.hyps[i].clause[j].clone(), Src::Case(i, j)));
                    self.search(&next, &rest)?
                }
            });
        }
        Some(Proof::Split {
            hyp: i,
            cases: done,
        })
    }

    /// Fourier–Motzkin with tightening over one branch's constraints.
    fn eliminate(&mut self, units: &[(Lin, Src)]) -> Option<Proof> {
        let mut arena: Vec<Step> = Vec::new();
        let mut rows: Vec<(Lin, Src)> = units.to_vec();
        loop {
            // Tighten, drop what holds, stop at a refutation, keep the
            // strongest constraint of each left side.
            let mut best: BTreeMap<Vec<(Atom, i128)>, (Lin, Src)> = BTreeMap::new();
            for (mut l, mut src) in rows {
                if refuted(&l) {
                    return Some(leaf(arena, src));
                }
                if l.terms.is_empty() {
                    continue;
                }
                let g = l.terms.iter().fold(0, |g, (_, c)| gcd(g, *c));
                if g > 1 {
                    self.steps += 1;
                    arena.push(Step::Cut(src, g));
                    src = Src::Step(arena.len() - 1);
                    l = Lin {
                        terms: l.terms.iter().map(|(a, c)| (*a, c / g)).collect(),
                        k: l.k.div_euclid(g) + i128::from(l.k.rem_euclid(g) != 0),
                    };
                }
                match best.get(&l.terms) {
                    Some((o, _)) if o.k >= l.k => {}
                    _ => {
                        best.insert(l.terms.clone(), (l, src));
                    }
                }
            }
            if best.len() > self.lim.rows || self.steps > self.lim.steps {
                return None;
            }
            // The atom whose elimination adds fewest constraints; an atom
            // bounded on one side only takes its constraints with it.
            let mut count: BTreeMap<Atom, (usize, usize)> = BTreeMap::new();
            for (l, _) in best.values() {
                for (a, c) in &l.terms {
                    let e = count.entry(*a).or_default();
                    if *c > 0 {
                        e.0 += 1;
                    } else {
                        e.1 += 1;
                    }
                }
            }
            let (&x, _) = count.iter().min_by_key(|(a, (p, n))| {
                let grow = (p * n) as i128 - (*p as i128) - (*n as i128);
                (grow, **a)
            })?;
            let (with, without): (Vec<_>, Vec<_>) =
                best.into_values().partition(|(l, _)| l.coeff(x) != 0);
            rows = without;
            let (ups, downs): (Vec<_>, Vec<_>) = with.iter().partition(|(l, _)| l.coeff(x) > 0);
            for (p, ps) in &ups {
                for (q, qs) in &downs {
                    self.steps += 1;
                    if self.steps > self.lim.steps {
                        return None;
                    }
                    let (cp, cq) = (p.coeff(x), -q.coeff(x));
                    let g = gcd(cp, cq);
                    let (mp, mq) = (cq / g, cp / g);
                    let Some(l) = p.scaled(mp).and_then(|a| a.plus(q, mq)) else {
                        continue;
                    };
                    arena.push(Step::Sum(vec![(*ps, mp), (*qs, mq)]));
                    rows.push((l, Src::Step(arena.len() - 1)));
                }
            }
        }
    }
}

/// The leaf ending at `last`, with only the steps it uses, renumbered.
fn leaf(arena: Vec<Step>, last: Src) -> Proof {
    let mut keep = vec![false; arena.len()];
    let mut todo = vec![last];
    while let Some(s) = todo.pop() {
        if let Src::Step(k) = s {
            if !keep[k] {
                keep[k] = true;
                match &arena[k] {
                    Step::Sum(parts) => todo.extend(parts.iter().map(|(s, _)| *s)),
                    Step::Cut(s, _) => todo.push(*s),
                }
            }
        }
    }
    let mut map = vec![usize::MAX; arena.len()];
    let mut steps = Vec::new();
    let re = |s: Src, map: &[usize]| match s {
        Src::Step(k) => Src::Step(map[k]),
        other => other,
    };
    for (k, step) in arena.into_iter().enumerate() {
        if !keep[k] {
            continue;
        }
        map[k] = steps.len();
        steps.push(match step {
            Step::Sum(parts) => {
                Step::Sum(parts.into_iter().map(|(s, m)| (re(s, &map), m)).collect())
            }
            Step::Cut(s, d) => Step::Cut(re(s, &map), d),
        });
    }
    Proof::Leaf {
        steps,
        last: re(last, &map),
    }
}

/// The proof as the certificate writes it, one line each, after its
/// hypotheses (`h1` ...). A split names its hypothesis, then each case in
/// order; a leaf's steps are `s1` ... and it ends with `contradiction`.
pub fn write_proof(proof: &Proof, indent: &str, out: &mut String) {
    let src = |s: Src| match s {
        Src::Hyp(i) => format!("h{}", i + 1),
        Src::Case(i, j) => format!("h{}.{}", i + 1, j + 1),
        Src::Step(k) => format!("s{}", k + 1),
    };
    match proof {
        Proof::Split { hyp, cases } => {
            out.push_str(&format!("{indent}split h{}\n", hyp + 1));
            for (j, c) in cases.iter().enumerate() {
                out.push_str(&format!("{indent}case {}\n", j + 1));
                write_proof(c, indent, out);
            }
        }
        Proof::Leaf { steps, last } => {
            for (k, s) in steps.iter().enumerate() {
                let body = match s {
                    Step::Sum(parts) => format!(
                        "sum({})",
                        parts
                            .iter()
                            .map(|(s, m)| format!("{m} {}", src(*s)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    Step::Cut(s, d) => format!("cut({}, {d})", src(*s)),
                };
                out.push_str(&format!("{indent}s{} {body}\n", k + 1));
            }
            out.push_str(&format!("{indent}contradiction {}\n", src(*last)));
        }
    }
}

/// The number of leaves and steps of a proof, for the reports.
pub fn size(proof: &Proof) -> (usize, usize) {
    match proof {
        Proof::Leaf { steps, .. } => (1, steps.len()),
        Proof::Split { cases, .. } => cases.iter().fold((0, 0), |(l, s), c| {
            let (a, b) = size(c);
            (l + a, s + b)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lin(terms: &[(Atom, i128)], k: i128) -> Lin {
        let mut t: Vec<(Atom, i128)> = terms.to_vec();
        t.sort();
        Lin { terms: t, k }
    }

    fn hyp(c: Vec<Lin>) -> Hyp {
        Hyp {
            clause: c,
            why: String::new(),
            goal: false,
        }
    }

    fn goal(c: Vec<Lin>) -> Hyp {
        Hyp {
            clause: c,
            why: String::new(),
            goal: true,
        }
    }

    /// Replays a proof, as the certificate checker does, to catch a wrong
    /// one here too.
    fn replay(hyps: &[Hyp], p: &Proof, cases: &mut Vec<(usize, usize)>) -> bool {
        match p {
            Proof::Split { hyp, cases: cs } => {
                cs.len() == hyps[*hyp].clause.len()
                    && cs.iter().enumerate().all(|(j, c)| {
                        cases.push((*hyp, j));
                        let ok = replay(hyps, c, cases);
                        cases.pop();
                        ok
                    })
            }
            Proof::Leaf { steps, last } => {
                let mut done: Vec<Lin> = Vec::new();
                let get = |s: Src, done: &Vec<Lin>| -> Option<Lin> {
                    match s {
                        Src::Hyp(i) if hyps[i].clause.len() == 1 => Some(hyps[i].clause[0].clone()),
                        Src::Case(i, j) if cases.contains(&(i, j)) => {
                            Some(hyps[i].clause[j].clone())
                        }
                        Src::Step(k) => done.get(k).cloned(),
                        _ => None,
                    }
                };
                for s in steps {
                    let l = match s {
                        Step::Sum(parts) => {
                            let mut acc = Lin::default();
                            for (s, m) in parts {
                                if *m <= 0 {
                                    return false;
                                }
                                acc = acc.plus(&get(*s, &done).unwrap(), *m).unwrap();
                            }
                            acc
                        }
                        Step::Cut(s, d) => {
                            let l = get(*s, &done).unwrap();
                            assert!(l.terms.iter().all(|(_, c)| c % d == 0));
                            Lin {
                                terms: l.terms.iter().map(|(a, c)| (*a, c / d)).collect(),
                                k: l.k.div_euclid(*d) + i128::from(l.k.rem_euclid(*d) != 0),
                            }
                        }
                    };
                    done.push(l);
                }
                match get(*last, &done) {
                    Some(l) => refuted(&l),
                    None => hyps.iter().any(|h| h.clause.is_empty()),
                }
            }
        }
    }

    fn proves(hyps: &[Hyp]) -> bool {
        match refute(hyps, &LIMITS) {
            Ok(p) => {
                assert!(replay(hyps, &p, &mut Vec::new()), "a wrong proof: {p:?}");
                true
            }
            Err(_) => false,
        }
    }

    #[test]
    fn a_chain_of_differences_refutes_its_denial() {
        // x <= y, y <= z - 1; goal x < z, denied: z - x <= 0.
        let h = vec![
            hyp(vec![lin(&[(0, 1), (1, -1)], 0)]),
            hyp(vec![lin(&[(1, 1), (2, -1)], 1)]),
            goal(vec![lin(&[(2, 1), (0, -1)], 0)]),
        ];
        assert!(proves(&h));
        // Without the second, it doesn't follow.
        let h2 = vec![h[0].clone(), h[2].clone()];
        assert!(!proves(&h2));
    }

    #[test]
    fn tightening_decides_what_the_rationals_allow() {
        // 2x = 1 has a rational solution but no whole one.
        let h = vec![
            hyp(vec![lin(&[(0, 2)], -1)]),
            goal(vec![lin(&[(0, -2)], 1)]),
        ];
        assert!(proves(&h));
        // 1 <= 3x <= 2.
        let h = vec![
            hyp(vec![lin(&[(0, -3)], 1)]),
            goal(vec![lin(&[(0, 3)], -2)]),
        ];
        assert!(proves(&h));
    }

    #[test]
    fn a_disjunction_is_split() {
        // x <= 0 or x >= 10; 3 <= x <= 5 is refuted in both cases.
        let h = vec![
            hyp(vec![lin(&[(0, 1)], 0), lin(&[(0, -1)], 10)]),
            hyp(vec![lin(&[(0, -1)], 3)]),
            goal(vec![lin(&[(0, 1)], -5)]),
        ];
        assert!(proves(&h));
        let p = refute(&h, &LIMITS).unwrap();
        assert!(matches!(p, Proof::Split { hyp: 0, .. }));
    }

    #[test]
    fn a_call_is_equal_to_itself_by_congruence() {
        // f(x) <= 5 with x = y; goal f(y) <= 5. Atoms: 0 x, 1 y, 2 f(x), 3 f(y).
        let mut h = vec![
            hyp(vec![lin(&[(2, 1)], -5)]),
            hyp(vec![lin(&[(0, 1), (1, -1)], 0)]),
            hyp(vec![lin(&[(1, 1), (0, -1)], 0)]),
            goal(vec![lin(&[(3, -1)], 6)]),
        ];
        assert!(!proves(&h));
        for c in congruence(2, 3, &[(Lin::atom(0), Lin::atom(1))]).unwrap() {
            h.push(hyp(c));
        }
        assert!(proves(&h));
    }

    #[test]
    fn a_read_after_a_store_is_the_stored_value_or_the_old_one() {
        // a'[i] after a[j] := 7, with i = j: a'[i] = 7. Atoms: 0 i, 1 j,
        // 2 a'[i], 3 a[i].
        let mut h = vec![
            hyp(vec![lin(&[(0, 1), (1, -1)], 0)]),
            hyp(vec![lin(&[(1, 1), (0, -1)], 0)]),
            // denied: a'[i] != 7, as a'[i] <= 6 (one side is enough here).
            goal(vec![lin(&[(2, 1)], -6)]),
        ];
        for c in read_over_write(2, &Lin::atom(0), &Lin::atom(1), &Lin::konst(7), 3).unwrap() {
            h.push(hyp(c));
        }
        assert!(proves(&h));
        // With i < j, a'[i] = a[i]: a[i] <= 3 gives a'[i] <= 3.
        let mut h = vec![
            hyp(vec![lin(&[(0, 1), (1, -1)], 1)]),
            hyp(vec![lin(&[(3, 1)], -3)]),
            goal(vec![lin(&[(2, -1)], 4)]),
        ];
        for c in read_over_write(2, &Lin::atom(0), &Lin::atom(1), &Lin::konst(7), 3).unwrap() {
            h.push(hyp(c));
        }
        assert!(proves(&h));
    }

    #[test]
    fn formulas_become_clauses_and_negate() {
        let x = Lin::atom(0);
        let f = Formula::Or(vec![
            Formula::And(vec![
                Formula::le(x.clone()),
                Formula::le(x.scaled(-1).unwrap()),
            ]),
            Formula::le(x.plus(&Lin::konst(-5), 1).unwrap()),
        ]);
        let c = cnf(&f, 16).unwrap();
        assert_eq!(c.len(), 2);
        let n = cnf(&f.not().unwrap(), 16).unwrap();
        assert_eq!(n.len(), 2);
        assert_eq!(cnf(&Formula::False, 4).unwrap(), vec![Vec::<Lin>::new()]);
    }

    #[test]
    fn the_limits_stop_a_large_problem_with_the_same_answer() {
        // A chain of 40 differences: within the limits, refuted.
        let mut h = Vec::new();
        for a in 0..40u32 {
            h.push(hyp(vec![lin(&[(a, 1), (a + 1, -1)], 0)]));
        }
        h.push(goal(vec![lin(&[(40, 1), (0, -1)], 1)]));
        assert!(proves(&h));
        let tiny = Limits {
            steps: 5,
            leaves: 4,
            rows: 400,
        };
        let a = refute(&h, &tiny).unwrap_err();
        let b = refute(&h, &tiny).unwrap_err();
        assert_eq!(a, b);
        assert!(a.contains("limit"));
    }

    #[test]
    fn the_proof_is_written_one_step_a_line() {
        let h = vec![
            hyp(vec![lin(&[(0, 1), (1, -1)], 0)]),
            goal(vec![lin(&[(1, 1), (0, -1)], 1)]),
        ];
        let p = refute(&h, &LIMITS).unwrap();
        let mut out = String::new();
        write_proof(&p, "", &mut out);
        assert_eq!(out, "s1 sum(1 h1, 1 h2)\ncontradiction s1\n");
        assert_eq!(lin(&[(0, 2), (3, -1)], 5).show(), "+2*a0 -1*a3 +5 <= 0");
    }
}
