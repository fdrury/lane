//! The engine's call stack a module can use, bounded when compiling
//! (LN-2034).
//!
//! WebAssembly's call stack belongs to the engine: a module can't size
//! it, and its frames are the engine's machine code's, not the module's.
//! What the compiler knows is every routine's values (its parameters and
//! locals) and every call, and each recursion cycle's stated depth (R5).
//! From those it bounds the deepest stack by a stated model of a frame,
//! as native code bounds its own (`../native/thumb/mod.rs`'s `deepest`):
//!
//! - a frame is `FRAME_BYTES` for the return address, the frame pointer,
//!   the saved registers and the engine's own record, plus
//!   `VALUE_BYTES` for each parameter and local and for
//!   `OPERAND_VALUES` operands in flight (a compiler such as Cranelift
//!   keeps them in registers or 8-byte slots; 16 leaves room for both);
//! - a recursion cycle (`-- recursion <= N;`) runs at most N + 1 calls of
//!   its routines at once, as the VM's depth check allows, each at the
//!   largest of their frames;
//! - the runtime's routines and the WASI calls below the deepest routine
//!   take `RUNTIME_BYTES`.
//!
//! The bound is written into the module (a custom section, `lane.stack`)
//! and checked against the stack the target says the engine gives
//! (`stack__kibibytes` in a bakery `target` block whose `system` is
//! `wasi-wasm32`, or wasmtime's default), and `lane run --target` gives
//! the engine that stack.

use crate::ir::{Op, Program as Ir};

/// A frame's fixed part, in bytes.
pub const FRAME_BYTES: u64 = 64;
/// Each value a frame holds, in bytes.
pub const VALUE_BYTES: u64 = 16;
/// The operands a frame is counted to hold besides its locals.
pub const OPERAND_VALUES: u64 = 16;
/// The runtime's deepest routine and a WASI call, under any routine.
pub const RUNTIME_BYTES: u64 = 8 * 1024;

/// The bound: bytes, and the most calls of the program's routines at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bound {
    pub bytes: u64,
    pub calls: u64,
}

/// A routine's frame by the model, from its count of parameters and locals.
pub fn frame(values: u64) -> u64 {
    FRAME_BYTES + VALUE_BYTES * (values + OPERAND_VALUES)
}

/// The deepest stack from `roots`, given each compiled routine's values
/// (`None` for a routine not compiled). `None` when a routine recurses
/// outside a stated cycle (the checker refuses that first, R5).
pub fn bound(ir: &Ir, values: &[Option<u64>], roots: &[usize]) -> Option<Bound> {
    let callees: Vec<Vec<usize>> = ir
        .funcs
        .iter()
        .map(|f| {
            let mut v: Vec<usize> = (f.entry..f.end)
                .filter_map(|at| match ir.code[at as usize] {
                    Op::Call(g, ..) => Some(g as usize),
                    _ => None,
                })
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        })
        .collect();
    let mut most = Bound::default();
    for &r in roots {
        let b = deepest(ir, values, &callees, r, &mut Vec::new())?;
        if b.bytes > most.bytes {
            most = b;
        }
    }
    Some(Bound {
        bytes: most.bytes + RUNTIME_BYTES,
        calls: most.calls,
    })
}

fn deepest(
    ir: &Ir,
    values: &[Option<u64>],
    callees: &[Vec<usize>],
    f: usize,
    seen: &mut Vec<usize>,
) -> Option<Bound> {
    if seen.contains(&f) {
        return None;
    }
    seen.push(f);
    let frame_of = |k: usize| frame(values[k].unwrap_or(0));
    let cycle = ir.cycles.iter().find(|c| c.members.contains(&(f as u32)));
    let result = match cycle {
        Some(c) => {
            let members: Vec<usize> = c.members.iter().map(|&m| m as usize).collect();
            seen.extend(members.iter().copied().filter(|&m| m != f));
            let mut below = Bound::default();
            let mut largest = 0u64;
            for &m in &members {
                largest = largest.max(frame_of(m));
                for &g in &callees[m] {
                    if !members.contains(&g) {
                        let b = deepest(ir, values, callees, g, seen)?;
                        if b.bytes > below.bytes {
                            below = b;
                        }
                    }
                }
            }
            seen.truncate(seen.len() - (members.len() - 1));
            let calls = c.depth.saturating_add(1);
            Some(Bound {
                bytes: calls.saturating_mul(largest).saturating_add(below.bytes),
                calls: calls.saturating_add(below.calls),
            })
        }
        None => {
            let mut below = Bound::default();
            for &g in &callees[f] {
                let b = deepest(ir, values, callees, g, seen)?;
                if b.bytes > below.bytes {
                    below = b;
                }
            }
            Some(Bound {
                bytes: frame_of(f) + below.bytes,
                calls: 1 + below.calls,
            })
        }
    };
    seen.pop();
    result
}

/// The `lane.stack` custom section's text: what a host reads to know the
/// stack the module needs.
pub fn section(b: Bound) -> Vec<u8> {
    format!(
        "deepest call stack: {} bytes, {} calls (frame model: {FRAME_BYTES} bytes and {VALUE_BYTES} a value, with {OPERAND_VALUES} operands; runtime {RUNTIME_BYTES} bytes; LN-2034)",
        b.bytes, b.calls
    )
    .into_bytes()
}
