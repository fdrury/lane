//! Windows x64 unwind information, `.pdata` and `.xdata` (LN-1628): how a
//! debugger on Windows finds the caller of the routine it stopped in.
//! Written only with `--debug-info`, in sections after the image (`pe.rs`),
//! so the code and data are the same bytes at the same addresses.
//!
//! Windows walks an x64 stack by a table, not by frame pointers: for the
//! address a thread stopped at, it finds the entry (`RUNTIME_FUNCTION`, in
//! `.pdata`) whose code holds it, and undoes what that routine's prologue
//! did, as the entry's `UNWIND_INFO` (in `.xdata`) lists it, to find the
//! return address and the registers its caller had. An address no entry
//! holds is a leaf's, whose return address is at rsp.
//!
//! The description is read back from the machine code, by the crate's own
//! decoder (`disasm.rs`), not taken from what the code generator meant to
//! write. From each routine's first instruction every path is followed,
//! and the stack at each instruction recorded: what the routine has pushed
//! and reserved, whether rbp is its frame pointer, and where it keeps its
//! caller's registers. Then:
//!
//! - **The prologue**, the run at the routine's start of pushes, `mov rbp,
//!   rsp`, `sub rsp, n` and (in a Lane routine) stores of r12 to r15 into
//!   the frame, becomes its unwind codes, each at the offset past the
//!   instruction that did it.
//! - **The body** runs in the state the prologue leaves. A routine with a
//!   frame pointer (Lane's own: `push rbp; mov rbp, rsp; sub rsp, n`) is
//!   unwound from rbp, so its body may push and pop. One without (the
//!   runtime's) keeps rsp where its prologue left it; a stretch where it
//!   has pushed or reserved more has an entry of its own, chained to the
//!   routine's (`UNW_FLAG_CHAININFO`), whose codes undo only the extra.
//! - **A routine in more than one stretch** (the runtime's `open`, whose
//!   three entries jump into one body; a Lane routine's code is one
//!   stretch) has an entry for each later stretch, chained to its first
//!   and with no codes of its own: its frame is set up there. Chained,
//!   rather than a copy of the codes, so that Windows takes the stretches
//!   as one routine: a `jmp` from one stretch to another is then not read
//!   as a tail call (an epilogue), which it would be between two
//!   routines.
//! - **Epilogues**: Windows recognises `add rsp, n`, pops and `ret` by
//!   reading the code, and undoes them itself. A stretch that has undone
//!   part of its prologue but isn't in that form (`pop rdi` and then a
//!   store before `ret`) has an entry of its own describing what is left.
//! - **Leaves** that never move rsp have no entry, as Windows expects.
//!
//! The same analysis gives DWARF's call frame information (`frames`,
//! LN-1617), for every target and both `--debug-info` forms: each
//! instruction's state is a rule for the CFA and the saved registers.
//!
//! Only what control reaches from the routines' entries is decoded, so
//! bytes kept among the code (the Linux runtime's `/proc/self/exe`) are
//! never read as instructions.
//!
//! Before the tables are used, every instruction the paths reach is
//! unwound by a model of Windows' unwinder (`RtlVirtualUnwind`, epilogues
//! and chains included) from a stack laid out as that instruction's state
//! says, and must come out at the return address, with rsp and the
//! caller's registers right; `unwind_tests.rs` also unwinds programs as
//! they run, with Windows' own `RtlVirtualUnwind`.

use std::collections::{BTreeMap, HashMap};

use super::disasm;

/// Registers, numbered as unwind codes and the `CONTEXT`'s integer
/// registers number them.
const NAMES: [&str; 16] = [
    "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15",
];
const RSP: u8 = 4;
const RBP: u8 = 5;

/// The names an instruction writing rsp or rbp would give them.
const STACK_NAMES: [&str; 8] = ["rsp", "esp", "sp", "spl", "rbp", "ebp", "bp", "bpl"];

fn register(name: &str) -> Option<u8> {
    NAMES.iter().position(|n| *n == name).map(|k| k as u8)
}

/// The registers Windows' x64 convention keeps for the caller (but rsp,
/// which unwinding computes): what an unwinder restores.
fn kept(r: u8) -> bool {
    matches!(r, 3 | 5 | 6 | 7 | 12..=15)
}

// Unwind operations (`UNWIND_CODE.UnwindOp`).
const UWOP_PUSH_NONVOL: u8 = 0;
const UWOP_ALLOC_LARGE: u8 = 1;
const UWOP_ALLOC_SMALL: u8 = 2;
const UWOP_SET_FPREG: u8 = 3;
const UWOP_SAVE_NONVOL: u8 = 4;
const UWOP_SAVE_NONVOL_FAR: u8 = 5;
const UNW_FLAG_CHAININFO: u8 = 4;

/// One step a routine has taken on the stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Op {
    /// `push r` in the prologue, keeping `r` for the caller.
    Push(u8),
    /// Bytes reserved: `sub rsp, n`, or a value pushed (8).
    Reserve(u32),
    /// `mov rbp, rsp`: rbp is the frame pointer from here on.
    Frame,
    /// `mov [rbp + offset], r` in the prologue: `r` kept for the caller in
    /// the frame.
    Store(u8, i32),
}

/// The stack at an instruction, before it runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct State {
    ops: Vec<Op>,
    /// With a frame pointer: bytes pushed or reserved past the frame,
    /// which unwinding from rbp needn't know.
    below: u32,
}

impl State {
    fn framed(&self) -> bool {
        self.ops.contains(&Op::Frame)
    }

    fn empty(&self) -> bool {
        self.ops.is_empty() && self.below == 0
    }

    fn keeps(&self, r: u8) -> bool {
        self.ops
            .iter()
            .any(|op| matches!(op, Op::Push(x) | Op::Store(x, _) if *x == r))
    }

    /// `n` more bytes pushed or reserved.
    fn grown(mut self, n: u32) -> State {
        if self.framed() {
            self.below += n;
        } else {
            self.ops.push(Op::Reserve(n));
        }
        self
    }

    /// `n` bytes given back (`add rsp, n`, or a pop into a register that
    /// wasn't kept there).
    fn shrunk(mut self, mut n: u32) -> Result<State, String> {
        if self.framed() {
            if self.below < n {
                return Err(format!("gives back {n:#x} bytes it didn't take"));
            }
            self.below -= n;
            return Ok(self);
        }
        while n > 0 {
            match self.ops.last_mut() {
                Some(Op::Reserve(m)) if *m > n => {
                    *m -= n;
                    n = 0;
                }
                Some(&mut Op::Reserve(m)) => {
                    self.ops.pop();
                    n -= m;
                }
                _ => return Err(format!("gives back {n:#x} bytes it didn't take")),
            }
        }
        Ok(self)
    }

    /// `pop r`.
    fn popped(mut self, r: u8) -> Result<State, String> {
        if self.framed() {
            if self.below >= 8 {
                self.below -= 8;
                return Ok(self);
            }
            let n = self.ops.len();
            if r == RBP && self.below == 0 && self.ops.ends_with(&[Op::Push(RBP), Op::Frame]) {
                self.ops.truncate(n - 2);
                return Ok(self);
            }
            return Err("pops below its frame".into());
        }
        match self.ops.last() {
            Some(Op::Push(x)) if *x == r => {
                self.ops.pop();
                Ok(self)
            }
            Some(Op::Reserve(_)) => self.shrunk(8),
            _ => Err(format!(
                "pops {} where it didn't push it",
                NAMES[r as usize]
            )),
        }
    }
}

/// What an instruction does to the stack or to the flow of control.
enum Kind {
    Push(u8),
    Pop(u8),
    Sub(u32),
    Add(u32),
    /// `mov rbp, rsp`.
    SetFrame,
    /// `mov rsp, rbp`.
    Unframe,
    /// `mov qword [rbp + offset], r`.
    Store(u8, i32),
    Ret,
    /// `int3`: control never passes it.
    Stop,
    Jump(usize),
    Branch(usize),
    Call(Option<usize>),
    /// Writes rsp or rbp in another way, which no unwind code describes.
    Moves,
    Plain,
}

fn immediate(text: &str) -> Option<u32> {
    u32::from_str_radix(text.strip_prefix("0x")?, 16).ok()
}

