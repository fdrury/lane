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
fn levels(m: &Machine) -> Vec<u32> {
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
fn ends(s: &Seg) -> Vec<N> {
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
