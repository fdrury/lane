//! `lane build --debug-info` (LN-1586): what the debuggers are told about
//! the compiled program, in the plain terms of `dwarf.rs`.
//!
//! While compiling, each routine records where its prologue and epilogues
//! are, its local values and where they live (`Record`), and each
//! statement where its code starts; none of it changes the code. After
//! the code is finished, `debug_unit` turns that, the listing's tags and
//! the image's addresses into a `dwarf::Unit`:
//!
//! - **Lines**: every instruction of a Lane routine has the line its tag
//!   gives, as the listing attributes it: a source operation its own
//!   position; inserted code (a prologue, a check's compare and its
//!   failure path, a conversion) the position that caused it. A row is a
//!   statement start (`is_stmt`) only where a statement's code starts
//!   (`ir::Program::stmts`) and at a routine's first instruction, so a
//!   breakpoint on a line goes where its statement starts, and `next`
//!   steps a statement at a time; a failure path is never one. Runtime and
//!   generated routines have no rows: debuggers step over them.
//! - **Routines**: each Lane routine, by its name as written, with its
//!   code (one stretch: a routine compiled at a call goes before its
//!   caller, `ensure_fn`), the type of what it gives (LN-1623), its parameters
//!   and locals; the initialization of module-level values; and each
//!   runtime routine by its name, so a backtrace names `fail` or `out`.
//! - **Frames**: every routine's, runtime routines' too, from the
//!   machine code by the analysis `unwind.rs` makes the Windows tables
//!   from (LN-1617), so a backtrace walks out of any instruction it
//!   reaches.
//! - **Values** where the code keeps them: a frame slot (`[rbp - n]`), a
//!   home register (r12 to r15, 13.1a rule 1), static memory (module-level
//!   values and the main procedure's locals, LN-1125), or, for a
//!   parameter passed by address, the address in its argument word; a
//!   parameter loaded into a home register is in its argument word until
//!   the prologue loads it.
//! - **Scopes** (LN-1615): a local is described only where its name means
//!   something and has its value: from the end of its declaration's code
//!   to the end of its block's (the block `lane debug` shows it in), and
//!   in each failure path of a check there. Each set of locals in scope
//!   over the same code is a lexical block, inside the block of the
//!   locals declared before them.
//! - **Types** as the code lays them out (`README.md`, "Static types"):
//!   whole numbers named by their unit, fixed point by its delta, records,
//!   arrays, choices, text, nullable values and collections.

use super::*;
use crate::native::dwarf::{self, Bound, Member, Place, TypeId};
use crate::native::listing::Trace;
use crate::native::pe::{Addresses, StaticPlace};
use crate::native::x86::Assembled;

/// What compiling records for the debug information.
#[derive(Default)]
pub(super) struct Record {
    /// Each statement compiled (its index in `ir::Program::stmts`) and the
    /// offset its code starts at.
    pub stmts: Vec<(usize, usize)>,
    pub routines: Vec<RoutineRecord>,
}

/// One compiled routine: the IR function (`None`: the initialization of
/// module-level values), its code, its frame, and its values.
pub(super) struct RoutineRecord {
    func: Option<usize>,
    start: usize,
    end: usize,
    frame: (usize, usize, usize),
    saves: Vec<(Reg, i32)>,
    epilogues: Vec<(usize, usize)>,
    vars: Vec<(u32, VarInfo)>,
    frame_size: u64,
    /// Where each instruction compiled as a root starts, by instruction
    /// (the first time).
    reached: std::collections::BTreeMap<u32, usize>,
    /// Each failure path (start, end) and the check's place.
    stubs: Vec<(usize, usize, usize)>,
    /// Where the body's code ends: the failure paths follow.
    body_end: usize,
    /// Each parameter loaded into a register: where the load ends, and
    /// its argument word.
    loads: HashMap<u32, (usize, i32)>,
}

impl RoutineRecord {
    /// Its code: from its start to its end.
    pub(super) fn span(&self) -> (usize, usize) {
        (self.start, self.end)
    }

    /// Its code moved (`Asm::end_routine`): each offset, where `to` puts
    /// it.
    pub(super) fn moved(&mut self, to: &dyn Fn(usize) -> usize) {
        (self.start, self.end, self.body_end) = (to(self.start), to(self.end), to(self.body_end));
        self.frame = (to(self.frame.0), to(self.frame.1), to(self.frame.2));
        for e in &mut self.epilogues {
            *e = (to(e.0), to(e.1));
        }
        for o in self.reached.values_mut() {
            *o = to(*o);
        }
        for s in &mut self.stubs {
            *s = (to(s.0), to(s.1), to(s.2));
        }
        for l in self.loads.values_mut() {
            l.0 = to(l.0);
        }
    }
}

