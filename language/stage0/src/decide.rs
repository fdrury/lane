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

pub use int::Int;

/// An atom: a whole-number value the caller names.
pub type Atom = u32;

/// `Σ cᵢ·aᵢ + k`, terms sorted by atom, no zero coefficient. As a
/// constraint it means `lin <= 0`.
#[derive(Clone, Debug, PartialEq, Eq, Default, PartialOrd, Ord, Hash)]
pub struct Lin {
    pub terms: Vec<(Atom, Int)>,
    pub k: Int,
}

/// Coefficients and constants stay within this many bits (R110: a
/// count); a combination past it is left out, which can only lose a
/// proof. Far beyond what 128-bit constants (R86) and the step limits
/// produce.
const BITS: u32 = 1024;

fn small(x: Int) -> Option<Int> {
    (x.bits() <= BITS).then_some(x)
}

impl Lin {
    pub fn konst(k: i128) -> Lin {
        Lin {
            terms: Vec::new(),
            k: Int::from(k),
        }
    }

    pub fn atom(a: Atom) -> Lin {
        Lin {
            terms: vec![(a, Int::from(1))],
            k: Int::default(),
        }
    }

    /// `self + m·o`, or `None` past the procedure's number size.
    pub fn plus(&self, o: &Lin, m: i128) -> Option<Lin> {
        self.plus_by(o, &Int::from(m))
    }

    /// `self + m·o` for any whole `m`.
    pub fn plus_by(&self, o: &Lin, m: &Int) -> Option<Lin> {
        let mut terms = Vec::with_capacity(self.terms.len() + o.terms.len());
        let (mut i, mut j) = (0, 0);
        while i < self.terms.len() || j < o.terms.len() {
            match (self.terms.get(i), o.terms.get(j)) {
                (Some((a, c)), Some((b, d))) if a == b => {
                    let x = small(c.add(&m.mul(d)))?;
                    if !x.is_zero() {
                        terms.push((*a, x));
                    }
                    i += 1;
                    j += 1;
                }
                (Some((a, c)), Some((b, _))) if a < b => {
                    terms.push((*a, c.clone()));
                    i += 1;
                }
                (Some((a, c)), None) => {
                    terms.push((*a, c.clone()));
                    i += 1;
                }
                (_, Some((b, d))) => {
                    let x = small(m.mul(d))?;
                    if !x.is_zero() {
                        terms.push((*b, x));
                    }
                    j += 1;
                }
                (None, None) => break,
            }
        }
        let k = small(self.k.add(&m.mul(&o.k)))?;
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
    pub fn coeff(&self, a: Atom) -> Int {
        self.terms
            .iter()
            .find(|(b, _)| *b == a)
            .map_or(Int::default(), |(_, c)| c.clone())
    }

    /// The constraint as the certificate writes it: `+2*a1 -1*a3 +5 <= 0`.
    pub fn show(&self) -> String {
        let signed = |x: &Int| {
            if x.signum() < 0 {
                x.to_string()
            } else {
                format!("+{x}")
            }
        };
        let mut out = String::new();
        for (a, c) in &self.terms {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&format!("{}*a{a}", signed(c)));
        }
        if !self.k.is_zero() || out.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&signed(&self.k));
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
            return if lin.k.signum() <= 0 {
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

/// McCarthy's read-over-write rules (LN-861) for `read`, the element at
/// positions `at` of an array after `v` was stored at positions `to`, and
/// `old`, the element at `at` before the store: at the same positions the
/// stored value, where one differs the old one. As a formula, which
/// `cnf` makes into clauses (a position equal by its text folds away).
pub fn read_over_write(read: Atom, at: &[Lin], to: &[Lin], v: &Lin, old: Atom) -> Option<Formula> {
    if at.len() != to.len() {
        return None;
    }
    let r = Lin::atom(read);
    let mut same = Vec::new();
    let mut parts = Vec::new();
    let to_old = Formula::eq(r.plus(&Lin::atom(old), -1)?)?;
    for (i, j) in at.iter().zip(to) {
        let d = i.plus(j, -1)?;
        same.push(Formula::ne(d.clone())?);
        // This position differs, or the element is the old one.
        parts.push(Formula::Or(vec![Formula::eq(d)?, to_old.clone()]));
    }
    // Some position differs, or the element is the value stored.
    same.push(Formula::eq(r.plus(v, -1)?)?);
    parts.push(Formula::Or(same));
    Some(Formula::And(parts))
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
    /// Case `j` of branch `b` (LN-860): its constraint `lin <= 0`, or the
    /// denial `-lin + 1 <= 0`.
    Branch(usize, usize),
    /// An earlier step of the same leaf.
    Step(usize),
}

/// A step of a leaf's proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// `Σ mᵢ·srcᵢ`, each `mᵢ > 0`.
    Sum(Vec<(Src, Int)>),
    /// The constraint divided by `d`, which divides every coefficient, with
    /// its constant rounded up.
    Cut(Src, Int),
}

/// A refutation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    /// Steps ending in a constraint `k <= 0` with `k > 0`.
    Leaf { steps: Vec<Step>, last: Src },
    /// One case for each constraint of hypothesis `hyp`.
    Split { hyp: usize, cases: Vec<Proof> },
    /// Two cases over whole numbers (LN-860): `lin <= 0`, then `lin >= 1`
    /// (`-lin + 1 <= 0`). Every whole number is in one of them, so the
    /// split needs no hypothesis: branch-and-bound's step.
    Branch {
        id: usize,
        lin: Lin,
        cases: Vec<Proof>,
    },
}