/// The offset from rbp of a `qword [rbp±0x..]` operand.
fn frame_slot(text: &str) -> Option<i32> {
    let d = text.strip_prefix("qword [rbp")?.strip_suffix(']')?;
    let (sign, hex) = match d.as_bytes().first()? {
        b'+' => (1, &d[1..]),
        b'-' => (-1, &d[1..]),
        _ => return None,
    };
    Some(sign * i32::try_from(immediate(hex)?).ok()?)
}

fn kind(insn: &disasm::Insn) -> Kind {
    let text = insn.text.as_str();
    let (m, rest) = text.split_once(' ').unwrap_or((text, ""));
    let ops: Vec<&str> = if rest.is_empty() {
        Vec::new()
    } else {
        rest.split(", ").collect()
    };
    if insn.conditional {
        return insn
            .branch
            .map_or(Kind::Moves, |t| Kind::Branch(t as usize));
    }
    let other = || {
        if ops.first().is_some_and(|o| STACK_NAMES.contains(o)) && !matches!(m, "cmp" | "test") {
            Kind::Moves
        } else {
            Kind::Plain
        }
    };
    match (m, ops.as_slice()) {
        ("push", [r]) => register(r).map_or(Kind::Moves, Kind::Push),
        ("pop", [r]) => register(r).map_or(Kind::Moves, Kind::Pop),
        ("sub", ["rsp", n]) => immediate(n).map_or(Kind::Moves, Kind::Sub),
        ("add", ["rsp", n]) => immediate(n).map_or(Kind::Moves, Kind::Add),
        ("mov", ["rbp", "rsp"]) => Kind::SetFrame,
        ("mov", ["rsp", "rbp"]) => Kind::Unframe,
        ("mov", [place, r]) => match (frame_slot(place), register(r)) {
            (Some(off), Some(x)) => Kind::Store(x, off),
            _ => other(),
        },
        ("ret", []) => Kind::Ret,
        ("int3", []) => Kind::Stop,
        ("call", _) => Kind::Call(insn.branch.map(|t| t as usize)),
        ("jmp", _) => insn.branch.map_or(Kind::Moves, |t| Kind::Jump(t as usize)),
        _ => other(),
    }
}

/// A routine as the analysis found it.
struct Routine {
    name: String,
    entry: usize,
    /// Where its prologue ends, and each step of it with the offset (from
    /// the entry) past the instruction that took it.
    prologue_end: usize,
    prologue: Vec<(usize, Op)>,
    /// The state its body runs in.
    body: State,
}

/// Every instruction the paths reach: its length, its routine, and the
/// state it starts in.
type Reached = BTreeMap<usize, (usize, usize, State)>;

/// Follow every path from each named routine's entry (and from each
/// routine a call goes to).
fn analyse(code: &[u8], named: &[(usize, String)]) -> Result<(Vec<Routine>, Reached), String> {
    let mut decoded: BTreeMap<usize, disasm::Insn> = BTreeMap::new();
    let mut entries: BTreeMap<usize, String> = BTreeMap::new();
    for (at, name) in named {
        if *at < code.len() {
            entries.entry(*at).or_insert_with(|| name.clone());
        }
    }
    // Decode what control can reach from each entry, and from each routine
    // a call reached goes to: never the bytes between (the Linux runtime
    // keeps `/proc/self/exe` among its code).
    let mut work: Vec<usize> = entries.keys().copied().collect();
    while let Some(pc) = work.pop() {
        if pc >= code.len() || decoded.contains_key(&pc) {
            continue;
        }
        let insn = disasm::decode(code, pc, pc as u64)
            .ok_or_else(|| format!("no instruction the decoder knows at {pc:#x}"))?;
        let next = pc + insn.len;
        match kind(&insn) {
            Kind::Ret | Kind::Stop => {}
            Kind::Jump(t) => work.push(t),
            Kind::Branch(t) => work.extend([t, next]),
            Kind::Call(t) => {
                if let Some(t) = t.filter(|&t| t < code.len()) {
                    entries
                        .entry(t)
                        .or_insert_with(|| format!("the routine at {t:#x}"));
                    work.push(t);
                }
                work.push(next);
            }
            _ => work.push(next),
        }
        decoded.insert(pc, insn);
    }
    let mut end = 0;
    for (&pc, insn) in &decoded {
        if pc < end {
            return Err(format!("control reaches {pc:#x}, inside an instruction"));
        }
        end = pc + insn.len;
    }
    let names: Vec<String> = entries.values().cloned().collect();
    let mut routines = Vec::new();
    let mut reached: Reached = BTreeMap::new();
    // Record that `pc` starts in `st` in routine `r`; false if it was
    // already, an error if it was otherwise.
    let claim = |reached: &mut Reached, pc: usize, r: usize, st: &State| {
        let len = decoded
            .get(&pc)
            .map(|i: &disasm::Insn| i.len)
            .ok_or_else(|| {
                format!(
                    "{}: control reaches {pc:#x}, inside an instruction",
                    names[r]
                )
            })?;
        match reached.get(&pc) {
            None => {
                reached.insert(pc, (len, r, st.clone()));
                Ok(true)
            }
            Some((_, r2, st2)) if *r2 == r && st2 == st => Ok(false),
            Some((_, r2, st2)) => Err(format!(
                "{pc:#x} is reached in {} with {st2:?} and in {} with {st:?}",
                names[*r2], names[r]
            )),
        }
    };
    for (r, (&entry, name)) in entries.iter().enumerate() {
        let mut st = State::default();
        let mut prologue = Vec::new();
        let mut pc = entry;
        loop {
            let insn = decoded
                .get(&pc)
                .ok_or_else(|| format!("{name} starts inside an instruction"))?;
            // Pushes come first, then rbp is set, then the reserve; the
            // stores of a Lane routine's home registers follow.
            let reserved = st.ops.iter().any(|op| matches!(op, Op::Reserve(_)));
            let op = match kind(insn) {
                Kind::Push(x) if !st.framed() && !reserved && kept(x) && !st.keeps(x) => {
                    Op::Push(x)
                }
                Kind::Push(_) if !st.framed() && !reserved => Op::Reserve(8),
                Kind::SetFrame if !reserved && st.keeps(RBP) => Op::Frame,
                Kind::Sub(n) => Op::Reserve(n),
                Kind::Store(x, off) if st.framed() && kept(x) && x != RBP && !st.keeps(x) => {
                    Op::Store(x, off)
                }
                _ => break,
            };
            claim(&mut reached, pc, r, &st)?;
            st.ops.push(op);
            pc += insn.len;
            prologue.push((pc - entry, op));
            if pc >= code.len() {
                return Err(format!("{name}: its prologue runs off the code"));
            }
        }
        routines.push(Routine {
            name: name.clone(),
            entry,
            prologue_end: pc,
            prologue,
            body: st.clone(),
        });
        // A routine whose body joins another's, in the same state after
        // the same prologue (the runtime's `open` for reading, writing
        // and appending: three entries, one body), becomes that routine
        // past its prologue, so that Windows takes the jump between them
        // as a jump inside one routine, not a tail call.
        let mut owner = r;
        let mut mine = Vec::new();
        let mut work = vec![(pc, st)];
        while let Some((pc, st)) = work.pop() {
            if pc >= code.len() {
                return Err(format!("{name}: control runs off the code"));
            }
            if let Some(&(_, r2, ref st2)) = reached.get(&pc) {
                if owner == r
                    && r2 != r
                    && *st2 == st
                    && routines[r2].body == routines[r].body
                    && !(routines[r2].entry..routines[r2].prologue_end).contains(&pc)
                {
                    for p in mine.drain(..) {
                        if let Some(at) = reached.get_mut(&p) {
                            at.1 = r2;
                        }
                    }
                    owner = r2;
                    continue;
                }
            }
            if !claim(&mut reached, pc, owner, &st)? {
                continue;
            }
            mine.push(pc);
            let insn = &decoded[&pc];
            let next = pc + insn.len;
            let here = |what: String| format!("{name}, at {pc:#x} (`{}`): {what}", insn.text);
            match kind(insn) {
                Kind::Push(_) => work.push((next, st.grown(8))),
                Kind::Sub(n) => work.push((next, st.grown(n))),
                Kind::Pop(x) => work.push((next, st.popped(x).map_err(here)?)),
                Kind::Add(n) => work.push((next, st.shrunk(n).map_err(here)?)),
                Kind::Unframe => {
                    let Some(k) = st.ops.iter().position(|op| *op == Op::Frame) else {
                        return Err(here("no frame pointer to go back to".into()));
                    };
                    let mut st = st;
                    st.ops.truncate(k + 1);
                    st.below = 0;
                    work.push((next, st));
                }
                Kind::SetFrame => return Err(here("sets rbp after its prologue".into())),
                Kind::Store(..) | Kind::Plain => work.push((next, st)),
                Kind::Call(_) => {
                    if next >= code.len() || entries.contains_key(&next) {
                        return Err(here(
                            "a call is its last instruction, so the return address is another routine's".into(),
                        ));
                    }
                    work.push((next, st));
                }
                Kind::Ret if st.empty() => {}
                Kind::Ret => return Err(here(format!("returns with {st:?} on the stack"))),
                Kind::Stop => {}
                Kind::Jump(t) if entries.contains_key(&t) => {
                    if !st.empty() {
                        return Err(here(format!(
                            "jumps to {} with {st:?} on the stack",
                            entries[&t]
                        )));
                    }
                }
                Kind::Jump(t) => work.push((t, st)),
                Kind::Branch(t) if entries.contains_key(&t) => {
                    return Err(here(format!("branches into {}", entries[&t])));
                }
                Kind::Branch(t) => {
                    work.push((t, st.clone()));
                    work.push((next, st));
                }
                Kind::Moves => {
                    return Err(here("moves rsp or rbp as no unwind code says".into()));
                }
            }
        }
    }
    Ok((routines, reached))
}