/// The DWARF number of a general register.
fn dwarf_reg(r: Reg) -> u8 {
    match r {
        Rax => 0,
        Rdx => 1,
        Rcx => 2,
        Rbx => 3,
        Rsi => 4,
        Rdi => 5,
        Rbp => 6,
        Rsp => 7,
        R8 => 8,
        R9 => 9,
        R10 => 10,
        R11 => 11,
        R12 => 12,
        R13 => 13,
        R14 => 14,
        R15 => 15,
    }
}

/// The unit of a name as written: what follows `__`.
fn unit_of(text: &str) -> Option<&str> {
    text.split_once("__").map(|(_, u)| u)
}

impl<'p> Cg<'p> {
    /// Record the routine just compiled, from `start` to here.
    pub(super) fn record_routine(&mut self, func: Option<usize>, start: usize) {
        let mut vars: Vec<(u32, VarInfo)> =
            self.f.vars.iter().map(|(k, v)| (*k, v.clone())).collect();
        vars.sort_by_key(|(k, _)| *k);
        let saves = self
            .f
            .saved
            .iter()
            .filter_map(|&(r, at)| match at {
                Loc::Frame(o) => Some((r, o)),
                _ => None,
            })
            .collect();
        let mut reached = std::collections::BTreeMap::new();
        for &(at, o) in &self.f.dbg_reached {
            reached.entry(at).or_insert(o);
        }
        let stubs = self.f.dbg_stubs.clone();
        let body_end = stubs.first().map_or(self.a.offset(), |s| s.0);
        self.dbg.routines.push(RoutineRecord {
            func,
            start,
            end: self.a.offset(),
            frame: self.f.dbg_frame,
            saves,
            epilogues: self.f.dbg_epilogues.clone(),
            vars,
            frame_size: self.frame_bytes(),
            reached,
            stubs,
            body_end,
            loads: self
                .f
                .dbg_loads
                .iter()
                .map(|&(k, o, w)| (k, (o, w)))
                .collect(),
        });
    }

