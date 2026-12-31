//! Oven on x86-64 (LN-511): the kernel that runs a program with tasks,
//! driven by a test program's scenario in logical time, compiled into the
//! executable. Its tables come from the bakery (`native/kernel`); this file
//! lowers the concurrency built-ins and emits the kernel's routines.
//!
//! **The built-ins.** A connection is named by its parameter's name, as
//! the bakery names it, so each built-in's connection is known when
//! compiling: `latest(c)` reads the connection's value in static memory,
//! `publish(c, v)` and `send(c, v)` store the value in a temporary and
//! call that connection's routine with its address, `received(c)` takes
//! the oldest item into a nullable value, `c.dropped()` reads a count,
//! `release_time()` and `clock_time()` the logical time (LN-509).
//! `run_until`, `raise`, `overrun` and `watch` drive the system, as the
//! world outside does (LN-1265).
//!
//! **The kernel's state** is static memory: each connection's value, a
//! channel's ring (oldest item first from `head`, `count` items, how many
//! it dropped), each task's state, its next release, last release,
//! whether it was raised, and when its stopped job's fault is due (and,
//! in real time, how long a job measured past its budget took); the
//! publications waiting for their deadline, in the order they were made
//! (LN-503); the overruns the scenario asked for; and three buffers of
//! text written at each flush in the VM's order: what became visible, the
//! faults, then what was sent (`tasks::run::flush`).
//!
//! **The routines** keep the runtime's convention (`runtime.rs`): arguments
//! in rcx, rdx, r8; any register but rsp and rbp may change; so the kernel
//! keeps everything that lives across a call in static memory. Each
//! routine sets up a frame of its own, so every call it makes is aligned.
//! What depends on one task or one connection (its step's call, its ring,
//! its value's text) is a routine or a stretch of code of its own, with
//! its offsets as constants; what lives in queues (publications,
//! overruns) is a loop.

use super::*;
use crate::bakery::Initial;
use crate::names::ConnKind;
use crate::native::kernel::{self, Kind, Tables};
use crate::tasks::run::Fault;

mod clock;

/// Bytes of each text buffer.
const BUF: i32 = 0x1_0000;
/// Publications that may wait for their deadline at once.
const PEND_CAP: i32 = 1024;
/// Overruns the scenario may ask for ahead.
const OV_CAP: i32 = 256;
/// "No time": a last release before any (so its separation has passed)
/// and no next release.
const NONE: i64 = -(1 << 62);

/// Words of the kernel's own state (`Oven::g`).
const NOW: i32 = 0;
const DEADLINE: i32 = 8;
/// The first instant not yet run (`Live::t`).
const T: i32 = 16;
const IN_JOB: i32 = 24;
const PEND_N: i32 = 32;
const OV_N: i32 = 40;
const UNTIL: i32 = 48;
const RESULT: i32 = 56;
/// Scratch words, each used by one routine only.
const S_PTR: i32 = 64;
const S_BUF: i32 = 72;
const S_DUE: i32 = 80;
const S_HEALTH: i32 = 88;
const S_AT: i32 = 96;
const S_ENTRY: i32 = 104;
const S_DPTR: i32 = 112;
const S_OB: i32 = 120;
const S_MIN: i32 = 128;
/// Real-time mode's (LN-2248): the host's clock at the start, its
/// frequency (Windows), when the running job started, the time waited
/// for, a `timespec` or counter (two words), and a job's time.
const RT_START: i32 = 136;
const RT_FREQ: i32 = 144;
const RT_BEFORE: i32 = 152;
const RT_TARGET: i32 = 160;
const RT_TS: i32 = 168;
const RT_ELAPSED: i32 = 184;
const G_WORDS: u32 = 24;
/// Values crossing a link between two programs, waiting to be passed on
/// (LN-1360): the side (0 the tested program, then each partner), the
/// time it left, its connection, and the value.
const OB_CAP: i32 = 256;
/// The bytes of the largest value a link carries.
const OB_VALUE: i32 = 256;

/// Columns of the per-task words (`Oven::tw`).
const TW_NEXT: usize = 0;
const TW_LAST: usize = 1;
const TW_RAISED: usize = 2;
const TW_LATE: usize = 3;
const TW_RAN: usize = 4;
const TW_STOPPED: usize = 5;
const TW_FIRST: usize = 6;
/// Real-time mode's (LN-2248): the nanoseconds a job stopped because it
/// was measured past its budget took, until its fault is reported; 0
/// otherwise.
const TW_MEASURED: usize = 7;
const TW_COLS: usize = 8;

/// Columns of the per-connection words (`Oven::cw`).
const CW_HEAD: usize = 0;
const CW_COUNT: usize = 1;
const CW_DROPPED: usize = 2;
const CW_WATCHED: usize = 3;
const CW_COLS: usize = 4;

/// Where Oven keeps its state, and the labels of its routines, as the
/// code generator lowers the built-ins (set up before any function is
/// compiled, emitted after the scenario is).
pub(super) struct Oven {
    pub(super) tables: Tables,
    /// Each connection's value type, in memory as the code generator lays
    /// it out.
    conn_sc: Vec<Sc>,
    /// Each connection's value, at its offset.
    values: Symbol,
    value_off: Vec<i32>,
    /// Each channel's ring of `capacity` values.
    rings: Symbol,
    ring_off: Vec<i32>,
    /// Where `received(c)` puts the nullable item it takes.
    taken: Symbol,
    taken_off: Vec<i32>,
    g: Symbol,
    tw: Symbol,
    cw: Symbol,
    pend: Symbol,
    /// Bytes of a publication: its time, its connection, its value.
    pend_size: i32,
    ov: Symbol,
    trace: Symbol,
    faults: Symbol,
    sent: Symbol,
    digits: Symbol,
    task_table: Symbol,
    /// `task_fault`, laid out, and where the kernel builds one.
    fault_sc: Option<Sc>,
    fault_rec: Symbol,
    publish: Vec<Label>,
    send: Vec<Label>,
    received: Vec<Label>,
    run_until: Label,
    raise: Label,
    overrun: Label,
    put: Label,
    put_i64: Label,
    /// Which program of a test this is (LN-2164): 0 the tested one, then
    /// each program run beside it.
    side: usize,
    /// Which connections a link carries out of this program.
    routed: Vec<bool>,
    /// What left any program over a link, shared by all: its count, then
    /// its entries of `ob_size` bytes.
    outbox: Symbol,
    ob_size: i32,
    /// This program's routines that the tested one's `run_until` calls.
    due: Label,
    release: Label,
    next: Label,
    flush: Label,
    start: Label,
    /// A partner's module-level values (the tested program's are the
    /// process's own).
    init: Label,
    /// The programs run beside this one, once compiled.
    partners: Vec<Oven>,
    /// How many of this program's routines were compiled, once they are
    /// (a partner's: the tested program's are the code generator's).
    functions: usize,
    /// Real-time mode (LN-2248): the host's clock, which paces the
    /// instants and measures each job.
    clock: Option<clock::Clock>,
}

impl Oven {
    /// The routines compiled for the programs run beside this one.
    pub(super) fn partner_functions(&self) -> usize {
        self.partners.iter().map(|p| p.functions).sum()
    }
}

/// What a program run beside the tested one shares with it (LN-2164):
/// the outbox and its entries' size, the output routines, and the clock.
type Shared = (Symbol, i32, Label, Label, Option<clock::Clock>);

/// What the code generator knows of one program, swapped out while it
/// compiles another program of a test (LN-2164) into the same executable.
struct Program<'p> {
    ir: &'p Ir,
    files: Vec<(String, String)>,
    funcs: Vec<FnEntry<'p>>,
    globals: HashMap<u32, VarInfo>,
    f: FnState<'p>,
    record_decls: HashMap<String, &'p ir::RecordType>,
    record_types: HashMap<String, Sc>,
    choices: Vec<Vec<String>>,
    choice_ids: HashMap<String, u16>,
    members: HashMap<String, (u16, u32)>,
    text_types: HashMap<String, u32>,
    routines: HashMap<(bool, Sc, u16), Label>,
    pending_routines: Vec<(Label, bool, Sc, u16)>,
    orders: Vec<Rc<[SortKey]>>,
    init_traps: bool,
    sites: HashMap<u32, usize>,
    literals: HashMap<u32, i64>,
    cycle_state: HashMap<u32, Symbol>,
    widths: crate::floats::Widths,
    entry: Option<usize>,
    dbg: debuginfo::Record,
    routine_marks: Vec<(usize, usize, usize)>,
}

impl Oven {
    fn tw(&self, col: usize, k: usize) -> Mem {
        Mem::Symbol(self.tw, (8 * (col * self.tables.tasks.len() + k)) as i32)
    }

    fn cw(&self, col: usize, i: usize) -> Mem {
        Mem::Symbol(self.cw, (8 * (col * self.tables.conns.len() + i)) as i32)
    }

    fn g(&self, off: i32) -> Mem {
        Mem::Symbol(self.g, off)
    }

    fn value(&self, i: usize) -> Mem {
        Mem::Symbol(self.values, self.value_off[i])
    }

    fn col(&self, k: usize, col: usize) -> Mem {
        Mem::Symbol(self.task_table, (8 * (k * kernel::TASK_WORDS + col)) as i32)
    }
}

/// L1400: what Oven doesn't run yet.
fn refuse(span: Span, msg: impl Into<String>) -> CErr {
    CErr::Compile(
        Diagnostic::error("L1400", span, msg).with_help(
            "`lane run` runs it on the VM in logical time; Oven, the native kernel, runs a subset so far (LN-511, LN-2243)",
        ),
    )
}

/// A fault's member of `task_fault_kind`, by its position.
fn fault_index(kind: Fault) -> i32 {
    match kind {
        Fault::Overrun => 0,
        Fault::Dropped => 1,
        Fault::Early => 2,
    }
}

impl<'p> Cg<'p> {
    fn oven(&self) -> &Oven {
        self.kernel.as_ref().expect("a program with tasks")
    }

    /// Set Oven up for `system`, before any function is compiled: each
    /// connection's type and storage, and the labels the built-ins call.
    pub(super) fn oven_setup(&mut self, system: &crate::tasks::System, real_time: bool) -> CR<()> {
        self.oven_setup_side(system, &system.routes, 0, None)?;
        if real_time {
            let Some(tick) = clock::tick_of(&system.base) else {
                return Err(CErr::Compile(Diagnostic::error(
                    "L1401",
                    Span::default(),
                    format!(
                        "`--real-time` needs a clock that counts a unit of time it knows by name, and `{}` counts `{}` (LN-2248)",
                        system.program, system.base
                    ),
                ).with_help("count the clock in seconds, milliseconds, microseconds or nanoseconds: `unit release_microseconds is reading of microseconds;`, or build without `--real-time`, in logical time")));
            };
            let c = clock::Clock::new(&mut self.a, tick);
            self.kernel.as_mut().expect("set up").clock = Some(c);
        }
        Ok(())
    }

