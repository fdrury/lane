//! MC/DC in Lane's form: masking, with `and` and `or` stopping early
//! (certification.md 1.7, decision D1).
//!
//! A **vector** is one evaluation of a decision: each condition true,
//! false, or not evaluated (`-`), and the outcome. A pair of vectors shows
//! that condition `c` independently affects its decision when:
//!
//! 1. `c` was evaluated in both, with different values;
//! 2. the outcomes differ;
//! 3. `c` is not masked in either vector: no `and` above it has a sibling
//!    that is false, and no `or` above it has a sibling that is true (a
//!    sibling that was not evaluated masks nothing);
//! 4. every other condition either has the same value in both vectors, or
//!    is masked (or not evaluated) in at least one of them, so it could
//!    not have changed the outcome there.
//!
//! The pair is also **unique-cause** when every other condition has the
//! same value, and the same evaluated-or-not state, in both.
//!
//! `xor`, `==` and `!=` between flags evaluate both sides and never mask.

use super::Node;
use crate::ast::BinOp;

pub const NOT_EVALUATED: u8 = 0;
pub const FALSE: u8 = 1;
pub const TRUE: u8 = 2;

/// A vector packed into a `u64`: the outcome in bit 0, then two bits per
/// condition.
pub fn key(values: &[u8], outcome: bool) -> u64 {
    let mut k = outcome as u64;
    for (i, &v) in values
        .iter()
        .take(super::MAX_RECORDED_CONDITIONS)
        .enumerate()
    {
        k |= (v as u64) << (1 + 2 * i);
    }
    k
}

/// The values and outcome of a packed vector of `n` conditions.
pub fn unpack(key: u64, n: usize) -> (Vec<u8>, bool) {
    let values = (0..n.min(super::MAX_RECORDED_CONDITIONS))
        .map(|i| ((key >> (1 + 2 * i)) & 3) as u8)
        .collect();
    (values, key & 1 == 1)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vector {
    pub values: Vec<u8>,
    pub outcome: bool,
    /// How many evaluations gave this vector (0 for a suggested one).
    pub count: u64,
}

impl Vector {
    /// `TF- -> T`.
    pub fn show(&self) -> String {
        format!(
            "{} -> {}",
            self.values
                .iter()
                .map(|&v| value_char(v).to_string())
                .collect::<Vec<_>>()
                .join(" "),
            if self.outcome { 'T' } else { 'F' }
        )
    }

    /// `TF-` (no spaces, no outcome), for files and JSON.
    pub fn values_text(&self) -> String {
        self.values.iter().map(|&v| value_char(v)).collect()
    }
}

pub fn value_char(v: u8) -> char {
    match v {
        TRUE => 'T',
        FALSE => 'F',
        _ => '-',
    }
}

/// Evaluate `tree` with the conditions set to `assign`, stopping early as
/// the engines do; gives the vector this produces.
pub fn evaluate(tree: &Node, assign: &[bool]) -> Vector {
    fn eval(n: &Node, assign: &[bool], values: &mut [u8]) -> bool {
        match n {
            Node::Leaf(k) => {
                values[*k] = if assign[*k] { TRUE } else { FALSE };
                assign[*k]
            }
            Node::Not(x) => !eval(x, assign, values),
            Node::And(l, r) => eval(l, assign, values) && eval(r, assign, values),
            Node::Or(l, r) => eval(l, assign, values) || eval(r, assign, values),
            Node::Strict(op, l, r) => {
                let a = eval(l, assign, values);
                let b = eval(r, assign, values);
                match op {
                    BinOp::Eq => a == b,
                    BinOp::Ne | BinOp::Xor => a != b,
                    _ => unreachable!("not a Boolean operator"),
                }
            }
        }
    }
    let mut values = vec![NOT_EVALUATED; assign.len()];
    let outcome = eval(tree, assign, &mut values);
    Vector {
        values,
        outcome,
        count: 0,
    }
}

/// For each condition: is it masked in this vector (or not evaluated), so
/// that it could not have changed the outcome?
pub fn masked(tree: &Node, values: &[u8]) -> Vec<bool> {
    /// The value of a sub-expression, if it was evaluated.
    fn value(n: &Node, values: &[u8]) -> Option<bool> {
        match n {
            Node::Leaf(k) => match values[*k] {
                TRUE => Some(true),
                FALSE => Some(false),
                _ => None,
            },
            Node::Not(x) => value(x, values).map(|b| !b),
            Node::And(l, r) => match value(l, values)? {
                false => Some(false),
                true => value(r, values),
            },
            Node::Or(l, r) => match value(l, values)? {
                true => Some(true),
                false => value(r, values),
            },
            Node::Strict(op, l, r) => {
                let (a, b) = (value(l, values)?, value(r, values)?);
                Some(if *op == BinOp::Eq { a == b } else { a != b })
            }
        }
    }
    fn walk(n: &Node, values: &[u8], above: bool, out: &mut [bool]) {
        match n {
            Node::Leaf(k) => out[*k] = above || values[*k] == NOT_EVALUATED,
            Node::Not(x) => walk(x, values, above, out),
            Node::And(l, r) | Node::Or(l, r) => {
                // The value of a sibling that decides the operator alone.
                let decides = matches!(n, Node::Or(..));
                let (lv, rv) = (value(l, values), value(r, values));
                walk(l, values, above || rv == Some(decides), out);
                walk(r, values, above || lv == Some(decides), out);
            }
            Node::Strict(_, l, r) => {
                walk(l, values, above, out);
                walk(r, values, above, out);
            }
        }
    }
    let mut out = vec![true; values.len()];
    walk(tree, values, false, &mut out);
    out
}

/// Do `a` and `b` show that condition `c` independently affects the
/// decision (`ma`, `mb` are their masks)?
pub fn shows(c: usize, a: &Vector, ma: &[bool], b: &Vector, mb: &[bool]) -> bool {
    let (x, y) = (a.values[c], b.values[c]);
    if x == NOT_EVALUATED || y == NOT_EVALUATED || x == y || a.outcome == b.outcome {
        return false;
    }
    if ma[c] || mb[c] {
        return false;
    }
    (0..a.values.len())
        .filter(|&d| d != c)
        .all(|d| a.values[d] == b.values[d] || ma[d] || mb[d])
}

/// Is the pair also unique-cause: every other condition the same?
pub fn unique_cause(c: usize, a: &Vector, b: &Vector) -> bool {
    (0..a.values.len())
        .filter(|&d| d != c)
        .all(|d| a.values[d] == b.values[d])
}

/// The most conditions for which the vectors that would close a gap are
/// worked out (by trying every assignment).
pub const MAX_SUGGESTED_CONDITIONS: usize = 16;

/// What would show a condition not yet shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suggestion {
    /// One more vector, pairing with observed vector number `with` (from 0).
    Add { vector: Vector, with: usize },
    /// Two new vectors.
    AddTwo(Vector, Vector),
    /// No pair exists: the condition is constant, or the structure masks
    /// it whenever it is evaluated.
    Impossible,
    /// Too many conditions to work out.
    TooMany,
}