    /// The debug information of the finished program: its code `code`,
    /// traced by `trace`, loaded at `at`, entered at offset `entry`; an
    /// error if the frames can't be described from the machine code
    /// (LN-1632).
    pub(super) fn debug_unit(
        &self,
        code: &Assembled,
        trace: &Trace,
        at: &Addresses,
        opts: &DebugOptions,
        entry: usize,
    ) -> Result<dwarf::Unit, String> {
        let files: Vec<String> = self.files.iter().map(|(p, _)| opts.path(p)).collect();
        let mut u = dwarf::Unit {
            producer: format!(
                "Lane stage 0 {} (lane build --debug-info)",
                env!("CARGO_PKG_VERSION")
            ),
            name: files.first().cloned().unwrap_or_default(),
            comp_dir: opts.comp_dir.clone(),
            files,
            code_base: at.text,
            code_len: code.code.len() as u64,
            ..dwarf::Unit::default()
        };
        // Each Lane routine's code.
        let spans: Vec<(usize, usize)> = self.dbg.routines.iter().map(|r| r.span()).collect();
        // Where each statement starts; at an offset where several do (a
        // context and its first statement, a declaration with no code),
        // the last, whose code it is.
        let mut stmt_at: HashMap<usize, usize> = HashMap::new();
        for &(k, off) in &self.dbg.stmts {
            let e = stmt_at.entry(off).or_insert(k);
            *e = (*e).max(k);
        }
        let stubs: std::collections::HashSet<usize> = trace.stubs.iter().map(|s| s.0).collect();
        let starts: std::collections::HashSet<(u16, u32)> = self
            .ir
            .stmts
            .iter()
            .map(|s| (s.span.file, s.span.line))
            .collect();
        let mut types = Types {
            cg: self,
            opts,
            list: Vec::new(),
            memo: HashMap::new(),
        };
        for r in &self.dbg.routines {
            if r.start == r.end {
                continue;
            }
            let (lo, hi) = (r.start as u64, r.end as u64);
            let rows = self.rows(code, trace, &stmt_at, &starts, &stubs, lo, hi);
            if !rows.is_empty() {
                u.sequences.push(dwarf::Sequence { rows, end: hi });
            }
            let (name, file, line, locals, params) = match r.func {
                Some(idx) => {
                    let f = &self.ir.funcs[idx];
                    (
                        f.fname.text.clone(),
                        f.span.file as u32 + 1,
                        f.span.line,
                        f.locals.as_slice(),
                        f.params as u32,
                    )
                }
                None => ("initialization".to_string(), 1, 0, &[][..], 0),
            };
            let scopes = r.func.map(|idx| self.scopes_of(idx, r, &[(lo, hi)]));
            let mut vars = Vec::new();
            let mut scoped = Vec::new();
            for (slot, v) in &r.vars {
                let Some(info) = locals.get(*slot as usize) else {
                    continue;
                };
                // The lowering's own slots (a counter, an `on` value).
                if info.name.span == Span::default() {
                    continue;
                }
                let Some(mut var) = types.variable(info, &v.var, *slot < params, at) else {
                    continue;
                };
                // A parameter the prologue loads into a register is in its
                // argument word until then.
                if let Some(&(loaded, word)) = r.loads.get(slot) {
                    var.entry = Some((loaded as u64, dwarf::Place::Frame(16 + 8 * word as i64)));
                }
                match scopes
                    .as_ref()
                    .and_then(|s| s.get(*slot as usize))
                    .cloned()
                    .flatten()
                {
                    Some(live) if *slot >= params => {
                        if !live.is_empty() {
                            scoped.push((live, var));
                        }
                    }
                    _ => vars.push(var),
                }
            }
            let result = r.func.and_then(|idx| {
                let f = &self.ir.funcs[idx];
                let den = opts.dens.at(f.fname.span);
                match self.funcs[idx].result {
                    // Given in rax, where a debugger reads a whole number,
                    // a flag, a character or an enumeration of 8 bytes or
                    // fewer. A float is in rax too, not in xmm0, where a
                    // debugger reads one, and a record, text or array is
                    // written where the caller says, whose address isn't
                    // left in rax (LN-1710).
                    Some(Ty::S(
                        sc @ (Sc::Int | Sc::Bool | Sc::Char | Sc::Choice(_) | Sc::Bits(_)),
                    )) => Some(types.scalar(sc, unit_of(&f.fname.text), den, false)),
                    _ => None,
                }
            });
            u.routines.push(dwarf::Routine {
                name,
                file,
                line,
                code: (lo, hi),
                frame: Some(dwarf::Frame {
                    pushed: r.frame.0 as u64,
                    framed: r.frame.1 as u64,
                    saves: r
                        .saves
                        .iter()
                        .map(|&(reg, o)| (dwarf_reg(reg), o as i64))
                        .collect(),
                    saved: r.frame.2 as u64,
                    size: r.frame_size,
                    epilogues: r
                        .epilogues
                        .iter()
                        .map(|&(p, q)| (p as u64, q as u64))
                        .collect(),
                }),
                artificial: r.func.is_none(),
                result,
                vars,
                scopes: nest(scoped),
            });
        }
        // Module-level values, in slot order.
        let mut globals: Vec<(&u32, &VarInfo)> = self.globals.iter().collect();
        globals.sort_by_key(|(k, _)| **k);
        for (slot, v) in globals {
            let Some(info) = self.ir.global_names.get(*slot as usize) else {
                continue;
            };
            if info.name.span == Span::default() {
                continue;
            }
            if let Some(var) = types.variable(info, &v.var, false, at) {
                u.globals.push(var);
            }
        }
        // The runtime and generated routines, by their names, each up to
        // the next routine; the entry point ends every backtrace.
        let lane: Vec<(usize, usize)> = spans;
        let inside = |o: usize| lane.iter().any(|&(s, e)| s <= o && o < e);
        let mut named: Vec<(usize, &str)> = code
            .names
            .iter()
            .filter(|(o, _)| *o < code.code.len() && !inside(*o))
            .map(|(o, n)| (*o, n.as_str()))
            .collect();
        named.sort_by_key(|(o, _)| *o);
        named.dedup_by_key(|(o, _)| *o);
        let mut bounds: Vec<usize> = named.iter().map(|(o, _)| *o).collect();
        bounds.extend(lane.iter().map(|(s, _)| *s));
        bounds.push(code.code.len());
        bounds.sort_unstable();
        for (o, n) in named {
            let end = bounds
                .iter()
                .copied()
                .find(|&b| b > o)
                .unwrap_or(code.code.len());
            u.routines.push(dwarf::Routine {
                name: n.to_string(),
                code: (o as u64, end as u64),
                artificial: true,
                ..dwarf::Routine::default()
            });
        }
        // Every routine's frame, from the machine code (LN-1617).
        u.frames = super::super::unwind::frames(&code.code, &code.names, entry)?
            .into_iter()
            .map(|f| dwarf::Fde {
                start: f.start as u64,
                end: f.end as u64,
                rows: f
                    .rows
                    .into_iter()
                    .map(|(at, r)| {
                        (
                            at as u64,
                            dwarf::Cfa {
                                reg: if r.framed {
                                    dwarf::REG_RBP
                                } else {
                                    dwarf::REG_RSP
                                },
                                offset: r.offset,
                                saved: r.saved,
                            },
                        )
                    })
                    .collect(),
                outermost: f.outermost,
            })
            .collect();
        u.types = types.list;
        Ok(u)
    }