    /// `oven_setup` for program `side` of a test, whose links are
    /// `routes`; a partner shares the tested program's outbox and output
    /// routines (`shared`).
    fn oven_setup_side(
        &mut self,
        system: &crate::tasks::System,
        routes: &[crate::tasks::wiring::Route],
        side: usize,
        shared: Option<Shared>,
    ) -> CR<()> {
        let tables = Tables::of(system);
        let ir = self.ir;
        let mut conn_sc = Vec::new();
        for (i, c) in tables.conns.iter().enumerate() {
            // A device register's word (LN-561), its bytes least
            // significant first.
            if c.device.is_some() {
                conn_sc.push(Sc::Int);
                continue;
            }
            let item = if Some(i) == tables.health {
                Type::Record("task_fault".into())
            } else {
                let found = ir.funcs.iter().flat_map(|f| &f.locals).find_map(|s| {
                    match (&s.ty, s.name.norm == c.name) {
                        (Type::Connection(_, item), true) => Some((**item).clone()),
                        _ => None,
                    }
                });
                found.unwrap_or(Type::Whole)
            };
            let sc = match self.sc_of(&item, Span::default())? {
                Some(sc) if !self.is_wide(sc) => sc,
                _ => {
                    return Err(refuse(
                        Span::default(),
                        format!(
                            "`{}` holds a value Oven doesn't keep yet: only single values and records are kept",
                            c.name
                        ),
                    ))
                }
            };
            conn_sc.push(sc);
        }
        let round = |n: u32| n.div_ceil(8) * 8;
        let mut value_off = Vec::new();
        let mut ring_off = Vec::new();
        let mut taken_off = Vec::new();
        let (mut v, mut r, mut t) = (0u32, 0u32, 0u32);
        let mut largest = 8;
        for (i, sc) in conn_sc.iter().enumerate() {
            let size = round(sc.size());
            largest = largest.max(size);
            value_off.push(v as i32);
            v += size;
            ring_off.push(r as i32);
            if tables.conns[i].kind == ConnKind::Channel {
                r += size * tables.conns[i].capacity as u32;
            }
            taken_off.push(t as i32);
            let n = self.nullable(*sc);
            t += round(n.size());
        }
        let fault_sc = match tables.health {
            Some(h) => Some(conn_sc[h]),
            None => None,
        };
        let n = tables.tasks.len() as u32;
        let m = tables.conns.len() as u32;
        let task_table = self.img.rdata(&tables.task_words(), 8);
        let pend_size = 16 + largest as i32;
        let routed: Vec<bool> = (0..tables.conns.len())
            .map(|i| routes.iter().any(|r| r.from == (side, i)))
            .collect();
        let linked = |i: usize| {
            routes
                .iter()
                .any(|r| r.from == (side, i) || r.to == (side, i))
        };
        let (outbox, ob_size, put, put_i64, clock) = match shared {
            Some(s) => s,
            None => {
                // The tested program's end of every link it has carries
                // the link's type, so its largest sizes the outbox's
                // entries; a link between two partners has at least
                // `OB_VALUE` bytes.
                let most = (0..conn_sc.len())
                    .filter(|&i| linked(i))
                    .map(|i| round(conn_sc[i].size()) as i32)
                    .fold(OB_VALUE, i32::max);
                let size = 32 + most;
                (
                    self.img.bss((8 + OB_CAP * size) as u32, 8),
                    size,
                    self.a.new_label(),
                    self.a.new_label(),
                    None,
                )
            }
        };
        if let Some(i) = (0..conn_sc.len())
            .find(|&i| linked(i) && round(conn_sc[i].size()) as i32 > ob_size - 32)
        {
            return Err(refuse(
                Span::default(),
                format!(
                    "`{}` joins two partners with a value larger than any link of the tested program carries ({} bytes)",
                    tables.conns[i].name,
                    ob_size - 32
                ),
            ));
        }
        let oven = Oven {
            conn_sc,
            values: self.img.bss(v.max(8), 8),
            value_off,
            rings: self.img.bss(r.max(8), 8),
            ring_off,
            taken: self.img.bss(t.max(8), 8),
            taken_off,
            g: self.img.bss(8 * G_WORDS, 8),
            tw: self.img.bss(8 * TW_COLS as u32 * n.max(1), 8),
            cw: self.img.bss(8 * CW_COLS as u32 * m.max(1), 8),
            pend: self.img.bss((PEND_CAP * pend_size) as u32, 8),
            pend_size,
            ov: self.img.bss((OV_CAP * 16) as u32, 8),
            trace: self.img.bss(8 + BUF as u32, 8),
            faults: self.img.bss(8 + BUF as u32, 8),
            sent: self.img.bss(8 + BUF as u32, 8),
            digits: self.img.bss(32, 8),
            task_table,
            fault_rec: self.img.bss(round(fault_sc.map_or(8, |s| s.size())), 8),
            fault_sc,
            publish: (0..m).map(|_| self.a.new_label()).collect(),
            send: (0..m).map(|_| self.a.new_label()).collect(),
            received: (0..m).map(|_| self.a.new_label()).collect(),
            run_until: self.a.new_label(),
            raise: self.a.new_label(),
            overrun: self.a.new_label(),
            put,
            put_i64,
            side,
            routed,
            outbox,
            ob_size,
            due: self.a.new_label(),
            release: self.a.new_label(),
            next: self.a.new_label(),
            flush: self.a.new_label(),
            start: self.a.new_label(),
            init: self.a.new_label(),
            partners: Vec::new(),
            functions: 0,
            clock,
            tables,
        };
        self.kernel = Some(oven);
        Ok(())
    }

    // ----- the built-ins ---------------------------------------------------

    /// The connection `x` names: a parameter named as the bakery names it.
    fn oven_conn(&self, x: X) -> CR<usize> {
        let span = self.sp(x);
        let name = match self.op(x) {
            Op::Load(slot) => &self.slot_info(*slot).name.norm,
            _ => return Err(refuse(span, "a connection is named by its parameter here")),
        };
        self.oven()
            .tables
            .conns
            .iter()
            .position(|c| &c.name == name)
            .ok_or_else(|| refuse(span, format!("`{name}` is no connection of the system")))
    }

    fn is_task_builtin(&self, name: &str) -> bool {
        self.kernel.is_some() && crate::builtins::TASK_BUILTINS.contains(&name)
    }

    /// The shape of a concurrency built-in's value, if `name` is one.
    pub(super) fn oven_shape(&mut self, name: &str, e: X) -> CR<Option<Shape>> {
        if !self.is_task_builtin(name) {
            return Ok(None);
        }
        Ok(Some(match name {
            "latest" => {
                let i = self.oven_conn(self.arg(e, 0))?;
                match self.oven().conn_sc[i] {
                    sc if sc.is_agg() => Shape::Obj(sc),
                    _ => Shape::Scalar,
                }
            }
            "received" => {
                let i = self.oven_conn(self.arg(e, 0))?;
                let sc = self.oven().conn_sc[i];
                Shape::Obj(self.nullable(sc))
            }
            "read_device" => Shape::Array,
            _ => Shape::Scalar,
        }))
    }

    /// A concurrency built-in that gives a record or a nullable value.
    /// Written to `dest` when one is given, as a call's result is.
    pub(super) fn oven_obj(&mut self, name: &str, e: X, dest: Option<ABase>) -> CR<Option<Called>> {
        if !self.is_task_builtin(name) {
            return Ok(None);
        }
        let span = self.sp(e);
        let i = self.oven_conn(self.arg(e, 0))?;
        let sc = self.oven().conn_sc[i];
        match name {
            "latest" if sc.is_agg() => {
                let o = self.oven();
                let at = ABase::At(Loc::Sym(o.values, o.value_off[i]));
                if let Some(d) = dest {
                    self.copy_bytes(at, d, sc.size() as u64);
                    return Ok(Some(Called::Obj(ObjRef { base: d, sc })));
                }
                Ok(Some(Called::Obj(ObjRef { base: at, sc })))
            }
            "received" => {
                let n = self.nullable(sc);
                let label = self.oven().received[i];
                self.a.call(label);
                // Copied out at once: the next `received` reuses the place.
                let (taken, off) = (self.oven().taken, self.oven().taken_off[i]);
                let t = match dest {
                    Some(d) => d,
                    None => ABase::At(self.temp_obj(n, span)?),
                };
                self.copy_bytes(ABase::At(Loc::Sym(taken, off)), t, n.size() as u64);
                Ok(Some(Called::Obj(ObjRef { base: t, sc: n })))
            }
            _ => Err(refuse(span, format!("`{name}` gives no record"))),
        }
    }

    /// A concurrency built-in's single value, in rax.
    pub(super) fn oven_expr(&mut self, name: &str, e: X) -> CR<Option<Val>> {
        if !self.is_task_builtin(name) {
            return Ok(None);
        }
        let span = self.sp(e);
        match name {
            "clock_time" if self.oven().clock.is_some() => {
                // Real-time mode (LN-2248): the host's clock, in the
                // program's unit.
                let c = self.oven().clock.expect("real time");
                self.a.call(c.now);
                self.a.cqo();
                self.imm(Rcx, c.tick);
                self.a.idiv(W64, Rcx);
                Ok(Some(Val::of(Sc::Int)))
            }
            "release_time" | "clock_time" => {
                let now = self.oven().g(NOW);
                self.a.load(W64, Rax, now);
                Ok(Some(Val::of(Sc::Int)))
            }
            "latest" => {
                let i = self.oven_conn(self.arg(e, 0))?;
                let sc = self.oven().conn_sc[i];
                if sc.is_agg() {
                    let o = self.oven_obj(name, e, None)?.expect("a record");
                    let Called::Obj(o) = o else { unreachable!() };
                    self.addr_of(Rax, o.base);
                    return self.load_value(o.sc, span).map(Some);
                }
                let at = self.oven().value(i);
                self.load_elem(Rax, sc, at);
                Ok(Some(Val::of(sc)))
            }
            "received" => {
                let Some(Called::Obj(o)) = self.oven_obj(name, e, None)? else {
                    unreachable!()
                };
                self.addr_of(Rax, o.base);
                self.load_value(o.sc, span).map(Some)
            }
            _ => Err(refuse(
                span,
                format!("`{name}` gives no value Oven computes yet"),
            )),
        }
    }

    /// `c.dropped()` (LN-504).
    pub(super) fn oven_dropped(&mut self, receiver: places::Recv, span: Span) -> CR<Val> {
        let name = match receiver {
            places::Recv::Slot(slot) => self.slot_info(slot).name.norm.clone(),
            places::Recv::Val(x) => match self.op(x) {
                Op::Load(slot) => self.slot_info(*slot).name.norm.clone(),
                _ => return Err(refuse(span, "a channel is named by its parameter here")),
            },
        };
        let Some(o) = self.kernel.as_ref() else {
            return Err(unsupported(span, "`dropped` belongs to a job of a program with tasks, and native code runs one only from its test program (LN-511)"));
        };
        let i = o
            .tables
            .conns
            .iter()
            .position(|c| c.name == name)
            .ok_or_else(|| refuse(span, format!("`{name}` is no channel of the system")))?;
        let at = o.cw(CW_DROPPED, i);
        self.a.load(W64, Rax, at);
        Ok(Val::of(Sc::Int))
    }