// ----- the same analysis, for DWARF's call frame information ----------------------

/// The DWARF number of a register numbered as unwind codes number them.
fn dwarf_number(r: u8) -> u8 {
    match r {
        1 => 2, // rcx
        2 => 1, // rdx
        4 => 7, // rsp
        5 => 6, // rbp
        6 => 4, // rsi
        7 => 5, // rdi
        r => r, // rax, rbx, r8 to r15
    }
}

/// Where the caller's frame is at an instruction, as DWARF's `.debug_frame`
/// says it (LN-1617): the CFA (the caller's rsp before its call, so the
/// return address is at CFA - 8) is rbp + `offset` when `framed`, else
/// rsp + `offset`; each register kept for the caller is saved `n` bytes
/// below the CFA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub framed: bool,
    pub offset: u64,
    /// (DWARF register number, bytes below the CFA), by register number.
    pub saved: Vec<(u8, u64)>,
}

impl Rule {
    /// On entry: the return address at rsp, nothing kept yet.
    pub fn entry() -> Rule {
        Rule {
            framed: false,
            offset: 8,
            saved: Vec::new(),
        }
    }

    fn of(st: &State) -> Result<Rule, String> {
        let (mut bytes, mut frame, mut saved) = (8u64, None, Vec::new());
        for op in &st.ops {
            match *op {
                Op::Push(r) => {
                    bytes += 8;
                    saved.push((dwarf_number(r), bytes));
                }
                Op::Reserve(n) => bytes += n as u64,
                Op::Frame => frame = Some(bytes),
                Op::Store(r, off) => {
                    // `[rbp + off]`, rbp being CFA - frame.
                    let below = frame.map(|f| f as i64 - off as i64).unwrap_or(0);
                    if below <= 0 {
                        return Err(format!("keeps {} at rbp{off:+}", NAMES[r as usize]));
                    }
                    saved.push((dwarf_number(r), below as u64));
                }
            }
        }
        if let Some(&(r, n)) = saved.iter().find(|(_, n)| n % 8 != 0) {
            return Err(format!(
                "keeps register {r} {n} bytes below the CFA, not a multiple of 8"
            ));
        }
        saved.sort_unstable();
        Ok(match frame {
            Some(f) => Rule {
                framed: true,
                offset: f,
                saved,
            },
            None => Rule {
                framed: false,
                offset: bytes,
                saved,
            },
        })
    }
}

/// A stretch of one routine's code, from `start` to `end`, and its rule
/// from each instruction where the rule changes. `outermost`: the
/// process's entry point, which nothing returns to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frames {
    pub start: usize,
    pub end: usize,
    pub rows: Vec<(usize, Rule)>,
    pub outermost: bool,
}

/// The call frame information of the code `code`, whose routines start at
/// the offsets `named` gives, from the analysis the Windows tables are
/// made from (`describe`): each stretch of a routine whose instructions
/// the paths reach, one after another, and its rule at each. The entry
/// point at `entry` isn't followed (on Linux it moves rsp to its own
/// stack, which no rule describes): it is the outermost frame, from its
/// start to the next routine's.
pub fn frames(code: &[u8], named: &[(usize, String)], entry: usize) -> Result<Vec<Frames>, String> {
    let others: Vec<(usize, String)> = named.iter().filter(|(o, _)| *o != entry).cloned().collect();
    let (routines, reached) = analyse(code, &others)?;
    let starts: std::collections::BTreeSet<usize> = routines.iter().map(|r| r.entry).collect();
    let mut out: Vec<Frames> = Vec::new();
    let mut last: Option<(usize, usize)> = None; // (routine, end)
    for (&pc, (len, r, st)) in &reached {
        let rule = Rule::of(st).map_err(|e| format!("{}, at {pc:#x}: {e}", routines[*r].name))?;
        let joins = last == Some((*r, pc)) && !starts.contains(&pc);
        match out.last_mut() {
            Some(f) if joins => {
                if f.rows.last().map(|(_, x)| x) != Some(&rule) {
                    f.rows.push((pc, rule));
                }
                f.end = pc + len;
            }
            _ => out.push(Frames {
                start: pc,
                end: pc + len,
                rows: vec![(pc, rule)],
                outermost: false,
            }),
        }
        last = Some((*r, pc + len));
    }
    if entry < code.len() {
        let end = named
            .iter()
            .map(|(o, _)| *o)
            .chain(reached.keys().copied())
            .filter(|&o| o > entry)
            .min()
            .unwrap_or(code.len())
            .min(code.len());
        if reached.contains_key(&entry) {
            return Err(format!(
                "the entry point at {entry:#x} is reached from a routine"
            ));
        }
        out.push(Frames {
            start: entry,
            end,
            rows: vec![(entry, Rule::entry())],
            outermost: true,
        });
        out.sort_by_key(|f| f.start);
    }
    Ok(out)
}

/// How a stretch of a routine is described.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Class {
    /// By the routine's own entry: its prologue, its body, and epilogues
    /// Windows recognises.
    Primary,
    /// By the routine's entry, chained, after undoing `n` bytes more.
    Deeper(u32),
    /// By an entry of its own, describing all of this state.
    Own(State),
}

/// Whether Windows takes the code at `pc` for an epilogue that returns
/// (`add rsp, n`, pops, then `ret`): it then undoes it by reading the code.
fn returning_epilogue(code: &[u8], pc: usize) -> bool {
    let b = |k: usize| code.get(pc + k).copied().unwrap_or(0xCC);
    let mut k = 0;
    if b(0) == 0x48 && b(1) == 0x83 && b(2) == 0xC4 {
        k = 4;
    } else if b(0) == 0x48 && b(1) == 0x81 && b(2) == 0xC4 {
        k = 7;
    }
    loop {
        if b(k) & 0xF8 == 0x58 {
            k += 1;
        } else if b(k) & 0xF0 == 0x40 && b(k + 1) & 0xF8 == 0x58 {
            k += 2;
        } else {
            break;
        }
    }
    b(k) == 0xC3
}

/// One `UNWIND_INFO`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Info {
    prolog: u8,
    /// The frame register (low 4 bits) and its offset / 16 (high 4).
    frame: u8,
    /// The codes, last first, as 16-bit slots.
    codes: Vec<u16>,
    /// The stretch whose entry this one continues (`UNW_FLAG_CHAININFO`).
    chain: Option<usize>,
}

impl Info {
    fn len(&self) -> usize {
        4 + 2 * self.codes.len().next_multiple_of(2) + if self.chain.is_some() { 12 } else { 0 }
    }
}

fn slot(at: usize, op: u8, info: u8) -> u16 {
    at as u16 | (u16::from(op | info << 4) << 8)
}

