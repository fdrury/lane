//! An estimate of each clock cycle's logic depth (LN-1808, LN-2059): how
//! many levels of logic its longest path from a register or an input to
//! a register or an output goes through, which sets how fast the clock
//! can be. It is counted on the graph, before synthesis, so it is a
//! guide, not a timing report: a place-and-route tool's (nextpnr's
//! `Max frequency`) is the real one.
//!
//! The levels, per operation: wiring (a constant, a shift by a constant,
//! taking low bits, a narrowing) none; a gate or a multiplexer 1; an
//! adder, a subtracter or a comparison 1 and one more for each 8 bits of
//! its carry chain; a multiplier 2 and one more for each 4 bits of its
//! narrower operand; a divider a subtracter and a multiplexer for each
//! bit of its quotient.

use super::exec::{Machine, Seg};
use super::graph::{Op, N};

/// The levels of each node, from its operands' (every node comes after
/// its operands).
pub fn levels(m: &Machine) -> Vec<u32> {
    let g = &m.graph;
    let mut d = vec![0u32; g.nodes.len()];
    for (k, node) in g.nodes.iter().enumerate() {
        let w = |n: N| g.kind(n).width();
        let at = |n: N| d[n as usize];
        let chain = |a: N, b: N| 1 + w(a).max(w(b)).div_ceil(8);
        d[k] = match node.op {
            Op::Const(_) | Op::Input(_) | Op::Reg(_) | Op::InElem(..) | Op::MemData(_) => 0,
            Op::Shr(a, _) | Op::Low(a, _) | Op::Narrow(a) | Op::Shl(a, _, _) | Op::Wrap(a, _) => {
                at(a)
            }
            Op::Not(a) | Op::BitNot(a, _) => at(a),
            Op::And(a, b)
            | Op::Or(a, b)
            | Op::Xor(a, b)
            | Op::BitAnd(a, b)
            | Op::BitOr(a, b)
            | Op::BitXor(a, b) => at(a).max(at(b)) + 1,
            Op::Mux(c, a, b) => at(c).max(at(a)).max(at(b)) + 1,
            Op::Add(a, b) | Op::Sub(a, b) | Op::Cmp(_, a, b) => at(a).max(at(b)) + chain(a, b),
            Op::Mul(a, b) => at(a).max(at(b)) + 2 + w(a).min(w(b)).div_ceil(4),
            Op::Quot(a, b) | Op::Rem(a, b) => at(a).max(at(b)) + w(a) * (2 + w(b).div_ceil(8)),
        };
    }
    d
}

/// What a cycle computes that a register or an output takes.
pub fn ends(s: &Seg) -> Vec<N> {
    let mut out: Vec<N> = s.next.iter().map(|(c, _)| *c).collect();
    out.extend(s.updates.iter().map(|(_, n)| *n));
    out.extend([s.done, s.fault]);
    out.extend(s.result.iter());
    out.extend(s.reads.iter().map(|(_, a)| *a));
    for (_, we, a, d) in &s.mem_writes {
        out.extend([*we, *a, *d]);
    }
    for (_, en, d) in &s.events {
        out.extend([*en, *d]);
    }
    out
}

/// The deepest cycle: its levels, and the state it runs in (`None` for
/// the entry: the cycle `start__flag` is set, or the whole of a
/// combinational design).
pub fn deepest(m: &Machine) -> (u32, Option<String>) {
    let d = levels(m);
    let depth = |s: &Seg| ends(s).iter().map(|n| d[*n as usize]).max().unwrap_or(0);
    let mut best = (depth(&m.entry), None);
    for (name, s) in &m.states {
        let k = depth(s);
        if k > best.0 {
            best = (k, Some(name.clone()));
        }
    }
    best
}

/// A cycle's levels: its deepest end.
pub fn seg_depth(d: &[u32], s: &Seg) -> u32 {
    ends(s).iter().map(|n| d[*n as usize]).max().unwrap_or(0)
}