    /// A scenario's built-in run in a job stops, as on the VM (L1050).
    fn oven_scenario_only(&mut self, name: &str, span: Span) {
        let d = Diagnostic::error(
            "L1050",
            span,
            format!("`{name}` runs only in a test program's scenario, not in a job"),
        );
        let stub = self.stub(&d, self.rt.fail, vec![]);
        let in_job = self.oven().g(IN_JOB);
        self.a.load(W64, Rax, in_job);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::Ne, stub);
    }

    /// A concurrency built-in as a statement; false if `name` is none.
    pub(super) fn oven_statement(&mut self, name: &str, args: &[X], span: Span) -> CR<bool> {
        if !self.is_task_builtin(name) {
            return Ok(false);
        }
        match name {
            "publish" | "send" => {
                let i = self.oven_conn(args[0])?;
                let sc = self.oven().conn_sc[i];
                let t = ABase::At(self.temp_obj(sc, span)?);
                self.store_value(t, sc, args[1], true, self.sp(args[1]))?;
                self.addr_of(Rdx, t);
                let label = if name == "publish" {
                    self.oven().publish[i]
                } else {
                    self.oven().send[i]
                };
                self.a.call(label);
            }
            "write_device" => self.oven_write_device(args, span)?,
            "watch" => {
                self.oven_scenario_only(name, span);
                let i = self.oven_conn(args[0])?;
                let device = self.oven().tables.conns[i].device.is_some();
                if !device && !self.oven_shown(self.oven().conn_sc[i]) {
                    return Err(refuse(
                        span,
                        format!(
                            "`{}` holds values Oven doesn't write yet: whole numbers, floats, flags, members of a choice, bit patterns a whole number of hexadecimal digits wide, and records of these are written",
                            self.oven().tables.conns[i].name
                        ),
                    ));
                }
                let at = self.oven().cw(CW_WATCHED, i);
                self.a.store_imm(W64, at, 1);
            }
            "run_until" => {
                self.oven_scenario_only(name, span);
                let v = self.expr(args[0])?;
                if v.sc != Sc::Int {
                    return Err(refuse(span, "a time is a whole number"));
                }
                let until = self.temp();
                self.a.store(W64, until.mem(0), Rax);
                let unit = self.oven().tables.base.clone();
                let d = Diagnostic::error(
                    "L0291",
                    span,
                    format!(
                        "`run_until` to {} {unit}, and the run is already at {}",
                        ph('d', 0),
                        ph('d', 1)
                    ),
                );
                let g = self.oven().g;
                let stub = self.stub(
                    &d,
                    self.rt.fail,
                    vec![Pre::Load(Rdx, until), Pre::Load(R8, Loc::Sym(g, T))],
                );
                self.a.load(W64, Rax, until.mem(0));
                self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Symbol(g, T));
                self.a.jcc(Cond::L, stub);
                self.a.mov_rr(W64, Rcx, Rax);
                let label = self.oven().run_until;
                self.a.call(label);
            }
            "raise" | "overrun" => {
                self.oven_scenario_only(name, span);
                let v = self.expr(args[0])?;
                if !matches!(v.sc, Sc::Choice(_)) {
                    return Err(refuse(
                        span,
                        "a part of the system is a member of `task_part`",
                    ));
                }
                self.a.mov_rr(W64, Rcx, Rax);
                let label = if name == "raise" {
                    self.oven().raise
                } else {
                    self.oven().overrun
                };
                self.a.call(label);
            }
            _ => {
                return Err(refuse(
                    span,
                    format!("`{name}` isn't run by Oven yet (LN-2243)"),
                ))
            }
        }
        Ok(true)
    }

    /// `read_device(d)`'s type (LN-561): its register's bytes.
    pub(super) fn oven_read_ty(&mut self, e: X) -> CR<Option<Ty>> {
        if self.kernel.is_none() {
            return Ok(None);
        }
        let i = self.oven_conn(self.arg(e, 0))?;
        let Some((bytes, _)) = self.oven().tables.conns[i].device else {
            return Err(refuse(self.sp(e), "`read_device` reads a device register"));
        };
        Ok(Some(Ty::A(Sc::Bits(8), vec![Dim::Fixed(bytes as u64)])))
    }

    /// `read_device(d)` (LN-561): one read of the register's whole word,
    /// its bytes least significant first, kept where the array is.
    pub(super) fn oven_read_device(&mut self, e: X) -> CR<Option<ArrRef>> {
        let Some(Ty::A(elem, _)) = self.oven_read_ty(e)? else {
            return Ok(None);
        };
        let i = self.oven_conn(self.arg(e, 0))?;
        let bytes = self.oven().tables.conns[i].device.map_or(8, |d| d.0);
        let o = self.oven();
        let (word, read) = (o.value(i), Loc::Sym(o.taken, o.taken_off[i]));
        self.a.load(W64, Rax, word);
        self.a.store(W64, read.mem(0), Rax);
        Ok(Some(ArrRef {
            base: ABase::At(read),
            elem,
            dims: vec![DimV::K(bytes as u64)],
            steps: None,
            text: None,
        }))
    }

    /// `write_device(d, bytes)` (LN-561): the register's whole word set
    /// from the bytes, least significant first; watched, its new value in
    /// hexadecimal, "(the device)" after it when the scenario wrote it.
    fn oven_write_device(&mut self, args: &[X], span: Span) -> CR<()> {
        let i = self.oven_conn(args[0])?;
        let Some((bytes, _)) = self.oven().tables.conns[i].device else {
            return Err(refuse(span, "`write_device` writes a device register"));
        };
        let r = self.arr(args[1])?;
        if r.elem.size() != 1 || r.dims.len() != 1 {
            return Err(refuse(span, "a register is written its bytes"));
        }
        let word = self.oven().value(i);
        match r.dims[0] {
            DimV::K(n) if n == bytes as u64 => {}
            DimV::K(n) => {
                return Err(refuse(
                    span,
                    format!("a register of {bytes} byte(s) is written {n} byte(s)"),
                ))
            }
            d => {
                let ok = self.a.new_label();
                self.dim(Rax, d);
                self.a.cmp_ri(W64, Rax, bytes as i32);
                self.a.jcc(Cond::E, ok);
                self.k_fail(
                    "L1010",
                    &format!("a register of {bytes} byte(s) is written another number of bytes"),
                );
                self.a.bind(ok);
            }
        }
        self.a.store_imm(W64, word, 0);
        self.addr_of(Rsi, r.base);
        self.a.lea(Rdi, word);
        self.k_copy(bytes);
        let skip = self.a.new_label();
        let watched = self.oven().cw(CW_WATCHED, i);
        self.a.load(W64, Rax, watched);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, skip);
        let (g, trace) = (self.oven().g, self.oven().trace);
        let name = self.oven().tables.conns[i].name.clone();
        self.k_stamp(trace, Mem::Symbol(g, NOW));
        self.k_text(trace, &format!("{name} := "));
        // As `devices::target::hex` writes it: 0x, then the digits, an
        // underscore before each group of four from the right.
        self.k_hex(trace, word, 2 * bytes as usize, true);
        let (job, end) = (self.a.new_label(), self.a.new_label());
        self.a.load(W64, Rax, Mem::Symbol(g, IN_JOB));
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::Ne, job);
        self.k_text(trace, " (the device)\n");
        self.a.jmp(end);
        self.a.bind(job);
        self.k_text(trace, "\n");
        self.a.bind(end);
        self.a.bind(skip);
        Ok(())
    }

    /// Write the low `n` hexadecimal digits of the word at `word` to
    /// `buf` after `0x`: in capitals with an underscore before each group
    /// of four from the right when `device`, as `devices::target::hex`
    /// writes a register; otherwise in small letters with no underscores,
    /// as the VM shows a bit pattern. Keeps r11.
    fn k_hex(&mut self, buf: Symbol, word: Mem, n: usize, device: bool) {
        let digits = self.oven().digits;
        let table = if device {
            self.string(b"0123456789ABCDEF")
        } else {
            self.string(b"0123456789abcdef")
        };
        let mut text = b"0x".to_vec();
        let mut places = Vec::new();
        for k in 0..n {
            if device && k > 0 && (n - k) % 4 == 0 {
                text.push(b'_');
            }
            places.push(text.len());
            text.push(b'0');
        }
        for (pos, ch) in text.iter().enumerate() {
            if !places.contains(&pos) {
                self.a.mov_ri(W32, Rax, *ch as i32);
                self.a.store8(Mem::Symbol(digits, pos as i32), Rax);
            }
        }
        self.a.lea(R10, Mem::Symbol(table, 0));
        for (k, &pos) in places.iter().enumerate() {
            self.a.load(W64, Rdx, word);
            let shift = 4 * (n - 1 - k);
            if shift > 0 {
                self.a.shift_ri(Shift::Shr, W64, Rdx, shift as u8);
            }
            self.a.alu_ri(Alu::And, W64, Rdx, 0xF);
            self.a.load_u8(Rax, Mem::Index(R10, Rdx, 1, 0));
            self.a.store8(Mem::Symbol(digits, pos as i32), Rax);
        }
        self.a.lea(Rcx, Mem::Symbol(buf, 0));
        self.a.lea(Rdx, Mem::Symbol(digits, 0));
        self.imm(R8, text.len() as i64);
        let put = self.oven().put;
        self.a.call(put);
    }

    /// Whether Oven writes values of `sc` (a watched connection's).
    fn oven_shown(&self, sc: Sc) -> bool {
        match sc {
            Sc::Int | Sc::Bool | Sc::Choice(_) => true,
            Sc::Bits(w) => w > 0 && w % 4 == 0,
            Sc::Float | Sc::Float32 => true,
            Sc::Agg(..) => match self.agg_kind(sc) {
                Some(AggKind::Record { fields, .. }) => fields.iter().all(|f| {
                    f.dims.is_empty()
                        && f.named.is_none()
                        && f.coll.is_none()
                        && self.oven_shown(f.elem)
                }),
                _ => false,
            },
            Sc::Char => false,
        }
    }

    // ----- emitting the kernel --------------------------------------------

    fn k_frame(&mut self) {
        self.a.push(Rbp);
        self.a.mov_rr(W64, Rbp, Rsp);
        self.a.sub_rsp_imm32(32);
    }

    fn k_leave(&mut self) {
        self.a.mov_rr(W64, Rsp, Rbp);
        self.a.pop(Rbp);
        self.a.ret();
    }

    /// Stop with a kernel error (no source line: the kernel's own).
    fn k_fail(&mut self, code: &'static str, msg: &str) {
        let d = Diagnostic::error(code, Span::default(), msg.to_string());
        let rec = self.record(&d);
        self.a.lea(Rcx, Mem::Symbol(rec, 0));
        self.a.call(self.rt.fail);
    }

    /// Append `text` to buffer `buf`.
    fn k_text(&mut self, buf: Symbol, text: &str) {
        let s = self.string(text.as_bytes());
        self.a.lea(Rcx, Mem::Symbol(buf, 0));
        self.a.lea(Rdx, Mem::Symbol(s, 0));
        self.imm(R8, text.len() as i64);
        let put = self.oven().put;
        self.a.call(put);
    }

    /// Append the whole number at `m` to buffer `buf`.
    fn k_number(&mut self, buf: Symbol, m: Mem) {
        self.a.load(W64, Rdx, m);
        self.a.lea(Rcx, Mem::Symbol(buf, 0));
        let put = self.oven().put_i64;
        self.a.call(put);
    }

    /// Append `{time} {unit}: ` to buffer `buf`, the time at `m`.
    fn k_stamp(&mut self, buf: Symbol, m: Mem) {
        self.k_number(buf, m);
        let unit = format!(" {}: ", self.oven().tables.base);
        self.k_text(buf, &unit);
    }

    /// Append the value of connection `i` whose address is at `ptr` to
    /// buffer `buf`, as `Value::display` writes it.
    fn k_show(&mut self, buf: Symbol, i: usize, ptr: Mem) {
        let sc = self.oven().conn_sc[i];
        self.k_show_at(buf, sc, ptr, 0);
    }

    /// Append the value of type `sc` at `off` bytes past the address at
    /// `ptr` to `buf`, as `Value::display` writes it: a record as
    /// `name { field := value, ... }`, a float its exact decimal, a bit
    /// pattern `0x` and its digits.
    fn k_show_at(&mut self, buf: Symbol, sc: Sc, ptr: Mem, off: i32) {
        match sc {
            Sc::Int => {
                self.a.load(W64, Rax, ptr);
                self.a.load(W64, Rdx, Mem::Base(Rax, off));
                self.a.lea(Rcx, Mem::Symbol(buf, 0));
                let put = self.oven().put_i64;
                self.a.call(put);
            }
            Sc::Bool => {
                let (no, done) = (self.a.new_label(), self.a.new_label());
                self.a.load(W64, Rax, ptr);
                self.a.load_u8(Rax, Mem::Base(Rax, off));
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::E, no);
                self.k_text(buf, "true");
                self.a.jmp(done);
                self.a.bind(no);
                self.k_text(buf, "false");
                self.a.bind(done);
            }
            Sc::Choice(id) => {
                let names = self.choices[id as usize].clone();
                let done = self.a.new_label();
                for (k, name) in names.iter().enumerate() {
                    let next = self.a.new_label();
                    self.a.load(W64, Rax, ptr);
                    self.a.load(W32, Rax, Mem::Base(Rax, off));
                    self.a.cmp_ri(W64, Rax, k as i32);
                    self.a.jcc(Cond::Ne, next);
                    self.k_text(buf, name);
                    self.a.jmp(done);
                    self.a.bind(next);
                }
                self.a.bind(done);
            }
            // Its exact decimal (`floats::show`), as `write_output` writes
            // it; a binary32 float as the binary64 equal to it (LN-620).
            Sc::Float | Sc::Float32 => {
                let text = self.rt.float_text;
                self.a.load(W64, Rax, ptr);
                self.load_elem(Rcx, sc, Mem::Base(Rax, off));
                self.a.lea(Rdx, Mem::Symbol(text, 0));
                self.a.call(self.rt.fmt_f64);
                self.a.lea(Rdx, Mem::Symbol(text, 0));
                self.a.mov_rr(W64, R8, Rax);
                self.a.alu_rr(Alu::Sub, W64, R8, Rdx);
                self.a.lea(Rcx, Mem::Symbol(buf, 0));
                let put = self.oven().put;
                self.a.call(put);
            }
            Sc::Bits(w) => {
                self.a.load(W64, R11, ptr);
                self.k_hex(buf, Mem::Base(R11, off), w as usize / 4, false);
            }
            Sc::Agg(..) => {
                let Some(AggKind::Record { text, fields }) = self.agg_kind(sc).cloned() else {
                    return;
                };
                self.k_text(buf, &format!("{text} {{ "));
                for (k, f) in fields.iter().enumerate() {
                    let sep = if k > 0 { ", " } else { "" };
                    self.k_text(buf, &format!("{sep}{} := ", f.norm));
                    self.k_show_at(buf, f.elem, ptr, off + f.offset as i32);
                }
                self.k_text(buf, " }");
            }
            // Never watched (`oven_shown`).
            Sc::Char => {}
        }
    }

    /// Copy `bytes` bytes from the address in rsi to the address in rdi.
    fn k_copy(&mut self, bytes: u32) {
        self.imm(Rcx, bytes as i64);
        self.a.rep_movsb();
    }

    /// Report a fault of `kind` from `part`, at the time at `at` (LN-508):
    /// its line in the faults buffer, and, if the program has a health
    /// step, a `task_fault` sent on its channel.
    fn k_report(&mut self, at: Mem, kind: Fault, part: usize) -> CR<()> {
        let (g, faults) = (self.oven().g, self.oven().faults);
        self.a.load(W64, Rax, at);
        self.a.store(W64, Mem::Symbol(g, S_AT), Rax);
        self.k_stamp(faults, Mem::Symbol(g, S_AT));
        let text = self.oven().tables.fault_text(kind, part);
        self.k_text(faults, &text);
        self.k_health(kind, part)
    }

    /// The fault of task `k`'s job stopped because it was measured on the
    /// host past its budget (real-time mode, LN-2248, LN-2352), at the
    /// time at `at` (its release plus its budget): the VM's line with how
    /// long it ran, and the health step told of an overrun, as for a job
    /// the scenario stopped.
    fn k_measured(&mut self, at: Mem, k: usize) -> CR<()> {
        let (g, faults) = (self.oven().g, self.oven().faults);
        let row = self.oven().tables.tasks[k].clone();
        let measured = self.oven().tw(TW_MEASURED, k);
        self.a.load(W64, Rax, at);
        self.a.store(W64, Mem::Symbol(g, S_AT), Rax);
        self.k_stamp(faults, Mem::Symbol(g, S_AT));
        self.k_text(
            faults,
            &format!(
                "fault: `{}` overran its budget and was stopped, after ",
                row.name
            ),
        );
        self.k_number(faults, measured);
        let t = &self.oven().tables;
        let text = format!(
            " ns on the host against {} {} ({}, {})\n",
            row.budget,
            t.base,
            Fault::Overrun.member(),
            t.parts.get(row.part).map_or("", String::as_str)
        );
        self.k_text(faults, &text);
        self.a.store_imm(W64, measured, 0);
        self.k_health(Fault::Overrun, row.part)
    }

    /// Tell the health step, if there is one, of a fault of `kind` from
    /// `part` at the time in the scratch word `S_AT` (LN-508).
    fn k_health(&mut self, kind: Fault, part: usize) -> CR<()> {
        let g = self.oven().g;
        let (Some(h), Some(sc)) = (self.oven().tables.health, self.oven().fault_sc) else {
            return Ok(());
        };
        // The health step's own overrun is written, never told to it
        // (LN-2355), as on the VM.
        let t = &self.oven().tables;
        if kind == Fault::Overrun && t.tasks.iter().any(|r| r.part == part && r.on == Some(h)) {
            return Ok(());
        }
        let rec = self.oven().fault_rec;
        let fields = self.fields(sc);
        self.zero(ABase::At(Loc::Sym(rec, 0)), sc.size() as u64);
        for f in fields {
            let value_from_at = !matches!(
                f.norm.as_str(),
                "kind__task_fault_kind" | "source__task_part"
            );
            if value_from_at {
                self.a.load(W64, Rax, Mem::Symbol(g, S_AT));
            } else if f.norm == "kind__task_fault_kind" {
                self.imm(Rax, fault_index(kind) as i64);
            } else {
                self.imm(Rax, part as i64);
            }
            self.store_elem(f.elem, Mem::Symbol(rec, f.offset as i32), Rax);
        }
        self.a.lea(Rdx, Mem::Symbol(rec, 0));
        let send = self.oven().send[h];
        self.a.call(send);
        Ok(())
    }

    /// Emit Oven: every task's step compiled, and the kernel's routines,
    /// for the tested program and each program run beside it (LN-2164).
    /// Returns the routine the process starts in (start the system, run
    /// the scenario, write what is left) and the stack the kernel and the
    /// steps add to the scenario's.
    pub(super) fn oven_emit(
        &mut self,
        scenario: Label,
        system: &'p crate::tasks::System,
    ) -> CR<(Label, u64)> {
        let mut step_stack = self.oven_core()?;
        for (j, p) in system.partners.iter().enumerate() {
            step_stack = step_stack.max(self.oven_partner(system, j, p)?);
        }
        self.section = self.tracer.section("kernel (Oven, LN-511)".into());
        self.tag(What::Inserted(Ins::Runtime), Span::default());
        let o_put = self.oven().put;
        let o_put_i64 = self.oven().put_i64;
        let g = self.oven().g;
        let n = self.oven().tables.tasks.len();
        // put(rcx = buffer, rdx = pointer, r8 = length)
        {
            let full = self.a.new_label();
            self.a.bind(o_put);
            self.a.name_label(o_put, "oven_put");
            self.k_frame();
            self.a.load(W64, Rax, Mem::Base(Rcx, 0));
            self.a.lea(R9, Mem::Index(Rax, R8, 1, 0));
            self.a.cmp_ri(W64, R9, BUF);
            self.a.jcc(Cond::A, full);
            self.a.store(W64, Mem::Base(Rcx, 0), R9);
            self.a.lea(Rdi, Mem::Index(Rcx, Rax, 1, 8));
            self.a.mov_rr(W64, Rsi, Rdx);
            self.a.mov_rr(W64, Rcx, R8);
            self.a.rep_movsb();
            self.k_leave();
            self.a.bind(full);
            self.k_fail("L1081", "Oven's buffer for one instant's output is full (64 KiB): too much was watched or reported at one instant");
        }
        // put_i64(rcx = buffer, rdx = value)
        {
            let digits = self.oven().digits;
            self.a.bind(o_put_i64);
            self.a.name_label(o_put_i64, "oven_put_i64");
            self.k_frame();
            self.a.store(W64, Mem::Symbol(g, S_BUF), Rcx);
            self.a.mov_rr(W64, Rcx, Rdx);
            self.a.lea(Rdx, Mem::Symbol(digits, 32));
            self.a.call(self.rt.fmt_i64);
            self.a.lea(R8, Mem::Symbol(digits, 32));
            self.a.alu_rr(Alu::Sub, W64, R8, Rax);
            self.a.mov_rr(W64, Rdx, Rax);
            self.a.load(W64, Rcx, Mem::Symbol(g, S_BUF));
            self.a.call(o_put);
            self.k_leave();
        }
        if let Some(c) = self.oven().clock {
            self.k_clock(c);
        }
        let pass_on = self.a.new_label();
        self.k_pass_on(pass_on, system)?;
        self.k_run_until(pass_on, !system.routes.is_empty());
        // raise(rcx = part) and overrun(rcx = part)
        for raise in [true, false] {
            let label = if raise {
                self.oven().raise
            } else {
                self.oven().overrun
            };
            self.a.bind(label);
            self.a
                .name_label(label, if raise { "oven_raise" } else { "oven_overrun" });
            self.k_frame();
            let done = self.a.new_label();
            for k in 0..n {
                let part = self.oven().tables.tasks[k].part;
                let skip = self.a.new_label();
                self.a.cmp_ri(W64, Rcx, part as i32);
                self.a.jcc(Cond::Ne, skip);
                if raise {
                    let raised = self.oven().tw(TW_RAISED, k);
                    let set = self.a.new_label();
                    self.a.load(W64, Rax, raised);
                    self.a.test_rr(W64, Rax, Rax);
                    self.a.jcc(Cond::E, set);
                    self.k_report(Mem::Symbol(g, NOW), Fault::Early, part)?;
                    self.a.bind(set);
                    let raised = self.oven().tw(TW_RAISED, k);
                    self.a.store_imm(W64, raised, 1);
                } else {
                    let (ov, full) = (self.oven().ov, self.a.new_label());
                    self.a.load(W64, Rax, Mem::Symbol(g, OV_N));
                    self.a.cmp_ri(W64, Rax, OV_CAP);
                    self.a.jcc(Cond::Ge, full);
                    self.a.mov_rr(W64, Rdx, Rax);
                    self.a.shift_ri(Shift::Shl, W64, Rdx, 4);
                    self.a.lea(R10, Mem::Symbol(ov, 0));
                    self.imm(R11, k as i64);
                    self.a.store(W64, Mem::Index(R10, Rdx, 1, 0), R11);
                    self.a.load(W64, R11, Mem::Symbol(g, NOW));
                    self.a.store(W64, Mem::Index(R10, Rdx, 1, 8), R11);
                    self.a.alu_ri(Alu::Add, W64, Rax, 1);
                    self.a.store(W64, Mem::Symbol(g, OV_N), Rax);
                    self.a.jmp(done);
                    self.a.bind(full);
                    self.k_fail(
                        "L1082",
                        "the scenario asked for more overruns ahead than Oven keeps (256)",
                    );
                }
                self.a.jmp(done);
                self.a.bind(skip);
            }
            self.a.bind(done);
            self.k_leave();
        }
        // main: start every program, run the scenario, then write what
        // is left.
        let main = self.a.new_label();
        {
            self.a.bind(main);
            self.a.name_label(main, "oven_main");
            self.k_frame();
            let start = self.oven().start;
            self.a.call(start);
            let others: Vec<(Label, Label)> = self
                .oven()
                .partners
                .iter()
                .map(|p| (p.init, p.start))
                .collect();
            for (init, start) in others {
                self.a.call(init);
                self.a.call(start);
            }
            if let Some(c) = self.oven().clock {
                self.a.call(c.start);
            }
            self.a.call(scenario);
            self.a.store(W64, Mem::Symbol(g, RESULT), Rax);
            let flush = self.oven().flush;
            self.a.call(flush);
            self.a.load(W64, Rax, Mem::Symbol(g, RESULT));
            self.k_leave();
        }
        Ok((main, step_stack + 0x400))
    }

    /// One program's part of Oven: its steps compiled, its connections'
    /// routines, its jobs, and its `due`, `release`, `next`, `flush` and
    /// `start`. Returns the stack its steps take.
    fn oven_core(&mut self) -> CR<u64> {
        let n = self.oven().tables.tasks.len();
        // Each task's step, compiled, and what its call takes.
        let mut steps = Vec::new();
        let mut step_stack = 0u64;
        for k in 0..n {
            let row = self.oven().tables.tasks[k].clone();
            let span = Span::default();
            let Some(&idx) = self.ir.func_index.get(&row.step) else {
                return Err(refuse(span, format!("no step `{}`", row.step)));
            };
            let idx = idx as usize;
            self.ensure_fn(idx)?;
            step_stack = step_stack.max(self.funcs[idx].stack);
            let params = self.funcs[idx].params.clone();
            let want =
                usize::from(row.initial.is_some()) + usize::from(row.on.is_some()) + row.args.len();
            if params.len() != want {
                return Err(refuse(
                    self.funcs[idx].info.span,
                    format!(
                        "step `{}` takes {} parameter(s), and its task gives it {want}",
                        row.step,
                        params.len()
                    ),
                ));
            }
            let single = |t: &Ty| match t {
                Ty::S(s) => Some(*s),
                _ => None,
            };
            let state = match row.initial.is_some() {
                true => Some(single(&params[0]).ok_or_else(|| {
                    refuse(
                        self.funcs[idx].info.span,
                        format!(
                            "the state of step `{}` is not a single value or a record",
                            row.step
                        ),
                    )
                })?),
                false => None,
            };
            let result = match &self.funcs[idx].result {
                None => None,
                Some(t) => Some(single(t).ok_or_else(|| {
                    refuse(
                        self.funcs[idx].info.span,
                        format!(
                            "the state step `{}` gives is not a single value or a record",
                            row.step
                        ),
                    )
                })?),
            };
            if state.is_some() != result.is_some() || (state.is_some() && state != result) {
                return Err(refuse(
                    self.funcs[idx].info.span,
                    format!("step `{}` must give a state of the type it takes", row.step),
                ));
            }
            let item = match row.on {
                Some(c) => {
                    let p = &params[usize::from(state.is_some())];
                    match single(p) {
                        Some(s) if s == self.oven().conn_sc[c] => Some(s),
                        _ => {
                            return Err(refuse(
                                self.funcs[idx].info.span,
                                format!(
                                    "step `{}` takes its item as a value Oven doesn't pass yet",
                                    row.step
                                ),
                            ))
                        }
                    }
                }
                None => None,
            };
            let round = |sz: u32| sz.div_ceil(8) * 8;
            let slot =
                |cg: &mut Self, s: Option<Sc>| cg.img.bss(round(s.map_or(8, |s| s.size())), 8);
            let st = slot(self, state);
            let res = slot(self, state);
            let it = slot(self, item);
            steps.push((idx, state, item, st, res, it));
        }
        let side = self.oven().side;
        let title = match side {
            0 => "kernel (Oven, LN-511)".to_string(),
            _ => format!(
                "kernel (Oven, LN-511): `{}`, run beside",
                self.oven().tables.program
            ),
        };
        self.section = self.tracer.section(title);
        self.tag(What::Inserted(Ins::Runtime), Span::default());
        let g = self.oven().g;
        let flush = self.oven().flush;
        // flush: what became visible, the faults, then what was sent.
        {
            self.a.bind(flush);
            self.a.name_label(flush, "oven_flush");
            self.k_frame();
            for buf in [self.oven().trace, self.oven().faults, self.oven().sent] {
                let skip = self.a.new_label();
                self.a.load(W64, Rdx, Mem::Symbol(buf, 0));
                self.a.test_rr(W64, Rdx, Rdx);
                self.a.jcc(Cond::E, skip);
                self.a.lea(Rcx, Mem::Symbol(buf, 8));
                self.a.call(self.rt.out);
                self.a.store_imm(W64, Mem::Symbol(buf, 0), 0);
                self.a.bind(skip);
            }
            self.k_leave();
        }
        let m = self.oven().tables.conns.len();
        // Each connection's publish, send, and received.
        for i in 0..m {
            self.k_conn_routines(i)?;
        }
        // Each task's job: its step called, its state kept or dropped.
        let mut jobs = Vec::new();
        for (k, &(idx, state, item, st, res, it)) in steps.iter().enumerate() {
            let thunk = self.a.new_label();
            self.a.bind(thunk);
            self.a.name_label(
                thunk,
                &format!("oven_step_{}", self.oven().tables.tasks[k].name),
            );
            let row = self.oven().tables.tasks[k].clone();
            let mut words: Vec<(Option<Sc>, Option<Symbol>, i64)> = Vec::new();
            if let Some(s) = state {
                words.push((Some(s), Some(st), 0));
            }
            if let Some(s) = item {
                words.push((Some(s), Some(it), 0));
            }
            for &c in &row.args {
                words.push((None, None, c as i64));
            }
            let agg_result = state.is_some_and(|s| s.is_agg());
            let count = words.len() + usize::from(agg_result);
            let frame = ((8 * count as u32).max(32)).div_ceil(16) * 16;
            self.a.push(Rbp);
            self.a.mov_rr(W64, Rbp, Rsp);
            self.a.sub_rsp_imm32(frame);
            for (w, (sc, sym, k)) in words.iter().enumerate() {
                let at = Mem::Base(Rsp, 8 * w as i32);
                match (sc, sym) {
                    (Some(s), Some(sym)) if s.is_agg() => {
                        self.a.lea(Rax, Mem::Symbol(*sym, 0));
                        self.a.store(W64, at, Rax);
                    }
                    (Some(s), Some(sym)) => {
                        self.load_elem(Rax, *s, Mem::Symbol(*sym, 0));
                        self.a.store(W64, at, Rax);
                    }
                    _ => {
                        self.imm(Rax, *k);
                        self.a.store(W64, at, Rax);
                    }
                }
            }
            if agg_result {
                self.a.lea(Rax, Mem::Symbol(res, 0));
                self.a
                    .store(W64, Mem::Base(Rsp, 8 * words.len() as i32), Rax);
            }
            if self.funcs[idx].has_contracts {
                self.a.store_imm(W64, Mem::Symbol(self.rt.call_line, 0), 0);
            }
            self.a.call(self.funcs[idx].label);
            if let Some(s) = state.filter(|s| !s.is_agg()) {
                self.store_elem(s, Mem::Symbol(res, 0), Rax);
            }
            self.k_leave();
            jobs.push(thunk);
        }
        // The jobs: release, run, keep or drop.
        let mut job_routines = Vec::new();
        for k in 0..n {
            let label = self.a.new_label();
            self.k_job(k, label, jobs[k], &steps[k], flush)?;
            job_routines.push(label);
        }
        // release: every job released now, in priority order.
        let release = self.oven().release;
        {
            self.a.bind(release);
            self.a.name_label(release, "oven_release");
            self.k_frame();
            for k in 0..n {
                let ran = self.oven().tw(TW_RAN, k);
                self.a.store_imm(W64, ran, 0);
            }
            let again = self.a.new_label();
            self.a.bind(again);
            let order = self.oven().tables.order.clone();
            for &k in &order {
                let next = self.a.new_label();
                let o = self.oven();
                let (ran, last, raised, next_rel) = (
                    o.tw(TW_RAN, k),
                    o.tw(TW_LAST, k),
                    o.tw(TW_RAISED, k),
                    o.tw(TW_NEXT, k),
                );
                let sep = o.col(k, kernel::COL_SEPARATION);
                let row = o.tables.tasks[k].clone();
                self.a.load(W64, Rax, ran);
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::Ne, next);
                let t = Mem::Symbol(g, T);
                let spaced = |cg: &mut Self| {
                    cg.a.load(W64, Rax, last);
                    cg.a.alu_rm(Alu::Add, W64, Rax, sep);
                    cg.a.alu_rm(Alu::Cmp, W64, Rax, t);
                    cg.a.jcc(Cond::G, next);
                };
                match row.kind {
                    Kind::Periodic => {
                        self.a.load(W64, Rax, next_rel);
                        self.a.alu_rm(Alu::Cmp, W64, Rax, t);
                        self.a.jcc(Cond::Ne, next);
                    }
                    Kind::Interrupt => {
                        self.a.load(W64, Rax, raised);
                        self.a.test_rr(W64, Rax, Rax);
                        self.a.jcc(Cond::E, next);
                        spaced(self);
                    }
                    Kind::Event => {
                        spaced(self);
                        if let Some(windows) = &row.windows {
                            // Under a time table, in a window of its
                            // partition with room for its budget (LN-2249).
                            let frame = self.oven().tables.frame;
                            let open = self.a.new_label();
                            self.a.load(W64, Rax, t);
                            self.a.cqo();
                            self.imm(Rcx, frame);
                            self.a.idiv(W64, Rcx);
                            for &(s, last) in windows {
                                let after = self.a.new_label();
                                self.imm(R8, s);
                                self.a.cmp_rr(W64, Rdx, R8);
                                self.a.jcc(Cond::L, after);
                                self.imm(R8, last);
                                self.a.cmp_rr(W64, Rdx, R8);
                                self.a.jcc(Cond::Le, open);
                                self.a.bind(after);
                            }
                            self.a.jmp(next);
                            self.a.bind(open);
                        }
                        let c = row.on.expect("an event task's channel");
                        let count = self.oven().cw(CW_COUNT, c);
                        self.a.load(W64, Rax, count);
                        self.a.test_rr(W64, Rax, Rax);
                        self.a.jcc(Cond::E, next);
                    }
                }
                self.a.call(job_routines[k]);
                self.a.jmp(again);
                self.a.bind(next);
            }
            self.k_leave();
        }
        // due: publications that become visible now, then the faults of
        // jobs stopped at their budget.
        let due = self.oven().due;
        self.k_due(due, flush)?;
        // next: the next time anything happens after T, in rax (i64::MAX
        // for nothing).
        let next = self.oven().next;
        self.k_next(next);
        // start: every connection's and task's starting value.
        {
            let start = self.oven().start;
            self.a.bind(start);
            self.a.name_label(start, "oven_start");
            self.k_frame();
            for i in 0..m {
                let init = self.oven().tables.conns[i].initial.clone();
                if let Some(init) = init {
                    let o = self.oven();
                    let (sc, loc) = (o.conn_sc[i], Loc::Sym(o.values, o.value_off[i]));
                    self.k_initial(&init, sc, loc)?;
                }
            }
            for i in 0..m {
                if let Some((_, reset)) = self.oven().tables.conns[i].device {
                    let at = self.oven().value(i);
                    self.imm(Rax, reset as i64);
                    self.a.store(W64, at, Rax);
                }
            }
            for k in 0..n {
                let (_, state, _, st, _, _) = steps[k];
                let init = self.oven().tables.tasks[k].initial.clone();
                if let (Some(init), Some(sc)) = (init, state) {
                    self.k_initial(&init, sc, Loc::Sym(st, 0))?;
                }
                let row = self.oven().tables.tasks[k].clone();
                let next_rel = self.oven().tw(TW_NEXT, k);
                match row.kind {
                    Kind::Periodic => {
                        let off = self.oven().col(k, kernel::COL_OFFSET);
                        self.a.load(W64, Rax, off);
                        self.a.store(W64, next_rel, Rax);
                    }
                    _ => {
                        self.imm(Rax, NONE);
                        self.a.store(W64, next_rel, Rax);
                    }
                }
                let (last, late) = (self.oven().tw(TW_LAST, k), self.oven().tw(TW_LATE, k));
                self.imm(Rax, NONE);
                self.a.store(W64, last, Rax);
                self.a.store(W64, late, Rax);
            }
            self.k_leave();
        }
        Ok(step_stack)
    }

    // ----- programs run together (LN-2164) --------------------------------

    /// What the code generator knows of `ir`, fresh: its routines not yet
    /// compiled, its records, choices and text types.
    fn program_of(&mut self, ir: &'p Ir) -> Program<'p> {
        let mut p = Program {
            ir,
            files: Vec::new(),
            funcs: Vec::new(),
            globals: HashMap::new(),
            f: FnState::default(),
            record_decls: HashMap::new(),
            record_types: HashMap::new(),
            choices: Vec::new(),
            choice_ids: HashMap::new(),
            members: HashMap::new(),
            text_types: HashMap::new(),
            routines: HashMap::new(),
            pending_routines: Vec::new(),
            orders: Vec::new(),
            init_traps: false,
            sites: HashMap::new(),
            literals: literal_globals(ir),
            cycle_state: HashMap::new(),
            widths: ir.widths.clone(),
            entry: None,
            dbg: debuginfo::Record::default(),
            routine_marks: Vec::new(),
        };
        for (k, s) in ir.sites.iter().enumerate() {
            p.sites.entry(s.at).or_insert(k);
        }
        for r in &ir.record_types {
            p.record_decls.insert(r.name.norm.clone(), r);
        }
        for (name, members) in &ir.choices {
            let id = p.choices.len() as u16;
            p.choice_ids.insert(name.norm.clone(), id);
            for (k, m) in members.iter().enumerate() {
                p.members.insert(m.norm.clone(), (id, k as u32));
            }
            p.choices
                .push(members.iter().map(|m| m.text.clone()).collect());
        }
        for (name, n) in &ir.text_types {
            p.text_types.insert(name.norm.clone(), *n);
        }
        for f in &ir.funcs {
            let label = self.a.new_label();
            p.funcs.push(FnEntry {
                info: f,
                label,
                status: Status::Pending,
                params: Vec::new(),
                result: None,
                result_cap: None,
                has_contracts: f.has_contracts,
                stack: 0,
                frame: 0,
                outside: 0,
                predicted: None,
                strided: f.strided.clone(),
            });
        }
        p
    }

    /// Swap what the code generator knows of the program it compiles with
    /// `p`'s. The image, the runtime, the records of failures and the
    /// layouts of records stay shared: one executable holds both.
    fn swap_program(&mut self, p: &mut Program<'p>) {
        use std::mem::swap;
        swap(&mut self.ir, &mut p.ir);
        swap(&mut self.files, &mut p.files);
        swap(&mut self.funcs, &mut p.funcs);
        swap(&mut self.globals, &mut p.globals);
        swap(&mut self.f, &mut p.f);
        swap(&mut self.record_decls, &mut p.record_decls);
        swap(&mut self.record_types, &mut p.record_types);
        swap(&mut self.choices, &mut p.choices);
        swap(&mut self.choice_ids, &mut p.choice_ids);
        swap(&mut self.members, &mut p.members);
        swap(&mut self.text_types, &mut p.text_types);
        swap(&mut self.routines, &mut p.routines);
        swap(&mut self.pending_routines, &mut p.pending_routines);
        swap(&mut self.orders, &mut p.orders);
        swap(&mut self.init_traps, &mut p.init_traps);
        swap(&mut self.sites, &mut p.sites);
        swap(&mut self.literals, &mut p.literals);
        swap(&mut self.cycle_state, &mut p.cycle_state);
        swap(&mut self.widths, &mut p.widths);
        swap(&mut self.entry, &mut p.entry);
        swap(&mut self.dbg, &mut p.dbg);
        swap(&mut self.routine_marks, &mut p.routine_marks);
    }

    /// Partner `j` of `system` (program `j + 1`), compiled into this
    /// executable with its own Oven, kept among the tested program's
    /// partners. Returns the stack its steps and its initialization take.
    fn oven_partner(
        &mut self,
        system: &'p crate::tasks::System,
        j: usize,
        p: &'p crate::tasks::wiring::Partner,
    ) -> CR<u64> {
        let mut prog = self.program_of(&p.ir);
        let main = self.kernel.take().expect("the tested program's Oven");
        let shared = (
            main.outbox,
            main.ob_size,
            main.put,
            main.put_i64,
            main.clock,
        );
        self.swap_program(&mut prog);
        let r = self.oven_partner_core(system, j, p, shared);
        let partner = self.kernel.take();
        self.swap_program(&mut prog);
        self.kernel = Some(main);
        let stack = r?;
        if let Some(mut partner) = partner {
            partner.functions = prog
                .funcs
                .iter()
                .filter(|f| f.status == Status::Done)
                .count();
            self.kernel
                .as_mut()
                .expect("the tested program's Oven")
                .partners
                .push(partner);
        }
        Ok(stack)
    }

    /// `oven_partner`, with the partner's program swapped in.
    fn oven_partner_core(
        &mut self,
        system: &'p crate::tasks::System,
        j: usize,
        p: &'p crate::tasks::wiring::Partner,
        shared: Shared,
    ) -> CR<u64> {
        self.oven_setup_side(&p.system, &system.routes, j + 1, Some(shared))?;
        let init = self.oven().init;
        self.compile_init(init)?;
        let init_stack = self.f.callee_stack;
        let steps = self.oven_core()?;
        self.emit_routines();
        Ok(steps.max(init_stack))
    }

    /// Put connection `i`'s value, at the address at `ptr`, in the outbox,
    /// as having left at the time at `at` (LN-1360).
    fn k_outbox(&mut self, i: usize, at: Mem, ptr: Mem) {
        let o = self.oven();
        let (outbox, ob_size, side) = (o.outbox, o.ob_size, o.side);
        let size = o.conn_sc[i].size().div_ceil(8) * 8;
        let (full, done) = (self.a.new_label(), self.a.new_label());
        self.a.load(W64, Rax, Mem::Symbol(outbox, 0));
        self.a.cmp_ri(W64, Rax, OB_CAP);
        self.a.jcc(Cond::Ge, full);
        self.a.imul_rri(W64, Rdi, Rax, ob_size);
        self.a.lea(R10, Mem::Symbol(outbox, 8));
        self.a.alu_rr(Alu::Add, W64, Rdi, R10);
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.store(W64, Mem::Symbol(outbox, 0), Rax);
        self.imm(Rax, side as i64);
        self.a.store(W64, Mem::Base(Rdi, 0), Rax);
        self.a.load(W64, Rax, at);
        self.a.store(W64, Mem::Base(Rdi, 8), Rax);
        self.imm(Rax, i as i64);
        self.a.store(W64, Mem::Base(Rdi, 16), Rax);
        self.a.alu_ri(Alu::Add, W64, Rdi, 32);
        self.a.load(W64, Rsi, ptr);
        self.k_copy(size);
        self.a.jmp(done);
        self.a.bind(full);
        self.k_fail(
            "L1083",
            "more values wait to cross links than Oven keeps (256)",
        );
        self.a.bind(done);
    }

    /// `pass_on` at `label`: what left any program over a link, put in
    /// the pending publications of the program at the other end, to
    /// arrive after the link's latency, in the order it left (LN-1360).
    fn k_pass_on(&mut self, label: Label, system: &crate::tasks::System) -> CR<()> {
        let g = self.oven().g;
        let (outbox, ob_size) = (self.oven().outbox, self.oven().ob_size);
        self.a.bind(label);
        self.a.name_label(label, "oven_pass_on");
        self.k_frame();
        let (top, end, full) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.store_imm(W64, Mem::Symbol(g, S_OB), 0);
        self.a.bind(top);
        self.a.load(W64, Rax, Mem::Symbol(g, S_OB));
        self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Symbol(outbox, 0));
        self.a.jcc(Cond::Ge, end);
        for r in &system.routes {
            let next = self.a.new_label();
            self.a.load(W64, Rax, Mem::Symbol(g, S_OB));
            self.a.imul_rri(W64, R11, Rax, ob_size);
            self.a.lea(R10, Mem::Symbol(outbox, 8));
            self.a.alu_rr(Alu::Add, W64, R11, R10);
            self.a.load(W64, Rax, Mem::Base(R11, 0));
            self.a.cmp_ri(W64, Rax, r.from.0 as i32);
            self.a.jcc(Cond::Ne, next);
            self.a.load(W64, Rax, Mem::Base(R11, 16));
            self.a.cmp_ri(W64, Rax, r.from.1 as i32);
            self.a.jcc(Cond::Ne, next);
            let o = self.oven();
            let target = match r.to.0 {
                0 => o,
                s => &o.partners[s - 1],
            };
            let (tg, pend, ps) = (target.g, target.pend, target.pend_size);
            let size = target.conn_sc[r.to.1].size().div_ceil(8) * 8;
            self.a.load(W64, Rax, Mem::Symbol(tg, PEND_N));
            self.a.cmp_ri(W64, Rax, PEND_CAP);
            self.a.jcc(Cond::Ge, full);
            self.a.imul_rri(W64, Rdi, Rax, ps);
            self.a.lea(R10, Mem::Symbol(pend, 0));
            self.a.alu_rr(Alu::Add, W64, Rdi, R10);
            self.a.alu_ri(Alu::Add, W64, Rax, 1);
            self.a.store(W64, Mem::Symbol(tg, PEND_N), Rax);
            self.a.load(W64, Rax, Mem::Base(R11, 8));
            self.imm(R10, r.latency);
            self.a.alu_rr(Alu::Add, W64, Rax, R10);
            self.a.store(W64, Mem::Base(Rdi, 0), Rax);
            self.imm(Rax, r.to.1 as i64);
            self.a.store(W64, Mem::Base(Rdi, 8), Rax);
            self.a.alu_ri(Alu::Add, W64, Rdi, 16);
            self.a.lea(Rsi, Mem::Base(R11, 32));
            self.k_copy(size);
            self.a.bind(next);
        }
        self.a.load(W64, Rax, Mem::Symbol(g, S_OB));
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.store(W64, Mem::Symbol(g, S_OB), Rax);
        self.a.jmp(top);
        self.a.bind(end);
        self.a.store_imm(W64, Mem::Symbol(outbox, 0), 0);
        self.k_leave();
        self.a.bind(full);
        self.k_fail(
            "L1080",
            "more publications wait for their deadlines than Oven keeps (1024)",
        );
        Ok(())
    }

    /// `run_until(rcx = until)`: every instant of every program from T to
    /// just before `until`, each program's publications due, then (if
    /// links join them) what crossed passed on, then each program's jobs,
    /// then what crossed passed on again; then the next instant of any.
    fn k_run_until(&mut self, pass_on: Label, linked: bool) {
        let g = self.oven().g;
        let sides: Vec<(Symbol, Label, Label, Label)> = std::iter::once(self.oven())
            .chain(self.oven().partners.iter())
            .map(|o| (o.g, o.due, o.release, o.next))
            .collect();
        let ru = self.oven().run_until;
        self.a.bind(ru);
        self.a.name_label(ru, "oven_run_until");
        self.k_frame();
        self.a.store(W64, Mem::Symbol(g, UNTIL), Rcx);
        let (top, done, keep) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.bind(top);
        self.a.load(W64, Rax, Mem::Symbol(g, T));
        self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Symbol(g, UNTIL));
        self.a.jcc(Cond::Ge, done);
        for &(sg, ..) in &sides[1..] {
            self.a.store(W64, Mem::Symbol(sg, T), Rax);
        }
        // Real-time mode (LN-2248): the instant waits for its time.
        let clock = self.oven().clock;
        if let Some(c) = clock {
            self.a.load(W64, Rcx, Mem::Symbol(g, T));
            self.a.call(c.wait_until);
        }
        for &(_, due, ..) in &sides {
            self.a.call(due);
        }
        if linked {
            self.a.call(pass_on);
        }
        for &(_, _, release, _) in &sides {
            self.a.call(release);
        }
        if linked {
            self.a.call(pass_on);
        }
        for (s, &(.., next)) in sides.iter().enumerate() {
            self.a.call(next);
            if s > 0 {
                let skip = self.a.new_label();
                self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Symbol(g, S_MIN));
                self.a.jcc(Cond::Ge, skip);
                self.a.store(W64, Mem::Symbol(g, S_MIN), Rax);
                self.a.bind(skip);
            } else {
                self.a.store(W64, Mem::Symbol(g, S_MIN), Rax);
            }
        }
        self.a.load(W64, Rax, Mem::Symbol(g, S_MIN));
        self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Symbol(g, UNTIL));
        self.a.jcc(Cond::Le, keep);
        self.a.load(W64, Rax, Mem::Symbol(g, UNTIL));
        self.a.bind(keep);
        self.a.store(W64, Mem::Symbol(g, T), Rax);
        self.a.jmp(top);
        self.a.bind(done);
        if let Some(c) = clock {
            self.a.load(W64, Rcx, Mem::Symbol(g, UNTIL));
            self.a.call(c.wait_until);
        }
        self.a.load(W64, Rax, Mem::Symbol(g, UNTIL));
        for &(sg, ..) in &sides {
            self.a.store(W64, Mem::Symbol(sg, T), Rax);
            self.a.store(W64, Mem::Symbol(sg, NOW), Rax);
        }
        self.k_leave();
    }

    /// Store a starting value from the bakery (`Initial`) of type `sc` at
    /// `dst`.
    fn k_initial(&mut self, init: &Initial, sc: Sc, dst: Loc) -> CR<()> {
        let span = Span::default();
        let word = match init {
            Initial::Number(n, _) => Some(*n as i64),
            Initial::Flag(f) => Some(i64::from(*f)),
            Initial::Name(c) => {
                let norm = c.to_ascii_lowercase();
                let g = self
                    .ir
                    .global_names
                    .iter()
                    .position(|s| s.name.norm == norm)
                    .map(|g| g as u32);
                match g {
                    Some(g) => {
                        if let Some(&v) = self.literals.get(&g) {
                            Some(v)
                        } else {
                            match self.globals.get(&g).cloned() {
                                Some(VarInfo { konst: Some(v), .. }) => Some(v as i64),
                                Some(VarInfo {
                                    var: Var::Scalar(_, loc),
                                    ..
                                }) => {
                                    self.a.load(W64, Rax, loc.mem(0));
                                    self.store_elem(sc, dst.mem(0), Rax);
                                    return Ok(());
                                }
                                Some(VarInfo {
                                    var: Var::Obj(o), ..
                                }) if o.sc == sc => {
                                    self.copy_bytes(o.base, ABase::At(dst), sc.size() as u64);
                                    return Ok(());
                                }
                                _ => {
                                    return Err(refuse(
                                        span,
                                        format!(
                                            "the starting value `{c}` isn't one Oven can give yet"
                                        ),
                                    ))
                                }
                            }
                        }
                    }
                    None => match self.members.get(&norm) {
                        Some(&(_, k)) => Some(i64::from(k)),
                        None => {
                            return Err(refuse(
                                span,
                                format!("the starting value `{c}` is no constant of the program"),
                            ))
                        }
                    },
                }
            }
        };
        if let Some(v) = word {
            if sc.is_agg() {
                return Err(refuse(span, "a record's starting value is a constant"));
            }
            self.imm(Rax, v);
            self.store_elem(sc, dst.mem(0), Rax);
        }
        Ok(())
    }

    /// Connection `i`'s routines: `publish(rdx = value)`, `send(rdx =
    /// value)`, and `received()`.
    fn k_conn_routines(&mut self, i: usize) -> CR<()> {
        let g = self.oven().g;
        let sc = self.oven().conn_sc[i];
        let size = sc.size().div_ceil(8) * 8;
        let row = self.oven().tables.conns[i].clone();
        let shown = self.oven_shown(sc);
        // publish
        {
            let label = self.oven().publish[i];
            self.a.bind(label);
            self.a
                .name_label(label, &format!("oven_publish_{}", row.name));
            self.k_frame();
            self.a.store(W64, Mem::Symbol(g, S_PTR), Rdx);
            let (outside, full) = (self.a.new_label(), self.a.new_label());
            self.a.load(W64, Rax, Mem::Symbol(g, IN_JOB));
            self.a.test_rr(W64, Rax, Rax);
            self.a.jcc(Cond::E, outside);
            // A job's: seen at its deadline (LN-503).
            let (pend, ps) = (self.oven().pend, self.oven().pend_size);
            self.a.load(W64, Rax, Mem::Symbol(g, PEND_N));
            self.a.cmp_ri(W64, Rax, PEND_CAP);
            self.a.jcc(Cond::Ge, full);
            self.a.imul_rri(W64, Rdi, Rax, ps);
            self.a.lea(R10, Mem::Symbol(pend, 0));
            self.a.alu_rr(Alu::Add, W64, Rdi, R10);
            self.a.alu_ri(Alu::Add, W64, Rax, 1);
            self.a.store(W64, Mem::Symbol(g, PEND_N), Rax);
            self.a.load(W64, Rax, Mem::Symbol(g, NOW));
            self.a.alu_rm(Alu::Add, W64, Rax, Mem::Symbol(g, DEADLINE));
            self.a.store(W64, Mem::Base(Rdi, 0), Rax);
            self.imm(Rax, i as i64);
            self.a.store(W64, Mem::Base(Rdi, 8), Rax);
            self.a.alu_ri(Alu::Add, W64, Rdi, 16);
            self.a.load(W64, Rsi, Mem::Symbol(g, S_PTR));
            self.k_copy(size);
            self.k_leave();
            self.a.bind(full);
            self.k_fail(
                "L1080",
                "more publications wait for their deadlines than Oven keeps (1024)",
            );
            // The world outside's: seen at once.
            self.a.bind(outside);
            if shown {
                let skip = self.a.new_label();
                let watched = self.oven().cw(CW_WATCHED, i);
                self.a.load(W64, Rax, watched);
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::E, skip);
                let trace = self.oven().trace;
                self.k_stamp(trace, Mem::Symbol(g, NOW));
                self.k_text(trace, &format!("{} := ", row.name));
                self.k_show(trace, i, Mem::Symbol(g, S_PTR));
                self.k_text(trace, "\n");
                self.a.bind(skip);
            }
            self.a.load(W64, Rsi, Mem::Symbol(g, S_PTR));
            let at = self.oven().value(i);
            self.a.lea(Rdi, at);
            self.k_copy(size);
            self.k_leave();
        }
        // send: delivered at once; a full channel drops its oldest
        // (LN-504), its first drop a fault.
        {
            let label = self.oven().send[i];
            self.a.bind(label);
            self.a.name_label(label, &format!("oven_send_{}", row.name));
            self.k_frame();
            if row.kind != ConnKind::Channel {
                self.k_fail("L1010", "a value is sent only on a channel");
            } else {
                let scratch = if Some(i) == self.oven().tables.health {
                    S_HEALTH
                } else {
                    S_PTR
                };
                self.a.store(W64, Mem::Symbol(g, scratch), Rdx);
                if shown {
                    let skip = self.a.new_label();
                    let watched = self.oven().cw(CW_WATCHED, i);
                    self.a.load(W64, Rax, watched);
                    self.a.test_rr(W64, Rax, Rax);
                    self.a.jcc(Cond::E, skip);
                    let sent = self.oven().sent;
                    self.k_stamp(sent, Mem::Symbol(g, NOW));
                    self.k_text(sent, &format!("{} <- ", row.name));
                    self.k_show(sent, i, Mem::Symbol(g, scratch));
                    self.k_text(sent, "\n");
                    self.a.bind(skip);
                }
                // An item a link carries to another program (LN-1360).
                let routed = self.oven().routed[i];
                if routed {
                    self.k_outbox(i, Mem::Symbol(g, NOW), Mem::Symbol(g, scratch));
                }
                let o = self.oven();
                let (head, count, dropped) =
                    (o.cw(CW_HEAD, i), o.cw(CW_COUNT, i), o.cw(CW_DROPPED, i));
                if !routed {
                    let (rings, off) = (o.rings, o.ring_off[i]);
                    let cap = row.capacity as i32;
                    let (room, put, wrapped) =
                        (self.a.new_label(), self.a.new_label(), self.a.new_label());
                    self.a.load(W64, Rax, count);
                    self.a.cmp_ri(W64, Rax, cap);
                    self.a.jcc(Cond::L, room);
                    // Full: the oldest is overwritten, and the head moves on.
                    self.a.load(W64, Rax, head);
                    self.a.lea(Rdx, Mem::Base(Rax, 1));
                    self.a.cmp_ri(W64, Rdx, cap);
                    self.a.jcc(Cond::L, wrapped);
                    self.a.mov_ri(W32, Rdx, 0);
                    self.a.bind(wrapped);
                    self.a.store(W64, head, Rdx);
                    self.a.store_imm(W64, Mem::Symbol(g, S_DUE), 1);
                    self.a.jmp(put);
                    self.a.bind(room);
                    self.a.store_imm(W64, Mem::Symbol(g, S_DUE), 0);
                    self.a.mov_rr(W64, Rdx, Rax);
                    self.a.alu_ri(Alu::Add, W64, Rdx, 1);
                    self.a.store(W64, count, Rdx);
                    self.a.alu_rm(Alu::Add, W64, Rax, head);
                    let fits = self.a.new_label();
                    self.a.cmp_ri(W64, Rax, cap);
                    self.a.jcc(Cond::L, fits);
                    self.a.alu_ri(Alu::Sub, W64, Rax, cap);
                    self.a.bind(fits);
                    self.a.bind(put);
                    // rax = the place's index.
                    self.a.imul_rri(W64, Rdi, Rax, size as i32);
                    self.a.lea(R10, Mem::Symbol(rings, off));
                    self.a.alu_rr(Alu::Add, W64, Rdi, R10);
                    self.a.load(W64, Rsi, Mem::Symbol(g, scratch));
                    self.k_copy(size);
                    let done = self.a.new_label();
                    self.a.load(W64, Rax, Mem::Symbol(g, S_DUE));
                    self.a.test_rr(W64, Rax, Rax);
                    self.a.jcc(Cond::E, done);
                    self.a.load(W64, Rax, dropped);
                    self.a.alu_ri(Alu::Add, W64, Rax, 1);
                    self.a.store(W64, dropped, Rax);
                    if Some(i) != self.oven().tables.health {
                        self.a.cmp_ri(W64, Rax, 1);
                        self.a.jcc(Cond::Ne, done);
                        let part = row.part.unwrap_or(0);
                        self.k_report(Mem::Symbol(g, NOW), Fault::Dropped, part)?;
                    }
                    self.a.bind(done);
                }
            }
            self.k_leave();
        }
        // received: the oldest item into the nullable `taken`, or null.
        {
            let label = self.oven().received[i];
            self.a.bind(label);
            self.a
                .name_label(label, &format!("oven_received_{}", row.name));
            self.k_frame();
            let o = self.oven();
            let (taken, toff) = (o.taken, o.taken_off[i]);
            let n = self.nullable(sc);
            self.zero(ABase::At(Loc::Sym(taken, toff)), n.size() as u64);
            if row.kind == ConnKind::Channel {
                let empty = self.a.new_label();
                let count = self.oven().cw(CW_COUNT, i);
                self.a.load(W64, Rax, count);
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::E, empty);
                self.a.lea(Rdi, Mem::Symbol(taken, toff));
                self.k_take(i);
                self.a.mov_ri(W32, Rax, 1);
                self.a
                    .store8(Mem::Symbol(taken, toff + sc.size() as i32), Rax);
                self.a.bind(empty);
            }
            self.k_leave();
        }
        Ok(())
    }

    /// Take channel `i`'s oldest item to the address in rdi (the channel
    /// holds one).
    fn k_take(&mut self, i: usize) {
        let sc = self.oven().conn_sc[i];
        let size = sc.size().div_ceil(8) * 8;
        let o = self.oven();
        let (head, count) = (o.cw(CW_HEAD, i), o.cw(CW_COUNT, i));
        let (rings, off) = (o.rings, o.ring_off[i]);
        let cap = o.tables.conns[i].capacity as i32;
        self.a.load(W64, Rax, head);
        self.a.imul_rri(W64, Rsi, Rax, size as i32);
        self.a.lea(R10, Mem::Symbol(rings, off));
        self.a.alu_rr(Alu::Add, W64, Rsi, R10);
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        let wrapped = self.a.new_label();
        self.a.cmp_ri(W64, Rax, cap);
        self.a.jcc(Cond::L, wrapped);
        self.a.mov_ri(W32, Rax, 0);
        self.a.bind(wrapped);
        self.a.store(W64, head, Rax);
        self.a.load(W64, Rax, count);
        self.a.alu_ri(Alu::Sub, W64, Rax, 1);
        self.a.store(W64, count, Rax);
        self.k_copy(size);
    }

    /// Task `k`'s job, released now (T): a routine at `label`.
    fn k_job(
        &mut self,
        k: usize,
        label: Label,
        thunk: Label,
        step: &(usize, Option<Sc>, Option<Sc>, Symbol, Symbol, Symbol),
        flush: Label,
    ) -> CR<()> {
        let (_, state, _, st, res, it) = *step;
        let g = self.oven().g;
        let row = self.oven().tables.tasks[k].clone();
        let t = Mem::Symbol(g, T);
        self.a.bind(label);
        self.a.name_label(label, &format!("oven_job_{}", row.name));
        self.k_frame();
        let o = self.oven();
        let (ran, last, raised, next_rel, stopped, first, late) = (
            o.tw(TW_RAN, k),
            o.tw(TW_LAST, k),
            o.tw(TW_RAISED, k),
            o.tw(TW_NEXT, k),
            o.tw(TW_STOPPED, k),
            o.tw(TW_FIRST, k),
            o.tw(TW_LATE, k),
        );
        let measured = o.tw(TW_MEASURED, k);
        let (period, deadline, budget) = (
            o.col(k, kernel::COL_PERIOD),
            o.col(k, kernel::COL_DEADLINE),
            o.col(k, kernel::COL_BUDGET),
        );
        let ov = o.ov;
        self.a.store_imm(W64, ran, 1);
        self.a.load(W64, Rax, t);
        self.a.store(W64, last, Rax);
        self.a.store_imm(W64, raised, 0);
        if row.kind == Kind::Periodic {
            self.a.alu_rm(Alu::Add, W64, Rax, period);
            self.a.store(W64, next_rel, Rax);
        }
        // Stopped if the scenario's first overrun for this task is due
        // (LN-508): taken from the list.
        {
            let (scan, found, none, after) = (
                self.a.new_label(),
                self.a.new_label(),
                self.a.new_label(),
                self.a.new_label(),
            );
            self.a.mov_ri(W32, R8, 0);
            self.a.load(W64, R9, Mem::Symbol(g, OV_N));
            self.a.lea(R10, Mem::Symbol(ov, 0));
            self.a.bind(scan);
            self.a.cmp_rr(W64, R8, R9);
            self.a.jcc(Cond::Ge, none);
            self.a.mov_rr(W64, Rax, R8);
            self.a.shift_ri(Shift::Shl, W64, Rax, 4);
            self.a.load(W64, Rcx, Mem::Index(R10, Rax, 1, 0));
            self.a.cmp_ri(W64, Rcx, k as i32);
            self.a.jcc(Cond::E, found);
            self.a.alu_ri(Alu::Add, W64, R8, 1);
            self.a.jmp(scan);
            self.a.bind(found);
            self.a.load(W64, Rcx, Mem::Index(R10, Rax, 1, 8));
            self.a.alu_rm(Alu::Cmp, W64, Rcx, t);
            self.a.jcc(Cond::G, none);
            self.a.lea(Rdi, Mem::Index(R10, Rax, 1, 0));
            self.a.lea(Rsi, Mem::Base(Rdi, 16));
            self.a.mov_rr(W64, Rcx, R9);
            self.a.alu_rr(Alu::Sub, W64, Rcx, R8);
            self.a.alu_ri(Alu::Sub, W64, Rcx, 1);
            self.a.shift_ri(Shift::Shl, W64, Rcx, 4);
            self.a.rep_movsb();
            self.a.alu_ri(Alu::Sub, W64, R9, 1);
            self.a.store(W64, Mem::Symbol(g, OV_N), R9);
            self.a.store_imm(W64, stopped, 1);
            self.a.jmp(after);
            self.a.bind(none);
            self.a.store_imm(W64, stopped, 0);
            self.a.bind(after);
        }
        self.a.load(W64, Rax, t);
        self.a.store(W64, Mem::Symbol(g, NOW), Rax);
        self.a.load(W64, Rax, deadline);
        self.a.store(W64, Mem::Symbol(g, DEADLINE), Rax);
        if let Some(c) = row.on {
            self.a.lea(Rdi, Mem::Symbol(it, 0));
            self.k_take(c);
        }
        self.a.load(W64, Rax, Mem::Symbol(g, PEND_N));
        self.a.store(W64, first, Rax);
        let clock = self.oven().clock;
        if let Some(c) = clock {
            self.a.call(c.now);
            self.a.store(W64, Mem::Symbol(g, RT_BEFORE), Rax);
        }
        self.a.store_imm(W64, Mem::Symbol(g, IN_JOB), 1);
        self.a.call(thunk);
        self.a.store_imm(W64, Mem::Symbol(g, IN_JOB), 0);
        if let Some(c) = clock {
            // Measured on the host (LN-2248): a job past its budget is
            // stopped at its end, as the VM stops one the scenario
            // overruns (LN-508, LN-2352): the latest a budget timer could
            // stop it. Its time is kept for its fault's line.
            let fine = self.a.new_label();
            self.a.call(c.now);
            self.a.alu_rm(Alu::Sub, W64, Rax, Mem::Symbol(g, RT_BEFORE));
            self.a.store(W64, Mem::Symbol(g, RT_ELAPSED), Rax);
            self.imm(Rcx, row.budget.saturating_mul(c.tick));
            self.a.cmp_rr(W64, Rax, Rcx);
            self.a.jcc(Cond::Le, fine);
            self.a.store(W64, measured, Rax);
            self.a.store_imm(W64, stopped, 1);
            self.a.bind(fine);
        }
        let (kept, done) = (self.a.new_label(), self.a.new_label());
        self.a.load(W64, Rax, stopped);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, kept);
        // Stopped at its budget: its publications are never seen, its
        // state is the old one, and the fault is due at release + budget.
        self.a.load(W64, Rax, first);
        self.a.store(W64, Mem::Symbol(g, PEND_N), Rax);
        self.a.load(W64, Rax, t);
        self.a.alu_rm(Alu::Add, W64, Rax, budget);
        self.a.store(W64, late, Rax);
        self.a.jmp(done);
        self.a.bind(kept);
        if let Some(sc) = state {
            let size = sc.size().div_ceil(8) * 8;
            self.a.lea(Rsi, Mem::Symbol(res, 0));
            self.a.lea(Rdi, Mem::Symbol(st, 0));
            self.k_copy(size);
        }
        self.a.bind(done);
        self.a.call(flush);
        self.k_leave();
        Ok(())
    }

    /// `due` at `label`: what becomes visible at T, in order (LN-503), then
    /// the faults of jobs stopped at their budget (LN-508); then a flush.
    fn k_due(&mut self, label: Label, flush: Label) -> CR<()> {
        let g = self.oven().g;
        let t = Mem::Symbol(g, T);
        let (pend, ps) = (self.oven().pend, self.oven().pend_size);
        self.a.bind(label);
        self.a.name_label(label, "oven_due");
        self.k_frame();
        self.a.load(W64, Rax, t);
        self.a.store(W64, Mem::Symbol(g, NOW), Rax);
        // The publication due first: the earliest time at or before T,
        // the first made of those.
        let (top, scan, skip, chosen, late) = (
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
        );
        self.a.bind(top);
        self.imm(R8, -1);
        self.a.mov_ri(W32, Rdx, 0);
        self.a.lea(R10, Mem::Symbol(pend, 0));
        self.a.bind(scan);
        self.a.alu_rm(Alu::Cmp, W64, Rdx, Mem::Symbol(g, PEND_N));
        self.a.jcc(Cond::Ge, chosen);
        self.a.imul_rri(W64, Rax, Rdx, ps);
        self.a.load(W64, Rcx, Mem::Index(R10, Rax, 1, 0));
        self.a.alu_rm(Alu::Cmp, W64, Rcx, t);
        self.a.jcc(Cond::G, skip);
        let take = self.a.new_label();
        self.a.cmp_ri(W64, R8, 0);
        self.a.jcc(Cond::L, take);
        self.a.cmp_rr(W64, Rcx, R9);
        self.a.jcc(Cond::Ge, skip);
        self.a.bind(take);
        self.a.mov_rr(W64, R8, Rdx);
        self.a.mov_rr(W64, R9, Rcx);
        self.a.bind(skip);
        self.a.alu_ri(Alu::Add, W64, Rdx, 1);
        self.a.jmp(scan);
        self.a.bind(chosen);
        self.a.cmp_ri(W64, R8, 0);
        self.a.jcc(Cond::L, late);
        // Its entry's address, kept; then its connection's value set.
        self.a.imul_rri(W64, Rax, R8, ps);
        self.a.alu_rr(Alu::Add, W64, Rax, R10);
        self.a.store(W64, Mem::Symbol(g, S_ENTRY), Rax);
        self.a.lea(Rcx, Mem::Base(Rax, 16));
        self.a.store(W64, Mem::Symbol(g, S_DPTR), Rcx);
        let m = self.oven().tables.conns.len();
        let applied = self.a.new_label();
        for i in 0..m {
            let kind = self.oven().tables.conns[i].kind;
            if kind != ConnKind::Shared && kind != ConnKind::Channel {
                continue;
            }
            let next = self.a.new_label();
            self.a.load(W64, Rax, Mem::Symbol(g, S_ENTRY));
            self.a.load(W64, Rax, Mem::Base(Rax, 8));
            self.a.cmp_ri(W64, Rax, i as i32);
            self.a.jcc(Cond::Ne, next);
            if kind == ConnKind::Channel {
                // An item another program sent over a link arrives
                // (LN-1360).
                self.a.load(W64, Rdx, Mem::Symbol(g, S_DPTR));
                let send = self.oven().send[i];
                self.a.call(send);
                self.a.jmp(applied);
                self.a.bind(next);
                continue;
            }
            let sc = self.oven().conn_sc[i];
            if self.oven_shown(sc) {
                let skip = self.a.new_label();
                let watched = self.oven().cw(CW_WATCHED, i);
                self.a.load(W64, Rax, watched);
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::E, skip);
                let trace = self.oven().trace;
                let name = self.oven().tables.conns[i].name.clone();
                self.k_stamp(trace, Mem::Symbol(g, NOW));
                self.k_text(trace, &format!("{name} := "));
                self.k_show(trace, i, Mem::Symbol(g, S_DPTR));
                self.k_text(trace, "\n");
                self.a.bind(skip);
            }
            if self.oven().routed[i] {
                self.k_outbox(i, t, Mem::Symbol(g, S_DPTR));
            }
            self.a.load(W64, Rsi, Mem::Symbol(g, S_DPTR));
            let at = self.oven().value(i);
            self.a.lea(Rdi, at);
            self.k_copy(sc.size().div_ceil(8) * 8);
            self.a.jmp(applied);
            self.a.bind(next);
        }
        self.a.bind(applied);
        // Its entry removed: the later ones move down, in order.
        self.a.load(W64, Rdi, Mem::Symbol(g, S_ENTRY));
        self.a.lea(Rsi, Mem::Base(Rdi, ps));
        self.a.lea(R10, Mem::Symbol(pend, 0));
        self.a.load(W64, Rax, Mem::Symbol(g, PEND_N));
        self.a.alu_ri(Alu::Sub, W64, Rax, 1);
        self.a.store(W64, Mem::Symbol(g, PEND_N), Rax);
        self.a.imul_rri(W64, Rcx, Rax, ps);
        self.a.alu_rr(Alu::Add, W64, Rcx, R10);
        self.a.alu_rr(Alu::Sub, W64, Rcx, Rdi);
        self.a.rep_movsb();
        self.a.jmp(top);
        // The faults of stopped jobs due now, earliest first, then by task.
        self.a.bind(late);
        let n = self.oven().tables.tasks.len();
        let (again, done) = (self.a.new_label(), self.a.new_label());
        self.a.bind(again);
        self.imm(R8, -1);
        for k in 0..n {
            let at = self.oven().tw(TW_LATE, k);
            let (skip, take) = (self.a.new_label(), self.a.new_label());
            self.a.load(W64, Rcx, at);
            self.a.test_rr(W64, Rcx, Rcx);
            self.a.jcc(Cond::L, skip);
            self.a.alu_rm(Alu::Cmp, W64, Rcx, t);
            self.a.jcc(Cond::G, skip);
            self.a.cmp_ri(W64, R8, 0);
            self.a.jcc(Cond::L, take);
            self.a.cmp_rr(W64, Rcx, R9);
            self.a.jcc(Cond::Ge, skip);
            self.a.bind(take);
            self.imm(R8, k as i64);
            self.a.mov_rr(W64, R9, Rcx);
            self.a.bind(skip);
        }
        self.a.cmp_ri(W64, R8, 0);
        self.a.jcc(Cond::L, done);
        for k in 0..n {
            let next = self.a.new_label();
            self.a.cmp_ri(W64, R8, k as i32);
            self.a.jcc(Cond::Ne, next);
            let at = self.oven().tw(TW_LATE, k);
            self.imm(Rax, NONE);
            self.a.store(W64, at, Rax);
            let part = self.oven().tables.tasks[k].part;
            if self.oven().clock.is_some() {
                // In real time, a job measured past its budget writes
                // how long it ran (LN-2352).
                let (measured, scripted) = (self.oven().tw(TW_MEASURED, k), self.a.new_label());
                self.a.load(W64, Rax, measured);
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::E, scripted);
                self.k_measured(t, k)?;
                self.a.jmp(again);
                self.a.bind(scripted);
            }
            self.k_report(t, Fault::Overrun, part)?;
            self.a.jmp(again);
            self.a.bind(next);
        }
        self.a.bind(done);
        self.a.call(flush);
        self.k_leave();
        Ok(())
    }

    /// `next` at `label`: the next time anything happens after T, in rax,
    /// or i64::MAX: a release, a publication's deadline, a stopped job's
    /// fault, or a waiting interrupt or event once its separation passes.
    fn k_next(&mut self, label: Label) {
        let g = self.oven().g;
        let (pend, ps) = (self.oven().pend, self.oven().pend_size);
        self.a.bind(label);
        self.a.name_label(label, "oven_next");
        self.k_frame();
        self.a.load(W64, R9, Mem::Symbol(g, T));
        self.imm(R10, i64::MAX);
        // consider(rcx)
        let consider = |cg: &mut Self| {
            let skip = cg.a.new_label();
            cg.a.cmp_rr(W64, Rcx, R9);
            cg.a.jcc(Cond::Le, skip);
            cg.a.cmp_rr(W64, Rcx, R10);
            cg.a.jcc(Cond::Ge, skip);
            cg.a.mov_rr(W64, R10, Rcx);
            cg.a.bind(skip);
        };
        let n = self.oven().tables.tasks.len();
        for k in 0..n {
            let row = self.oven().tables.tasks[k].clone();
            let o = self.oven();
            let (next_rel, late, raised, last) = (
                o.tw(TW_NEXT, k),
                o.tw(TW_LATE, k),
                o.tw(TW_RAISED, k),
                o.tw(TW_LAST, k),
            );
            let sep = o.col(k, kernel::COL_SEPARATION);
            if row.kind == Kind::Periodic {
                self.a.load(W64, Rcx, next_rel);
                consider(self);
            }
            self.a.load(W64, Rcx, late);
            consider(self);
            let waiting = self.a.new_label();
            let not = self.a.new_label();
            match row.kind {
                Kind::Interrupt => {
                    self.a.load(W64, Rax, raised);
                    self.a.test_rr(W64, Rax, Rax);
                    self.a.jcc(Cond::E, not);
                }
                Kind::Event => {
                    let c = row.on.expect("an event task's channel");
                    let count = self.oven().cw(CW_COUNT, c);
                    self.a.load(W64, Rax, count);
                    self.a.test_rr(W64, Rax, Rax);
                    self.a.jcc(Cond::E, not);
                }
                Kind::Periodic => {
                    self.a.jmp(not);
                }
            }
            self.a.bind(waiting);
            // max(last + separation, T + 1)
            let later = self.a.new_label();
            self.a.load(W64, Rcx, last);
            self.a.alu_rm(Alu::Add, W64, Rcx, sep);
            self.a.lea(Rax, Mem::Base(R9, 1));
            self.a.cmp_rr(W64, Rcx, Rax);
            self.a.jcc(Cond::Ge, later);
            self.a.mov_rr(W64, Rcx, Rax);
            self.a.bind(later);
            if let Some(windows) = &row.windows {
                // The first start at or after rcx in a window of its
                // partition (LN-2249); r9 and r10 are kept.
                let frame = self.oven().tables.frame;
                self.a.mov_rr(W64, Rax, Rcx);
                self.a.cqo();
                self.imm(R8, frame);
                self.a.idiv(W64, R8);
                self.a.mov_rr(W64, R11, Rcx);
                self.a.alu_rr(Alu::Sub, W64, R11, Rdx);
                self.imm(Rax, i64::MAX);
                for &(s, last) in windows {
                    let (wrap, have, skip) =
                        (self.a.new_label(), self.a.new_label(), self.a.new_label());
                    self.imm(R8, last);
                    self.a.cmp_rr(W64, Rdx, R8);
                    self.a.jcc(Cond::G, wrap);
                    self.imm(R8, s);
                    self.a.cmp_rr(W64, Rdx, R8);
                    self.a.jcc(Cond::L, have);
                    self.a.mov_rr(W64, R8, Rdx);
                    self.a.jmp(have);
                    self.a.bind(wrap);
                    self.imm(R8, frame + s);
                    self.a.bind(have);
                    self.a.alu_rr(Alu::Add, W64, R8, R11);
                    self.a.cmp_rr(W64, R8, Rax);
                    self.a.jcc(Cond::Ge, skip);
                    self.a.mov_rr(W64, Rax, R8);
                    self.a.bind(skip);
                }
                self.a.mov_rr(W64, Rcx, Rax);
            }
            consider(self);
            self.a.bind(not);
        }
        // Publications.
        let (scan, done) = (self.a.new_label(), self.a.new_label());
        self.a.mov_ri(W32, Rdx, 0);
        self.a.lea(R11, Mem::Symbol(pend, 0));
        self.a.bind(scan);
        self.a.alu_rm(Alu::Cmp, W64, Rdx, Mem::Symbol(g, PEND_N));
        self.a.jcc(Cond::Ge, done);
        self.a.imul_rri(W64, Rax, Rdx, ps);
        self.a.load(W64, Rcx, Mem::Index(R11, Rax, 1, 0));
        consider(self);
        self.a.alu_ri(Alu::Add, W64, Rdx, 1);
        self.a.jmp(scan);
        self.a.bind(done);
        self.a.mov_rr(W64, Rax, R10);
        self.k_leave();
    }
}