/// The codes reserving `n` bytes, at prologue offset `at`.
fn alloc(at: usize, n: u32) -> Result<Vec<u16>, String> {
    if n % 8 != 0 {
        return Err(format!("reserves {n:#x} bytes, not a multiple of 8"));
    }
    Ok(match n {
        0 => Vec::new(),
        8..=128 => vec![slot(at, UWOP_ALLOC_SMALL, (n / 8 - 1) as u8)],
        _ if n / 8 <= 0xFFFF => vec![slot(at, UWOP_ALLOC_LARGE, 0), (n / 8) as u16],
        _ => vec![slot(at, UWOP_ALLOC_LARGE, 1), n as u16, (n >> 16) as u16],
    })
}

/// The unwind codes (last first) undoing `ops`, each taken at its offset
/// (0 for a stretch past its prologue), and the frame register's byte.
///
/// A Lane routine keeps the caller's r12 to r15 below rbp (`mov [rbp-8],
/// r12`), but `UWOP_SAVE_NONVOL` counts up from the frame Windows
/// computes, rbp less 16·F (`FrameOffset`). So F is the least that puts
/// every such slot at or above it, and the prologue is described as one
/// that leaves the same stack: `push rbp; sub rsp, 16·F; lea rbp, [rsp +
/// 16·F]`. Unwinding goes back through the same states: rsp is rbp less
/// 16·F, then rbp, then rbp is popped.
///
/// The `sub rsp, n` after `mov rbp, rsp` has no code. Windows would
/// ignore one (`UWOP_SET_FPREG` sets rsp from rbp, whatever the codes
/// after it did), but LLDB's reader adds every reserve to the frame's
/// size, also one after the frame pointer, and then finds the return
/// address and the saved registers too high (LN-1730). MSVC and Clang
/// never write a reserve after `UWOP_SET_FPREG` either.
fn codes(ops: &[(usize, Op)]) -> Result<(Vec<u16>, u8), String> {
    let lowest = ops
        .iter()
        .filter_map(|(_, op)| match op {
            Op::Store(_, off) => Some(*off),
            _ => None,
        })
        .min()
        .unwrap_or(0);
    let f = (lowest.min(0).unsigned_abs()).div_ceil(16);
    if f > 15 {
        return Err(format!("keeps a register {lowest} bytes below rbp"));
    }
    let mut list: Vec<Vec<u16>> = Vec::new();
    let mut framed = false;
    for &(at, op) in ops {
        if at > 0xFF {
            return Err(format!("a prologue longer than 255 bytes ({at})"));
        }
        match op {
            Op::Push(r) => list.push(vec![slot(at, UWOP_PUSH_NONVOL, r)]),
            Op::Reserve(n) => {
                if n % 8 != 0 {
                    return Err(format!("reserves {n:#x} bytes, not a multiple of 8"));
                }
                if !framed {
                    list.push(alloc(at, n)?);
                }
            }
            Op::Frame => {
                framed = true;
                list.push(alloc(at, 16 * f)?);
                list.push(vec![slot(at, UWOP_SET_FPREG, 0)]);
            }
            Op::Store(r, off) => {
                let o = (16 * f) as i32 + off;
                if o < 0 || o % 8 != 0 {
                    return Err(format!("keeps {} at rbp{off:+}", NAMES[r as usize]));
                }
                let o = o as u32;
                if o / 8 <= 0xFFFF {
                    list.push(vec![slot(at, UWOP_SAVE_NONVOL, r), (o / 8) as u16]);
                } else {
                    list.push(vec![
                        slot(at, UWOP_SAVE_NONVOL_FAR, r),
                        o as u16,
                        (o >> 16) as u16,
                    ]);
                }
            }
        }
    }
    let frame = if framed { RBP | (f as u8) << 4 } else { 0 };
    let codes: Vec<u16> = list.into_iter().rev().flatten().collect();
    if codes.len() > 0xFF {
        return Err("more than 255 unwind codes".into());
    }
    Ok((codes, frame))
}

/// A stretch of code and the `UNWIND_INFO` describing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stretch {
    start: usize,
    end: usize,
    info: usize,
}

/// The unwind information of a program's code: its stretches (one
/// `RUNTIME_FUNCTION` each) and their `UNWIND_INFO`s.
pub struct Unwind {
    stretches: Vec<Stretch>,
    infos: Vec<Info>,
    /// Each routine's name and its prologue, for tests and for reading.
    #[cfg_attr(not(test), allow(dead_code))]
    routines: Vec<(String, usize, Vec<(usize, Op)>)>,
    /// What the analysis found at each instruction, which the model of
    /// Windows' unwinder checks the tables against.
    reached: Vec<(usize, String, State)>,
}

/// Where `describe` checks the tables before `pe.rs` places them: `.text`
/// is always at 0x1000, and only differences of RVAs in `.xdata` matter.
const TEXT_RVA: u32 = 0x1000;
const PROVISIONAL_XDATA_RVA: u32 = 0x4000_0000;

/// The unwind information of the code `code`, whose routines start at the
/// offsets `named` gives (the routines calls go to are found too): every
/// instruction a path reaches, checked by a model of Windows' unwinder.
pub fn describe(code: &[u8], named: &[(usize, String)]) -> Result<Unwind, String> {
    let (routines, reached) = analyse(code, named)?;
    // Each instruction's class, then stretches of one routine and class.
    let mut runs: Vec<(usize, Class, usize, usize)> = Vec::new();
    for (&pc, (len, r, st)) in &reached {
        let rt = &routines[*r];
        let class = if (rt.entry..rt.prologue_end).contains(&pc)
            || *st == rt.body
            || (rt.body.framed() && st.framed())
        {
            Class::Primary
        } else if !st.framed()
            && st.ops.len() > rt.body.ops.len()
            && st.ops.starts_with(&rt.body.ops)
            && st.ops[rt.body.ops.len()..]
                .iter()
                .all(|op| matches!(op, Op::Reserve(_)))
        {
            Class::Deeper(
                st.ops[rt.body.ops.len()..]
                    .iter()
                    .map(|op| match op {
                        Op::Reserve(n) => *n,
                        _ => 0,
                    })
                    .sum(),
            )
        } else if returning_epilogue(code, pc) {
            Class::Primary
        } else {
            Class::Own(st.clone())
        };
        match runs.last_mut() {
            Some(run) if run.0 == *r && run.1 == class && pc != rt.entry => run.3 = pc + len,
            _ => runs.push((*r, class, pc, pc + len)),
        }
    }
    // A routine needs entries if anything in it moves rsp.
    let mut needs = vec![false; routines.len()];
    for (r, rt) in routines.iter().enumerate() {
        needs[r] = !rt.body.ops.is_empty();
    }
    for (r, class, ..) in &runs {
        if *class != Class::Primary {
            needs[*r] = true;
        }
    }
    let mut stretches = Vec::new();
    let mut infos: Vec<Info> = Vec::new();
    let mut known: HashMap<Info, usize> = HashMap::new();
    let mut add = |info: Info, infos: &mut Vec<Info>| {
        *known.entry(info.clone()).or_insert_with(|| {
            infos.push(info);
            infos.len() - 1
        })
    };
    // Each routine's primary entry first, so the others can chain to it.
    let mut primary: Vec<Option<(usize, u8)>> = vec![None; routines.len()];
    for (r, class, start, end) in &runs {
        let rt = &routines[*r];
        if !needs[*r] || *class != Class::Primary || *start != rt.entry {
            continue;
        }
        let (codes, frame) = codes(&rt.prologue).map_err(|e| format!("{}: {e}", rt.name))?;
        let info = add(
            Info {
                prolog: (rt.prologue_end - rt.entry) as u8,
                frame,
                codes,
                chain: None,
            },
            &mut infos,
        );
        primary[*r] = Some((stretches.len(), frame));
        stretches.push(Stretch {
            start: *start,
            end: *end,
            info,
        });
    }
    for (r, class, start, end) in &runs {
        let rt = &routines[*r];
        if !needs[*r] || (*class == Class::Primary && *start == rt.entry) {
            continue;
        }
        let Some((parent, frame)) = primary[*r] else {
            return Err(format!("{}: no entry at its start", rt.name));
        };
        let info = match class {
            Class::Primary => Info {
                prolog: 0,
                frame,
                codes: Vec::new(),
                chain: Some(parent),
            },
            Class::Deeper(n) => Info {
                prolog: 0,
                frame,
                codes: alloc(0, *n).map_err(|e| format!("{}: {e}", rt.name))?,
                chain: Some(parent),
            },
            Class::Own(st) => {
                let ops: Vec<(usize, Op)> = st.ops.iter().map(|op| (0, *op)).collect();
                let (codes, frame) = codes(&ops).map_err(|e| format!("{}: {e}", rt.name))?;
                Info {
                    prolog: 0,
                    frame,
                    codes,
                    chain: None,
                }
            }
        };
        let info = add(info, &mut infos);
        stretches.push(Stretch {
            start: *start,
            end: *end,
            info,
        });
    }
    // Chains name their parent's stretch, which sorting moves: by start.
    let order: Vec<usize> = {
        let mut o: Vec<usize> = (0..stretches.len()).collect();
        o.sort_by_key(|&k| stretches[k].start);
        o
    };
    let mut place = vec![0; stretches.len()];
    for (new, &old) in order.iter().enumerate() {
        place[old] = new;
    }
    for info in &mut infos {
        if let Some(c) = &mut info.chain {
            *c = place[*c];
        }
    }
    let stretches: Vec<Stretch> = order.iter().map(|&k| stretches[k]).collect();
    let u = Unwind {
        stretches,
        infos,
        routines: routines
            .iter()
            .map(|r| (r.name.clone(), r.entry, r.prologue.clone()))
            .collect(),
        reached: reached
            .into_iter()
            .map(|(pc, (_, r, st))| (pc, routines[r].name.clone(), st))
            .collect(),
    };
    let (pdata, xdata) = u.tables(TEXT_RVA, PROVISIONAL_XDATA_RVA);
    u.check(code, &pdata, &xdata, TEXT_RVA, PROVISIONAL_XDATA_RVA)?;
    Ok(u)
}

