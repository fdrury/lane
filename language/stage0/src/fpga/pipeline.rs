//! Meeting a clock target (`--clock`, LN-1808, LN-2061): a cycle whose
//! estimated logic is deeper than the target allows is split in two
//! with registers between, a pass of its loop taking one cycle more.
//!
//! The cut is at half the cycle's levels: every value at or below the
//! cut that the rest of the cycle needs is computed in the first cycle
//! and held in a register (`reg_cut...`), and the second cycle computes
//! the rest from those registers, as before: the same next state, the
//! same register updates, the result, the fault, and the block RAM reads
//! and writes. Nothing else changes in the first cycle, so the
//! machine's registers hold their values into the second; an input or a
//! block RAM's read register the rest needs is held too, as they change
//! after the first cycle. Only a state machine's cycles are split: a
//! design with no loop keeps its timing, which is its interface.

use std::collections::HashMap;

use super::depth;
use super::exec::{Machine, RegInfo, Seg};
use super::graph::{Op, N};

/// The operands of a node.
fn operands(op: Op) -> Vec<N> {
    match op {
        Op::Const(_) | Op::Input(_) | Op::Reg(_) | Op::InElem(..) | Op::MemData(_) => vec![],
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
    }
}

/// The node with its operands replaced.
fn with_operands(op: Op, f: &mut dyn FnMut(N) -> N) -> Op {
    match op {
        Op::Add(a, b) => Op::Add(f(a), f(b)),
        Op::Sub(a, b) => Op::Sub(f(a), f(b)),
        Op::Mul(a, b) => Op::Mul(f(a), f(b)),
        Op::Quot(a, b) => Op::Quot(f(a), f(b)),
        Op::Rem(a, b) => Op::Rem(f(a), f(b)),
        Op::Cmp(c, a, b) => Op::Cmp(c, f(a), f(b)),
        Op::And(a, b) => Op::And(f(a), f(b)),
        Op::Or(a, b) => Op::Or(f(a), f(b)),
        Op::Xor(a, b) => Op::Xor(f(a), f(b)),
        Op::BitAnd(a, b) => Op::BitAnd(f(a), f(b)),
        Op::BitOr(a, b) => Op::BitOr(f(a), f(b)),
        Op::BitXor(a, b) => Op::BitXor(f(a), f(b)),
        Op::Mux(c, a, b) => Op::Mux(f(c), f(a), f(b)),
        Op::Shr(a, k) => Op::Shr(f(a), k),
        Op::Low(a, k) => Op::Low(f(a), k),
        Op::Not(a) => Op::Not(f(a)),
        Op::Narrow(a) => Op::Narrow(f(a)),
        Op::BitNot(a, k) => Op::BitNot(f(a), k),
        Op::Shl(a, s, k) => Op::Shl(f(a), s, k),
        Op::Wrap(a, k) => Op::Wrap(f(a), k),
        leaf => leaf,
    }
}

/// Splits the cycle of state `which` (`None`: the entry's) at half its
/// levels. Gives false when it can't make the cycle shallower (its
/// depth is one operation).
pub fn split(m: &mut Machine, which: Option<usize>) -> bool {
    let d = depth::levels(m);
    let seg = match which {
        Some(k) => m.states[k].1.clone(),
        None => m.entry.clone(),
    };
    let before = depth::seg_depth(&d, &seg);
    if before < 2 || !seg.events.is_empty() {
        return false;
    }
    let cut = before / 2;
    let number = m.states.len();
    let mut cuts: Vec<(N, N)> = Vec::new(); // (old node, its register's node)
    let mut new: HashMap<N, N> = HashMap::new();
    // Rebuilds node `n` for the second cycle (operands first, so a
    // simple recursion; the graph is a DAG in node order).
    fn rebuild(
        m: &mut Machine,
        d: &[u32],
        cut: u32,
        number: usize,
        n: N,
        new: &mut HashMap<N, N>,
        cuts: &mut Vec<(N, N)>,
    ) -> N {
        if let Some(r) = new.get(&n) {
            return *r;
        }
        let node = m.graph.nodes[n as usize].clone();
        let r = match node.op {
            // Constants, the machine's registers (unchanged in the first
            // cycle) and a parameter's loaded memory (unchanged while
            // busy) are read as they are.
            Op::Const(_) | Op::Reg(_) | Op::InElem(..) => n,
            _ if d[n as usize] <= cut => {
                let reg = m.regs.len() as u32;
                m.regs.push(RegInfo {
                    name: format!("reg_cut{number}_{}", cuts.len()),
                    kind: node.kind,
                });
                let rn = m.graph.reg(reg, node.kind);
                cuts.push((n, rn));
                rn
            }
            op => {
                let mut ops = Vec::new();
                for a in operands(op) {
                    ops.push(rebuild(m, d, cut, number, a, new, cuts));
                }
                let mut it = ops.into_iter();
                let op2 = with_operands(op, &mut |_| it.next().unwrap());
                if op2 == op {
                    n
                } else {
                    m.graph.remake(op2, node.kind)
                }
            }
        };
        new.insert(n, r);
        r
    }
    let mut map = |m: &mut Machine, n: N| rebuild(m, &d, cut, number, n, &mut new, &mut cuts);
    let mut second = seg.clone();
    for (c, _) in second.next.iter_mut() {
        *c = map(m, *c);
    }
    for (_, n) in second.updates.iter_mut() {
        *n = map(m, *n);
    }
    second.done = map(m, second.done);
    second.fault = map(m, second.fault);
    for n in second.result.iter_mut() {
        *n = map(m, *n);
    }
    for (_, a) in second.reads.iter_mut() {
        *a = map(m, *a);
    }
    for (_, we, a, data) in second.mem_writes.iter_mut() {
        *we = map(m, *we);
        *a = map(m, *a);
        *data = map(m, *data);
    }
    let d2 = depth::levels(m);
    let after = depth::seg_depth(&d2, &second);
    if after >= before {
        return false;
    }
    let yes = m.graph.flag(true);
    let no = m.graph.flag(false);
    let first = Seg {
        next: vec![(yes, number)],
        updates: cuts
            .iter()
            .map(|(old, rn)| {
                let Op::Reg(r) = m.graph.op(*rn) else {
                    unreachable!()
                };
                (r, *old)
            })
            .collect(),
        done: no,
        result: Vec::new(),
        fault: no,
        reads: Vec::new(),
        mem_writes: Vec::new(),
        events: Vec::new(),
    };
    let base = match which {
        Some(k) => m.states[k].0.clone(),
        None => "STATE_START".to_string(),
    };
    let name = format!("{base}_SPLIT{number}");
    match which {
        Some(k) => m.states[k].1 = first,
        None => m.entry = first,
    }
    m.states.push((name, second));
    true
}

/// Splits the deepest cycle, again and again, until every cycle is at
/// most `budget` levels or the deepest can't be split. Gives the number
/// of splits.
pub fn meet(m: &mut Machine, budget: u32) -> usize {
    let mut splits = 0;
    while m.states.len() < 4096 {
        let d = depth::levels(m);
        let mut deepest = (depth::seg_depth(&d, &m.entry), None);
        for (k, (_, s)) in m.states.iter().enumerate() {
            let x = depth::seg_depth(&d, s);
            if x > deepest.0 {
                deepest = (x, Some(k));
            }
        }
        if deepest.0 <= budget || !split(m, deepest.1) {
            break;
        }
        splits += 1;
    }
    splits
}