    /// Where each local of routine `idx` (compiled as `r`, its code
    /// `ranges`) is in scope (LN-1615), by slot: from the end of the code
    /// of the instruction that declares it to the end of its block's
    /// code, as `lane debug` shows it (`debug::scopes_of`): the block is
    /// the innermost of `Program::blocks` holding the declaration, or for
    /// a for-each's item its loop; and in each failure path of a check
    /// made there. `None`: no instruction declares it.
    fn scopes_of(
        &self,
        idx: usize,
        r: &RoutineRecord,
        ranges: &[(u64, u64)],
    ) -> Vec<Option<Vec<(u64, u64)>>> {
        let ir = self.ir;
        let f = &ir.funcs[idx];
        // Where the code of the first root instruction at or after `at`
        // starts; past the last, the end of the body.
        let code_at = |at: u32| r.reached.range(at..).next().map_or(r.body_end, |(_, &o)| o);
        let innermost = |spans: &mut dyn Iterator<Item = (u32, u32)>, at: u32| {
            spans
                .filter(|&(start, end)| start <= at && at < end)
                .min_by_key(|&(start, end)| end - start)
        };
        let mut out = vec![None; f.locals.len()];
        for at in f.entry..f.end.min(ir.code.len() as u32) {
            let (slot, each) = match ir.code[at as usize] {
                Op::Declare(Slot::Local(k), _) | Op::DeclareView(Slot::Local(k), _) => (k, false),
                Op::EachItem(_, _, k) => (k, true),
                _ => continue,
            };
            let Some(scope @ None) = out.get_mut(slot as usize) else {
                continue;
            };
            let block = if each {
                innermost(&mut ir.stmts.iter().map(|s| (s.start, s.end)), at)
            } else {
                innermost(&mut ir.blocks.iter().map(|b| (b.0, b.1)), at)
            };
            let (_, end) = block.unwrap_or((f.entry, f.end));
            let (from, to) = (code_at(at + 1), code_at(end));
            let mut live = vec![(from as u64, to.max(from) as u64)];
            for &(s, e, site) in &r.stubs {
                if from <= site && site < to {
                    live.push((s as u64, e as u64));
                }
            }
            *scope = Some(within(&live, ranges));
        }
        out
    }

    /// The line rows of a Lane routine's code, from `lo` to `hi`. `starts`
    /// holds each (file, line) a statement starts on.
    #[allow(clippy::too_many_arguments)]
    fn rows(
        &self,
        code: &Assembled,
        trace: &Trace,
        stmt_at: &HashMap<usize, usize>,
        starts: &std::collections::HashSet<(u16, u32)>,
        stubs: &std::collections::HashSet<usize>,
        lo: u64,
        hi: u64,
    ) -> Vec<dwarf::Row> {
        let mut rows: Vec<dwarf::Row> = Vec::new();
        let from = code.marks.partition_point(|m| (m.at as u64) < lo);
        for m in &code.marks[from..] {
            if m.at as u64 >= hi {
                break;
            }
            let tag = trace
                .tags
                .get(m.tag as usize)
                .copied()
                .unwrap_or(listing::Tag {
                    section: 0,
                    what: What::Source,
                    span: Span::default(),
                });
            let mut span = tag.span;
            let mut is_stmt = m.at as u64 == lo;
            if let Some(&k) = stmt_at.get(&m.at) {
                if !stubs.contains(&m.at) {
                    span = self.ir.stmts[k].span;
                    is_stmt = true;
                    // A statement written over several lines that holds
                    // no statement: each later line no statement starts
                    // on is a statement row here too, of no length, so a
                    // breakpoint on it stops where the statement starts
                    // (LN-1596); the statement's own row comes last, and
                    // gives this address its line.
                    let s = &self.ir.stmts[k];
                    let holds = self
                        .ir
                        .stmts
                        .get(k + 1)
                        .is_some_and(|t| s.start < t.start && t.start < s.end);
                    if !holds {
                        for line in span.line + 1..=span.end_line {
                            if !starts.contains(&(span.file, line)) {
                                rows.push(dwarf::Row {
                                    offset: m.at as u64,
                                    file: span.file as u32 + 1,
                                    line,
                                    column: 0,
                                    is_stmt: true,
                                });
                            }
                        }
                    }
                }
            }
            let row = dwarf::Row {
                offset: m.at as u64,
                file: span.file as u32 + 1,
                line: span.line,
                column: span.col,
                is_stmt,
            };
            if let Some(last) = rows.last() {
                if !is_stmt
                    && (last.file, last.line, last.column) == (row.file, row.line, row.column)
                {
                    continue;
                }
            }
            rows.push(row);
        }
        rows
    }
}