/// An operation in words, for the path a clock target misses on.
fn what(m: &Machine, n: N) -> Option<String> {
    let g = &m.graph;
    let w = |n: N| g.kind(n).width();
    Some(match g.op(n) {
        Op::Quot(a, b) | Op::Rem(a, b) => {
            format!("a division of a {}-bit value by a {}-bit value", w(a), w(b))
        }
        Op::Mul(a, b) => format!("a {}-by-{}-bit multiplication", w(a), w(b)),
        Op::Add(a, b) | Op::Sub(a, b) => {
            format!("a {}-bit addition or subtraction", w(a).max(w(b)))
        }
        Op::Cmp(_, a, b) => format!("a {}-bit comparison", w(a).max(w(b))),
        Op::Mux(..) => "a multiplexer".to_string(),
        Op::And(..) | Op::Or(..) | Op::Xor(..) => "a gate".to_string(),
        Op::BitAnd(..) | Op::BitOr(..) | Op::BitXor(..) => "a bitwise gate".to_string(),
        _ => return None,
    })
}

/// The deepest cycle's path, for a clock target: its levels, its state,
/// the operation that takes most of it, and whether that operation is a
/// division.
pub struct Critical {
    pub levels: u32,
    pub state: Option<String>,
    /// The operation taking the most levels, and how many.
    pub main: Option<(String, u32)>,
    pub division: bool,
    /// The operations on the path, in words, with how many of each.
    pub through: Vec<(String, u32)>,
}

pub fn critical(m: &Machine) -> Critical {
    let d = levels(m);
    let g = &m.graph;
    let (levels, state) = deepest(m);
    let seg = match &state {
        Some(name) => &m.states.iter().find(|(n, _)| n == name).unwrap().1,
        None => &m.entry,
    };
    let mut at = ends(seg)
        .into_iter()
        .max_by_key(|n| d[*n as usize])
        .unwrap_or(0);
    let mut main: Option<(N, u32)> = None;
    let mut through: Vec<(String, u32)> = Vec::new();
    loop {
        let ops: Vec<N> = match g.op(at) {
            Op::Add(a, b)
            | Op::Sub(a, b)
            | Op::Mul(a, b)
            | Op::Quot(a, b)
            | Op::Rem(a, b)
            | Op::Cmp(_, a, b)
            | Op::And(a, b)
            | Op::Or(a, b)
            | Op::Xor(a, b)
            | Op::BitAnd(a, b)
            | Op::BitOr(a, b)
            | Op::BitXor(a, b) => vec![a, b],
            Op::Mux(c, a, b) => vec![c, a, b],
            Op::Shr(a, _)
            | Op::Low(a, _)
            | Op::Not(a)
            | Op::Narrow(a)
            | Op::BitNot(a, _)
            | Op::Shl(a, _, _)
            | Op::Wrap(a, _) => vec![a],
            _ => vec![],
        };
        let Some(&next) = ops.iter().max_by_key(|n| d[**n as usize]) else {
            break;
        };
        let step = d[at as usize] - d[next as usize];
        if step > 0 {
            if main.is_none_or(|(_, k)| step > k) {
                main = Some((at, step));
            }
            if let Some(w) = what(m, at) {
                match through.iter_mut().find(|(t, _)| *t == w) {
                    Some(e) => e.1 += 1,
                    None => through.push((w, 1)),
                }
            }
        }
        at = next;
    }
    Critical {
        levels,
        state,
        division: main.is_some_and(|(n, _)| matches!(g.op(n), Op::Quot(..) | Op::Rem(..))),
        main: main.and_then(|(n, k)| what(m, n).map(|w| (w, k))),
        through,
    }
}

/// Where a state is, in words: `the loop at line 31 (STATE_LINE31_AT47)`.
pub fn place(state: &Option<String>, sequential: bool) -> String {
    match state {
        None if sequential => "the cycle `start__flag` is set".to_string(),
        None => "the whole design, which has no loop".to_string(),
        Some(s) => {
            let line = s
                .split('_')
                .find_map(|p| p.strip_prefix("LINE"))
                .and_then(|l| l.parse::<u32>().ok());
            match line {
                Some(l) => format!("the loop at line {l} ({s})"),
                // A cycle a clock target split off the first.
                None if s.starts_with("STATE_START_SPLIT") => {
                    format!("a part split off the cycle `start__flag` is set ({s})")
                }
                None => s.clone(),
            }
        }
    }
}
