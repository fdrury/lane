//! From the IR's jumps back to structured control flow.
//!
//! The IR is linear code with jumps (`ir/mod.rs`); WebAssembly has only
//! `block`, `loop` and `if`, and branches to the end of a block or the
//! start of a loop. The lowering made the jumps from contexts, `if`s,
//! `on`s and for-eaches, so their graph is *reducible*: every loop has
//! one entry, its header, which dominates the rest of it. For such a
//! graph structured code can always be recovered without copying code or
//! adding variables. This file finds the graph's basic blocks, their
//! reverse postorder and dominator tree, which blocks head loops and
//! which are merge points, as Ramsey's "Beyond Relooper" (2022) does;
//! `gen.rs` then walks the dominator tree and writes a `loop` for each
//! loop header, a `block` ending just before each merge point, and an
//! `if` for each two-way branch.
//!
//! How others do it: Emscripten's original Relooper rebuilds loops and
//! ifs from shapes and falls back to a label variable and a dispatch loop;
//! Binaryen's newer pass and LLVM's WebAssembly back end (CFGStackify,
//! used by Rust and Clang for wasm32-wasip1) place blocks and loops from
//! the dominator tree, as here; Go's port compiles every function to one
//! big loop and a jump table, which handles any graph but hides the
//! structure. Lane's graphs are always reducible, so the dominator-tree
//! method is enough, and its output reads like the source's contexts; a
//! graph that isn't reducible is refused (L1321), never miscompiled.

/// How an instruction leaves its block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// It doesn't: the next instruction follows.
    Next,
    /// Always to the target.
    Goto(u32),
    /// To the target when taken, else to the next instruction.
    Branch(u32),
    /// Out of the function (or never: a stop).
    Stop,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub start: u32,
    /// One past its last instruction.
    pub end: u32,
    /// How its last instruction leaves it.
    pub exit: Exit,
    /// Its successors: for a branch, the next block first, then the
    /// target.
    pub succs: Vec<usize>,
}

pub struct Cfg {
    pub blocks: Vec<Block>,
    /// Reachable blocks in reverse postorder.
    pub rpo: Vec<usize>,
    /// Each block's position in `rpo`; `usize::MAX` if unreachable.
    pub order: Vec<usize>,
    /// Each reachable block's immediate dominator (the entry's is itself).
    pub idom: Vec<usize>,
    pub loop_header: Vec<bool>,
    pub merge: Vec<bool>,
}