/// The parts of `ranges` (each a stretch of code) inside `within`, sorted
/// and joined where they touch; none empty.
fn within(ranges: &[(u64, u64)], within: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut out: Vec<(u64, u64)> = Vec::new();
    for &(a, b) in ranges {
        for &(c, d) in within {
            let (lo, hi) = (a.max(c), b.min(d));
            if lo < hi {
                out.push((lo, hi));
            }
        }
    }
    out.sort_unstable();
    let mut joined: Vec<(u64, u64)> = Vec::new();
    for (lo, hi) in out {
        match joined.last_mut() {
            Some(last) if lo <= last.1 => last.1 = last.1.max(hi),
            _ => joined.push((lo, hi)),
        }
    }
    joined
}

/// Whether every stretch of `inner` is inside a stretch of `outer`.
fn holds(outer: &[(u64, u64)], inner: &[(u64, u64)]) -> bool {
    inner
        .iter()
        .all(|&(a, b)| outer.iter().any(|&(c, d)| c <= a && b <= d))
}

/// The lexical blocks of locals each in scope over its code: one block
/// per set of locals in scope over the same code, inside the block whose
/// code holds its own. Lane declares a block's locals at its top, so a
/// local's code holds that of each local declared after it in its block
/// and in the blocks inside, and the blocks nest.
fn nest(mut locals: Vec<(Vec<(u64, u64)>, dwarf::Variable)>) -> Vec<dwarf::Scope> {
    let size = |r: &[(u64, u64)]| r.iter().map(|(a, b)| b - a).sum::<u64>();
    // Larger first, so a block is made before those inside it; then in
    // order of the code.
    locals.sort_by(|(a, _), (b, _)| size(b).cmp(&size(a)).then(a.cmp(b)));
    fn place(scopes: &mut Vec<dwarf::Scope>, live: Vec<(u64, u64)>, var: dwarf::Variable) {
        if let Some(s) = scopes.iter_mut().find(|s| s.ranges == live) {
            s.vars.push(var);
        } else if let Some(s) = scopes.iter_mut().find(|s| holds(&s.ranges, &live)) {
            place(&mut s.scopes, live, var);
        } else {
            scopes.push(dwarf::Scope {
                ranges: live,
                vars: vec![var],
                scopes: Vec::new(),
            });
            scopes.sort_by(|a, b| a.ranges.cmp(&b.ranges));
        }
    }
    let mut scopes = Vec::new();
    for (live, var) in locals {
        place(&mut scopes, live, var);
    }
    scopes
}

/// The types described so far, each once.
struct Types<'c, 'p> {
    cg: &'c Cg<'p>,
    opts: &'c DebugOptions,
    list: Vec<dwarf::Type>,
    memo: HashMap<dwarf::Type, TypeId>,
}

impl Types<'_, '_> {
    fn add(&mut self, t: dwarf::Type) -> TypeId {
        if let Some(&id) = self.memo.get(&t) {
            return id;
        }
        let id = self.list.len();
        self.list.push(t.clone());
        self.memo.insert(t, id);
        id
    }

    fn base(&mut self, name: &str, encoding: u8, size: u64) -> TypeId {
        self.add(dwarf::Type::Base {
            name: name.to_string(),
            encoding,
            size,
        })
    }

