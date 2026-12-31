//! Oven on the Cortex-M4 (LN-2005, LN-2006, LN-511): the kernel that runs
//! a program with tasks on SysTick, compiled into the image with the
//! scenario of the test program that drives it.
//!
//! **Tables.** The same [`Tables`] the x86-64 kernel reads (`native/kernel`):
//! each task's kind, period, offset, deadline, budget, separation and
//! releasing channel, the priority order, each connection's kind,
//! capacity and starting value. What depends on one task or connection
//! (its step's call, its ring, how its value is written) is a routine of
//! its own, generated here (LN-2240 (a)); what lives in queues
//! (publications, overruns) is a loop over static memory.
//!
//! **Time.** SysTick, the core's 24-bit down-counter, is the kernel's one
//! timer, set to the next thing that happens (LN-2244 (a), no tick): the
//! next instant, or the end of the running job's budget. The kernel keeps
//! the cycles counted so far as a 64-bit number; `clock_time()` is that
//! count divided by the cycles in one unit of the clock (LN-2341), and
//! `release_time()` the job's release. A test program's scenario is the
//! world outside: while it acts, the clock is stopped (SysTick off), as a
//! test bench halts a target, so `run_until(t)` runs every instant before
//! `t` at its time on SysTick and the scenario then acts at `t`, as on the
//! VM.
//!
//! **Jobs.** At each instant the kernel makes visible the publications
//! whose deadline has come, reports the faults due, then runs every job
//! released now to its end, highest priority first, re-reading what is
//! ready after each job, as `tasks::run::release` does. Jobs run in
//! thread mode with interrupts on, one at a time (LN-2340 (a)): a job
//! released while another runs waits for it, so a job reads every shared
//! value as it was at its release without copies (logical execution time,
//! LN-503).
//!
//! **Budgets** (LN-508, LN-2342). Before a job starts, SysTick is set to
//! the end of its budget. A job still running then is stopped by the
//! SysTick handler: it builds an exception frame at the stack pointer the
//! kernel saved before the call, returning to the kernel's "stopped" path
//! for that task, which drops the job's new state and its publications
//! (what it sent stays sent) and reports the fault at its release plus its
//! budget, telling the health step. A scenario's `overrun(PART)` makes the
//! task's next job wait at its end until its budget runs out, so the
//! kernel's own timer stops it.
//!
//! **Device registers** (LN-2006, LN-561): `read_device` and
//! `write_device` are one load or store of the register's width at its
//! address (`device.rs`). In a test program's image the kernel first
//! writes each register's reset value, as the device would hold it, and a
//! scenario's `write_device` is the device's write.

use super::*;
use crate::bakery::Initial;
use crate::names::ConnKind;
use crate::native::kernel::{Kind, Tables};
use crate::native::thumb::device;
use crate::tasks::run::Fault;

/// The diagnostic for a program with tasks this kernel doesn't run yet.
pub fn refuse(span: Span, what: impl Into<String>) -> Diagnostic {
    Diagnostic::error(
        "L1430",
        span,
        format!(
            "the cortex-m4 kernel doesn't run {} yet",
            what.into()
        ),
    )
    .with_help("`lane run` runs it on the VM, and `lane build` for an x86-64 target with Oven; the Cortex-M4 kernel runs periodic, event and interrupt tasks, shared values and channels of single values and records, device registers, the health step and time tables (LN-2005, LN-2343)")
}

/// The default core clock when the bakery names no speed: 168 MHz, the
/// top speed of the commonest Cortex-M4 parts (LN-2341).
pub const DEFAULT_MHZ: u64 = 168;

/// Cycles in one unit of a clock counting `unit`, at `mhz`, if the unit
/// is a unit of time known by name (LN-2248 (a)).
pub fn cycles_per_unit(unit: &str, mhz: u64) -> Option<u64> {
    let u = unit.to_ascii_lowercase();
    let u = u.strip_suffix('s').unwrap_or(&u);
    let ns: u64 = match u {
        "nanosecond" => 1,
        "microsecond" => 1_000,
        "millisecond" => 1_000_000,
        "second" => 1_000_000_000,
        _ => return None,
    };
    Some((mhz * ns / 1_000).max(1))
}

/// Publications that may wait for their deadline at once.
const PEND_CAP: u32 = 64;
/// Overruns the scenario may ask for ahead, per task.
const OV_CAP: u32 = 8;
/// Bytes of each text buffer (its length and capacity words, then text).
const KBUF: u32 = runtime::REDIRECT_CAP + 8;
/// "No time": a last release before any, and no next release.
const NONE: i64 = -(1 << 62);
const NEVER: i64 = 1 << 62;

// The kernel's words (`Kern::g`).
const NOW: i64 = 0;
const DEADLINE: i64 = 8;
const T: i64 = 16;
const UNTIL: i64 = 24;
const BASE: i64 = 32;
const BUDGET_END: i64 = 40;
const NEXT_E: i64 = 48;
const TARGET: i64 = 56;
const PERIOD: i64 = 64;
const IN_JOB: i64 = 68;
const JOB_ACTIVE: i64 = 72;
const JOB_SP: i64 = 76;
const STOP_PC: i64 = 80;
const PEND_N: i64 = 88;
const FIRST: i64 = 92;
const STOPREQ: i64 = 96;
/// How deep the kernel's services called from a job are (`k_svc_enter`).
const SVC: i64 = 100;
const G_BYTES: u32 = 128;

// Per task (`Kern::tw`), a row of `TW` bytes.
const TW: i64 = 40;
const TW_NEXT: i64 = 0;
const TW_LAST: i64 = 8;
const TW_LATE: i64 = 16;
const TW_RAISED: i64 = 24;
const TW_RAN: i64 = 28;
const TW_OVN: i64 = 32;

// Per connection (`Kern::cw`), a row of `CW` bytes.
const CW: i64 = 24;
const CW_HEAD: i64 = 0;
const CW_COUNT: i64 = 4;
const CW_DROPPED: i64 = 8;
const CW_WATCHED: i64 = 16;

// SysTick's registers.
const SYST_CSR: u32 = 0xE000_E010;
/// The largest count SysTick holds, plus one.
const SYST_SPAN: u32 = 1 << 24;
/// The interrupt control and state register: bit 25 clears a pending
/// SysTick.
const ICSR: u32 = 0xE000_ED04;

/// The kernel's state and labels, set up before any function is compiled
/// (the built-ins name them) and emitted after.
pub struct Kern {
    pub tables: Tables,
    /// What each connection carries, and its layout (a device register's
    /// is its word).
    tys: Vec<Type>,
    lays: Vec<Lay>,
    /// Device registers: address and width.
    devices: Vec<Option<(u64, u32)>>,
    values: u32,
    value_off: Vec<u32>,
    rings: u32,
    ring_off: Vec<u32>,
    states: u32,
    state_off: Vec<u32>,
    state_lay: Vec<Option<Lay>>,
    news: u32,
    items: u32,
    item_off: Vec<u32>,
    g: u32,
    tw: u32,
    cw: u32,
    ov: u32,
    pend: u32,
    pend_size: u32,
    bufs: [u32; 3],
    fault_rec: u32,
    fault_lay: Option<Lay>,
    pub cpu: u64,
    publish: Vec<Label>,
    send: Vec<Label>,
    take: Vec<Label>,
    show: Vec<Label>,
    run_until: Label,
    raise: Label,
    overrun: Label,
    flush: Label,
    clock: Label,
    program: Label,
    idle: Label,
    svc_enter: Label,
    svc_leave: Label,
    pub tick: Label,
    pub main: Label,
    /// The scenario's routine, and each task's step.
    scenario: usize,
    steps: Vec<usize>,
}

const TRACE: usize = 0;
const FAULTS: usize = 1;
const SENT: usize = 2;

impl Kern {
    /// Each task's step.
    pub fn k_steps(&self) -> Vec<usize> {
        self.steps.clone()
    }
}

impl<'a> Gen<'a> {
    fn kern(&self) -> &Kern {
        self.kern.as_ref().expect("a program with tasks")
    }

    /// Set the kernel up for `system`, whose scenario is routine
    /// `scenario`, before any function is compiled.
    pub fn k_setup(&mut self, system: &crate::tasks::System, scenario: usize, cpu: u64) -> G<()> {
        let span = Span::default();
        if !system.partners.is_empty() || !system.routes.is_empty() {
            return Err(refuse(span, "programs joined by links"));
        }
        if system
            .schedule
            .as_ref()
            .is_some_and(|s| s.major_frame >= 1 << 31)
        {
            return Err(refuse(
                span,
                "a major frame of 2^31 units of the clock or more",
            ));
        }
        let tables = Tables::of(system);
        let ir = self.ir;
        let mut tys = Vec::new();
        let mut lays = Vec::new();
        let mut devices = Vec::new();
        for (i, c) in system.conns.iter().enumerate() {
            if let Some(d) = &c.device {
                if let Some(why) = device::refusal(d.address, d.bytes) {
                    return Err(gen_unsupported(d.span, why));
                }
                devices.push(Some((d.address, d.bytes)));
                tys.push(Type::Whole);
                lays.push(Lay::Sc(Sc::I64));
                continue;
            }
            devices.push(None);
            let item = if Some(i) == system.health {
                Type::Record("task_fault".into())
            } else {
                ir.funcs
                    .iter()
                    .flat_map(|f| &f.locals)
                    .find_map(|s| match (&s.ty, s.name.norm == c.name) {
                        (Type::Connection(_, item), true) => Some((**item).clone()),
                        _ => None,
                    })
                    .unwrap_or(Type::Whole)
            };
            let lay = self.lay_of(&item, span)?;
            if c.kind == ConnKind::Channel && matches!(lay, Lay::Null(_)) {
                return Err(refuse(
                    span,
                    format!("`{}`, a channel of nullable items", c.name),
                ));
            }
            if shown_parts(&lay) > SHOWN_MOST {
                return Err(refuse(
                    span,
                    format!(
                        "`{}`, whose value has more than {SHOWN_MOST} elements to write when watched",
                        c.name
                    ),
                ));
            }
            tys.push(item);
            lays.push(lay);
        }
        let round = |n: u64| n.div_ceil(8) * 8;
        let (mut v, mut r, mut it) = (0u64, 0u64, 0u64);
        let mut value_off = Vec::new();
        let mut ring_off = Vec::new();
        let mut item_off = Vec::new();
        let mut largest = 8;
        for (i, lay) in lays.iter().enumerate() {
            let size = round(lay.size());
            largest = largest.max(size);
            value_off.push(v as u32);
            v += size;
            ring_off.push(r as u32);
            if tables.conns[i].kind == ConnKind::Channel {
                r += size * tables.conns[i].capacity;
            }
            // Room for a nullable item: its value, then its presence.
            item_off.push(it as u32);
            it += size + 8;
        }
        let mut steps = Vec::new();
        let mut state_lay = Vec::new();
        let mut state_off = Vec::new();
        let mut s = 0u64;
        for t in &tables.tasks {
            let Some(&f) = ir.func_index.get(&t.step) else {
                return Err(refuse(span, format!("the step `{}`", t.step)));
            };
            steps.push(f as usize);
            let lay = match &t.initial {
                Some(_) => {
                    let ty = ir.funcs[f as usize].locals[0].ty.clone();
                    // A state is only copied and passed by address, so
                    // any layout will do.
                    Some(self.lay_of(&ty, span)?)
                }
                None => None,
            };
            state_off.push(s as u32);
            s += round(lay.as_ref().map_or(8, |l| l.size()));
            state_lay.push(lay);
        }
        let fault_lay = match system.health {
            Some(h) => Some(lays[h].clone()),
            None => None,
        };
        let n = tables.tasks.len().max(1) as u32;
        let m = tables.conns.len().max(1) as u32;
        let pend_size = 16 + largest as u32;
        let a = &mut self.a;
        let d = &mut self.d;
        let kern = Kern {
            tys,
            values: d.bss(v.max(8) as u32, 8),
            value_off,
            rings: d.bss(r.max(8) as u32, 8),
            ring_off,
            states: d.bss(s.max(8) as u32, 8),
            news: d.bss(s.max(8) as u32, 8),
            state_off,
            state_lay,
            items: d.bss(it.max(8) as u32, 8),
            item_off,
            g: d.bss(G_BYTES, 8),
            tw: d.bss(TW as u32 * n, 8),
            cw: d.bss(CW as u32 * m, 8),
            ov: d.bss(8 * OV_CAP * n, 8),
            pend: d.bss(PEND_CAP * pend_size, 8),
            pend_size,
            bufs: [d.bss(KBUF, 8), d.bss(KBUF, 8), d.bss(KBUF, 8)],
            fault_rec: d.bss(round(fault_lay.as_ref().map_or(8, |l| l.size())) as u32, 8),
            fault_lay,
            cpu,
            publish: (0..m).map(|_| a.new_label()).collect(),
            send: (0..m).map(|_| a.new_label()).collect(),
            take: (0..m).map(|_| a.new_label()).collect(),
            show: (0..m).map(|_| a.new_label()).collect(),
            run_until: a.new_label(),
            raise: a.new_label(),
            overrun: a.new_label(),
            flush: a.new_label(),
            clock: a.new_label(),
            program: a.new_label(),
            idle: a.new_label(),
            svc_enter: a.new_label(),
            svc_leave: a.new_label(),
            tick: a.new_label(),
            main: a.new_label(),
            scenario,
            steps,
            lays,
            devices,
            tables,
        };
        self.kern = Some(kern);
        Ok(())
    }