impl Cfg {
    /// The graph of the instructions `start..end`, where `exit(at)` says
    /// how instruction `at` leaves its block. `Err` names a jump that
    /// enters a loop other than at its header.
    pub fn build(start: u32, end: u32, exit: impl Fn(u32) -> Exit) -> Result<Cfg, u32> {
        let n = (end - start) as usize;
        let mut leader = vec![false; n + 1];
        leader[0] = true;
        leader[n] = true;
        for at in start..end {
            let e = exit(at);
            match e {
                Exit::Next => {}
                Exit::Goto(t) | Exit::Branch(t) => {
                    leader[(t - start) as usize] = true;
                    leader[(at + 1 - start) as usize] = true;
                }
                Exit::Stop => leader[(at + 1 - start) as usize] = true,
            }
        }
        let mut block_of = vec![usize::MAX; n + 1];
        let mut blocks = Vec::new();
        let mut k = 0;
        while k < n {
            let mut j = k + 1;
            while !leader[j] {
                j += 1;
            }
            for slot in block_of.iter_mut().take(j).skip(k) {
                *slot = blocks.len();
            }
            let last = start + j as u32 - 1;
            blocks.push(Block {
                start: start + k as u32,
                end: start + j as u32,
                exit: exit(last),
                succs: Vec::new(),
            });
            k = j;
        }
        let count = blocks.len();
        for b in 0..count {
            let next = block_of[(blocks[b].end - start) as usize];
            let target = |t: u32| block_of[(t - start) as usize];
            let succs = match blocks[b].exit {
                // Falling off the end of the function never happens: the
                // lowering ends every routine with a return or a stop.
                Exit::Next if next == usize::MAX => vec![],
                Exit::Next => vec![next],
                Exit::Goto(t) => vec![target(t)],
                Exit::Branch(t) if next == usize::MAX => vec![target(t)],
                Exit::Branch(t) => vec![next, target(t)],
                Exit::Stop => vec![],
            };
            blocks[b].succs = succs;
        }
        // Reverse postorder, by an explicit stack (no recursion).
        let mut seen = vec![false; count];
        let mut post = Vec::with_capacity(count);
        let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
        seen[0] = true;
        while let Some((b, i)) = stack.pop() {
            if i < blocks[b].succs.len() {
                stack.push((b, i + 1));
                let s = blocks[b].succs[i];
                if !seen[s] {
                    seen[s] = true;
                    stack.push((s, 0));
                }
            } else {
                post.push(b);
            }
        }
        let rpo: Vec<usize> = post.into_iter().rev().collect();
        let mut order = vec![usize::MAX; count];
        for (k, &b) in rpo.iter().enumerate() {
            order[b] = k;
        }
        let mut preds = vec![Vec::new(); count];
        for &b in &rpo {
            for &s in &blocks[b].succs {
                preds[s].push(b);
            }
        }
        // Dominators: Cooper, Harvey and Kennedy's iteration.
        let mut idom = vec![usize::MAX; count];
        idom[0] = 0;
        let intersect = |idom: &[usize], mut a: usize, mut b: usize| {
            while a != b {
                while order[a] > order[b] {
                    a = idom[a];
                }
                while order[b] > order[a] {
                    b = idom[b];
                }
            }
            a
        };
        let mut changed = true;
        while changed {
            changed = false;
            for &b in rpo.iter().skip(1) {
                let mut new = usize::MAX;
                for &p in &preds[b] {
                    if idom[p] == usize::MAX {
                        continue;
                    }
                    new = if new == usize::MAX {
                        p
                    } else {
                        intersect(&idom, p, new)
                    };
                }
                if idom[b] != new {
                    idom[b] = new;
                    changed = true;
                }
            }
        }
        let dominates = |a: usize, mut b: usize| loop {
            if a == b {
                return true;
            }
            if b == 0 {
                return false;
            }
            b = idom[b];
        };
        let mut loop_header = vec![false; count];
        let mut merge = vec![false; count];
        for &b in &rpo {
            let mut forward = 0;
            for &p in &preds[b] {
                if order[p] >= order[b] {
                    if !dominates(b, p) {
                        return Err(blocks[p].start);
                    }
                    loop_header[b] = true;
                } else {
                    forward += 1;
                }
            }
            merge[b] = forward >= 2;
        }
        Ok(Cfg {
            blocks,
            rpo,
            order,
            idom,
            loop_header,
            merge,
        })
    }

    /// The merge points among `b`'s children in the dominator tree, the
    /// one latest in reverse postorder first (its block is outermost).
    pub fn merge_children(&self, b: usize) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .rpo
            .iter()
            .copied()
            .filter(|&c| c != b && self.idom[c] == b && self.merge[c])
            .collect();
        out.sort_by_key(|&c| std::cmp::Reverse(self.order[c]));
        out
    }

    /// Is the edge from `from` to `to` a loop's back edge?
    pub fn backward(&self, from: usize, to: usize) -> bool {
        self.order[to] <= self.order[from]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loop_and_an_if_are_found() {
        // 0: test; 1: branch to 4; 2: body; 3: goto 0; 4: return
        let exits = [
            Exit::Next,
            Exit::Branch(4),
            Exit::Next,
            Exit::Goto(0),
            Exit::Stop,
        ];
        let cfg = Cfg::build(0, 5, |at| exits[at as usize]).unwrap();
        assert_eq!(cfg.blocks.len(), 3);
        assert!(cfg.loop_header[0]);
        assert!(!cfg.merge[2]);
    }

    #[test]
    fn a_jump_into_a_loop_is_refused() {
        // 0: branch to 2; 1: goto 3 (enters the loop at 3); 2: next;
        // 3: branch back to 2; 4: return
        let exits = [
            Exit::Branch(2),
            Exit::Goto(3),
            Exit::Next,
            Exit::Branch(2),
            Exit::Stop,
        ];
        assert!(Cfg::build(0, 5, |at| exits[at as usize]).is_err());
    }
}