    /// A whole number of `unit`, at delta 1/`den` when it is fixed point.
    fn whole(&mut self, unit: Option<&str>, den: u64) -> TypeId {
        if den > 0 {
            return self.add(dwarf::Type::Fixed {
                name: unit.unwrap_or("fixed").to_string(),
                signed: true,
                size: 8,
                scale: dwarf::scale_of(den),
            });
        }
        self.base(unit.unwrap_or("whole"), dwarf::DW_ATE_SIGNED, 8)
    }

    /// A single value of machine type `sc` named with `unit`: as an array
    /// element, a field or a collection's item, or (`slot`) in an 8-byte
    /// frame slot or register, where a binary32 float is held as the
    /// binary64 value equal to it.
    fn scalar(&mut self, sc: Sc, unit: Option<&str>, den: u64, slot: bool) -> TypeId {
        match sc {
            Sc::Int => self.whole(unit, den),
            Sc::Float => self.base(unit.unwrap_or("float"), dwarf::DW_ATE_FLOAT, 8),
            Sc::Float32 => {
                let size = if slot { 8 } else { 4 };
                self.base(unit.unwrap_or("float"), dwarf::DW_ATE_FLOAT, size)
            }
            Sc::Char => self.base("character", dwarf::DW_ATE_UNSIGNED_CHAR, 1),
            Sc::Bool => self.base("flag", dwarf::DW_ATE_BOOLEAN, 1),
            Sc::Bits(w) => {
                let size = if w == 0 { 8 } else { w as u64 / 8 };
                let name = unit.map_or_else(|| format!("bits{}", size * 8), str::to_string);
                self.base(&name, dwarf::DW_ATE_UNSIGNED, size)
            }
            Sc::Choice(id) => {
                let name = self
                    .cg
                    .ir
                    .choices
                    .get(id as usize)
                    .map_or("choice".to_string(), |(n, _)| n.text.clone());
                let members = self
                    .cg
                    .choices
                    .get(id as usize)
                    .cloned()
                    .unwrap_or_default();
                self.add(dwarf::Type::Enum {
                    name,
                    size: 4,
                    members,
                })
            }
            Sc::Agg(..) => self.agg(sc, unit, den),
        }
    }

    /// Text of capacity `n` kept as one value: its length, then its
    /// characters.
    fn text(&mut self, n: u64) -> TypeId {
        let length = self.base("count_i", dwarf::DW_ATE_SIGNED, 8);
        let ch = self.scalar(Sc::Char, None, 0, false);
        let chars = self.add(dwarf::Type::Array {
            element: ch,
            dims: vec![Bound::Count(n)],
            strides: Vec::new(),
        });
        self.add(dwarf::Type::Struct {
            name: format!("text[{n}]"),
            size: 8 + n.div_ceil(8) * 8,
            members: vec![
                Member {
                    name: "length".into(),
                    ty: length,
                    offset: 0,
                },
                Member {
                    name: "characters".into(),
                    ty: chars,
                    offset: 8,
                },
            ],
        })
    }

    /// A value kept in memory: a record, a nullable value, text, or a
    /// 128-bit whole number.
    fn agg(&mut self, sc: Sc, unit: Option<&str>, den: u64) -> TypeId {
        let size = sc.size() as u64;
        match self.cg.agg_kind(sc).cloned() {
            Some(AggKind::Record { text, fields }) => {
                let norm = self
                    .cg
                    .record_types
                    .iter()
                    .find(|(_, s)| **s == sc)
                    .map(|(n, _)| n.clone())
                    .unwrap_or_default();
                let decl = self.cg.record_decls.get(&norm).copied();
                let mut members: Vec<Member> = Vec::new();
                for f in &fields {
                    let name = decl
                        .and_then(|d| d.fields.iter().find(|(n, _)| n.norm == f.norm))
                        .map_or_else(|| f.norm.clone(), |(n, _)| n.text.clone());
                    let den = self.opts.dens.field(&norm, &f.norm);
                    let ty = match f.coll {
                        Some((ct, cap)) => self.coll(ct, Some(cap)),
                        None => {
                            let e = self.scalar(f.elem, unit_of(&name), den, false);
                            self.array(e, f.dims.iter().map(|&d| Bound::Count(d)).collect())
                        }
                    };
                    members.push(Member {
                        name,
                        ty,
                        offset: f.offset as u64,
                    });
                }
                if let Some(t) = self.outcome(&norm, &text, size, &fields, &members) {
                    return t;
                }
                self.add(dwarf::Type::Struct {
                    name: text,
                    size,
                    members,
                })
            }
            Some(AggKind::Nullable(b)) => {
                let inner = unit.map(|u| u.strip_suffix("_n").unwrap_or(u));
                let value = self.scalar(b, inner, den, false);
                let flag = self.scalar(Sc::Bool, None, 0, false);
                self.add(dwarf::Type::Struct {
                    name: unit.unwrap_or("nullable").to_string(),
                    size,
                    members: vec![
                        Member {
                            name: "value".into(),
                            ty: value,
                            offset: 0,
                        },
                        Member {
                            name: "present".into(),
                            ty: flag,
                            offset: b.size() as u64,
                        },
                    ],
                })
            }
            Some(AggKind::Text(n)) => self.text(n as u64),
            Some(AggKind::Wide(w)) => self.base(
                unit.unwrap_or("whole"),
                dwarf::DW_ATE_SIGNED,
                8 * w.words() as u64,
            ),
            None => self.base("word", dwarf::DW_ATE_UNSIGNED, size),
        }
    }