    /// The routines the kernel needs at the start: each task's step and
    /// the scenario.
    pub fn k_roots(&self) -> Vec<usize> {
        let k = self.kern();
        let mut v = vec![k.scenario];
        v.extend(k.steps.iter().copied());
        v
    }

    // ----- the built-ins ---------------------------------------------------

    /// The connection a built-in's argument names: a connection parameter,
    /// named as the bakery names it.
    fn k_conn_of(&self, v: &V, span: Span) -> G<usize> {
        let name = match v {
            V::Slot(Slot::Local(k), _) => match self.current {
                Some(f) => self.ir.funcs[f].locals[*k as usize].name.norm.clone(),
                None => String::new(),
            },
            _ => {
                return Err(refuse(
                    span,
                    "a connection that isn't named by its parameter",
                ))
            }
        };
        self.kern()
            .tables
            .conns
            .iter()
            .position(|c| c.name == name)
            .ok_or_else(|| {
                refuse(
                    span,
                    format!("`{name}`, which is no connection of the system"),
                )
            })
    }

    /// `c.dropped()` (LN-504).
    pub(super) fn k_dropped(&mut self, slot: Slot, span: Span) -> G<()> {
        let i = self.k_conn_of(&V::Slot(slot, Sc::I64), span)?;
        let cw = self.kern().cw;
        self.a.data_address(R12, cw, CW * i as i64);
        self.a.ldr(R0, R12, CW_DROPPED);
        self.a.ldr(R1, R12, CW_DROPPED + 4);
        self.push_r0(Sc::I64);
        Ok(())
    }

    /// A concurrency built-in (`builtins::TASK_BUILTINS`).
    pub(super) fn k_builtin(&mut self, k: u8, argc: usize, at: u32, span: Span) -> G<()> {
        let name = crate::builtins::TASK_BUILTINS[k as usize];
        if self.kern.is_none() {
            return Err(unsupported(
                span,
                format!("`{name}`, which belongs to a program with tasks, outside its test program (LN-2005)"),
            ));
        }
        let args = self.pop_n(argc);
        let g = self.kern().g;
        match name {
            "release_time" => {
                self.a.data_address(R12, g, 0);
                self.a.ldr(R0, R12, NOW);
                self.a.ldr(R1, R12, NOW + 4);
                self.push_r0(Sc::I64);
            }
            "clock_time" => {
                // In the scenario, the clock is stopped at now; in a job,
                // the cycles counted, in units of the clock (LN-509).
                let (job, done) = (self.a.new_label(), self.a.new_label());
                self.a.data_address(R12, g, 0);
                self.a.ldr(R0, R12, IN_JOB);
                self.a.cmp_imm(R0, 0);
                self.a.bcond(Cond::Ne, job);
                self.a.ldr(R0, R12, NOW);
                self.a.ldr(R1, R12, NOW + 4);
                self.a.b(done);
                self.a.bind(job);
                let clock = self.kern().clock;
                self.a.cpsid_i();
                self.a.bl(clock);
                self.a.cpsie_i();
                let cpu = self.kern().cpu;
                self.a.mov32(R2, cpu as u32);
                self.a.mov32(R3, (cpu >> 32) as u32);
                self.a.bl(self.rt.udivmod64);
                self.a.bind(done);
                self.push_r0(Sc::I64);
            }
            "latest" => {
                let i = self.k_conn_of(&args[0].0, span)?;
                let (values, off, lay) = {
                    let k = self.kern();
                    (k.values, k.value_off[i], k.lays[i].clone())
                };
                match lay {
                    Lay::Sc(sc) => {
                        self.a.data_address(R12, values, off as i64);
                        self.load_elem(sc, R0, R1, R12, 0);
                        self.push_r0(sc);
                    }
                    lay => self.f.stack.push(V::Agg(Place::Static(values, off), lay)),
                }
            }
            "publish" | "send" => {
                let i = self.k_conn_of(&args[0].0, span)?;
                let lay = self.kern().lays[i].clone();
                let (v, d) = args[1].clone();
                let p = self.make_place(&lay);
                match &lay {
                    Lay::Sc(sc) => {
                        self.load(&v, d, R0, R1, span)?;
                        self.addr(R12, p, 0);
                        self.store_elem(*sc, R0, R1, R12, 0);
                    }
                    _ => self.store_into(&v, d, p, &lay, span, at)?,
                }
                self.addr(R0, p, 0);
                let l = if name == "publish" {
                    self.kern().publish[i]
                } else {
                    self.kern().send[i]
                };
                self.a.bl(l);
            }
            "received" => {
                let i = self.k_conn_of(&args[0].0, span)?;
                let lay = Lay::Null(Box::new(self.kern().lays[i].clone()));
                let p = self.make_place(&lay);
                self.addr(R0, p, 0);
                self.a.movw(R1, 0);
                let l = self.kern().take[i];
                self.a.bl(l);
                self.f.stack.push(V::Agg(p, lay));
            }
            "watch" => {
                let i = self.k_conn_of(&args[0].0, span)?;
                let cw = self.kern().cw;
                self.a.data_address(R12, cw, CW * i as i64);
                self.a.movw(R0, 1);
                self.a.str(R0, R12, CW_WATCHED);
            }
            "run_until" | "raise" | "overrun" => {
                let (v, d) = args[0].clone();
                self.load(&v, d, R0, R1, span)?;
                let k = self.kern();
                let l = match name {
                    "run_until" => k.run_until,
                    "raise" => k.raise,
                    _ => k.overrun,
                };
                self.a.bl(l);
            }
            "read_device" => {
                let i = self.k_conn_of(&args[0].0, span)?;
                let Some((address, bytes)) = self.kern().devices[i] else {
                    return Err(refuse(
                        span,
                        "`read_device` of a connection that is no register",
                    ));
                };
                let lay = Lay::Arr(Box::new(Lay::Sc(Sc::Bits(8))), vec![bytes as u64]);
                let p = self.make_place(&Lay::Sc(Sc::I64));
                device::read(&mut self.a, address, bytes, R0);
                self.addr(R12, p, 0);
                self.a.str(R0, R12, 0);
                self.f.stack.push(V::Agg(p, lay));
            }
            "write_device" => {
                let i = self.k_conn_of(&args[0].0, span)?;
                let Some((address, bytes)) = self.kern().devices[i] else {
                    return Err(refuse(
                        span,
                        "`write_device` of a connection that is no register",
                    ));
                };
                let (v, _) = args[1].clone();
                match &v {
                    V::Agg(p, _) => {
                        let p = *p;
                        self.addr(R12, p, 0);
                    }
                    _ => return Err(refuse(span, "`write_device` of this value")),
                }
                let size = match bytes {
                    1 => Size::B,
                    2 => Size::H,
                    _ => Size::W,
                };
                self.a.mem(true, size, R4, R12, 0);
                device::write(&mut self.a, address, bytes, R4);
                // Watched: written as the VM writes it, "(the device)"
                // after the scenario's.
                let (k_cw, k_g, buf) = {
                    let k = self.kern();
                    (k.cw, k.g, k.bufs[TRACE])
                };
                let skip = self.a.new_label();
                self.a.data_address(R12, k_cw, CW * i as i64);
                self.a.ldr(R0, R12, CW_WATCHED);
                self.a.cmp_imm(R0, 0);
                self.a.bcond(Cond::Eq, skip);
                self.k_redirect(Some(buf));
                self.a.data_address(R12, k_g, 0);
                self.a.ldr(R0, R12, NOW);
                self.a.ldr(R1, R12, NOW + 4);
                let name = self.kern().tables.conns[i].name.clone();
                self.k_stamp(&format!("{name} := "));
                self.a.mov(R0, R4);
                self.a.movw(R1, 0);
                self.a.movw(R2, (bytes * 2) as u16);
                self.a.bl(self.rt.out_hex);
                let job = self.a.new_label();
                self.a.data_address(R12, k_g, 0);
                self.a.ldr(R0, R12, IN_JOB);
                self.a.cmp_imm(R0, 0);
                self.a.bcond(Cond::Ne, job);
                self.k_text(" (the device)");
                self.a.bind(job);
                self.k_text("\n");
                self.k_redirect(None);
                self.a.bind(skip);
            }
            other => return Err(refuse(span, format!("`{other}`"))),
        }
        Ok(())
    }

    // ----- small pieces ----------------------------------------------------

    /// Output goes to kernel buffer `buf` (or the program's output).
    fn k_redirect(&mut self, buf: Option<u32>) {
        let state = self.rt.state;
        match buf {
            Some(b) => self.a.data_address(R0, b, 0),
            None => self.a.movw(R0, 0),
        }
        self.a.data_address(R12, state, 0);
        self.a.str(R0, R12, runtime::REDIRECT);
    }