/// The result of the analysis for one condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Independence {
    /// Shown by observed vectors `a` and `b` (numbered from 0).
    Shown {
        a: usize,
        b: usize,
        unique_cause: bool,
    },
    NotShown(Suggestion),
}

/// For each condition of a decision: shown by which observed vectors, or
/// what would show it. `constants` gives each condition's fixed value, if
/// it is written as `true` or `false`.
pub fn analyse(tree: &Node, constants: &[Option<bool>], observed: &[Vector]) -> Vec<Independence> {
    let n = constants.len();
    let masks: Vec<Vec<bool>> = observed.iter().map(|v| masked(tree, &v.values)).collect();
    let mut possible: Option<Vec<(Vector, Vec<bool>)>> = None;
    (0..n)
        .map(|c| {
            // Prefer a unique-cause pair when the observed vectors hold one.
            let mut found = None;
            for i in 0..observed.len() {
                for j in i + 1..observed.len() {
                    if shows(c, &observed[i], &masks[i], &observed[j], &masks[j]) {
                        let unique = unique_cause(c, &observed[i], &observed[j]);
                        if found.is_none() || unique {
                            found = Some((i, j, unique));
                        }
                        if unique {
                            break;
                        }
                    }
                }
                if matches!(found, Some((_, _, true))) {
                    break;
                }
            }
            if let Some((a, b, unique_cause)) = found {
                return Independence::Shown { a, b, unique_cause };
            }
            if constants[c].is_some() {
                return Independence::NotShown(Suggestion::Impossible);
            }
            if n > MAX_SUGGESTED_CONDITIONS {
                return Independence::NotShown(Suggestion::TooMany);
            }
            let possible = possible.get_or_insert_with(|| every_vector(tree, constants));
            Independence::NotShown(suggest(c, observed, &masks, possible))
        })
        .collect()
}

/// Every distinct vector the decision's structure can produce.
fn every_vector(tree: &Node, constants: &[Option<bool>]) -> Vec<(Vector, Vec<bool>)> {
    let n = constants.len();
    let mut out: Vec<Vector> = Vec::new();
    for bits in 0u32..(1u32 << n) {
        let assign: Vec<bool> = (0..n)
            .map(|k| constants[k].unwrap_or(bits >> k & 1 == 1))
            .collect();
        let v = evaluate(tree, &assign);
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out.into_iter()
        .map(|v| {
            let m = masked(tree, &v.values);
            (v, m)
        })
        .collect()
}

fn suggest(
    c: usize,
    observed: &[Vector],
    masks: &[Vec<bool>],
    possible: &[(Vector, Vec<bool>)],
) -> Suggestion {
    let mut best: Option<(Vector, usize, bool)> = None;
    for (i, o) in observed.iter().enumerate() {
        for (w, mw) in possible {
            if shows(c, o, &masks[i], w, mw) {
                let unique = unique_cause(c, o, w);
                if best.as_ref().is_none_or(|b| unique && !b.2) {
                    best = Some((w.clone(), i, unique));
                }
            }
        }
    }
    if let Some((vector, with, _)) = best {
        return Suggestion::Add { vector, with };
    }
    for (i, (a, ma)) in possible.iter().enumerate() {
        for (b, mb) in &possible[i + 1..] {
            if shows(c, a, ma, b, mb) {
                return Suggestion::AddTwo(a.clone(), b.clone());
            }
        }
    }
    Suggestion::Impossible
}