impl Unwind {
    /// The sizes of `.pdata` and `.xdata`, which don't depend on where
    /// they go.
    pub fn sizes(&self) -> (usize, usize) {
        (
            12 * self.stretches.len(),
            self.infos.iter().map(Info::len).sum(),
        )
    }

    /// `.pdata` (a `RUNTIME_FUNCTION` per stretch, by address) and
    /// `.xdata` (the `UNWIND_INFO`s), for code at `text_rva` and `.xdata`
    /// at `xdata_rva`.
    pub fn tables(&self, text_rva: u32, xdata_rva: u32) -> (Vec<u8>, Vec<u8>) {
        let mut at = Vec::new();
        let mut n = 0;
        for info in &self.infos {
            at.push(xdata_rva + n as u32);
            n += info.len();
        }
        let function = |b: &mut Vec<u8>, s: &Stretch| {
            b.extend_from_slice(&(text_rva + s.start as u32).to_le_bytes());
            b.extend_from_slice(&(text_rva + s.end as u32).to_le_bytes());
            b.extend_from_slice(&at[s.info].to_le_bytes());
        };
        let mut xdata = Vec::new();
        for info in &self.infos {
            let flags = if info.chain.is_some() {
                UNW_FLAG_CHAININFO
            } else {
                0
            };
            xdata.push(1 | flags << 3);
            xdata.push(info.prolog);
            xdata.push(info.codes.len() as u8);
            xdata.push(info.frame);
            for c in &info.codes {
                xdata.extend_from_slice(&c.to_le_bytes());
            }
            if info.codes.len() % 2 == 1 {
                xdata.extend_from_slice(&[0, 0]);
            }
            if let Some(parent) = info.chain {
                function(&mut xdata, &self.stretches[parent]);
            }
        }
        let mut pdata = Vec::new();
        for s in &self.stretches {
            function(&mut pdata, s);
        }
        (pdata, xdata)
    }

    /// Each routine that has entries, by name, with its prologue as the
    /// instructions that took each step, and the number of stretches
    /// that describe it (its first, its later stretches, and those where
    /// it has pushed more or undone part of its prologue).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn prologues(&self) -> Vec<(String, String, usize)> {
        let owner: HashMap<usize, &str> = self
            .reached
            .iter()
            .map(|(pc, name, _)| (*pc, name.as_str()))
            .collect();
        let mut out = Vec::new();
        for (name, entry, prologue) in &self.routines {
            if !self.stretches.iter().any(|s| s.start == *entry) {
                continue;
            }
            let count = self
                .stretches
                .iter()
                .filter(|s| owner.get(&s.start) == Some(&name.as_str()))
                .count();
            let words: Vec<String> = prologue
                .iter()
                .map(|(_, op)| match op {
                    Op::Push(r) => format!("push {}", NAMES[*r as usize]),
                    Op::Reserve(n) => format!("sub rsp, {n:#x}"),
                    Op::Frame => "mov rbp, rsp".to_string(),
                    Op::Store(r, off) => format!("mov [rbp{off:+}], {}", NAMES[*r as usize]),
                })
                .collect();
            out.push((name.clone(), words.join("; "), count));
        }
        out
    }

    /// Unwind every instruction the analysis reached, through the tables
    /// `pdata` and `xdata` as written, by the model of Windows' unwinder
    /// (`Machine`): each must come out at its return address, with rsp
    /// just above it and every register the caller keeps as the caller
    /// had it.
    pub fn check(
        &self,
        code: &[u8],
        pdata: &[u8],
        xdata: &[u8],
        text_rva: u32,
        xdata_rva: u32,
    ) -> Result<(), String> {
        let m = Machine::new(code, text_rva, pdata, xdata, xdata_rva)?;
        for (pc, name, st) in &self.reached {
            let (mut regs, mem, want) = lay_out(st);
            let rip = m
                .unwind(text_rva + *pc as u32, &mut regs, &mem)
                .map_err(|e| format!("{name}, at {pc:#x} ({st:?}): {e}"))?;
            let got: Vec<u64> = (0..16)
                .filter(|&r| kept(r))
                .map(|r| regs[r as usize])
                .collect();
            let wanted: Vec<u64> = (0..16)
                .filter(|&r| kept(r))
                .map(|r| want[r as usize])
                .collect();
            if rip != RETURN || regs[RSP as usize] != CFA || got != wanted {
                return Err(format!(
                    "{name}, at {pc:#x} ({st:?}): unwinding gives rip {rip:#x}, rsp {:#x}, kept registers {got:x?}; want {RETURN:#x}, {CFA:#x}, {wanted:x?}",
                    regs[RSP as usize]
                ));
            }
        }
        Ok(())
    }
}

// ----- a model of Windows' unwinder --------------------------------------------------------

/// The stack's top before the call (the CFA), and the return address.
const CFA: u64 = 0x4000_0000_0000;
const RETURN: u64 = 0x7FFF_0000_0001;

/// A register's value in the caller, and in the routine.
fn callers(r: u8) -> u64 {
    0xC0_0000 + r as u64
}

fn routines_own(r: u8) -> u64 {
    0xA0_0000 + r as u64
}

/// The registers and the stack at an instruction in `st`, and the
/// registers unwinding must give: the caller's for those the routine has
/// kept, the routine's own (unchanged) for the others.
fn lay_out(st: &State) -> ([u64; 16], HashMap<u64, u64>, [u64; 16]) {
    let mut regs = [0u64; 16];
    for r in 0..16u8 {
        regs[r as usize] = routines_own(r);
    }
    let mut mem = HashMap::new();
    let mut sp = CFA - 8;
    mem.insert(sp, RETURN);
    let mut frame = None;
    for op in &st.ops {
        match *op {
            Op::Push(r) => {
                sp -= 8;
                mem.insert(sp, callers(r));
            }
            Op::Reserve(n) => sp -= n as u64,
            Op::Frame => frame = Some(sp),
            Op::Store(r, off) => {
                let base = frame.unwrap_or(sp);
                mem.insert(base.wrapping_add(off as i64 as u64), callers(r));
            }
        }
    }
    if let Some(f) = frame {
        sp -= st.below as u64;
        regs[RBP as usize] = f;
    }
    regs[RSP as usize] = sp;
    let mut want = regs;
    for r in 0..16u8 {
        if st.keeps(r) {
            want[r as usize] = callers(r);
        }
    }
    (regs, mem, want)
}