    /// An outcome (LN-1703), lowered to the record `norm` (`outcomes.rs`)
    /// whose fields are `fields`, described as `members`: its member, then
    /// a variant per member of it holding that member's payloads only, as
    /// `lane debug` shows it (LN-1600), and as Rust describes an enum.
    /// `None` if the record isn't an outcome the checked program
    /// declares (a program read from IR: then the record as it is).
    fn outcome(
        &mut self,
        norm: &str,
        text: &str,
        size: u64,
        fields: &[FieldInfo],
        members: &[Member],
    ) -> Option<TypeId> {
        let payloads = self.opts.dens.outcome_payloads(norm)?.clone();
        let decl = self.cg.record_decls.get(norm).copied()?;
        let Sc::Choice(id) = fields.first()?.elem else {
            return None;
        };
        let tag = members.first()?;
        let choice = self.cg.choices.get(id as usize)?.clone();
        let mut variants = Vec::new();
        for (k, member) in choice.iter().enumerate() {
            let shape: Vec<Member> = payloads
                .get(&member.to_ascii_lowercase())
                .into_iter()
                .flatten()
                .filter_map(|&at| {
                    let field = &decl.fields.get(at)?.0.norm;
                    let j = fields.iter().position(|f| f.norm == *field)?;
                    members.get(j).cloned()
                })
                .collect();
            let ty = self.add(dwarf::Type::Struct {
                name: member.clone(),
                size,
                members: shape,
            });
            variants.push((
                k as u64,
                Member {
                    name: member.clone(),
                    ty,
                    offset: 0,
                },
            ));
        }
        Some(self.add(dwarf::Type::Variant {
            name: text.to_string(),
            size,
            discr: Member {
                name: "member".into(),
                ty: tag.ty,
                offset: tag.offset,
            },
            variants,
        }))
    }

    /// `element` in `dims` (none: `element` itself), laid out row after
    /// row.
    fn array(&mut self, element: TypeId, dims: Vec<Bound>) -> TypeId {
        self.strided(element, dims, Vec::new())
    }

    /// `element` in `dims`, each dimension's step `strides` in bytes
    /// (none: row after row).
    fn strided(&mut self, element: TypeId, dims: Vec<Bound>, strides: Vec<Bound>) -> TypeId {
        if dims.is_empty() {
            return element;
        }
        self.add(dwarf::Type::Array {
            element,
            dims,
            strides,
        })
    }

    /// A collection's block (`coll.rs`): its count, head and capacity,
    /// then its items (a map: its keys) and a map's values, when the
    /// capacity is known when compiling.
    fn coll(&mut self, ct: CollTy, cap: Option<u64>) -> TypeId {
        let word = self.base("count_i", dwarf::DW_ATE_SIGNED, 8);
        let mut members = vec![
            Member {
                name: "count".into(),
                ty: word,
                offset: COUNT as u64,
            },
            Member {
                name: "head".into(),
                ty: word,
                offset: 8,
            },
            Member {
                name: "capacity".into(),
                ty: word,
                offset: CAPACITY as u64,
            },
        ];
        let mut size = 24;
        if let Some(cap) = cap {
            let item = self.scalar(ct.item, None, 0, false);
            let items = self.array(item, vec![Bound::Count(cap)]);
            members.push(Member {
                name: if ct.kind == CollKind::Map {
                    "keys".into()
                } else {
                    "items".into()
                },
                ty: items,
                offset: 24,
            });
            let item_bytes = (cap * ct.item.size() as u64).div_ceil(8) * 8;
            size = 24 + item_bytes;
            if ct.kind == CollKind::Map {
                let value = self.scalar(ct.value, None, 0, false);
                let values = self.array(value, vec![Bound::Count(cap)]);
                members.push(Member {
                    name: "values".into(),
                    ty: values,
                    offset: 24 + item_bytes,
                });
                size += cap * ct.value.size() as u64;
            }
        }
        self.add(dwarf::Type::Struct {
            name: ct.kind.word().to_string(),
            size,
            members,
        })
    }

