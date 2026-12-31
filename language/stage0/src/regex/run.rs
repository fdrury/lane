//! Running a compiled pattern. The native routines
//! (`native/regex_runtime.rs`) follow these steps exactly, so the two
//! agree on every match, and on when a budget runs out.

use super::{Captures, Inst, Program, SLOTS};

// How many steps the searches that never backtrack have run on this
// thread, for the tests that a search's work grows only linearly
// (LN-2171): a count, unlike a time, is the same on a loaded machine.
#[cfg(test)]
thread_local! {
    static STEPS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn count_step() {
    STEPS.with(|s| s.set(s.get() + 1));
}

#[cfg(not(test))]
#[inline(always)]
fn count_step() {}

/// The steps the searches that never backtrack have run on this thread:
/// an instruction explored without reading, or a waiting thread tried
/// against a character. Each happens at most once per instruction per
/// position, so a search of `n` characters by a program of `k`
/// instructions takes at most `2 * k * (n + 1)` steps.
#[cfg(test)]
pub(crate) fn steps() -> u64 {
    STEPS.with(std::cell::Cell::get)
}

/// A backtracking search ran out of its budget of steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spent;

/// Threads waiting at one position: each an instruction that reads a
/// character (or `Match`), and its captures. At most one per instruction.
struct Threads {
    pcs: Vec<u32>,
    caps: Vec<Captures>,
}

impl Threads {
    fn new(n: usize) -> Threads {
        Threads {
            pcs: Vec::with_capacity(n),
            caps: Vec::with_capacity(n),
        }
    }

    fn clear(&mut self) {
        self.pcs.clear();
        self.caps.clear();
    }
}

enum Frame {
    Explore(u32),
    Restore(usize, Option<usize>),
}

/// Whether `inst` reads character `c`.
fn reads(inst: Inst, c: u8) -> bool {
    match inst {
        Inst::Char(x) => x == c,
        Inst::Any => true,
        Inst::Set(bits, high) => {
            if c < 128 {
                (bits >> c) & 1 == 1
            } else {
                high
            }
        }
        _ => false,
    }
}

/// Every thread `pc` leads to at `pos` without reading, added to `list`
/// in priority order, each instruction once (`mark` holds `pos + 1` for
/// those already added at `pos`). The stack replaces recursion: an
/// instruction is explored at most once, and each pushes at most two
/// frames, so it never holds more than twice the program's length.
#[allow(clippy::too_many_arguments)]
fn add(
    p: &Program,
    text: &[u8],
    list: &mut Threads,
    mark: &mut [usize],
    stack: &mut Vec<Frame>,
    pc: u32,
    mut caps: Captures,
    pos: usize,
    eol: bool,
) {
    stack.push(Frame::Explore(pc));
    while let Some(f) = stack.pop() {
        let pc = match f {
            Frame::Restore(slot, old) => {
                caps[slot] = old;
                continue;
            }
            Frame::Explore(pc) => pc,
        };
        if mark[pc as usize] == pos + 1 {
            continue;
        }
        mark[pc as usize] = pos + 1;
        count_step();
        match p.insts[pc as usize] {
            Inst::Jump(x) => stack.push(Frame::Explore(x)),
            Inst::Split(x, y) => {
                stack.push(Frame::Explore(y));
                stack.push(Frame::Explore(x));
            }
            Inst::Save(n) => {
                let n = usize::from(n);
                stack.push(Frame::Restore(n, caps[n]));
                caps[n] = Some(pos);
                stack.push(Frame::Explore(pc + 1));
            }
            Inst::Start => {
                if pos == 0 {
                    stack.push(Frame::Explore(pc + 1));
                }
            }
            Inst::End => {
                if eol && pos == text.len() {
                    stack.push(Frame::Explore(pc + 1));
                }
            }
            Inst::Mark(_) | Inst::Moved(_) => stack.push(Frame::Explore(pc + 1)),
            // Refused when compiling for this search.
            Inst::Back(..) => {}
            Inst::Char(_) | Inst::Any | Inst::Set(..) | Inst::Match => {
                list.pcs.push(pc);
                list.caps.push(caps);
            }
        }
    }
}

/// POSIX's leftmost-longest match: the match that starts first, and of
/// those the longest; among threads that end there, the first in priority
/// (an alternative before the ones after it, one more repetition before
/// one fewer) gives the groups. Threads are kept in priority order, and a
/// thread that started later always comes after one that started earlier,
/// so once a match is found no new thread starts, and the ones that
/// started after it are dropped.
///
/// With `whether`, only whether any match exists: the search stops at the first thread that reaches `Match` (LN-1837), with its
/// captures, which need not be the leftmost-longest match's. The search
/// starts at position `from` (LN-1838), and positions stay the whole
/// text's: `^` matches only at 0 and `$` only at the text's end, as with
/// POSIX's `REG_NOTBOL` from any later start. Without `eol`, `$` doesn't
/// match at the end of `text`, which is then a cut before the end of the
/// text searched (POSIX's `REG_NOTEOL`, LN-2084).
pub(super) fn search_with(
    p: &Program,
    text: &[u8],
    from: usize,
    whether: bool,
    eol: bool,
) -> Option<Captures> {
    let n = p.insts.len();
    let mut now = Threads::new(n);
    let mut next = Threads::new(n);
    let mut mark = vec![0usize; n];
    let mut stack = Vec::with_capacity(2 * n + 2);
    let mut best: Option<Captures> = None;
    let mut pos = from;
    loop {
        if best.is_none() {
            add(
                p,
                text,
                &mut now,
                &mut mark,
                &mut stack,
                0,
                [None; SLOTS],
                pos,
                eol,
            );
        }
        if now.pcs.is_empty() && (best.is_some() || pos >= text.len()) {
            break;
        }
        for k in 0..now.pcs.len() {
            count_step();
            let (pc, caps) = (now.pcs[k], now.caps[k]);
            if let Some(b) = &best {
                if caps[0] > b[0] {
                    continue;
                }
            }
            let inst = p.insts[pc as usize];
            if inst == Inst::Match {
                let better = match &best {
                    None => true,
                    Some(b) => caps[0] < b[0] || (caps[0] == b[0] && caps[1] > b[1]),
                };
                if better {
                    best = Some(caps);
                    if whether {
                        return best;
                    }
                }
            } else if pos < text.len() && reads(inst, text[pos]) {
                add(
                    p,
                    text,
                    &mut next,
                    &mut mark,
                    &mut stack,
                    pc + 1,
                    caps,
                    pos + 1,
                    eol,
                );
            }
        }
        if pos >= text.len() {
            break;
        }
        std::mem::swap(&mut now, &mut next);
        next.clear();
        pos += 1;
    }
    best
}

enum Step {
    Try(u32, usize),
    Restore(usize, Option<usize>),
    RestoreLoop(usize, usize),
}

/// The leftmost-longest match by depth-first search, for patterns with
/// back-references: from each start in turn, every path is tried (a split's
/// first branch first), and the longest match found from the first start
/// that has one is the answer; the first path found to reach it gives the
/// groups. Each instruction run is a step, and the search ends with
/// [`Spent`] when `budget` steps have run. A stack entry is pushed only by
/// a step, so the stack never holds more than `budget` entries. The first
/// start is `from` (LN-1838), and `eol` says whether `$` matches at the end
/// of `text`, as in [`search_with`].
pub(super) fn backtrack(
    p: &Program,
    text: &[u8],
    from: usize,
    budget: u64,
    eol: bool,
) -> Result<Option<Captures>, Spent> {
    let mut steps: u64 = 0;
    let mut stack: Vec<Step> = Vec::new();
    let mut loops = vec![usize::MAX; p.loops];
    for start in from..=text.len() {
        let mut caps: Captures = [None; SLOTS];
        let mut best: Option<Captures> = None;
        stack.push(Step::Try(0, start));
        while let Some(s) = stack.pop() {
            let (mut pc, mut pos) = match s {
                Step::Restore(slot, old) => {
                    caps[slot] = old;
                    continue;
                }
                Step::RestoreLoop(k, old) => {
                    loops[k] = old;
                    continue;
                }
                Step::Try(pc, pos) => (pc as usize, pos),
            };
            loop {
                if steps == budget {
                    return Err(Spent);
                }
                steps += 1;
                match p.insts[pc] {
                    i @ (Inst::Char(_) | Inst::Any | Inst::Set(..)) => {
                        if pos < text.len() && reads(i, text[pos]) {
                            pc += 1;
                            pos += 1;
                        } else {
                            break;
                        }
                    }
                    Inst::Split(x, y) => {
                        stack.push(Step::Try(y, pos));
                        pc = x as usize;
                    }
                    Inst::Jump(x) => pc = x as usize,
                    Inst::Save(n) => {
                        let n = usize::from(n);
                        stack.push(Step::Restore(n, caps[n]));
                        caps[n] = Some(pos);
                        pc += 1;
                    }
                    Inst::Start => {
                        if pos != 0 {
                            break;
                        }
                        pc += 1;
                    }
                    Inst::End => {
                        if !eol || pos != text.len() {
                            break;
                        }
                        pc += 1;
                    }
                    Inst::Mark(k) => {
                        let k = k as usize;
                        stack.push(Step::RestoreLoop(k, loops[k]));
                        loops[k] = pos;
                        pc += 1;
                    }
                    Inst::Moved(k) => {
                        if loops[k as usize] == pos {
                            break;
                        }
                        pc += 1;
                    }
                    Inst::Back(g, folded) => {
                        let g = usize::from(g);
                        let (Some(s), Some(e)) = (caps[2 * g], caps[2 * g + 1]) else {
                            break;
                        };
                        let len = e - s;
                        let same = |a: &[u8], b: &[u8]| {
                            if folded {
                                a.eq_ignore_ascii_case(b)
                            } else {
                                a == b
                            }
                        };
                        if pos + len <= text.len() && same(&text[s..e], &text[pos..pos + len]) {
                            pos += len;
                            pc += 1;
                        } else {
                            break;
                        }
                    }
                    Inst::Match => {
                        if best.is_none_or(|b| caps[1] > b[1]) {
                            best = Some(caps);
                        }
                        break;
                    }
                }
            }
        }
        if best.is_some() {
            return Ok(best);
        }
    }
    Ok(None)
}