/// The step limits (R110: counts, never time).
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Combinations and tightenings, over the whole search.
    pub steps: u32,
    /// Eliminations tried by the case split (each node, and each case
    /// tried against a node), and branches over whole numbers.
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
        branches: 0,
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
    /// Branches over whole numbers made so far: each one's name.
    branches: usize,
}

/// An empty clause is false: its leaf needs no step. A constraint with no
/// terms and `k > 0` is refuted already.
fn refuted(l: &Lin) -> bool {
    l.terms.is_empty() && l.k.signum() > 0
}

/// What elimination over one branch's constraints found.
enum Fm {
    /// A refutation.
    Refuted(Proof),
    /// No refutation over the rationals: each atom eliminated, in order,
    /// with the constraints that bounded it then.
    Open(Vec<(Atom, Vec<Lin>)>),
    /// A limit stopped it.
    Stopped,
}

/// What a whole-number point for an open elimination found.
enum Point {
    /// Whole values meeting every constraint: the branch can't be refuted.
    Whole,
    /// No whole value for this atom between its bounds, the atoms after
    /// it fixed; its least whole value allowed: the branch to make.
    Gap(Atom, Int),
}

/// Back substitution over an open elimination, last atom first, each
/// given a whole value between its bounds where the atoms after it have
/// theirs. Fourier–Motzkin guarantees a rational value at each step (the
/// constraints left after an atom is eliminated are its bounds' shadow),
/// not a whole one; where there is none, the gap is where to branch.
fn point(levels: &[(Atom, Vec<Lin>)]) -> Point {
    let mut val: BTreeMap<Atom, Int> = BTreeMap::new();
    for (x, rows) in levels.iter().rev() {
        let (mut lo, mut hi): (Option<Int>, Option<Int>) = (None, None);
        for l in rows {
            // c·x + rest <= 0, the rest's atoms already given values.
            let mut c = Int::default();
            let mut rest = l.k.clone();
            for (a, d) in &l.terms {
                if a == x {
                    c = d.clone();
                } else {
                    rest = rest.add(&d.mul(val.get(a).unwrap_or(&Int::default())));
                }
            }
            let r = rest.neg();
            if c.signum() > 0 {
                let u = r.div_floor(&c);
                if hi.as_ref().map_or(true, |h| u < *h) {
                    hi = Some(u);
                }
            } else if c.signum() < 0 {
                let v = r.neg().div_ceil(&c.neg());
                if lo.as_ref().map_or(true, |l| v > *l) {
                    lo = Some(v);
                }
            }
        }
        let v = match (lo, hi) {
            (Some(l), Some(h)) if l > h => return Point::Gap(*x, l),
            (Some(l), _) if l.signum() > 0 => l,
            (_, Some(h)) if h.signum() < 0 => h,
            _ => Int::default(),
        };
        val.insert(*x, v);
    }
    Point::Whole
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
        if let Some(leaf) = self.whole(units) {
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
                cases.push(self.whole(&next));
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

    /// Refute one branch's constraints over whole numbers (LN-860):
    /// Fourier–Motzkin, and where it leaves a rational solution but back
    /// substitution finds no whole one, branch-and-bound: split on the atom
    /// at its gap (`x <= l - 1` or `x >= l`) and refute both cases. A
    /// branch on an atom always cuts off the rational point found, and the
    /// splits on one atom along a path are at different values inside its
    /// bounds, so with every atom bounded the search ends: exact for whole
    /// numbers within the limits. A whole point found means no refutation
    /// exists.
    fn whole(&mut self, units: &[(Lin, Src)]) -> Option<Proof> {
        match self.eliminate(units) {
            Fm::Refuted(p) => Some(p),
            Fm::Stopped => None,
            Fm::Open(levels) => match point(&levels) {
                Point::Whole => None,
                Point::Gap(x, l) => {
                    self.leaves += 2;
                    if self.leaves > self.lim.leaves {
                        return None;
                    }
                    let id = self.branches;
                    self.branches += 1;
                    // x - (l - 1) <= 0.
                    let lin = Lin::atom(x).plus_by(&Lin::konst(1), &l.sub(&Int::from(1)).neg())?;
                    let den = lin.denied()?;
                    let mut low = units.to_vec();
                    low.push((lin.clone(), Src::Branch(id, 0)));
                    let first = self.whole(&low)?;
                    let mut high = units.to_vec();
                    high.push((den, Src::Branch(id, 1)));
                    let second = self.whole(&high)?;
                    Some(Proof::Branch {
                        id,
                        lin,
                        cases: vec![first, second],
                    })
                }
            },
        }
    }

    /// Fourier–Motzkin with tightening over one branch's constraints.
    fn eliminate(&mut self, units: &[(Lin, Src)]) -> Fm {
        let mut arena: Vec<Step> = Vec::new();
        let mut rows: Vec<(Lin, Src)> = units.to_vec();
        let mut levels: Vec<(Atom, Vec<Lin>)> = Vec::new();
        loop {
            // Tighten, drop what holds, stop at a refutation, keep the
            // strongest constraint of each left side.
            let mut best: BTreeMap<Vec<(Atom, Int)>, (Lin, Src)> = BTreeMap::new();
            for (mut l, mut src) in rows {
                if refuted(&l) {
                    return Fm::Refuted(leaf(arena, src));
                }
                if l.terms.is_empty() {
                    continue;
                }
                let g = l.terms.iter().fold(Int::default(), |g, (_, c)| g.gcd(c));
                if g > Int::from(1) {
                    self.steps += 1;
                    arena.push(Step::Cut(src, g.clone()));
                    src = Src::Step(arena.len() - 1);
                    l = Lin {
                        terms: l.terms.iter().map(|(a, c)| (*a, c.div_exact(&g))).collect(),
                        k: l.k.div_ceil(&g),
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
                return Fm::Stopped;
            }
            // The atom whose elimination adds fewest constraints; an atom
            // bounded on one side only takes its constraints with it.
            let mut count: BTreeMap<Atom, (usize, usize)> = BTreeMap::new();
            for (l, _) in best.values() {
                for (a, c) in &l.terms {
                    let e = count.entry(*a).or_default();
                    if c.signum() > 0 {
                        e.0 += 1;
                    } else {
                        e.1 += 1;
                    }
                }
            }
            let Some((&x, _)) = count.iter().min_by_key(|(a, (p, n))| {
                let grow = (p * n) as i128 - (*p as i128) - (*n as i128);
                (grow, **a)
            }) else {
                return Fm::Open(levels);
            };
            let (with, without): (Vec<_>, Vec<_>) =
                best.into_values().partition(|(l, _)| !l.coeff(x).is_zero());
            levels.push((x, with.iter().map(|(l, _)| l.clone()).collect()));
            rows = without;
            let (ups, downs): (Vec<_>, Vec<_>) =
                with.iter().partition(|(l, _)| l.coeff(x).signum() > 0);
            for (p, ps) in &ups {
                for (q, qs) in &downs {
                    self.steps += 1;
                    if self.steps > self.lim.steps {
                        return Fm::Stopped;
                    }
                    let (cp, cq) = (p.coeff(x), q.coeff(x).neg());
                    let g = cp.gcd(&cq);
                    let (mp, mq) = (cq.div_exact(&g), cp.div_exact(&g));
                    let Some(l) = Lin::default()
                        .plus_by(p, &mp)
                        .and_then(|a| a.plus_by(q, &mq))
                    else {
                        // Past the number size: left out, which can only
                        // lose a refutation; the back substitution below
                        // may then find no value, and branches.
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
/// order; a branch names itself (`b1`) and its constraint, then its two
/// cases (`b1.1` the constraint, `b1.2` its denial); a leaf's steps are
/// `s1` ... and it ends with `contradiction`.
pub fn write_proof(proof: &Proof, indent: &str, out: &mut String) {
    let src = |s: Src| match s {
        Src::Hyp(i) => format!("h{}", i + 1),
        Src::Case(i, j) => format!("h{}.{}", i + 1, j + 1),
        Src::Branch(b, j) => format!("b{}.{}", b + 1, j + 1),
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
        Proof::Branch { id, lin, cases } => {
            out.push_str(&format!("{indent}branch b{} {}\n", id + 1, lin.show()));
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
        Proof::Split { cases, .. } | Proof::Branch { cases, .. } => {
            cases.iter().fold((0, 0), |(l, s), c| {
                let (a, b) = size(c);
                (l + a, s + b)
            })
        }
    }
}

/// Whole numbers of any size (LN-860), for the procedure's coefficients and
/// constants: a sum of constraints multiplies their coefficients, so a
/// problem whose constants are 128-bit values (R86) needs more than 128
/// bits in its steps. An `i128` when the value fits, else a sign and
/// 32-bit words (least significant first); never both for one value, so
/// the derived equality is the numbers'. Only what the procedure needs:
/// sums, products, exact and rounded division, the greatest common
/// divisor, comparison, and decimal text.
pub mod int {
    use std::cmp::Ordering;
    use std::fmt;

    #[derive(Clone, PartialEq, Eq, Hash, Debug)]
    pub enum Int {
        S(i128),
        /// Negative?, and the magnitude's words, the last not 0; only
        /// for a value no `i128` holds.
        B(bool, Vec<u32>),
    }

    impl Default for Int {
        fn default() -> Int {
            Int::S(0)
        }
    }

    impl From<i128> for Int {
        fn from(v: i128) -> Int {
            Int::S(v)
        }
    }

    fn words(mut u: u128) -> Vec<u32> {
        let mut m = Vec::new();
        while u > 0 {
            m.push(u as u32);
            u >>= 32;
        }
        m
    }

    fn trim(m: &mut Vec<u32>) {
        while m.last() == Some(&0) {
            m.pop();
        }
    }

    fn cmp_mag(a: &[u32], b: &[u32]) -> Ordering {
        a.len()
            .cmp(&b.len())
            .then_with(|| a.iter().rev().cmp(b.iter().rev()))
    }

    fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
        let mut out = Vec::with_capacity(a.len().max(b.len()) + 1);
        let mut carry = 0u64;
        for i in 0..a.len().max(b.len()) {
            let s = u64::from(*a.get(i).unwrap_or(&0)) + u64::from(*b.get(i).unwrap_or(&0)) + carry;
            out.push(s as u32);
            carry = s >> 32;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        out
    }

    /// `a - b`, with `a >= b`.
    fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
        let mut out = Vec::with_capacity(a.len());
        let mut borrow = 0i64;
        for i in 0..a.len() {
            let mut d = i64::from(a[i]) - i64::from(*b.get(i).unwrap_or(&0)) - borrow;
            borrow = 0;
            if d < 0 {
                d += 1 << 32;
                borrow = 1;
            }
            out.push(d as u32);
        }
        trim(&mut out);
        out
    }

    fn mul_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
        let mut out = vec![0u32; a.len() + b.len()];
        for (i, &x) in a.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &y) in b.iter().enumerate() {
                let t = u64::from(out[i + j]) + u64::from(x) * u64::from(y) + carry;
                out[i + j] = t as u32;
                carry = t >> 32;
            }
            let mut k = i + b.len();
            while carry > 0 {
                let t = u64::from(out[k]) + carry;
                out[k] = t as u32;
                carry = t >> 32;
                k += 1;
            }
        }
        trim(&mut out);
        out
    }

    /// The quotient and remainder of magnitudes, `b` not 0: binary long
    /// division, enough for the few hundred bits the limits allow.
    fn divmod_mag(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
        let mut q = vec![0u32; a.len()];
        let mut r: Vec<u32> = Vec::new();
        for bit in (0..a.len() * 32).rev() {
            // r = 2r + the bit.
            let mut carry = (a[bit / 32] >> (bit % 32)) & 1;
            for w in r.iter_mut() {
                let next = *w >> 31;
                *w = (*w << 1) | carry;
                carry = next;
            }
            if carry > 0 {
                r.push(carry);
            }
            if cmp_mag(&r, b) != Ordering::Less {
                r = sub_mag(&r, b);
                q[bit / 32] |= 1 << (bit % 32);
            }
        }
        trim(&mut q);
        (q, r)
    }

    impl Int {
        fn parts(&self) -> (bool, Vec<u32>) {
            match self {
                Int::S(v) => (*v < 0, words(v.unsigned_abs())),
                Int::B(n, m) => (*n, m.clone()),
            }
        }

        fn of(neg: bool, mut m: Vec<u32>) -> Int {
            trim(&mut m);
            if m.len() <= 4 {
                let u = m
                    .iter()
                    .enumerate()
                    .fold(0u128, |u, (i, &w)| u | (u128::from(w) << (32 * i)));
                if !neg && u <= i128::MAX as u128 {
                    return Int::S(u as i128);
                }
                if neg && u <= i128::MAX as u128 + 1 {
                    return Int::S((u as i128).wrapping_neg());
                }
            }
            Int::B(neg, m)
        }

        pub fn to_i128(&self) -> Option<i128> {
            match self {
                Int::S(v) => Some(*v),
                Int::B(..) => None,
            }
        }

        pub fn is_zero(&self) -> bool {
            *self == Int::S(0)
        }

        pub fn signum(&self) -> i32 {
            match self {
                Int::S(v) => v.signum() as i32,
                Int::B(true, _) => -1,
                Int::B(false, _) => 1,
            }
        }

        /// The number of bits of the magnitude.
        pub fn bits(&self) -> u32 {
            match self {
                Int::S(v) => 128 - v.unsigned_abs().leading_zeros(),
                Int::B(_, m) => 32 * m.len() as u32 - m.last().map_or(32, |w| w.leading_zeros()),
            }
        }

        pub fn neg(&self) -> Int {
            match self {
                Int::S(v) if *v != i128::MIN => Int::S(-v),
                _ => {
                    let (n, m) = self.parts();
                    Int::of(!n && !m.is_empty(), m)
                }
            }
        }

        pub fn abs(&self) -> Int {
            if self.signum() < 0 {
                self.neg()
            } else {
                self.clone()
            }
        }

        pub fn add(&self, o: &Int) -> Int {
            if let (Int::S(a), Int::S(b)) = (self, o) {
                if let Some(s) = a.checked_add(*b) {
                    return Int::S(s);
                }
            }
            let ((an, am), (bn, bm)) = (self.parts(), o.parts());
            if an == bn {
                return Int::of(an, add_mag(&am, &bm));
            }
            match cmp_mag(&am, &bm) {
                Ordering::Less => Int::of(bn, sub_mag(&bm, &am)),
                _ => Int::of(an, sub_mag(&am, &bm)),
            }
        }

        pub fn sub(&self, o: &Int) -> Int {
            self.add(&o.neg())
        }

        pub fn mul(&self, o: &Int) -> Int {
            if let (Int::S(a), Int::S(b)) = (self, o) {
                if let Some(p) = a.checked_mul(*b) {
                    return Int::S(p);
                }
            }
            let ((an, am), (bn, bm)) = (self.parts(), o.parts());
            Int::of(an != bn, mul_mag(&am, &bm))
        }

        /// The quotient rounded toward 0 and the remainder (its sign the
        /// dividend's); `d` not 0.
        fn divmod(&self, d: &Int) -> (Int, Int) {
            if let (Int::S(a), Int::S(b)) = (self, d) {
                if let (Some(q), Some(r)) = (a.checked_div(*b), a.checked_rem(*b)) {
                    return (Int::S(q), Int::S(r));
                }
            }
            let ((an, am), (bn, bm)) = (self.parts(), d.parts());
            let (q, r) = divmod_mag(&am, &bm);
            (Int::of(an != bn, q), Int::of(an, r))
        }

        /// `self / d` rounded down, `d` above 0.
        pub fn div_floor(&self, d: &Int) -> Int {
            let (q, r) = self.divmod(d);
            if r.signum() < 0 {
                q.sub(&Int::S(1))
            } else {
                q
            }
        }

        /// `self / d` rounded up, `d` above 0.
        pub fn div_ceil(&self, d: &Int) -> Int {
            let (q, r) = self.divmod(d);
            if r.signum() > 0 {
                q.add(&Int::S(1))
            } else {
                q
            }
        }

        /// `self / d` where `d` divides `self`, `d` not 0.
        pub fn div_exact(&self, d: &Int) -> Int {
            self.divmod(d).0
        }

        /// Does `d` (not 0) divide `self`?
        #[cfg(test)]
        pub fn divisible(&self, d: &Int) -> bool {
            self.divmod(d).1.is_zero()
        }

        /// The greatest common divisor, at least 0.
        pub fn gcd(&self, o: &Int) -> Int {
            let (mut a, mut b) = (self.abs(), o.abs());
            while !b.is_zero() {
                let r = a.divmod(&b).1;
                (a, b) = (b, r);
            }
            a
        }
    }

    impl Ord for Int {
        fn cmp(&self, o: &Int) -> Ordering {
            if let (Int::S(a), Int::S(b)) = (self, o) {
                return a.cmp(b);
            }
            let ((an, am), (bn, bm)) = (self.parts(), o.parts());
            match (an, bn) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                (false, false) => cmp_mag(&am, &bm),
                (true, true) => cmp_mag(&bm, &am),
            }
        }
    }

    impl PartialOrd for Int {
        fn partial_cmp(&self, o: &Int) -> Option<Ordering> {
            Some(self.cmp(o))
        }
    }

    impl fmt::Display for Int {
        fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
            match self {
                Int::S(v) => write!(f, "{v}"),
                Int::B(neg, m) => {
                    // Groups of nine digits, least significant first.
                    let mut groups = Vec::new();
                    let mut m = m.clone();
                    let billion = [1_000_000_000u32];
                    while !m.is_empty() {
                        let (q, r) = divmod_mag(&m, &billion);
                        groups.push(r.first().copied().unwrap_or(0));
                        m = q;
                    }
                    if *neg {
                        write!(f, "-")?;
                    }
                    let mut it = groups.iter().rev();
                    if let Some(g) = it.next() {
                        write!(f, "{g}")?;
                    }
                    for g in it {
                        write!(f, "{g:09}")?;
                    }
                    Ok(())
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lin(terms: &[(Atom, i128)], k: i128) -> Lin {
        let mut t: Vec<(Atom, i128)> = terms.to_vec();
        t.sort();
        Lin {
            terms: t.into_iter().map(|(a, c)| (a, Int::from(c))).collect(),
            k: Int::from(k),
        }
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

    /// The cases a branch of a replay is in: a split's (hypothesis, case),
    /// or a branch's (its name, case, constraint).
    #[derive(Default)]
    struct Path {
        cases: Vec<(usize, usize)>,
        branches: Vec<(usize, usize, Lin)>,
    }

    /// Replays a proof, as the certificate checker does, to catch a wrong
    /// one here too.
    fn replay(hyps: &[Hyp], p: &Proof, path: &mut Path) -> bool {
        match p {
            Proof::Split { hyp, cases: cs } => {
                cs.len() == hyps[*hyp].clause.len()
                    && cs.iter().enumerate().all(|(j, c)| {
                        path.cases.push((*hyp, j));
                        let ok = replay(hyps, c, path);
                        path.cases.pop();
                        ok
                    })
            }
            Proof::Branch { id, lin, cases: cs } => {
                if cs.len() != 2 || path.branches.iter().any(|b| b.0 == *id) {
                    return false;
                }
                let den = lin.denied().unwrap();
                [lin.clone(), den]
                    .into_iter()
                    .zip(cs)
                    .enumerate()
                    .all(|(j, (l, c))| {
                        path.branches.push((*id, j, l));
                        let ok = replay(hyps, c, path);
                        path.branches.pop();
                        ok
                    })
            }
            Proof::Leaf { steps, last } => {
                let mut done: Vec<Lin> = Vec::new();
                let get = |s: Src, done: &Vec<Lin>| -> Option<Lin> {
                    match s {
                        Src::Hyp(i) if hyps[i].clause.len() == 1 => Some(hyps[i].clause[0].clone()),
                        Src::Case(i, j) if path.cases.contains(&(i, j)) => {
                            Some(hyps[i].clause[j].clone())
                        }
                        Src::Branch(b, j) => path
                            .branches
                            .iter()
                            .find(|x| x.0 == b && x.1 == j)
                            .map(|x| x.2.clone()),
                        Src::Step(k) => done.get(k).cloned(),
                        _ => None,
                    }
                };
                for s in steps {
                    let l = match s {
                        Step::Sum(parts) => {
                            let mut acc = Lin::default();
                            for (s, m) in parts {
                                if m.signum() <= 0 {
                                    return false;
                                }
                                acc = acc.plus_by(&get(*s, &done).unwrap(), m).unwrap();
                            }
                            acc
                        }
                        Step::Cut(s, d) => {
                            let l = get(*s, &done).unwrap();
                            assert!(l.terms.iter().all(|(_, c)| c.divisible(d)));
                            Lin {
                                terms: l.terms.iter().map(|(a, c)| (*a, c.div_exact(d))).collect(),
                                k: l.k.div_ceil(d),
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
                assert!(
                    replay(hyps, &p, &mut Path::default()),
                    "a wrong proof: {p:?}"
                );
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
    fn branch_and_bound_refutes_what_only_the_rationals_allow() {
        // Pugh's example: 27 <= 11x + 13y <= 45 and -10 <= 7x - 9y <= 4
        // have rational solutions but no whole one (LN-860).
        let rows = [
            lin(&[(0, -11), (1, -13)], 27),
            lin(&[(0, 11), (1, 13)], -45),
            lin(&[(0, -7), (1, 9)], -10),
            lin(&[(0, 7), (1, -9)], -4),
        ];
        for x in -60i128..60 {
            for y in -60i128..60 {
                let s = 11 * x + 13 * y;
                let d = 7 * x - 9 * y;
                assert!(!((27..=45).contains(&s) && (-10..=4).contains(&d)));
            }
        }
        let mut h: Vec<Hyp> = rows[..3].iter().map(|l| hyp(vec![l.clone()])).collect();
        h.push(goal(vec![rows[3].clone()]));
        assert!(proves(&h));
        let p = refute(&h, &LIMITS).unwrap();
        let mut out = String::new();
        write_proof(&p, "", &mut out);
        assert!(out.contains("branch b1 "), "{out}");
        // Widened to 27 <= 11x + 13y <= 46, a whole point exists (x = 3,
        // y = 1: 46 and 12; with -10 <= 7x - 9y <= 12): not shown, as the
        // back substitution finds a whole point.
        let h = vec![
            hyp(vec![rows[0].clone()]),
            hyp(vec![lin(&[(0, 11), (1, 13)], -46)]),
            hyp(vec![rows[2].clone()]),
            goal(vec![lin(&[(0, 7), (1, -9)], -12)]),
        ];
        assert!(!proves(&h));
    }

    #[test]
    fn whole_numbers_beyond_128_bits_are_exact() {
        let two = |k: u32| (0..k).fold(Int::from(1), |a, _| a.mul(&Int::from(2)));
        let big = two(200).add(&Int::from(7));
        assert_eq!(big.sub(&two(200)), Int::from(7));
        assert_eq!(big.mul(&big).div_exact(&big), big);
        assert_eq!(two(130).div_floor(&two(65)), two(65));
        assert_eq!(
            two(130).neg().add(&Int::from(1)).div_floor(&two(65)),
            two(65).neg()
        );
        assert_eq!(
            two(130).add(&Int::from(1)).div_ceil(&two(65)),
            two(65).add(&Int::from(1))
        );
        assert_eq!(two(150).gcd(&two(140).mul(&Int::from(3))), two(140));
        assert_eq!(
            two(128).to_string(),
            "340282366920938463463374607431768211456"
        );
        assert_eq!(
            two(128).neg().to_string(),
            "-340282366920938463463374607431768211456"
        );
        assert!(two(129).neg() < Int::from(i128::MIN));
        assert_eq!(Int::from(i128::MIN).neg().neg(), Int::from(i128::MIN));
        // 2^100·x <= 2^127 - 1 and x >= 2^28: their sum needs 2^128.
        let max = i128::MAX;
        let h = vec![
            hyp(vec![lin(&[(0, 1 << 100)], -max)]),
            goal(vec![lin(&[(0, -1)], 1 << 28)]),
        ];
        assert!(proves(&h));
        let h = vec![
            hyp(vec![lin(&[(0, 1 << 100)], -max)]),
            goal(vec![lin(&[(0, -1)], (1 << 27) - 1)]),
        ];
        assert!(!proves(&h));
        // Constants near 2^127: x <= y, 3x >= 3·2^124, 5y <= 5·(2^124 - 1).
        let a = 1i128 << 124;
        let h = vec![
            hyp(vec![lin(&[(0, 1), (1, -1)], 0)]),
            hyp(vec![lin(&[(0, -3)], 3 * a)]),
            goal(vec![lin(&[(1, 5)], -5 * (a - 1))]),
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
        let rules = |h: &mut Vec<Hyp>, at: &[Lin], to: &[Lin], read: Atom, old: Atom| {
            let f = read_over_write(read, at, to, &Lin::konst(7), old).unwrap();
            for c in cnf(&f, 64).unwrap() {
                h.push(hyp(c));
            }
        };
        // a'[i] after a[j] := 7, with i = j: a'[i] = 7. Atoms: 0 i, 1 j,
        // 2 a'[i], 3 a[i].
        let mut h = vec![
            hyp(vec![lin(&[(0, 1), (1, -1)], 0)]),
            hyp(vec![lin(&[(1, 1), (0, -1)], 0)]),
            // denied: a'[i] != 7, as a'[i] <= 6 (one side is enough here).
            goal(vec![lin(&[(2, 1)], -6)]),
        ];
        rules(&mut h, &[Lin::atom(0)], &[Lin::atom(1)], 2, 3);
        assert!(proves(&h));
        // With i < j, a'[i] = a[i]: a[i] <= 3 gives a'[i] <= 3.
        let mut h = vec![
            hyp(vec![lin(&[(0, 1), (1, -1)], 1)]),
            hyp(vec![lin(&[(3, 1)], -3)]),
            goal(vec![lin(&[(2, -1)], 4)]),
        ];
        rules(&mut h, &[Lin::atom(0)], &[Lin::atom(1)], 2, 3);
        assert!(proves(&h));
        // Without knowing how i and j compare, a'[i] may be either.
        let mut h = vec![
            hyp(vec![lin(&[(3, 1)], -3)]),
            goal(vec![lin(&[(2, -1)], 4)]),
        ];
        rules(&mut h, &[Lin::atom(0)], &[Lin::atom(1)], 2, 3);
        assert!(!proves(&h));
        // Two positions: g'[y][x] after g[y][x + 1] := 7 is the old one.
        // Atoms: 0 y, 1 x, 2 g'[y][x], 3 g[y][x].
        let mut h = vec![
            hyp(vec![lin(&[(3, 1)], -3)]),
            goal(vec![lin(&[(2, -1)], 4)]),
        ];
        let to = [Lin::atom(0), Lin::atom(1).plus(&Lin::konst(1), 1).unwrap()];
        rules(&mut h, &[Lin::atom(0), Lin::atom(1)], &to, 2, 3);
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