    /// Where `loc` is.
    fn place(&self, loc: Loc, at: &Addresses) -> Option<Place> {
        Some(match loc {
            Loc::Frame(o) => Place::Frame(o as i64),
            Loc::Sym(s, a) => Place::Static(self.address(s, at)?.wrapping_add(a as i64 as u64)),
            Loc::Reg(r) => Place::Reg(dwarf_reg(r)),
        })
    }

    /// The address of static memory `s`.
    fn address(&self, s: Symbol, at: &Addresses) -> Option<u64> {
        Some(match self.cg.img.static_place(s)? {
            StaticPlace::Rdata(o) => at.rdata + o as u64,
            StaticPlace::Data(o) => at.data + o as u64,
            StaticPlace::Bss(o) => at.bss + o as u64,
        })
    }

    /// The address where the value at `base` starts.
    fn base_place(&self, base: ABase, at: &Addresses) -> Option<Place> {
        match base {
            ABase::At(loc) => self.place(loc, at),
            // The slot holds the address: a parameter passed by address.
            ABase::Via(loc) => Some(Place::Via(Box::new(self.place(loc, at)?))),
        }
    }

    /// A dimension's count or step: known when compiling, or read from
    /// its slot, a whole number of 8 bytes (whose type the DWARF writer
    /// gives the artificial variable it names a count by, LN-1734).
    fn bound(&mut self, d: &DimV, at: &Addresses) -> Option<Bound> {
        Some(match d {
            DimV::K(n) => Bound::Count(*n),
            DimV::At(loc) => {
                self.base("count_i", dwarf::DW_ATE_SIGNED, 8);
                Bound::Word(self.place(*loc, at)?)
            }
        })
    }

    /// The variable or parameter of `info` held as `var`.
    fn variable(
        &mut self,
        info: &SlotInfo,
        var: &Var,
        param: bool,
        at: &Addresses,
    ) -> Option<dwarf::Variable> {
        let unit = unit_of(&info.name.text);
        let den = self.opts.dens.at(info.name.span);
        let mut stored = None;
        let (ty, place) = match var {
            Var::Scalar(sc, loc) => (self.scalar(*sc, unit, den, true), self.place(*loc, at)?),
            Var::Array(r) => {
                let e = self.scalar(r.elem, unit, den, false);
                let mut dims = Vec::new();
                for d in &r.dims {
                    dims.push(self.bound(d, at)?);
                }
                // A view with steps of its own, or a parameter that may be
                // passed one (a block or a column, R84): each dimension's
                // step in bytes, read from its word as for its length, as
                // gfortran describes an array section (LN-1616).
                let mut strides = Vec::new();
                for d in r.steps.iter().flatten() {
                    strides.push(self.bound(d, at)?);
                }
                // Text kept where it is stored, for the PDB, which has no
                // length known only when running: its length is the word
                // before its characters, and its capacity is known. (Only
                // then, so the DWARF is the same with or without a PDB.)
                let pdb = self.cg.target == Target::WindowsX64
                    && self.opts.place != super::DebugPlace::Embedded;
                if let (true, Some(DimV::K(cap)), ABase::At(loc)) = (pdb, r.text, r.base) {
                    let whole = match self.place(loc, at)? {
                        Place::Frame(o) => Some(Place::Frame(o - 8)),
                        Place::Static(a) => Some(Place::Static(a.wrapping_sub(8))),
                        _ => None,
                    };
                    stored = whole.map(|p| (self.text(cap), p));
                }
                (self.strided(e, dims, strides), self.base_place(r.base, at)?)
            }
            Var::Obj(o) => (self.agg(o.sc, unit, den), self.base_place(o.base, at)?),
            Var::Coll(c) => (self.coll(c.ty, c.cap), self.base_place(c.base, at)?),
        };
        Some(dwarf::Variable {
            name: info.name.text.clone(),
            ty,
            place,
            file: info.name.span.file as u32 + 1,
            line: info.name.span.line,
            param,
            entry: None,
            stored,
        })
    }
}