    fn k_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let s = self.d.string(text.as_bytes());
        self.a.data_address(R0, s, 0);
        self.a.mov32(R1, text.len() as u32);
        self.a.bl(self.rt.out_bytes);
    }

    /// The time in r0:r1, its unit, `: `, then `text`.
    fn k_stamp(&mut self, text: &str) {
        self.a.bl(self.rt.out_i64);
        let unit = self.kern().tables.base.clone();
        self.k_text(&format!(" {unit}: {text}"));
    }

    /// The value of layout `lay` at `off` past the address in r4, as
    /// `Value::display` writes it; `choice` names the choice a choice
    /// member belongs to.
    fn k_show_at(&mut self, lay: &Lay, off: i64, choice: Option<&str>) {
        match lay {
            Lay::Sc(Sc::I64) => {
                self.load_elem(Sc::I64, R0, R1, R4, off);
                self.a.bl(self.rt.out_i64);
            }
            Lay::Sc(Sc::Flag) => {
                let (no, done) = (self.a.new_label(), self.a.new_label());
                self.a.mem(true, Size::B, R0, R4, off);
                self.a.cmp_imm(R0, 0);
                self.a.bcond(Cond::Eq, no);
                self.k_text("true");
                self.a.b(done);
                self.a.bind(no);
                self.k_text("false");
                self.a.bind(done);
            }
            Lay::Sc(Sc::Choice) => {
                let names: Vec<String> = self
                    .ir
                    .choices
                    .iter()
                    .find(|(n, _)| Some(n.norm.as_str()) == choice)
                    .map(|(_, ms)| ms.iter().map(|m| m.text.clone()).collect())
                    .unwrap_or_default();
                let done = self.a.new_label();
                for (k, name) in names.iter().enumerate() {
                    let next = self.a.new_label();
                    self.a.ldr(R0, R4, off);
                    self.a.mov32(R1, k as u32);
                    self.a.cmp(R0, R1);
                    self.a.bcond(Cond::Ne, next);
                    self.k_text(name);
                    self.a.b(done);
                    self.a.bind(next);
                }
                self.a.bind(done);
            }
            Lay::Sc(Sc::F32) => {
                self.a.ldr(R0, R4, off);
                self.a.movw(R1, 0);
                self.a.bl(self.rt.out_f32);
            }
            Lay::Sc(Sc::Bits(w)) => {
                self.load_elem(Sc::Bits(*w), R0, R1, R4, off);
                self.a.movw(R2, (*w / 4).max(1) as u16);
                self.a.bl(self.rt.out_hex);
            }
            Lay::Rec(r) => {
                let rt = self
                    .ir
                    .record_types
                    .iter()
                    .find(|t| t.name.norm == r.name)
                    .cloned();
                let Some(rt) = rt else { return };
                self.k_text(&format!("{} {{ ", rt.name.text));
                for (k, (fname, foff, flay)) in r.fields.iter().enumerate() {
                    let text = rt
                        .fields
                        .iter()
                        .find(|(n, _)| &n.norm == fname)
                        .map_or(fname.clone(), |(n, _)| n.text.clone());
                    let sep = if k > 0 { ", " } else { "" };
                    self.k_text(&format!("{sep}{text} := "));
                    let unit = crate::names::unit(fname).map(str::to_string);
                    self.k_show_at(flay, off + *foff as i64, unit.as_deref());
                }
                self.k_text(" }");
            }
            Lay::Sc(Sc::Char) => {
                self.k_addr(R0, R4, off);
                self.a.movw(R1, 1);
                self.a.bl(self.rt.out_bytes);
            }
            // Text shows its characters in use (LN-195).
            Lay::Text(_) => {
                self.k_addr(R0, R4, off + 8);
                self.a.ldr(R1, R4, off);
                self.a.bl(self.rt.out_bytes);
            }
            Lay::Arr(elem, dims) => self.k_show_array(elem, dims, off, choice),
            Lay::Null(inner) => {
                let (null, done) = (self.a.new_label(), self.a.new_label());
                self.a
                    .mem(true, Size::B, R0, R4, off + presence_at(inner) as i64);
                self.a.cmp_imm(R0, 0);
                self.a.bcond(Cond::Eq, null);
                self.k_show_at(inner, off, choice);
                self.a.b(done);
                self.a.bind(null);
                self.k_text("null");
                self.a.bind(done);
            }
        }
    }

    /// `rd` = `base` + `off`.
    fn k_addr(&mut self, rd: Reg, base: Reg, off: i64) {
        self.a.mov32(rd, off as u32);
        self.a.alu(Alu::Add, false, rd, base, rd);
    }

    /// An array as the VM shows it: `{1, 2, 3}`, each row of more
    /// dimensions in braces of its own, and a non-empty row of characters
    /// as its characters, all of them (LN-195).
    fn k_show_array(&mut self, elem: &Lay, dims: &[u64], off: i64, choice: Option<&str>) {
        let Some((&n, rest)) = dims.split_first() else {
            self.k_show_at(elem, off, choice);
            return;
        };
        if rest.is_empty() && n > 0 && matches!(elem, Lay::Sc(Sc::Char)) {
            self.k_addr(R0, R4, off);
            self.a.mov32(R1, n as u32);
            self.a.bl(self.rt.out_bytes);
            return;
        }
        let stride = rest.iter().product::<u64>() * elem.size();
        self.k_text("{");
        for k in 0..n {
            if k > 0 {
                self.k_text(", ");
            }
            self.k_show_array(elem, rest, off + (k * stride) as i64, choice);
        }
        self.k_text("}");
    }

    /// The choice connection `i`'s value belongs to, if it is a member.
    fn k_choice_of(&self, i: usize) -> Option<String> {
        match &self.kern().tys[i] {
            Type::Choice(n) => Some(n.to_string().to_ascii_lowercase()),
            _ => None,
        }
    }

    /// r0:r1 = r0:r1 + the 64-bit word at [base, off].
    fn k_add64_mem(&mut self, base: Reg, off: i64) {
        self.a.ldr(R2, base, off);
        self.a.ldr(R3, base, off + 4);
        self.a.alu(Alu::Add, true, R0, R0, R2);
        self.a.alu(Alu::Adc, false, R1, R1, R3);
    }

    fn k_imm64(&mut self, lo: Reg, hi: Reg, v: i64) {
        self.a.mov32(lo, v as u32);
        self.a.mov32(hi, (v >> 32) as u32);
    }

    /// Branch to `l` when lo:hi < the 64-bit word at [base, off], signed.
    fn k_blt_mem(&mut self, lo: Reg, hi: Reg, base: Reg, off: i64, l: Label) {
        self.a.ldr(R2, base, off);
        self.a.ldr(R3, base, off + 4);
        self.a.cmp(lo, R2);
        self.a.alu(Alu::Sbc, true, R12, hi, R3);
        self.a.bcond(Cond::Lt, l);
    }

    /// A fault, reported at the time in g's word `at` (LN-508): written to
    /// the faults buffer, and sent to the health step if there is one.
    fn k_report(&mut self, at: i64, kind: Fault, part: usize) -> G<()> {
        let (g, buf) = (self.kern().g, self.kern().bufs[FAULTS]);
        self.k_redirect(Some(buf));
        self.a.data_address(R12, g, 0);
        self.a.ldr(R0, R12, at);
        self.a.ldr(R1, R12, at + 4);
        let text = self.kern().tables.fault_text(kind, part);
        self.k_stamp(&text);
        self.k_redirect(None);
        let (Some(h), Some(Lay::Rec(r))) =
            (self.kern().tables.health, self.kern().fault_lay.clone())
        else {
            return Ok(());
        };
        // The health step isn't told of its own overrun (LN-2355): written,
        // not sent, or one that always overran would tell itself forever.
        let tables = &self.kern().tables;
        let own = tables
            .tasks
            .iter()
            .any(|t| t.on == Some(h) && t.part == part);
        if kind == Fault::Overrun && own {
            return Ok(());
        }
        let rec = self.kern().fault_rec;
        self.a.data_address(R11, rec, 0);
        for (fname, foff, _) in &r.fields {
            match fname.as_str() {
                "kind__task_fault_kind" => {
                    let k = match kind {
                        Fault::Overrun => 0,
                        Fault::Dropped => 1,
                        Fault::Early => 2,
                    };
                    self.a.movw(R0, k);
                    self.a.str(R0, R11, *foff as i64);
                }
                "source__task_part" => {
                    self.a.mov32(R0, part as u32);
                    self.a.str(R0, R11, *foff as i64);
                }
                _ => {
                    self.a.data_address(R12, g, 0);
                    self.a.ldr(R0, R12, at);
                    self.a.ldr(R1, R12, at + 4);
                    self.a.str(R0, R11, *foff as i64);
                    self.a.str(R1, R11, *foff as i64 + 4);
                }
            }
        }
        self.a.mov(R0, R11);
        let send = self.kern().send[h];
        self.a.bl(send);
        Ok(())
    }

    /// Stop the program with a message (a queue of the kernel ran out).
    fn k_stop(&mut self, code: &str, msg: &str) {
        let state = self.rt.state;
        self.k_redirect(None);
        // What the program wrote so far goes to its output first.
        self.a.bl(self.rt.flush);
        self.a.data_address(R12, state, 0);
        self.a.ldr(R0, R12, runtime::STDERR_HANDLE);
        self.a.str(R0, R12, runtime::HANDLE_AT);
        self.k_text(&format!("error[{code}]: {msg}\n"));
        self.a.bl(self.rt.flush);
        self.a.movw(R0, 70);
        self.a.b(self.rt.exit);
    }

    // ----- the routines ----------------------------------------------------

    /// Emit the kernel: every routine the built-ins call, the instant, the
    /// SysTick handler, and `main`, which starts the kernel and calls the
    /// scenario.
    pub fn k_emit(&mut self) -> G<()> {
        for i in 0..self.kern().tables.conns.len() {
            self.k_conn_routines(i)?;
        }
        self.k_emit_clock();
        self.k_emit_flush();
        self.k_emit_raise()?;
        self.k_emit_overrun();
        self.k_emit_tick();
        self.k_emit_run_until()?;
        self.k_emit_main()?;
        Ok(())
    }

    /// Connection `i`'s routines: `show(r0)`, `publish(r0)`, `send(r0)`,
    /// `take(r0)` (a nullable value), each given the value's address.
    fn k_conn_routines(&mut self, i: usize) -> G<()> {
        let k = self.kern();
        let lay = k.lays[i].clone();
        let size = lay.size().div_ceil(8) * 8;
        let (g, cw, values, rings, pend, pend_size) =
            (k.g, k.cw, k.values, k.rings, k.pend, k.pend_size);
        let value_off = k.value_off[i] as i64;
        let ring_off = k.ring_off[i] as i64;
        let cap = k.tables.conns[i].capacity as u32;
        let name = k.tables.conns[i].name.clone();
        let part = k.tables.conns[i].part.unwrap_or(0);
        let is_health = k.tables.health == Some(i);
        let (show, publish, send, take) = (k.show[i], k.publish[i], k.send[i], k.take[i]);
        let (svc_enter, svc_leave) = (k.svc_enter, k.svc_leave);
        let bufs = k.bufs;
        let choice = self.k_choice_of(i);

        // show(r0 = the value's address).
        self.a.bind(show);
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.a.mov(R4, R0);
        self.k_show_at(&lay, 0, choice.as_deref());
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);

        // publish(r0): in a job, waits for the job's deadline (LN-503);
        // from the scenario, the world outside, seen at once.
        self.a.bind(publish);
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.a.mov(R4, R0);
        self.a.mov(R8, R1);
        self.a.bl(svc_enter);
        self.a.mov(R1, R8);
        self.a.data_address(R5, g, 0);
        let (outside, done, room) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.ldr(R0, R5, IN_JOB);
        self.a.cmp_imm(R0, 0);
        self.a.bcond(Cond::Eq, outside);
        self.a.ldr(R6, R5, PEND_N);
        self.a.mov32(R0, PEND_CAP);
        self.a.cmp(R6, R0);
        self.a.bcond(Cond::Cc, room);
        self.k_stop(
            "L1080",
            "the kernel's queue of publications waiting for their deadlines is full (LN-2245)",
        );
        self.a.bind(room);
        self.a.mov32(R0, pend_size);
        self.a.mul(R7, R6, R0);
        self.a.data_address(R0, pend, 0);
        self.a.alu(Alu::Add, false, R7, R7, R0);
        self.a.ldr(R0, R5, NOW);
        self.a.ldr(R1, R5, NOW + 4);
        self.k_add64_mem(R5, DEADLINE);
        self.a.str(R0, R7, 0);
        self.a.str(R1, R7, 4);
        self.a.mov32(R0, i as u32);
        self.a.str(R0, R7, 8);
        self.a.addw(R0, R7, 16);
        self.a.mov(R1, R4);
        self.a.mov32(R2, size as u32);
        self.a.bl(self.rt.copy);
        self.a.addw(R6, R6, 1);
        self.a.str(R6, R5, PEND_N);
        self.a.b(done);
        self.a.bind(outside);
        let unwatched = self.a.new_label();
        self.a.data_address(R12, cw, CW * i as i64);
        self.a.ldr(R0, R12, CW_WATCHED);
        self.a.cmp_imm(R0, 0);
        self.a.bcond(Cond::Eq, unwatched);
        self.k_redirect(Some(bufs[TRACE]));
        self.a.ldr(R0, R5, NOW);
        self.a.ldr(R1, R5, NOW + 4);
        self.k_stamp(&format!("{name} := "));
        self.a.mov(R0, R4);
        self.a.bl(show);
        self.k_text("\n");
        self.k_redirect(None);
        self.a.bind(unwatched);
        self.a.data_address(R0, values, value_off);
        self.a.mov(R1, R4);
        self.a.mov32(R2, size as u32);
        self.a.bl(self.rt.copy);
        self.a.bind(done);
        self.a.bl(svc_leave);
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);

        // send(r0): delivered at once; a full channel drops its oldest
        // item and counts it, its first drop a fault (LN-504).
        self.a.bind(send);
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.a.mov(R4, R0);
        self.a.mov(R8, R1);
        self.a.bl(svc_enter);
        self.a.mov(R1, R8);
        self.a.data_address(R5, g, 0);
        self.a.data_address(R6, cw, CW * i as i64);
        if self.kern().tables.conns[i].kind == ConnKind::Channel {
            let unwatched = self.a.new_label();
            self.a.ldr(R0, R6, CW_WATCHED);
            self.a.cmp_imm(R0, 0);
            self.a.bcond(Cond::Eq, unwatched);
            self.k_redirect(Some(bufs[SENT]));
            self.a.ldr(R0, R5, NOW);
            self.a.ldr(R1, R5, NOW + 4);
            self.k_stamp(&format!("{name} <- "));
            self.a.mov(R0, R4);
            self.a.bl(show);
            self.k_text("\n");
            self.k_redirect(None);
            self.a.bind(unwatched);
            let fits = self.a.new_label();
            self.a.ldr(R7, R6, CW_COUNT);
            self.a.mov32(R0, cap);
            self.a.cmp(R7, R0);
            self.a.bcond(Cond::Cc, fits);
            // Full: the oldest goes.
            let wrapped = self.a.new_label();
            self.a.ldr(R1, R6, CW_HEAD);
            self.a.addw(R1, R1, 1);
            self.a.cmp(R1, R0);
            self.a.bcond(Cond::Cc, wrapped);
            self.a.movw(R1, 0);
            self.a.bind(wrapped);
            self.a.str(R1, R6, CW_HEAD);
            self.a.subw(R7, R7, 1);
            self.a.str(R7, R6, CW_COUNT);
            self.a.ldr(R0, R6, CW_DROPPED);
            self.a.ldr(R1, R6, CW_DROPPED + 4);
            self.a.alu_imm(Alu::Add, true, R0, R0, 1);
            self.a.alu_imm(Alu::Adc, false, R1, R1, 0);
            self.a.str(R0, R6, CW_DROPPED);
            self.a.str(R1, R6, CW_DROPPED + 4);
            if !is_health {
                let later = self.a.new_label();
                self.a.cmp_imm(R0, 1);
                self.a.bcond(Cond::Ne, later);
                self.a.cmp_imm(R1, 0);
                self.a.bcond(Cond::Ne, later);
                self.k_report(NOW, Fault::Dropped, part)?;
                self.a.data_address(R6, cw, CW * i as i64);
                self.a.bind(later);
            }
            self.a.bind(fits);
            // The new item at (head + count) mod capacity.
            let inside = self.a.new_label();
            self.a.ldr(R7, R6, CW_COUNT);
            self.a.ldr(R1, R6, CW_HEAD);
            self.a.alu(Alu::Add, false, R1, R1, R7);
            self.a.mov32(R0, cap);
            self.a.cmp(R1, R0);
            self.a.bcond(Cond::Cc, inside);
            self.a.alu(Alu::Sub, false, R1, R1, R0);
            self.a.bind(inside);
            self.a.mov32(R0, size as u32);
            self.a.mul(R1, R1, R0);
            self.a.data_address(R0, rings, ring_off);
            self.a.alu(Alu::Add, false, R0, R0, R1);
            self.a.mov(R1, R4);
            self.a.mov32(R2, size as u32);
            self.a.bl(self.rt.copy);
            self.a.addw(R7, R7, 1);
            self.a.str(R7, R6, CW_COUNT);
        }
        self.a.bl(svc_leave);
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);

        // take(r0 = a nullable value's address, r1 = 1 for the value
        // alone): the oldest item, or null.
        self.a.bind(take);
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.a.mov(R4, R0);
        self.a.mov(R8, R1);
        self.a.bl(svc_enter);
        self.a.mov(R1, R8);
        self.a.mov(R8, R1);
        self.a.data_address(R6, cw, CW * i as i64);
        let presence = match &lay {
            Lay::Sc(_) => 8,
            l => l.size().div_ceil(8) * 8,
        };
        let null_size = presence + 8;
        // All zeros: null, and the value's bytes clear.
        let (zero, zeroed, empty, end) = (
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
        );
        self.a.movw(R0, 0);
        self.a.movw(R1, 0);
        self.a.bind(zero);
        self.a.mov32(R2, null_size as u32);
        self.a.cmp(R1, R2);
        self.a.bcond(Cond::Cs, zeroed);
        self.a.mem_reg(false, Size::B, R0, R4, R1, 0);
        self.a.addw(R1, R1, 1);
        self.a.b(zero);
        self.a.bind(zeroed);
        if self.kern().tables.conns[i].kind == ConnKind::Channel {
            self.a.ldr(R7, R6, CW_COUNT);
            self.a.cmp_imm(R7, 0);
            self.a.bcond(Cond::Eq, empty);
            self.a.ldr(R1, R6, CW_HEAD);
            self.a.mov32(R0, size as u32);
            self.a.mul(R1, R1, R0);
            self.a.data_address(R0, rings, ring_off);
            self.a.alu(Alu::Add, false, R1, R0, R1);
            self.a.mov(R0, R4);
            self.a.mov32(R2, lay.size() as u32);
            self.a.bl(self.rt.copy);
            let notalone = self.a.new_label();
            self.a.cmp_imm(R8, 0);
            self.a.bcond(Cond::Ne, notalone);
            self.a.movw(R0, 1);
            self.a.mem(false, Size::B, R0, R4, presence as i64);
            self.a.bind(notalone);
            let wrapped = self.a.new_label();
            self.a.ldr(R1, R6, CW_HEAD);
            self.a.addw(R1, R1, 1);
            self.a.mov32(R0, cap);
            self.a.cmp(R1, R0);
            self.a.bcond(Cond::Cc, wrapped);
            self.a.movw(R1, 0);
            self.a.bind(wrapped);
            self.a.str(R1, R6, CW_HEAD);
            self.a.subw(R7, R7, 1);
            self.a.str(R7, R6, CW_COUNT);
        }
        self.a.bind(empty);
        self.a.bind(end);
        self.a.bl(svc_leave);
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);
        Ok(())
    }

    /// `clock() -> r0:r1`: the cycles counted since start-up (interrupts
    /// off); `program(r0 = cycles)`: SysTick set to fire after that many,
    /// at most 2^24. Only r0 to r3 and r12 change.
    fn k_emit_clock(&mut self) {
        let (g, clock, program) = (self.kern().g, self.kern().clock, self.kern().program);
        self.a.bind(clock);
        self.a.name_label(clock, "oven_clock");
        let stopped = self.a.new_label();
        self.a.data_address(R12, g, 0);
        self.a.ldr(R0, R12, BASE);
        self.a.ldr(R1, R12, BASE + 4);
        self.a.mov32(R3, SYST_CSR);
        self.a.ldr(R2, R3, 0);
        self.a.alu_imm(Alu::And, true, R2, R2, 1);
        self.a.bcond(Cond::Eq, stopped);
        // BASE + (PERIOD - 1 - VAL).
        self.a.ldr(R2, R3, 8);
        self.a.ldr(R3, R12, PERIOD);
        self.a.alu(Alu::Sub, false, R3, R3, R2);
        self.a.alu_imm(Alu::Sub, false, R3, R3, 1);
        self.a.alu(Alu::Add, true, R0, R0, R3);
        self.a.alu_imm(Alu::Adc, false, R1, R1, 0);
        self.a.bind(stopped);
        self.a.bx(LR);

        self.a.bind(program);
        self.a.name_label(program, "oven_program");
        let (small, big) = (self.a.new_label(), self.a.new_label());
        self.a.mov32(R1, SYST_SPAN);
        self.a.cmp(R0, R1);
        self.a.bcond(Cond::Ls, small);
        self.a.mov(R0, R1);
        self.a.bind(small);
        self.a.cmp_imm(R0, 2);
        self.a.bcond(Cond::Cs, big);
        self.a.movw(R0, 2);
        self.a.bind(big);
        self.a.data_address(R12, g, 0);
        self.a.str(R0, R12, PERIOD);
        self.a.mov32(R3, SYST_CSR);
        self.a.movw(R2, 0);
        self.a.str(R2, R3, 0);
        self.a.alu_imm(Alu::Sub, false, R0, R0, 1);
        self.a.str(R0, R3, 4);
        self.a.str(R2, R3, 8);
        self.a.movw(R2, 7);
        self.a.str(R2, R3, 0);
        self.a.bx(LR);

        // idle(): wait for SysTick with interrupts off, then let it in.
        // `wfi` wakes on a pending interrupt even while PRIMASK masks it;
        // `cpsie` then takes it, and the handler returns to `oven_wake`.
        let idle = self.kern().idle;
        self.a.bind(idle);
        self.a.name_label(idle, "oven_idle");
        self.a.wfi();
        self.a.cpsie_i();
        let wake = self.a.new_label();
        self.a.bind(wake);
        self.a.name_label(wake, "oven_wake");
        self.a.nop();
        self.a.cpsid_i();
        self.a.bx(LR);

        // svc_enter(): a kernel service called from a running job (one
        // with its budget timer set) is not the job's time and can't be
        // stopped half done: interrupts off and the clock stopped, the
        // cycles so far counted (a wrap SysTick had not yet told, by
        // COUNTFLAG, too, its pending exception cleared). Nested calls
        // count their depth. Keeps every register but r0 to r3 and r12.
        let (enter, leave) = (self.kern().svc_enter, self.kern().svc_leave);
        self.a.bind(enter);
        self.a.name_label(enter, "oven_svc_enter");
        let (outer, done_e) = (self.a.new_label(), self.a.new_label());
        self.a.data_address(R12, g, 0);
        self.a.ldr(R0, R12, JOB_ACTIVE);
        self.a.cmp_imm(R0, 0);
        self.a.bcond(Cond::Eq, done_e);
        self.a.cpsid_i();
        self.a.ldr(R0, R12, SVC);
        self.a.addw(R1, R0, 1);
        self.a.str(R1, R12, SVC);
        self.a.cmp_imm(R0, 0);
        self.a.bcond(Cond::Eq, outer);
        self.a.bx(LR);
        self.a.bind(outer);
        let (running, nowrap) = (self.a.new_label(), self.a.new_label());
        self.a.mov32(R3, SYST_CSR);
        self.a.ldr(R2, R3, 0);
        self.a.alu_imm(Alu::And, true, R0, R2, 1);
        self.a.bcond(Cond::Ne, running);
        self.a.bx(LR);
        self.a.bind(running);
        // BASE += PERIOD - 1 - VAL, and PERIOD more if it wrapped.
        self.a.ldr(R1, R3, 8);
        self.a.ldr(R0, R12, PERIOD);
        self.a.alu(Alu::Sub, false, R1, R0, R1);
        self.a.alu_imm(Alu::Sub, false, R1, R1, 1);
        self.a.mov32(R0, 1 << 16);
        self.a.tst(R2, R0);
        self.a.bcond(Cond::Eq, nowrap);
        self.a.ldr(R0, R12, PERIOD);
        self.a.alu(Alu::Add, false, R1, R1, R0);
        self.a.bind(nowrap);
        self.a.ldr(R0, R12, BASE);
        self.a.ldr(R2, R12, BASE + 4);
        self.a.alu(Alu::Add, true, R0, R0, R1);
        self.a.alu_imm(Alu::Adc, false, R2, R2, 0);
        self.a.str(R0, R12, BASE);
        self.a.str(R2, R12, BASE + 4);
        self.a.movw(R0, 0);
        self.a.str(R0, R3, 0);
        self.a.mov32(R3, ICSR);
        self.a.mov32(R0, 1 << 25);
        self.a.str(R0, R3, 0);
        self.a.bind(done_e);
        self.a.bx(LR);

        // svc_leave(): the outermost service done: SysTick set to what is
        // left of the budget, interrupts on.
        self.a.bind(leave);
        self.a.name_label(leave, "oven_svc_leave");
        let (last, done_l, left) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.data_address(R12, g, 0);
        self.a.ldr(R0, R12, SVC);
        self.a.cmp_imm(R0, 0);
        self.a.bcond(Cond::Eq, done_l);
        self.a.subw(R0, R0, 1);
        self.a.str(R0, R12, SVC);
        self.a.cmp_imm(R0, 0);
        self.a.bcond(Cond::Eq, last);
        self.a.bx(LR);
        self.a.bind(last);
        self.a.ldr(R0, R12, BUDGET_END);
        self.a.ldr(R1, R12, BUDGET_END + 4);
        self.a.ldr(R2, R12, BASE);
        self.a.ldr(R3, R12, BASE + 4);
        self.a.alu(Alu::Sub, true, R0, R0, R2);
        self.a.alu(Alu::Sbc, true, R1, R1, R3);
        // Nothing left (it ran out inside the service): fire at once.
        self.a.bcond(Cond::Ge, left);
        self.a.movw(R0, 2);
        self.a.movw(R1, 0);
        self.a.bind(left);
        let fits = self.a.new_label();
        self.a.cmp_imm(R1, 0);
        self.a.bcond(Cond::Eq, fits);
        self.a.mov32(R0, SYST_SPAN);
        self.a.bind(fits);
        self.a.push(&[R4, LR]);
        self.a.bl(program);
        self.a.pop(&[R4, LR]);
        self.a.cpsie_i();
        self.a.bind(done_l);
        self.a.bx(LR);
    }

    /// `flush()`: the buffers, in the VM's order: what became visible,
    /// the faults, then what was sent (`tasks::run::flush`).
    fn k_emit_flush(&mut self) {
        let (flush, bufs) = (self.kern().flush, self.kern().bufs);
        self.a.bind(flush);
        self.a.name_label(flush, "oven_flush");
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.k_redirect(None);
        for b in bufs {
            let empty = self.a.new_label();
            self.a.data_address(R4, b, 0);
            self.a.ldr(R1, R4, 0);
            self.a.cmp_imm(R1, 0);
            self.a.bcond(Cond::Eq, empty);
            self.a.addw(R0, R4, 8);
            self.a.bl(self.rt.out_bytes);
            self.a.movw(R0, 0);
            self.a.str(R0, R4, 0);
            self.a.bind(empty);
        }
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);
    }

    /// `raise(r0 = a member of task_part)`: an interrupt raised; raised
    /// again while one waits, a fault (LN-1267).
    fn k_emit_raise(&mut self) -> G<()> {
        let (raise, tw) = (self.kern().raise, self.kern().tw);
        self.a.bind(raise);
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.a.mov(R4, R0);
        let done = self.a.new_label();
        let tasks = self.kern().tables.tasks.clone();
        for (k, t) in tasks.iter().enumerate() {
            if t.kind != Kind::Interrupt {
                continue;
            }
            let next = self.a.new_label();
            self.a.mov32(R0, t.part as u32);
            self.a.cmp(R4, R0);
            self.a.bcond(Cond::Ne, next);
            let fresh = self.a.new_label();
            self.a.data_address(R5, tw, TW * k as i64);
            self.a.ldr(R0, R5, TW_RAISED);
            self.a.cmp_imm(R0, 0);
            self.a.bcond(Cond::Eq, fresh);
            self.k_report(NOW, Fault::Early, t.part)?;
            self.a.bind(fresh);
            self.a.data_address(R5, tw, TW * k as i64);
            self.a.movw(R0, 1);
            self.a.str(R0, R5, TW_RAISED);
            self.a.b(done);
            self.a.bind(next);
        }
        self.a.bind(done);
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);
        Ok(())
    }

    /// `overrun(r0 = a member of task_part)`: the task's next job, released
    /// now or later, is made to run past its budget (LN-508).
    fn k_emit_overrun(&mut self) {
        let (overrun, tw, ov, g) = (
            self.kern().overrun,
            self.kern().tw,
            self.kern().ov,
            self.kern().g,
        );
        self.a.bind(overrun);
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.a.mov(R4, R0);
        let done = self.a.new_label();
        let tasks = self.kern().tables.tasks.clone();
        for (k, t) in tasks.iter().enumerate() {
            let next = self.a.new_label();
            self.a.mov32(R0, t.part as u32);
            self.a.cmp(R4, R0);
            self.a.bcond(Cond::Ne, next);
            let room = self.a.new_label();
            self.a.data_address(R5, tw, TW * k as i64);
            self.a.ldr(R6, R5, TW_OVN);
            self.a.cmp_imm(R6, OV_CAP as u8);
            self.a.bcond(Cond::Cc, room);
            self.k_stop("L1082", "too many overruns asked for ahead (LN-2245)");
            self.a.bind(room);
            self.a.data_address(R7, ov, 8 * (OV_CAP * k as u32) as i64);
            self.a.shift_imm(Shift::Lsl, false, R0, R6, 3);
            self.a.alu(Alu::Add, false, R7, R7, R0);
            self.a.data_address(R12, g, 0);
            self.a.ldr(R0, R12, NOW);
            self.a.ldr(R1, R12, NOW + 4);
            self.a.str(R0, R7, 0);
            self.a.str(R1, R7, 4);
            self.a.addw(R6, R6, 1);
            self.a.str(R6, R5, TW_OVN);
            self.a.b(done);
            self.a.bind(next);
        }
        self.a.bind(done);
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);
    }

    /// The SysTick handler: the cycles of the period that ended counted,
    /// SysTick stopped, and the running job's budget checked; a job past
    /// it is stopped (LN-508): the handler returns, through a frame it
    /// builds at the stack pointer saved before the job, to the kernel's
    /// path for a stopped job. Uses only the registers the exception saved.
    fn k_emit_tick(&mut self) {
        let (tick, g, program) = (self.kern().tick, self.kern().g, self.kern().program);
        self.a.bind(tick);
        self.a.name_label(tick, "oven_systick");
        let (ret, over) = (self.a.new_label(), self.a.new_label());
        self.a.data_address(R12, g, 0);
        self.a.ldr(R0, R12, BASE);
        self.a.ldr(R1, R12, BASE + 4);
        self.a.ldr(R2, R12, PERIOD);
        self.a.alu(Alu::Add, true, R0, R0, R2);
        self.a.alu_imm(Alu::Adc, false, R1, R1, 0);
        self.a.str(R0, R12, BASE);
        self.a.str(R1, R12, BASE + 4);
        self.a.mov32(R3, SYST_CSR);
        self.a.movw(R2, 0);
        self.a.str(R2, R3, 0);
        self.a.ldr(R2, R12, JOB_ACTIVE);
        self.a.cmp_imm(R2, 0);
        self.a.bcond(Cond::Eq, ret);
        // BUDGET_END - BASE, the cycles left.
        self.a.ldr(R2, R12, BUDGET_END);
        self.a.ldr(R3, R12, BUDGET_END + 4);
        self.a.alu(Alu::Sub, true, R2, R2, R0);
        self.a.alu(Alu::Sbc, true, R3, R3, R1);
        self.a.bcond(Cond::Lt, over);
        self.a.alu(Alu::Orr, true, R0, R2, R3);
        self.a.bcond(Cond::Eq, over);
        // More than 2^24 left: SysTick's longest, and again.
        let few = self.a.new_label();
        self.a.cmp_imm(R3, 0);
        self.a.mov(R0, R2);
        self.a.bcond(Cond::Eq, few);
        self.a.mov32(R0, SYST_SPAN);
        self.a.bind(few);
        // `program` keeps lr? It is a leaf using r0 to r3 and r12: call it
        // with lr saved in r1's place.
        self.a.mov(R1, LR);
        self.a.push(&[R1, LR]);
        self.a.bl(program);
        self.a.pop(&[R1, LR]);
        self.a.b(ret);
        self.a.bind(over);
        self.a.data_address(R12, g, 0);
        self.a.movw(R0, 0);
        self.a.str(R0, R12, JOB_ACTIVE);
        // The frame: r0 to r3, r12, lr, the stopped path, xPSR (Thumb).
        self.a.ldr(R1, R12, JOB_SP);
        self.a.subw(R1, R1, 32);
        for k in 0..6 {
            self.a.str(R0, R1, 4 * k);
        }
        self.a.ldr(R2, R12, STOP_PC);
        self.a.movw(R3, 1);
        self.a.alu(Alu::Bic, false, R2, R2, R3);
        self.a.str(R2, R1, 24);
        self.a.mov32(R2, 0x0100_0000);
        self.a.str(R2, R1, 28);
        self.a.mov(SP, R1);
        self.a.bind(ret);
        self.a.name_label(ret, "oven_systick_return");
        self.a.bx(LR);
    }

    /// `run_until(r0:r1 = t)`: every instant before `t`, each at its time
    /// on SysTick, then the clock stopped at `t` for the scenario.
    fn k_emit_run_until(&mut self) -> G<()> {
        let (run_until, g, clock, program, idle, flush, cpu) = {
            let k = self.kern();
            (k.run_until, k.g, k.clock, k.program, k.idle, k.flush, k.cpu)
        };
        self.a.bind(run_until);
        self.a.name_label(run_until, "oven_run_until");
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.a.data_address(R5, g, 0);
        self.a.str(R0, R5, UNTIL);
        self.a.str(R1, R5, UNTIL + 4);
        // A time before now is L0291, as on the VM.
        let later = self.a.new_label();
        self.a.ldr(R2, R5, T);
        self.a.ldr(R3, R5, T + 4);
        self.a.cmp(R0, R2);
        self.a.alu(Alu::Sbc, true, R12, R1, R3);
        self.a.bcond(Cond::Ge, later);
        self.k_stop("L0291", "`run_until` to a time before now");
        self.a.bind(later);
        let (top, end) = (self.a.new_label(), self.a.new_label());
        self.a.bind(top);
        self.a.data_address(R5, g, 0);
        self.a.ldr(R0, R5, T);
        self.a.ldr(R1, R5, T + 4);
        // t >= until: done.
        let go = self.a.new_label();
        self.k_blt_mem(R0, R1, R5, UNTIL, go);
        self.a.b(end);
        self.a.bind(go);
        // Wait for the clock to reach t * cpu cycles.
        self.a.mov32(R2, cpu as u32);
        self.a.umull(R6, R7, R0, R2);
        self.a.mla(R7, R1, R2, R7);
        self.a.str(R6, R5, TARGET);
        self.a.str(R7, R5, TARGET + 4);
        let (wait, arrived) = (self.a.new_label(), self.a.new_label());
        self.a.bind(wait);
        self.a.bl(clock);
        self.a.data_address(R5, g, 0);
        self.a.ldr(R2, R5, TARGET);
        self.a.ldr(R3, R5, TARGET + 4);
        // left = target - clock; arrived if left <= 0.
        self.a.alu(Alu::Sub, true, R2, R2, R0);
        self.a.alu(Alu::Sbc, true, R3, R3, R1);
        self.a.bcond(Cond::Lt, arrived);
        self.a.alu(Alu::Orr, true, R12, R2, R3);
        self.a.bcond(Cond::Eq, arrived);
        let few = self.a.new_label();
        self.a.mov(R0, R2);
        self.a.cmp_imm(R3, 0);
        self.a.bcond(Cond::Eq, few);
        self.a.mov32(R0, SYST_SPAN);
        self.a.bind(few);
        self.a.bl(program);
        self.a.bl(idle);
        self.a.b(wait);
        self.a.bind(arrived);
        // The instant at t: now = t.
        self.a.data_address(R5, g, 0);
        self.a.ldr(R0, R5, T);
        self.a.ldr(R1, R5, T + 4);
        self.a.str(R0, R5, NOW);
        self.a.str(R1, R5, NOW + 4);
        self.k_emit_due()?;
        self.a.bl(flush);
        self.k_emit_release()?;
        self.k_emit_next();
        self.a.b(top);
        self.a.bind(end);
        // The clock stops at until, for the scenario.
        self.a.data_address(R5, g, 0);
        self.a.mov32(R3, SYST_CSR);
        self.a.movw(R2, 0);
        self.a.str(R2, R3, 0);
        self.a.ldr(R0, R5, UNTIL);
        self.a.ldr(R1, R5, UNTIL + 4);
        self.a.str(R0, R5, T);
        self.a.str(R1, R5, T + 4);
        self.a.str(R0, R5, NOW);
        self.a.str(R1, R5, NOW + 4);
        self.a.mov32(R2, cpu as u32);
        self.a.umull(R6, R7, R0, R2);
        self.a.mla(R7, R1, R2, R7);
        // The clock never goes back: a job that ran past `until` leaves
        // it later.
        let behind = self.a.new_label();
        self.a.ldr(R2, R5, BASE);
        self.a.ldr(R3, R5, BASE + 4);
        self.a.cmp(R6, R2);
        self.a.alu(Alu::Sbc, true, R12, R7, R3);
        self.a.bcond(Cond::Lt, behind);
        self.a.str(R6, R5, BASE);
        self.a.str(R7, R5, BASE + 4);
        self.a.bind(behind);
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);
        Ok(())
    }

    /// The first half of an instant at NOW: the publications whose
    /// deadline has come, in the order they were made, then the faults of
    /// jobs stopped at their budget (`tasks::run::due`).
    fn k_emit_due(&mut self) -> G<()> {
        let (g, pend, pend_size, tw) = {
            let k = self.kern();
            (k.g, k.pend, k.pend_size, k.tw)
        };
        // r6: the entry read, r7: the entry kept, r8: entries left.
        self.a.data_address(R5, g, 0);
        self.a.data_address(R6, pend, 0);
        self.a.mov(R7, R6);
        self.a.ldr(R8, R5, PEND_N);
        self.a.movw(R9, 0);
        let (top, done, keep, next) = (
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
        );
        self.a.bind(top);
        self.a.cmp_imm(R8, 0);
        self.a.bcond(Cond::Eq, done);
        // due > now: kept.
        self.a.data_address(R5, g, 0);
        self.a.ldr(R0, R5, NOW);
        self.a.ldr(R1, R5, NOW + 4);
        self.k_blt_mem(R0, R1, R6, 0, keep);
        // Visible now: per connection.
        self.a.ldr(R10, R6, 8);
        let n = self.kern().tables.conns.len();
        for i in 0..n {
            let other = self.a.new_label();
            self.a.mov32(R0, i as u32);
            self.a.cmp(R10, R0);
            self.a.bcond(Cond::Ne, other);
            self.k_visible(i);
            self.a.b(next);
            self.a.bind(other);
        }
        self.a.b(next);
        self.a.bind(keep);
        // Kept: moved down to r7.
        let same = self.a.new_label();
        self.a.cmp(R6, R7);
        self.a.bcond(Cond::Eq, same);
        self.a.mov(R0, R7);
        self.a.mov(R1, R6);
        self.a.mov32(R2, pend_size);
        self.a.bl(self.rt.copy);
        self.a.bind(same);
        self.a.addw(R7, R7, pend_size as u16);
        self.a.addw(R9, R9, 1);
        self.a.bind(next);
        self.a.addw(R6, R6, pend_size as u16);
        self.a.subw(R8, R8, 1);
        self.a.b(top);
        self.a.bind(done);
        self.a.data_address(R5, g, 0);
        self.a.str(R9, R5, PEND_N);
        // Jobs stopped at their budget, reported now, in task order.
        let tasks = self.kern().tables.tasks.clone();
        for (k, t) in tasks.iter().enumerate() {
            let skip = self.a.new_label();
            self.a.data_address(R5, g, 0);
            self.a.data_address(R4, tw, TW * k as i64);
            self.a.ldr(R0, R5, NOW);
            self.a.ldr(R1, R5, NOW + 4);
            self.k_blt_mem(R0, R1, R4, TW_LATE, skip);
            self.k_imm64(R0, R1, NEVER);
            self.a.str(R0, R4, TW_LATE);
            self.a.str(R1, R4, TW_LATE + 4);
            self.k_report(NOW, Fault::Overrun, t.part)?;
            self.a.bind(skip);
        }
        Ok(())
    }

    /// The publication at r6 (of connection `i`) becomes visible now.
    /// Keeps r6 to r9.
    fn k_visible(&mut self, i: usize) {
        let k = self.kern();
        let (g, cw, values, off, show, buf, name, size) = (
            k.g,
            k.cw,
            k.values,
            k.value_off[i] as i64,
            k.show[i],
            k.bufs[TRACE],
            k.tables.conns[i].name.clone(),
            k.lays[i].size().div_ceil(8) * 8,
        );
        let unwatched = self.a.new_label();
        self.a.data_address(R12, cw, CW * i as i64);
        self.a.ldr(R0, R12, CW_WATCHED);
        self.a.cmp_imm(R0, 0);
        self.a.bcond(Cond::Eq, unwatched);
        self.k_redirect(Some(buf));
        self.a.data_address(R5, g, 0);
        self.a.ldr(R0, R5, NOW);
        self.a.ldr(R1, R5, NOW + 4);
        self.k_stamp(&format!("{name} := "));
        self.a.addw(R0, R6, 16);
        self.a.bl(show);
        self.k_text("\n");
        self.k_redirect(None);
        self.a.bind(unwatched);
        self.a.data_address(R0, values, off);
        self.a.addw(R1, R6, 16);
        self.a.mov32(R2, size as u32);
        self.a.bl(self.rt.copy);
    }

    /// The second half of an instant at NOW: every job released now, run
    /// to its end, highest priority first, what is ready read again after
    /// each (`tasks::run::release`).
    fn k_emit_release(&mut self) -> G<()> {
        let (g, tw, cw, flush) = {
            let k = self.kern();
            (k.g, k.tw, k.cw, k.flush)
        };
        let tasks = self.kern().tables.tasks.clone();
        let order = self.kern().tables.order.clone();
        for k in 0..tasks.len() {
            self.a.data_address(R4, tw, TW * k as i64);
            self.a.movw(R0, 0);
            self.a.str(R0, R4, TW_RAN);
        }
        let (again, none) = (self.a.new_label(), self.a.new_label());
        self.a.bind(again);
        for &k in &order {
            let t = &tasks[k];
            let not = self.a.new_label();
            self.a.data_address(R4, tw, TW * k as i64);
            self.a.data_address(R5, g, 0);
            self.a.ldr(R0, R4, TW_RAN);
            self.a.cmp_imm(R0, 0);
            self.a.bcond(Cond::Ne, not);
            match t.kind {
                Kind::Periodic => {
                    // next == now
                    self.a.ldr(R0, R4, TW_NEXT);
                    self.a.ldr(R1, R4, TW_NEXT + 4);
                    self.a.ldr(R2, R5, NOW);
                    self.a.ldr(R3, R5, NOW + 4);
                    self.a.cmp(R0, R2);
                    self.a.bcond(Cond::Ne, not);
                    self.a.cmp(R1, R3);
                    self.a.bcond(Cond::Ne, not);
                }
                Kind::Interrupt | Kind::Event => {
                    if t.kind == Kind::Interrupt {
                        self.a.ldr(R0, R4, TW_RAISED);
                        self.a.cmp_imm(R0, 0);
                        self.a.bcond(Cond::Eq, not);
                    } else {
                        let c = t.on.unwrap_or(0);
                        self.a.data_address(R12, cw, CW * c as i64);
                        self.a.ldr(R0, R12, CW_COUNT);
                        self.a.cmp_imm(R0, 0);
                        self.a.bcond(Cond::Eq, not);
                    }
                    // Spaced: last + separation <= now, so now < last +
                    // separation is not.
                    self.a.ldr(R0, R5, NOW);
                    self.a.ldr(R1, R5, NOW + 4);
                    self.a.ldr(R2, R4, TW_LAST);
                    self.a.ldr(R3, R4, TW_LAST + 4);
                    self.k_imm64(R10, R12, t.separation);
                    self.a.alu(Alu::Add, true, R2, R2, R10);
                    self.a.alu(Alu::Adc, false, R3, R3, R12);
                    self.a.cmp(R0, R2);
                    self.a.alu(Alu::Sbc, true, R12, R1, R3);
                    self.a.bcond(Cond::Lt, not);
                    // Under a time table, in a window of its partition with
                    // room for its budget (LN-2249, LN-2344).
                    if let Some(ws) = t.windows.clone() {
                        let frame = self.kern().tables.frame;
                        self.a.data_address(R5, g, 0);
                        self.a.ldr(R0, R5, NOW);
                        self.a.ldr(R1, R5, NOW + 4);
                        self.k_imm64(R2, R3, frame);
                        self.a.bl(self.rt.udivmod64);
                        let open = self.a.new_label();
                        for (f, l) in ws {
                            let other = self.a.new_label();
                            self.a.mov32(R0, f as u32);
                            self.a.cmp(R2, R0);
                            self.a.bcond(Cond::Cc, other);
                            self.a.mov32(R0, l as u32);
                            self.a.cmp(R2, R0);
                            self.a.bcond(Cond::Ls, open);
                            self.a.bind(other);
                        }
                        self.a.b(not);
                        self.a.bind(open);
                    }
                }
            }
            self.k_job(k)?;
            self.a.bl(flush);
            self.a.b(again);
            self.a.bind(not);
        }
        self.a.b(none);
        self.a.bind(none);
        Ok(())
    }

    /// Task `k`'s job, released now: its step called with the budget timer
    /// set, then its new state kept; or stopped at its budget.
    fn k_job(&mut self, k: usize) -> G<()> {
        let (g, tw, ov, items, states, news, clock, program, idle, cpu) = {
            let kk = self.kern();
            (
                kk.g, kk.tw, kk.ov, kk.items, kk.states, kk.news, kk.clock, kk.program, kk.idle,
                kk.cpu,
            )
        };
        let t = self.kern().tables.tasks[k].clone();
        let step = self.kern().steps[k];
        let state_lay = self.kern().state_lay[k].clone();
        let state_off = self.kern().state_off[k] as i64;
        self.a.data_address(R4, tw, TW * k as i64);
        self.a.data_address(R5, g, 0);
        self.a.movw(R0, 1);
        self.a.str(R0, R4, TW_RAN);
        self.a.movw(R0, 0);
        self.a.str(R0, R4, TW_RAISED);
        self.a.ldr(R0, R5, NOW);
        self.a.ldr(R1, R5, NOW + 4);
        self.a.str(R0, R4, TW_LAST);
        self.a.str(R1, R4, TW_LAST + 4);
        if t.kind == Kind::Periodic {
            self.k_imm64(R2, R3, t.period);
            self.a.alu(Alu::Add, true, R2, R2, R0);
            self.a.alu(Alu::Adc, false, R3, R3, R1);
            self.a.str(R2, R4, TW_NEXT);
            self.a.str(R3, R4, TW_NEXT + 4);
        }
        // An overrun the scenario asked for, at or before now: this job.
        let (no_ov, ov_done) = (self.a.new_label(), self.a.new_label());
        self.a.movw(R0, 0);
        self.a.str(R0, R5, STOPREQ);
        self.a.ldr(R6, R4, TW_OVN);
        self.a.cmp_imm(R6, 0);
        self.a.bcond(Cond::Eq, no_ov);
        self.a.data_address(R7, ov, 8 * (OV_CAP * k as u32) as i64);
        self.a.ldr(R0, R5, NOW);
        self.a.ldr(R1, R5, NOW + 4);
        self.k_blt_mem(R0, R1, R7, 0, no_ov);
        self.a.movw(R0, 1);
        self.a.str(R0, R5, STOPREQ);
        // Popped: the rest moved down one.
        self.a.subw(R6, R6, 1);
        self.a.str(R6, R4, TW_OVN);
        self.a.mov(R0, R7);
        self.a.addw(R1, R7, 8);
        self.a.mov32(R2, 8 * (OV_CAP - 1));
        self.a.bl(self.rt.copy);
        self.a.b(ov_done);
        self.a.bind(no_ov);
        self.a.bind(ov_done);
        self.a.data_address(R5, g, 0);
        self.k_imm64(R0, R1, t.deadline);
        self.a.str(R0, R5, DEADLINE);
        self.a.str(R1, R5, DEADLINE + 4);
        self.a.movw(R0, 1);
        self.a.str(R0, R5, IN_JOB);
        self.a.ldr(R0, R5, PEND_N);
        self.a.str(R0, R5, FIRST);
        // An event task's item, taken from its channel.
        if let Some(c) = t.on {
            let (take, off) = (self.kern().take[c], self.kern().item_off[c] as i64);
            self.a.data_address(R0, items, off);
            self.a.movw(R1, 1);
            self.a.bl(take);
        }
        // The budget timer.
        let stopped = self.a.new_label();
        self.a.data_address(R5, g, 0);
        self.a.code_address(R0, stopped);
        self.a.str(R0, R5, STOP_PC);
        self.a.bl(clock);
        self.a.data_address(R5, g, 0);
        let budget = (t.budget as u64).saturating_mul(cpu);
        self.k_imm64(R2, R3, budget as i64);
        self.a.alu(Alu::Add, true, R0, R0, R2);
        self.a.alu(Alu::Adc, false, R1, R1, R3);
        self.a.str(R0, R5, BUDGET_END);
        self.a.str(R1, R5, BUDGET_END + 4);
        self.a.mov32(R0, budget.min(SYST_SPAN as u64) as u32);
        self.a.bl(program);
        self.a.data_address(R5, g, 0);
        self.a.str(SP, R5, JOB_SP);
        self.a.movw(R0, 1);
        self.a.str(R0, R5, JOB_ACTIVE);
        // The step's arguments, by AAPCS.
        let info_items = self.funcs[step].items.clone();
        let agg = self.funcs[step].agg_result.clone();
        let mut words: Vec<(Item, KWord)> = Vec::new();
        if agg.is_some() {
            words.push((Item::W32, KWord::Addr(news, state_off)));
        }
        let mut p = 0;
        if let Some(lay) = &state_lay {
            match lay {
                Lay::Sc(sc) => words.push((Item::W64, KWord::Scalar(states, state_off, *sc))),
                _ => words.push((Item::W32, KWord::Addr(states, state_off))),
            }
            p += 1;
        }
        if let Some(c) = t.on {
            let off = self.kern().item_off[c] as i64;
            match self.kern().lays[c].clone() {
                Lay::Sc(sc) => words.push((Item::W64, KWord::Scalar(items, off, sc))),
                _ => words.push((Item::W32, KWord::Addr(items, off))),
            }
            p += 1;
        }
        for &c in &t.args {
            words.push((Item::W64, KWord::Conn(c as u32)));
            p += 1;
        }
        let flat: Vec<Item> = info_items.iter().flatten().copied().collect();
        let mine: Vec<Item> = words.iter().map(|w| w.0).collect();
        let expected: Vec<Item> = if agg.is_some() {
            std::iter::once(Item::W32)
                .chain(flat.iter().copied())
                .collect()
        } else {
            flat.clone()
        };
        if p != info_items.len() || mine != expected {
            return Err(refuse(
                Span::default(),
                format!("the step `{}` of `{}` as it is declared", t.step, t.name),
            ));
        }
        let (locs, stack_bytes) = assign(&mine);
        if stack_bytes > 0 {
            self.a.subw(SP, SP, stack_bytes as u16);
        }
        for (j, (it, w)) in words.iter().enumerate().rev() {
            match w {
                KWord::Addr(s, off) => self.a.data_address(R4, *s, *off),
                KWord::Scalar(s, off, sc) => {
                    self.a.data_address(R12, *s, *off);
                    self.load_elem(*sc, R4, R5, R12, 0);
                }
                KWord::Conn(c) => {
                    self.a.mov32(R4, *c);
                    self.a.movw(R5, 0);
                }
            }
            match locs[j] {
                ArgLoc::Stack(s) => {
                    self.a.str(R4, SP, s as i64);
                    if *it == Item::W64 {
                        self.a.str(R5, SP, s as i64 + 4);
                    }
                }
                ArgLoc::Reg(r) => {
                    self.a.mov(Reg(r), R4);
                    if *it == Item::W64 {
                        self.a.mov(Reg(r + 1), R5);
                    }
                }
            }
        }
        self.a.cpsie_i();
        let label = self.funcs[step].label;
        self.a.bl(label);
        if stack_bytes > 0 {
            self.a.addw(SP, SP, stack_bytes as u16);
        }
        // A scalar new state, in r0:r1.
        if let (None, Some(Lay::Sc(sc))) = (&agg, &state_lay) {
            self.a.data_address(R12, news, state_off);
            self.store_elem(*sc, R0, R1, R12, 0);
        }
        // Made to overrun: wait for the budget timer to stop it.
        let (ends, spin) = (self.a.new_label(), self.a.new_label());
        self.a.data_address(R5, g, 0);
        self.a.ldr(R0, R5, STOPREQ);
        self.a.cmp_imm(R0, 0);
        self.a.bcond(Cond::Eq, ends);
        self.a.cpsid_i();
        self.a.bind(spin);
        self.a.bl(idle);
        self.a.b(spin);
        self.a.bind(ends);
        self.a.cpsid_i();
        self.a.data_address(R5, g, 0);
        self.a.movw(R0, 0);
        self.a.str(R0, R5, JOB_ACTIVE);
        // The clock goes on counting from here, stopped.
        self.a.bl(clock);
        self.a.data_address(R5, g, 0);
        self.a.str(R0, R5, BASE);
        self.a.str(R1, R5, BASE + 4);
        self.a.mov32(R3, SYST_CSR);
        self.a.movw(R2, 0);
        self.a.str(R2, R3, 0);
        if let Some(lay) = &state_lay {
            let size = lay.size().div_ceil(8) * 8;
            self.a.data_address(R0, states, state_off);
            self.a.data_address(R1, news, state_off);
            self.a.mov32(R2, size as u32);
            self.a.bl(self.rt.copy);
        }
        let end = self.a.new_label();
        self.a.b(end);
        // Stopped by the budget timer: back on the kernel's stack, its old
        // state kept, its publications dropped, its fault due at its
        // release plus its budget (LN-508).
        self.a.bind(stopped);
        self.a.cpsid_i();
        self.a.data_address(R5, g, 0);
        self.a.ldr(R0, R5, FIRST);
        self.a.str(R0, R5, PEND_N);
        self.a.data_address(R4, tw, TW * k as i64);
        self.a.ldr(R0, R5, NOW);
        self.a.ldr(R1, R5, NOW + 4);
        self.k_imm64(R2, R3, t.budget);
        self.a.alu(Alu::Add, true, R0, R0, R2);
        self.a.alu(Alu::Adc, false, R1, R1, R3);
        self.a.str(R0, R4, TW_LATE);
        self.a.str(R1, R4, TW_LATE + 4);
        self.a.bind(end);
        self.a.data_address(R5, g, 0);
        self.a.movw(R0, 0);
        self.a.str(R0, R5, IN_JOB);
        Ok(())
    }

    /// The next time anything happens after NOW, into T: a release, a
    /// deadline, a stopped job's fault, a waiting interrupt or event once
    /// its separation has passed (`Live::next_event`); or `until`.
    fn k_emit_next(&mut self) {
        let (g, tw, cw, pend, pend_size) = {
            let k = self.kern();
            (k.g, k.tw, k.cw, k.pend, k.pend_size)
        };
        let tasks = self.kern().tables.tasks.clone();
        // r8:r9, the earliest found; candidates in r0:r1.
        self.a.data_address(R5, g, 0);
        self.a.ldr(R8, R5, UNTIL);
        self.a.ldr(R9, R5, UNTIL + 4);
        // consider(r0:r1): if now < it < best, best = it.
        let consider = |s: &mut Self| {
            let skip = s.a.new_label();
            s.a.data_address(R5, g, 0);
            s.a.ldr(R2, R5, NOW);
            s.a.ldr(R3, R5, NOW + 4);
            // it <= now: skip (now < it otherwise).
            s.a.cmp(R2, R0);
            s.a.alu(Alu::Sbc, true, R12, R3, R1);
            s.a.bcond(Cond::Ge, skip);
            s.a.cmp(R0, R8);
            s.a.alu(Alu::Sbc, true, R12, R1, R9);
            s.a.bcond(Cond::Ge, skip);
            s.a.mov(R8, R0);
            s.a.mov(R9, R1);
            s.a.bind(skip);
        };
        for (k, t) in tasks.iter().enumerate() {
            self.a.data_address(R4, tw, TW * k as i64);
            if t.kind == Kind::Periodic {
                self.a.ldr(R0, R4, TW_NEXT);
                self.a.ldr(R1, R4, TW_NEXT + 4);
                consider(self);
            }
            self.a.data_address(R4, tw, TW * k as i64);
            self.a.ldr(R0, R4, TW_LATE);
            self.a.ldr(R1, R4, TW_LATE + 4);
            consider(self);
            if t.kind != Kind::Periodic {
                let not = self.a.new_label();
                self.a.data_address(R4, tw, TW * k as i64);
                if t.kind == Kind::Interrupt {
                    self.a.ldr(R0, R4, TW_RAISED);
                } else {
                    self.a.data_address(R12, cw, CW * t.on.unwrap_or(0) as i64);
                    self.a.ldr(R0, R12, CW_COUNT);
                }
                self.a.cmp_imm(R0, 0);
                self.a.bcond(Cond::Eq, not);
                // max(last + separation, now + 1)
                self.a.ldr(R0, R4, TW_LAST);
                self.a.ldr(R1, R4, TW_LAST + 4);
                self.k_imm64(R2, R3, t.separation);
                self.a.alu(Alu::Add, true, R0, R0, R2);
                self.a.alu(Alu::Adc, false, R1, R1, R3);
                self.a.data_address(R5, g, 0);
                self.a.ldr(R2, R5, NOW);
                self.a.ldr(R3, R5, NOW + 4);
                self.a.alu_imm(Alu::Add, true, R2, R2, 1);
                self.a.alu_imm(Alu::Adc, false, R3, R3, 0);
                let later = self.a.new_label();
                self.a.cmp(R2, R0);
                self.a.alu(Alu::Sbc, true, R12, R3, R1);
                self.a.bcond(Cond::Lt, later);
                self.a.mov(R0, R2);
                self.a.mov(R1, R3);
                self.a.bind(later);
                match t.windows.clone() {
                    // Under a time table, the first start in a window of
                    // its partition with room for its budget (LN-2249).
                    Some(ws) if !ws.is_empty() => {
                        let frame = self.kern().tables.frame;
                        self.a.mov(R6, R0);
                        self.a.mov(R7, R1);
                        self.k_imm64(R2, R3, frame);
                        self.a.bl(self.rt.udivmod64);
                        self.a.mov(R10, R2);
                        self.a.alu(Alu::Sub, true, R4, R6, R10);
                        self.a.movw(R12, 0);
                        self.a.alu(Alu::Sbc, false, R11, R7, R12);
                        for (f, l) in ws {
                            let (later_w, done_w, keep) =
                                (self.a.new_label(), self.a.new_label(), self.a.new_label());
                            self.a.mov32(R2, l as u32);
                            self.a.cmp(R10, R2);
                            self.a.bcond(Cond::Hi, later_w);
                            self.a.mov32(R2, f as u32);
                            self.a.alu(Alu::Add, true, R0, R4, R2);
                            self.a.alu_imm(Alu::Adc, false, R1, R11, 0);
                            self.a.cmp(R0, R6);
                            self.a.alu(Alu::Sbc, true, R12, R1, R7);
                            self.a.bcond(Cond::Ge, keep);
                            self.a.mov(R0, R6);
                            self.a.mov(R1, R7);
                            self.a.bind(keep);
                            self.a.b(done_w);
                            self.a.bind(later_w);
                            self.a.mov32(R2, (frame + f) as u32);
                            self.a.alu(Alu::Add, true, R0, R4, R2);
                            self.a.alu_imm(Alu::Adc, false, R1, R11, 0);
                            self.a.bind(done_w);
                            consider(self);
                        }
                    }
                    _ => consider(self),
                }
                self.a.bind(not);
            }
        }
        // The publications' deadlines.
        let (top, done) = (self.a.new_label(), self.a.new_label());
        self.a.data_address(R5, g, 0);
        self.a.ldr(R7, R5, PEND_N);
        self.a.data_address(R6, pend, 0);
        self.a.bind(top);
        self.a.cmp_imm(R7, 0);
        self.a.bcond(Cond::Eq, done);
        self.a.ldr(R0, R6, 0);
        self.a.ldr(R1, R6, 4);
        consider(self);
        self.a.addw(R6, R6, pend_size as u16);
        self.a.subw(R7, R7, 1);
        self.a.b(top);
        self.a.bind(done);
        self.a.data_address(R5, g, 0);
        self.a.str(R8, R5, T);
        self.a.str(R9, R5, T + 4);
        let _ = NEXT_E;
    }

    /// `main`: the kernel's start (every starting value, each register's
    /// reset value), the scenario called with its connections, and what
    /// it did after its last `run_until` written; gives its result.
    fn k_emit_main(&mut self) -> G<()> {
        let (main, g, tw, values, states, flush) = {
            let k = self.kern();
            (k.main, k.g, k.tw, k.values, k.states, k.flush)
        };
        self.a.bind(main);
        self.a.name_label(main, "oven_main");
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.a.cpsid_i();
        self.a.mov32(R3, SYST_CSR);
        self.a.movw(R2, 0);
        self.a.str(R2, R3, 0);
        let tasks = self.kern().tables.tasks.clone();
        for (k, t) in tasks.iter().enumerate() {
            self.a.data_address(R4, tw, TW * k as i64);
            let next = if t.kind == Kind::Periodic {
                t.offset
            } else {
                NONE
            };
            self.k_imm64(R0, R1, next);
            self.a.str(R0, R4, TW_NEXT);
            self.a.str(R1, R4, TW_NEXT + 4);
            self.k_imm64(R0, R1, NONE);
            self.a.str(R0, R4, TW_LAST);
            self.a.str(R1, R4, TW_LAST + 4);
            self.k_imm64(R0, R1, NEVER);
            self.a.str(R0, R4, TW_LATE);
            self.a.str(R1, R4, TW_LATE + 4);
            if let (Some(init), Some(lay)) = (t.initial.clone(), self.kern().state_lay[k].clone()) {
                let off = self.kern().state_off[k];
                self.k_initial(&init, &lay, states, off)?;
            }
        }
        let conns = self.kern().tables.conns.clone();
        for (i, c) in conns.iter().enumerate() {
            if let Some((address, bytes)) = self.kern().devices[i] {
                let reset = c.device.map_or(0, |d| d.1);
                self.a.mov32(R4, reset as u32);
                device::write(&mut self.a, address, bytes, R4);
                continue;
            }
            if let Some(init) = &c.initial {
                let lay = self.kern().lays[i].clone();
                let off = self.kern().value_off[i];
                self.k_initial(init, &lay, values, off)?;
            }
        }
        let _ = g;
        // The scenario, given each connection's number.
        let f = self.kern().scenario;
        let mut words = Vec::new();
        for p in 0..self.ir.funcs[f].params as usize {
            let name = self.ir.funcs[f].locals[p].name.norm.clone();
            let Some(i) = conns.iter().position(|c| c.name == name) else {
                return Err(refuse(
                    self.ir.funcs[f].span,
                    format!("the scenario's parameter `{name}`"),
                ));
            };
            words.push(i as u32);
        }
        let items: Vec<Item> = words.iter().map(|_| Item::W64).collect();
        let (locs, stack_bytes) = assign(&items);
        if stack_bytes > 0 {
            self.a.subw(SP, SP, stack_bytes as u16);
        }
        for (j, w) in words.iter().enumerate().rev() {
            self.a.mov32(R4, *w);
            self.a.movw(R5, 0);
            match locs[j] {
                ArgLoc::Stack(s) => {
                    self.a.str(R4, SP, s as i64);
                    self.a.str(R5, SP, s as i64 + 4);
                }
                ArgLoc::Reg(r) => {
                    self.a.mov(Reg(r), R4);
                    self.a.mov(Reg(r + 1), R5);
                }
            }
        }
        let label = self.funcs[f].label;
        self.a.bl(label);
        if stack_bytes > 0 {
            self.a.addw(SP, SP, stack_bytes as u16);
        }
        self.a.mov(R4, R0);
        self.a.bl(flush);
        self.a.mov(R0, R4);
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);
        Ok(())
    }

    /// A starting value from the bakery into `sym` at `off`.
    fn k_initial(&mut self, init: &Initial, lay: &Lay, sym: u32, off: u32) -> G<()> {
        let span = Span::default();
        let word = match init {
            Initial::Number(n, _) => Some(*n as i64),
            Initial::Flag(f) => Some(i64::from(*f)),
            Initial::Name(c) => {
                let norm = c.to_ascii_lowercase();
                let gl = self.ir.global_names.iter().position(|s| {
                    s.name.norm == norm || s.name.norm.ends_with(&format!(":{norm}"))
                });
                match gl {
                    Some(gi) => {
                        let loc = self.slot_loc(Slot::Global(gi as u32), span)?;
                        match (loc, lay) {
                            (SlotLoc::Sc(p, sc), Lay::Sc(_) | Lay::Null(_)) => {
                                self.addr(R12, p, 0);
                                self.a.ldr(R0, R12, 0);
                                self.a.ldr(R1, R12, 4);
                                self.a.data_address(R12, sym, off as i64);
                                self.store_elem(sc, R0, R1, R12, 0);
                                self.k_present(lay, sym, off);
                            }
                            (SlotLoc::Agg(p, l), _) if &l == lay => {
                                self.a.data_address(R0, sym, off as i64);
                                self.addr(R1, p, 0);
                                self.a.mov32(R2, lay.size() as u32);
                                self.a.bl(self.rt.copy);
                            }
                            _ => return Err(refuse(span, format!("the starting value `{c}`"))),
                        }
                        None
                    }
                    None => match self.members.get(&norm) {
                        Some(&k) => Some(i64::from(k)),
                        None => return Err(refuse(span, format!("the starting value `{c}`"))),
                    },
                }
            }
        };
        if let Some(v) = word {
            let sc = match lay {
                Lay::Sc(sc) => *sc,
                Lay::Null(inner) if matches!(**inner, Lay::Sc(_)) => match **inner {
                    Lay::Sc(sc) => sc,
                    _ => Sc::I64,
                },
                _ => {
                    return Err(refuse(
                        span,
                        "a record's starting value that is no constant",
                    ))
                }
            };
            self.k_imm64(R0, R1, v);
            self.a.data_address(R12, sym, off as i64);
            self.store_elem(sc, R0, R1, R12, 0);
            self.k_present(lay, sym, off);
        }
        Ok(())
    }

    /// A nullable value's presence byte set, after its value is stored.
    fn k_present(&mut self, lay: &Lay, sym: u32, off: u32) {
        if let Lay::Null(inner) = lay {
            self.a
                .data_address(R12, sym, (off as u64 + presence_at(inner)) as i64);
            self.a.movw(R0, 1);
            self.a.mem(false, Size::B, R0, R12, 0);
        }
    }
}

/// Where a word of a step's arguments comes from.
#[derive(Clone, Copy, Debug)]
enum KWord {
    Addr(u32, i64),
    Scalar(u32, i64, Sc),
    Conn(u32),
}

/// A value the kernel keeps, copies and writes: a scalar (not a
/// character), or a record of such values.
/// The elements `watch` writes one by one for a value of `lay`: what an
/// array, record or nullable value unrolls to in the kernel's code.
fn shown_parts(lay: &Lay) -> u64 {
    match lay {
        Lay::Sc(_) | Lay::Text(_) => 1,
        Lay::Arr(e, dims) => dims.iter().product::<u64>().saturating_mul(shown_parts(e)),
        Lay::Rec(r) => r.fields.iter().map(|(_, _, l)| shown_parts(l)).sum(),
        Lay::Null(b) => shown_parts(b),
    }
}

/// Elements a watched connection's value may unroll to.
const SHOWN_MOST: u64 = 1024;

fn gen_unsupported(span: Span, what: String) -> Diagnostic {
    unsupported(span, what)
}