/// How many slots the unwind code `c` takes, its operands with it.
fn slots(c: u16) -> Result<usize, String> {
    let (op, arg) = ((c >> 8) as u8 & 15, (c >> 12) as u8);
    Ok(match op {
        UWOP_PUSH_NONVOL | UWOP_ALLOC_SMALL | UWOP_SET_FPREG => 1,
        UWOP_ALLOC_LARGE if arg == 0 => 2,
        UWOP_ALLOC_LARGE => 3,
        UWOP_SAVE_NONVOL => 2,
        UWOP_SAVE_NONVOL_FAR => 3,
        _ => return Err(format!("unwind operation {op}")),
    })
}

/// One `RUNTIME_FUNCTION`: begin, end, `UNWIND_INFO` (RVAs).
type Function = (u32, u32, u32);

/// Windows' x64 unwinder, as `RtlVirtualUnwind` is documented and
/// implemented, over a program's tables and code: find the entry, take
/// the establisher frame, recognise an epilogue by its code and emulate
/// it, or undo the prologue's codes that have run, then the chain's.
struct Machine<'a> {
    code: &'a [u8],
    text_rva: u32,
    functions: Vec<Function>,
    xdata: &'a [u8],
    xdata_rva: u32,
}

/// A parsed `UNWIND_INFO`.
struct Parsed {
    prolog: u32,
    frame_reg: u8,
    frame_off: u64,
    codes: Vec<u16>,
    chain: Option<Function>,
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

impl<'a> Machine<'a> {
    fn new(
        code: &'a [u8],
        text_rva: u32,
        pdata: &[u8],
        xdata: &'a [u8],
        xdata_rva: u32,
    ) -> Result<Machine<'a>, String> {
        let functions: Vec<Function> = pdata
            .chunks_exact(12)
            .map(|c| {
                (
                    le32(c, 0).unwrap_or(0),
                    le32(c, 4).unwrap_or(0),
                    le32(c, 8).unwrap_or(0),
                )
            })
            .collect();
        for w in functions.windows(2) {
            if w[0].1 > w[1].0 {
                return Err(format!(
                    "entries {:x?} and {:x?} overlap or are out of order",
                    w[0], w[1]
                ));
            }
        }
        if functions.iter().any(|f| f.0 >= f.1) {
            return Err("an entry is empty".into());
        }
        Ok(Machine {
            code,
            text_rva,
            functions,
            xdata,
            xdata_rva,
        })
    }

    /// `RtlLookupFunctionEntry`: a binary search.
    fn lookup(&self, rva: u32) -> Option<Function> {
        let k = self.functions.partition_point(|f| f.0 <= rva);
        let f = *self.functions.get(k.checked_sub(1)?)?;
        (rva < f.1).then_some(f)
    }

    fn info(&self, rva: u32) -> Result<Parsed, String> {
        let at = rva.wrapping_sub(self.xdata_rva) as usize;
        let b = self
            .xdata
            .get(at..at + 4)
            .ok_or("UNWIND_INFO outside .xdata")?;
        if b[0] & 7 != 1 {
            return Err(format!("UNWIND_INFO version {}", b[0] & 7));
        }
        let count = b[2] as usize;
        let codes = (0..count)
            .map(|k| {
                let c = at + 4 + 2 * k;
                self.xdata
                    .get(c..c + 2)
                    .map(|s| u16::from_le_bytes([s[0], s[1]]))
                    .ok_or("codes outside .xdata")
            })
            .collect::<Result<Vec<u16>, _>>()?;
        let chain = if (b[0] >> 3) & UNW_FLAG_CHAININFO != 0 {
            let c = at + 4 + 2 * count.next_multiple_of(2);
            Some((
                le32(self.xdata, c).ok_or("chain outside .xdata")?,
                le32(self.xdata, c + 4).ok_or("chain outside .xdata")?,
                le32(self.xdata, c + 8).ok_or("chain outside .xdata")?,
            ))
        } else {
            None
        };
        Ok(Parsed {
            prolog: b[1] as u32,
            frame_reg: b[3] & 15,
            frame_off: (b[3] >> 4) as u64 * 16,
            codes,
            chain,
        })
    }

    fn byte(&self, rva: u32) -> u8 {
        self.code
            .get(rva.wrapping_sub(self.text_rva) as usize)
            .copied()
            .unwrap_or(0xCC)
    }

    /// The entry a chain leads back to.
    fn primary(&self, mut f: Function) -> Result<Function, String> {
        for _ in 0..32 {
            match self.info(f.2)?.chain {
                Some(c) => f = c,
                None => return Ok(f),
            }
        }
        Err("a chain that doesn't end".into())
    }

    /// Unwind one frame from `rva` in `regs` over `mem`; the return
    /// address.
    fn unwind(
        &self,
        rva: u32,
        regs: &mut [u64; 16],
        mem: &HashMap<u64, u64>,
    ) -> Result<u64, String> {
        let read = |a: u64| {
            mem.get(&a)
                .copied()
                .ok_or_else(|| format!("reads {a:#x}, where the routine put nothing"))
        };
        let Some(f) = self.lookup(rva) else {
            // A leaf: the return address is at rsp.
            let rip = read(regs[RSP as usize])?;
            regs[RSP as usize] += 8;
            return Ok(rip);
        };
        let info = self.info(f.2)?;
        let prolog_offset = rva.wrapping_sub(f.0);
        let fp = |regs: &[u64; 16], info: &Parsed| {
            regs[info.frame_reg as usize].wrapping_sub(info.frame_off)
        };
        let establisher = if info.frame_reg == 0 {
            regs[RSP as usize]
        } else if prolog_offset >= info.prolog || info.chain.is_some() {
            fp(regs, &info)
        } else {
            // Code by code, as `RtlpUnwindOpSlots` steps, so that an
            // operand slot is never read as a code.
            let mut set = None;
            let mut k = 0;
            while k < info.codes.len() {
                let c = info.codes[k];
                if (c >> 8) as u8 & 15 == UWOP_SET_FPREG {
                    set = Some(c);
                    break;
                }
                k += slots(c)?;
            }
            match set {
                Some(c) if prolog_offset >= (c & 0xFF) as u32 => fp(regs, &info),
                _ => regs[RSP as usize],
            }
        };
        if self.in_epilogue(rva, f, &info)? {
            // Emulate it: `add rsp`, the pops, the return.
            let b = |k: u32| self.byte(rva + k);
            let mut k = 0;
            if b(0) & 0xF8 == 0x48 {
                if b(1) == 0x83 {
                    regs[RSP as usize] = regs[RSP as usize].wrapping_add(b(3) as i8 as i64 as u64);
                    k = 4;
                } else if b(1) == 0x81 {
                    let d = i32::from_le_bytes([b(3), b(4), b(5), b(6)]);
                    regs[RSP as usize] = regs[RSP as usize].wrapping_add(d as i64 as u64);
                    k = 7;
                }
            }
            loop {
                let r = if b(k) & 0xF8 == 0x58 {
                    k += 1;
                    b(k - 1) & 7
                } else if b(k) & 0xF0 == 0x40 && b(k + 1) & 0xF8 == 0x58 {
                    k += 2;
                    ((b(k - 2) & 1) << 3) | (b(k - 1) & 7)
                } else {
                    break;
                };
                regs[r as usize] = read(regs[RSP as usize])?;
                regs[RSP as usize] += 8;
            }
            let rip = read(regs[RSP as usize])?;
            regs[RSP as usize] += 8;
            return Ok(rip);
        }
        // Undo the codes that have run, then the chain's (all of them).
        let (mut f, mut info) = (f, info);
        loop {
            let offset = rva.wrapping_sub(f.0);
            let mut k = 0;
            while k < info.codes.len() {
                let c = info.codes[k];
                let (at, op, arg) = ((c & 0xFF) as u32, (c >> 8) as u8 & 15, (c >> 12) as u8);
                let slot = |n: usize| -> Result<u64, String> {
                    info.codes
                        .get(k + n)
                        .map(|s| *s as u64)
                        .ok_or_else(|| "a code's operand is missing".to_string())
                };
                let size = slots(c)?;
                if offset >= at {
                    let sp = regs[RSP as usize];
                    match op {
                        UWOP_PUSH_NONVOL => {
                            regs[arg as usize] = read(sp)?;
                            regs[RSP as usize] = sp + 8;
                        }
                        UWOP_ALLOC_SMALL => regs[RSP as usize] = sp + 8 * arg as u64 + 8,
                        UWOP_ALLOC_LARGE if arg == 0 => regs[RSP as usize] = sp + 8 * slot(1)?,
                        UWOP_ALLOC_LARGE => {
                            regs[RSP as usize] = sp + (slot(1)? | slot(2)? << 16);
                        }
                        UWOP_SET_FPREG => regs[RSP as usize] = fp(regs, &info),
                        UWOP_SAVE_NONVOL => {
                            regs[arg as usize] = read(establisher + 8 * slot(1)?)?;
                        }
                        _ => {
                            regs[arg as usize] = read(establisher + (slot(1)? | slot(2)? << 16))?;
                        }
                    }
                }
                k += size;
            }
            match info.chain {
                Some(c) => {
                    f = c;
                    info = self.info(c.2)?;
                }
                None => break,
            }
        }
        let rip = read(regs[RSP as usize])?;
        regs[RSP as usize] += 8;
        Ok(rip)
    }

    /// Whether the code at `rva` is an epilogue as Windows recognises one:
    /// an optional `add rsp, n` (or `lea rsp, [frame register + n]`), pops,
    /// then a return, or a jump out of the routine (a tail call).
    fn in_epilogue(&self, rva: u32, f: Function, info: &Parsed) -> Result<bool, String> {
        let b = |k: u32| self.byte(rva + k);
        let mut k = 0;
        if b(0) == 0x48 && b(1) == 0x83 && b(2) == 0xC4 {
            k = 4;
        } else if b(0) == 0x48 && b(1) == 0x81 && b(2) == 0xC4 {
            k = 7;
        } else if b(0) & 0xFE == 0x48 && b(1) == 0x8D {
            let reg = ((b(0) & 1) << 3) | (b(2) & 7);
            if reg != 0 && reg == info.frame_reg {
                match b(2) & 0xF8 {
                    0x60 => k = 4,
                    0xA0 => k = 7,
                    _ => {}
                }
            }
        }
        loop {
            if b(k) & 0xF8 == 0x58 {
                k += 1;
            } else if b(k) & 0xF0 == 0x40 && b(k + 1) & 0xF8 == 0x58 {
                k += 2;
            } else {
                break;
            }
        }
        Ok(match b(k) {
            0xC3 | 0xC2 => true,
            0xF3 => b(k + 1) == 0xC3,
            0xEB | 0xE9 => {
                let target = if b(k) == 0xEB {
                    (rva + k + 2).wrapping_add(b(k + 1) as i8 as i32 as u32)
                } else {
                    (rva + k + 5).wrapping_add(i32::from_le_bytes([
                        b(k + 1),
                        b(k + 2),
                        b(k + 3),
                        b(k + 4),
                    ]) as u32)
                };
                if target < f.0 || target >= f.1 {
                    // Outside this entry: a tail call unless it is the same
                    // routine (an entry chained to the same primary), and
                    // not its start.
                    let mine = self.primary(f)?;
                    let same = match self.lookup(target) {
                        Some(t) => self.primary(t)? == mine,
                        None => false,
                    };
                    !same || target == mine.0
                } else {
                    target == f.0 && info.chain.is_none()
                }
            }
            0xFF => b(k + 1) == 0x25,
            _ => false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::x86::{Asm, Reg::*, Width::W64};

    fn assemble(f: impl FnOnce(&mut Asm)) -> Vec<u8> {
        let mut a = Asm::new();
        f(&mut a);
        a.finish().unwrap().code
    }

    /// A Lane routine's prologue: the frame pointer, its reserve, and two
    /// home registers kept below rbp, which the codes reach from rbp less
    /// 16·F. The reserve after `mov rbp, rsp` has no code (LN-1730).
    #[test]
    fn a_lane_prologue_keeps_its_registers_below_rbp() {
        let code = assemble(|a| {
            a.push(Rbp);
            a.mov_rr(W64, Rbp, Rsp);
            a.sub_rsp_imm32(0x20);
            a.store(W64, crate::native::x86::Mem::Base(Rbp, -8), R12);
            a.store(W64, crate::native::x86::Mem::Base(Rbp, -16), R13);
            a.push(Rsi); // a value pushed in the body: rbp still finds the frame
            a.pop(Rsi);
            a.load(W64, R12, crate::native::x86::Mem::Base(Rbp, -8));
            a.load(W64, R13, crate::native::x86::Mem::Base(Rbp, -16));
            a.mov_rr(W64, Rsp, Rbp);
            a.pop(Rbp);
            a.ret();
        });
        let u = describe(&code, &[(0, "f".into())]).unwrap();
        assert_eq!(u.stretches.len(), 1);
        let info = &u.infos[0];
        // push rbp (1), mov rbp, rsp (4), sub rsp (11), two stores (15, 19).
        assert_eq!(info.prolog, 19);
        assert_eq!(info.frame, RBP | 1 << 4);
        assert_eq!(
            info.codes,
            vec![
                slot(19, UWOP_SAVE_NONVOL, 13),
                0,
                slot(15, UWOP_SAVE_NONVOL, 12),
                1,
                slot(4, UWOP_SET_FPREG, 0),
                slot(4, UWOP_ALLOC_SMALL, 1),
                slot(1, UWOP_PUSH_NONVOL, RBP),
            ]
        );
    }

    /// A large frame (AoC 2016 day 21's `run_scramble`): a Lane routine's
    /// reserve after `mov rbp, rsp` has no code however large (LN-1730),
    /// and one with no frame pointer is `UWOP_ALLOC_LARGE` with its size
    /// in a second slot, 0x35C here, whose operation bits read as
    /// `UWOP_SET_FPREG`. The unwinder steps code by code, never into an
    /// operand.
    #[test]
    fn a_large_frame_whose_size_looks_like_a_code() {
        let code = assemble(|a| {
            a.push(Rbp);
            a.mov_rr(W64, Rbp, Rsp);
            a.sub_rsp_imm32(0x1AE0);
            a.store(W64, crate::native::x86::Mem::Base(Rbp, -8), R12);
            a.store(W64, crate::native::x86::Mem::Base(Rbp, -16), R13);
            a.store(W64, crate::native::x86::Mem::Base(Rbp, -24), R14);
            a.store(W64, crate::native::x86::Mem::Base(Rbp, -32), R15);
            a.load(W64, R12, crate::native::x86::Mem::Base(Rbp, -8));
            a.load(W64, R13, crate::native::x86::Mem::Base(Rbp, -16));
            a.load(W64, R14, crate::native::x86::Mem::Base(Rbp, -24));
            a.load(W64, R15, crate::native::x86::Mem::Base(Rbp, -32));
            a.mov_rr(W64, Rsp, Rbp);
            a.pop(Rbp);
            a.ret();
        });
        let u = describe(&code, &[(0, "f".into())]).unwrap();
        let codes = &u.infos[0].codes;
        assert!(
            !codes
                .iter()
                .any(|c| matches!((*c >> 8) as u8 & 15, UWOP_ALLOC_LARGE)),
            "{codes:x?}"
        );
        let code = assemble(|a| {
            a.push(Rbx);
            a.sub_rsp_imm32(0x1AE0);
            a.nop();
            a.add_rsp_imm32(0x1AE0);
            a.pop(Rbx);
            a.ret();
        });
        let u = describe(&code, &[(0, "g".into())]).unwrap();
        let codes = &u.infos[0].codes;
        let large = codes
            .iter()
            .position(|c| (*c >> 8) as u8 & 15 == UWOP_ALLOC_LARGE)
            .unwrap();
        assert_eq!(codes[large + 1], 0x1AE0 / 8);
        assert_eq!((codes[large + 1] >> 8) as u8 & 15, UWOP_SET_FPREG);
    }

    /// The runtime's shape: pushes and a reserve, a stretch with a value
    /// pushed past them (chained, undoing only that), and the usual
    /// epilogue, which Windows reads for itself.
    #[test]
    fn a_runtime_routine_with_a_value_pushed_in_its_body() {
        let code = assemble(|a| {
            a.push(Rbx);
            a.sub_rsp_imm32(0x20);
            a.push(Rdx);
            a.nop();
            a.pop(Rdx);
            a.add_rsp_imm32(0x20);
            a.pop(Rbx);
            a.ret();
        });
        let u = describe(&code, &[(0, "g".into())]).unwrap();
        assert_eq!(u.stretches.len(), 3);
        assert_eq!(
            u.infos[0].codes,
            vec![slot(8, UWOP_ALLOC_SMALL, 3), slot(1, UWOP_PUSH_NONVOL, 3)]
        );
        let deeper = &u.infos[u.stretches[1].info];
        assert_eq!(deeper.codes, vec![slot(0, UWOP_ALLOC_SMALL, 0)]);
        assert_eq!(deeper.chain, Some(0));
        assert_eq!(u.infos[u.stretches[2].info].chain, Some(0));
        assert_eq!(
            u.prologues(),
            vec![("g".to_string(), "push rbx; sub rsp, 0x20".to_string(), 3)]
        );
    }

    /// A leaf that never moves rsp has no entry; one that undoes its
    /// prologue before a store has an entry for what is left.
    #[test]
    fn leaves_and_a_partly_undone_prologue() {
        let leaf = assemble(|a| {
            a.mov_rr(W64, Rax, Rcx);
            a.ret();
        });
        let u = describe(&leaf, &[(0, "leaf".into())]).unwrap();
        assert!(u.stretches.is_empty());
        let code = assemble(|a| {
            a.push(R8);
            a.nop();
            a.pop(Rdi);
            a.store(W64, crate::native::x86::Mem::Base(Rdi, 0), Rax);
            a.ret();
        });
        let u = describe(&code, &[(0, "parse".into())]).unwrap();
        let own: Vec<&Info> = u.infos.iter().filter(|i| i.chain.is_none()).collect();
        assert_eq!(own.len(), 2, "{:?}", u.infos);
    }

    /// The runtime's `open`: entries for reading and for writing, each
    /// with the same prologue, then one body. The second entry's prologue
    /// is an entry of its own; past it, its code is the first routine's,
    /// chained, so that Windows takes its jump into the body as a jump
    /// inside one routine and not a tail call.
    #[test]
    fn two_entries_that_share_a_body() {
        let code = assemble(|a| {
            let b = a.new_label();
            let second = a.new_label();
            // A caller of the second entry, so that it is a routine.
            a.sub_rsp_imm32(0x28);
            a.call(second);
            a.add_rsp_imm32(0x28);
            a.ret();
            // open for reading
            a.sub_rsp_imm32(0x38);
            a.mov_ri(W64, R11, 1);
            a.jmp(b);
            // open for writing
            a.bind(second);
            a.sub_rsp_imm32(0x38);
            a.mov_ri(W64, R11, 2);
            a.jmp(b);
            a.bind(b);
            a.nop();
            a.add_rsp_imm32(0x38);
            a.ret();
        });
        let opening = 7 + 5 + 7 + 1;
        let u = describe(&code, &[(0, "caller".into()), (opening, "open".into())]).unwrap();
        // caller; open's entry; the second entry's prologue; then open's
        // again from the second entry's body on, chained.
        let starts: Vec<usize> = u.stretches.iter().map(|s| s.start).collect();
        // sub rsp (7), mov r11 (7), jmp (5).
        let second = opening + 7 + 7 + 5;
        assert_eq!(
            starts,
            vec![0, opening, second, second + 7],
            "{:?}",
            u.stretches
        );
        let last = &u.infos[u.stretches[3].info];
        assert_eq!(last.chain, Some(1));
        assert!(last.codes.is_empty());
        // The second entry's own: the same prologue as open's.
        assert_eq!(u.stretches[2].info, u.stretches[1].info);
    }

    /// DWARF's call frame rules come from the same analysis (LN-1617): a
    /// runtime routine's pushes and reserves move the CFA from rsp, and
    /// its epilogue moves it back, each saved register at its place.
    #[test]
    fn the_frame_rules_follow_the_stack() {
        let code = assemble(|a| {
            a.push(Rbx); // 0..1
            a.sub_rsp_imm32(0x20); // ..8
            a.push(Rdx); // ..9, a value pushed for a while
            a.pop(Rdx); // ..10
            a.add_rsp_imm32(0x20); // ..17
            a.pop(Rbx); // ..18
            a.ret();
        });
        let f = frames(&code, &[(0, "g".into())], code.len()).unwrap();
        assert_eq!(f.len(), 1);
        let rule = |offset, saved: &[(u8, u64)]| Rule {
            framed: false,
            offset,
            saved: saved.to_vec(),
        };
        let rbx = (3, 16);
        assert_eq!(
            f[0].rows,
            vec![
                (0, Rule::entry()),
                (1, rule(16, &[rbx])),
                (8, rule(0x30, &[rbx])),
                (9, rule(0x38, &[rbx])),
                (10, rule(0x30, &[rbx])),
                (17, rule(16, &[rbx])),
                (18, Rule::entry()),
            ]
        );
        assert_eq!((f[0].start, f[0].end), (0, code.len()));
    }

    /// A Lane routine: the CFA is rsp + 16 once rbp is pushed, then rbp +
    /// 16 to the epilogue; rbp is at CFA - 16, the home registers below it
    /// (r12 at rbp - 8, CFA - 24) until `mov rsp, rbp` has given back
    /// the frame (they are loaded back by then).
    #[test]
    fn a_lane_routines_frame_rules() {
        let code = assemble(|a| {
            a.push(Rbp); // 0..1
            a.mov_rr(W64, Rbp, Rsp); // ..4
            a.sub_rsp_imm32(0x20); // ..11
            a.store(W64, crate::native::x86::Mem::Base(Rbp, -8), R12); // ..15
            a.push(Rsi); // a value pushed: rbp still gives the CFA
            a.pop(Rsi);
            a.load(W64, R12, crate::native::x86::Mem::Base(Rbp, -8)); // ..21
            a.mov_rr(W64, Rsp, Rbp); // ..24
            a.pop(Rbp); // ..25
            a.ret();
        });
        let f = frames(&code, &[(0, "f".into())], code.len()).unwrap();
        let rbp = (6, 16);
        assert_eq!(
            f[0].rows,
            vec![
                (0, Rule::entry()),
                (
                    1,
                    Rule {
                        framed: false,
                        offset: 16,
                        saved: vec![rbp]
                    }
                ),
                (
                    4,
                    Rule {
                        framed: true,
                        offset: 16,
                        saved: vec![rbp]
                    }
                ),
                (
                    15,
                    Rule {
                        framed: true,
                        offset: 16,
                        saved: vec![rbp, (12, 24)]
                    }
                ),
                (
                    24,
                    Rule {
                        framed: true,
                        offset: 16,
                        saved: vec![rbp]
                    }
                ),
                (25, Rule::entry()),
            ]
        );
    }

    /// Only what control reaches is decoded: bytes between routines (the
    /// Linux runtime keeps a path among its code) are left alone, and no
    /// rule covers them. The entry point isn't followed (on Linux it moves
    /// rsp to a stack of its own): it is the outermost frame, up to the
    /// next routine.
    #[test]
    fn data_between_routines_and_the_entry_point() {
        let code = assemble(|a| {
            let f = a.new_label();
            a.lea(Rsp, crate::native::x86::Mem::Base(Rsp, -8)); // 0..5
            a.call(f); // ..10
            a.int3(); // ..11
            a.ret(); // ..12, a routine
            a.bytes(b"/proc/self/exe\0"); // ..27
            a.bind(f);
            a.ret(); // 27..28
        });
        let named = [(0, "start".to_string()), (11, "g".into()), (27, "f".into())];
        let f = frames(&code, &named, 0).unwrap();
        let spans: Vec<(usize, usize, bool)> =
            f.iter().map(|x| (x.start, x.end, x.outermost)).collect();
        assert_eq!(spans, vec![(0, 11, true), (11, 12, false), (27, 28, false)]);
        // Windows' tables can't describe the entry point's `lea rsp`.
        assert!(describe(&code, &named).is_err());
    }

    /// What can't be described is refused, not guessed.
    #[test]
    fn what_no_code_describes_is_an_error() {
        let code = assemble(|a| {
            a.push(Rbx);
            a.ret();
        });
        let e = describe(&code, &[(0, "h".into())]).err().unwrap();
        assert!(e.contains("returns with"), "{e}");
        let code = assemble(|a| {
            a.lea(Rsp, crate::native::x86::Mem::Base(Rsp, 8));
            a.ret();
        });
        let e = describe(&code, &[(0, "k".into())]).err().unwrap();
        assert!(e.contains("moves rsp"), "{e}");
    }
}
