//! Running a program with tasks on the VM, in logical time (section 7.2
//! of the concurrency proposal), driven by a test program's scenario
//! (LN-1265).
//!
//! A **test program** is declared in the bakery with the program it tests
//! and its scenario, `program idle_speed_test { tests: idle_speed, main:
//! idled, }`: its file is compiled with the tested program's, as one
//! program, so it sees the tested program's constants and types, and its
//! own routines may use the scenario built-ins. Its main procedure, the
//! **scenario**, is a Lane procedure whose parameters are the connections
//! it feeds, reads, or watches, named as the bakery names them (as a
//! step's are):
//!
//! ```text
//! procedure idled(raw_speed__rpm_i_shared range 0 .. 8000,
//!         demand__percent_i_shared range 0 .. 100) {
//!     watch(demand__percent_i_shared);
//!     publish(raw_speed__rpm_i_shared, SLOW__RPM_I);
//!     run_until(SPEED_UP__RELEASE_MICROSECONDS_I);
//!     publish(raw_speed__rpm_i_shared, FAST__RPM_I);
//!     run_until(TRIPPED__RELEASE_MICROSECONDS_I);
//!     raise(OVERSPEED_SWITCH__TASK_PART);
//!     run_until(END__RELEASE_MICROSECONDS_I);
//!     return;
//! }
//! ```
//!
//! The scenario is the world outside the program: what it publishes on a
//! connection the bakery marks `outside` is seen at once, and what it
//! sends is delivered at once. `run_until(t)` runs every instant before
//! `t`, a reading of the clock, and the scenario then acts at `t`, before
//! anything else happens at `t`. `raise(PART)` raises an interrupt, and
//! `overrun(PART)` makes the task's next job, released at or after now,
//! overrun its budget (both name a member of `task_part`). `watch(c)`
//! writes each value a shared value takes when it becomes visible, and
//! each item sent on a channel, from now on. `latest(x)` reads a shared
//! value as it is now, so a scenario can check what the system did, and
//! `release_time()` gives now. When the scenario returns, the run ends.
//!
//! **The run.** Each job is released at its time, in time order, and run
//! to its end, in priority order at one instant (LN-506). Every job takes
//! no logical time. Shared values follow logical execution time
//! (LN-503): a job reads them as they were at its release, and what it
//! publishes becomes visible at its deadline; at one instant,
//! publications come before releases. Channels deliver at once (LN-503),
//! and a full channel drops its oldest item and counts it (LN-504). So
//! what each job computes depends only on the release times, which the
//! bakery fixes, and never on how long anything took: a run on the host
//! is evidence about the target's results (not its timing) whenever
//! every deadline is met.
//!
//! **Faults** (LN-508, section 4.4). The VM has no real time, so a job
//! overruns only when the scenario says so (`overrun`): it runs, then is
//! stopped at its end, before it returns, as the kernel's budget timer
//! would stop it. Its new state is dropped and the task keeps its old one,
//! nothing it published becomes visible (under logical execution time a
//! publication waits for the deadline, which a stopped job never
//! reaches), and what it sent stays sent (channels deliver at once). The
//! fault is reported when the budget runs out, at its release plus its
//! budget. A channel's first drop (LN-504) and an interrupt raised again
//! while one is waiting (LN-1267) are reported at once. Each fault is
//! written to the output, and goes to the health step on its built-in
//! fault channel, if the program has one (`health monitor { ... }`): an
//! event task whose item is a `task_fault` (`tasks::recipe`), naming its
//! source by a member of `task_part` (LN-1301).
//!
//! **Two programs together** (LN-1360, LN-2164). A test program whose
//! block says `with: ecus::brake,` runs that program beside the one it
//! tests, each on a VM of its own, in one logical time. At each instant
//! both apply what became visible or arrived, then what crossed a link is
//! passed on, to arrive after the link's latency; then both run the jobs
//! released now, the tested program's first, and what they sent over a
//! link is passed on. What the other program writes goes to the same
//! output, after the tested program's at each step.
//!
//! Native code runs the same: `lane build` on a test program compiles the
//! scenario and the program it drives with Oven, Lane's kernel, which
//! keeps this order of an instant in logical time (LN-511,
//! `native/kernel`), and its tests compare the two byte for byte.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::Write;
use std::rc::Rc;

use super::wiring::System;
use crate::ast::{Function, Item, Program};
use crate::bakery::Initial;
use crate::diag::Diagnostic;
use crate::names::{self, ConnKind};
use crate::span::Span;
use crate::value::{rt, RecordInfo, RecordValue, Value, R};
use crate::vm::Vm;

/// The connections of a running system, the job that runs now, and the
/// simulation the scenario drives: what the concurrency built-ins see
/// (`builtins::run`). A debugger keeps copies of it to step back by
/// (`debug/replay.rs`, LN-1590), so it is cheap to copy: its values share
/// their parts.
#[derive(Clone)]
pub struct Live {
    conns: Vec<ConnState>,
    /// The current job's release, or the scenario's time (LN-509).
    now: i64,
    /// The current job's deadline, from its release.
    deadline: i64,
    /// Publications waiting for their deadline (LN-503): when they become
    /// visible, in order, the connection, and the value.
    pending: Vec<(i64, u64, usize, Value)>,
    seq: u64,
    /// What a watched channel was sent, to write when the job ends.
    sent: Vec<(usize, Value)>,
    /// The health step's fault channel (LN-508), if the program has one.
    health: Option<usize>,
    /// `task_fault`, as the VM holds a record of it.
    fault_info: Option<Rc<RecordInfo>>,
    /// Faults reported since the last were written: (when, kind, its
    /// source's member of `task_part`).
    faults: Vec<(i64, Fault, usize)>,
    /// The system the scenario drives.
    system: Rc<System>,
    /// Each task's step, by its index in the IR.
    steps: Vec<u32>,
    /// Each task's state, if its step has one.
    states: Vec<Option<Value>>,
    /// The tasks from highest priority to lowest (LN-506).
    order: Vec<usize>,
    /// A periodic task's next release.
    next_release: Vec<Option<i64>>,
    /// Each task's last release.
    last: Vec<Option<i64>>,
    /// An interrupt raised and not yet handled.
    raised: Vec<bool>,
    /// Each task's coming overruns, in time order (LN-508).
    overruns: Vec<VecDeque<i64>>,
    /// Jobs stopped at their budget: when the fault is reported, and the
    /// task.
    late: Vec<(i64, usize)>,
    /// The first instant not yet run: everything before it has happened,
    /// nothing at it but what the scenario did.
    t: i64,
    /// A job is running, not the scenario.
    in_job: bool,
    /// Lines to write at the next flush, in order.
    trace: Vec<String>,
    /// The task whose job is running, kept when the job fails a check so
    /// a debugger shows it (LN-1590).
    job: Option<usize>,
    /// How many times a job has started or ended: a debugger's measure of
    /// which stretch of the run it is in (LN-1590).
    stretch: u64,
    /// The programs run alongside (LN-2164), in `System::partners`' order.
    partners: Vec<PartnerRun>,
    /// Which connections a link carries out of this program (LN-1360).
    routed: Vec<bool>,
    /// What left this program over a link since it was last passed on:
    /// when, the connection, and the value.
    outbox: Vec<(i64, usize, Value)>,
    /// What the run did of its coupling, for Taster (LN-2380).
    coupling: crate::taster::coupling::Counter,
}

/// A program run alongside the tested one (LN-2164): its code, and its run
/// between its turns.
#[derive(Clone)]
struct PartnerRun {
    ir: Rc<crate::ir::Program>,
    live: Option<Box<Live>>,
}

/// An output a partner's VM writes to, read after each of its turns.
struct Buffer(Rc<RefCell<Vec<u8>>>);

impl Write for Buffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What the runtime tells the health step (LN-508): the members of
/// `task_fault_kind`, in order (`tasks::recipe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// A job ran past its budget and was stopped (source: its task).
    Overrun,
    /// A full channel dropped its oldest item, the first time (source:
    /// the channel, LN-504).
    Dropped,
    /// An interrupt was raised again while one was waiting, so the two
    /// are handled once (source: the interrupt, LN-1267).
    Early,
}

impl Fault {
    /// Its member of `task_fault_kind`.
    pub fn member(self) -> &'static str {
        match self {
            Fault::Overrun => "OVERRUN__TASK_FAULT_KIND",
            Fault::Dropped => "DROPPED__TASK_FAULT_KIND",
            Fault::Early => "EARLY__TASK_FAULT_KIND",
        }
    }

    fn index(self) -> u32 {
        match self {
            Fault::Overrun => 0,
            Fault::Dropped => 1,
            Fault::Early => 2,
        }
    }
}

#[derive(Clone)]
struct ConnState {
    name: String,
    /// A shared value's latest visible value.
    value: Value,
    /// A channel's items, oldest first.
    queue: VecDeque<Value>,
    capacity: usize,
    /// How many items a full channel dropped (LN-504).
    dropped: i64,
    watched: bool,
    /// A channel's member of `task_part` (LN-1301).
    part: Option<usize>,
    /// A device register's simulated word, from its reset value, and its
    /// width in bytes (LN-561); 0 bytes for any other connection.
    word: u64,
    bytes: u32,
    /// A write has become visible since the start (LN-2380).
    fresh: bool,
}

/// The word a register write stores: `bytes` bytes, least significant
/// first (LN-561).
fn device_word(v: &Value, bytes: u32, span: Span) -> R<u64> {
    let items = match v {
        Value::Array(a) => a.iter().cloned().collect::<Vec<Value>>(),
        v => {
            return Err(rt(
                "L1010",
                span,
                format!("expected a register's bytes, found a {}", v.kind()),
            ))
        }
    };
    if items.len() != bytes as usize {
        return Err(rt(
            "L1010",
            span,
            format!(
                "a register of {bytes} byte(s) is written {} byte(s)",
                items.len()
            ),
        ));
    }
    let mut word = 0u64;
    for (k, b) in items.iter().enumerate() {
        match b {
            Value::Bits { value, .. } if *value <= 0xFF => word |= value << (8 * k),
            v => {
                return Err(rt(
                    "L1010",
                    span,
                    format!("expected a byte, found a {}", v.kind()),
                ))
            }
        }
    }
    Ok(word)
}

/// The built-ins only a test program's scenario calls (LN-1265).
fn scenario_only(name: &str, span: Span) -> R<Option<Value>> {
    Err(rt(
        "L1050",
        span,
        format!("`{name}` runs only in a test program's scenario, not in a job"),
    ))
}

impl Live {
    fn index(&self, v: &Value, span: Span) -> R<usize> {
        match v {
            Value::Int(i) if (*i as usize) < self.conns.len() => Ok(*i as usize),
            v => Err(rt(
                "L1010",
                span,
                format!("expected a connection, found a {}", v.kind()),
            )),
        }
    }

    /// The task whose member of `task_part` is `v`.
    fn task_of(&self, v: &Value, span: Span) -> R<usize> {
        let part = match v {
            Value::Choice { index, .. } => *index as usize,
            v => {
                return Err(rt(
                    "L1010",
                    span,
                    format!("expected a member of `task_part`, found a {}", v.kind()),
                ))
            }
        };
        self.system
            .tasks
            .iter()
            .position(|t| t.part == part)
            .ok_or_else(|| rt("L1010", span, "that part of the system is no task"))
    }

    /// Run a concurrency built-in (`builtins::TASK_BUILTINS`) but
    /// `run_until` (`run_until`, which runs jobs).
    pub fn call(&mut self, name: &str, args: Vec<Value>, span: Span) -> R<Option<Value>> {
        let mut args = args.into_iter();
        let mut first = || args.next().unwrap_or(Value::Null);
        match name {
            "release_time" | "clock_time" => Ok(Some(Value::Int(self.now))),
            "latest" => {
                let i = self.index(&first(), span)?;
                if let (true, Some(k)) = (self.conns[i].fresh, self.job) {
                    self.coupling.read(i, k);
                }
                Ok(Some(self.conns[i].value.clone()))
            }
            "received" => {
                let i = self.index(&first(), span)?;
                let item = self.conns[i].queue.pop_front();
                if let Some(k) = self.job {
                    match item {
                        Some(_) => self.coupling.read(i, k),
                        None => self.coupling.null(i),
                    }
                }
                Ok(Some(item.unwrap_or(Value::Null)))
            }
            "publish" => {
                let i = self.index(&first(), span)?;
                let v = first().kept();
                if self.in_job {
                    self.pending
                        .push((self.now + self.deadline, self.seq, i, v));
                    self.seq += 1;
                } else {
                    // The world outside writes at once.
                    if self.conns[i].watched {
                        self.trace.push(format!(
                            "{} {}: {} := {}",
                            self.now,
                            self.system.base,
                            self.conns[i].name,
                            v.display()
                        ));
                    }
                    self.conns[i].value = v;
                    self.conns[i].fresh = true;
                    self.coupling.written(i);
                }
                Ok(None)
            }
            "send" => {
                let i = self.index(&first(), span)?;
                let v = first().kept();
                self.deliver(i, v);
                Ok(None)
            }
            // LN-561: one access of the register's whole width, its bytes
            // least significant first, as a load of the word gives them on
            // a little-endian core. A job's write is the program's; the
            // scenario's is the device's, which the program reads next.
            "read_device" => {
                let i = self.index(&first(), span)?;
                let c = &self.conns[i];
                let items = (0..c.bytes)
                    .map(|k| Value::Bits {
                        value: (c.word >> (8 * k)) & 0xFF,
                        width: 8,
                    })
                    .collect();
                Ok(Some(Value::array(items)))
            }
            "write_device" => {
                let i = self.index(&first(), span)?;
                let bytes = self.conns[i].bytes;
                let word = device_word(&first(), bytes, span)?;
                if self.conns[i].watched {
                    let by = if self.in_job { "" } else { " (the device)" };
                    self.trace.push(format!(
                        "{} {}: {} := {}{by}",
                        self.now,
                        self.system.base,
                        self.conns[i].name,
                        crate::devices::target::hex(word, (bytes * 2) as usize)
                    ));
                }
                self.conns[i].word = word;
                Ok(None)
            }
            "raise" if !self.in_job => {
                let k = self.task_of(&first(), span)?;
                // Raised again while one waits: handled once, so it is a
                // fault (LN-1267).
                if self.raised[k] {
                    let part = self.system.tasks[k].part;
                    self.report(self.now, Fault::Early, part);
                }
                self.raised[k] = true;
                Ok(None)
            }
            "overrun" if !self.in_job => {
                let k = self.task_of(&first(), span)?;
                self.overruns[k].push_back(self.now);
                Ok(None)
            }
            "watch" if !self.in_job => {
                let i = self.index(&first(), span)?;
                self.conns[i].watched = true;
                Ok(None)
            }
            "raise" | "overrun" | "watch" | "run_until" => scenario_only(name, span),
            other => Err(rt(
                "L1010",
                span,
                format!("`{other}` is no concurrency built-in"),
            )),
        }
    }

    /// An item on a channel, at once; a full channel drops its oldest
    /// (LN-504), and its first drop is a fault (LN-1264). The fault
    /// channel's own drops are counted and reported to no one.
    fn deliver(&mut self, i: usize, v: Value) {
        if self.conns[i].watched {
            self.sent.push((i, v.clone()));
        }
        // An item a link carries to another program (LN-1360).
        if self.routed.get(i).copied().unwrap_or(false) {
            self.coupling.written(i);
            self.outbox.push((self.now, i, v));
            return;
        }
        let c = &mut self.conns[i];
        c.queue.push_back(v);
        let full = c.queue.len() > c.capacity;
        self.coupling.sent(i, full);
        let c = &mut self.conns[i];
        if full {
            c.queue.pop_front();
            c.dropped += 1;
            if c.dropped == 1 && Some(i) != self.health {
                let part = c.part.unwrap_or(0);
                self.report(self.now, Fault::Dropped, part);
            }
        }
    }

    /// Report a fault at `at` (LN-508): written to the output, and sent to
    /// the health step, if there is one. `source` is its member of
    /// `task_part` (LN-1301).
    fn report(&mut self, at: i64, kind: Fault, source: usize) {
        self.faults.push((at, kind, source));
        let (Some(h), Some(info)) = (self.health, self.fault_info.clone()) else {
            return;
        };
        // The health step's own overrun is written, never told to it, or
        // one that always overruns would tell itself forever (LN-2355).
        let health_step = self
            .system
            .tasks
            .iter()
            .any(|t| t.part == source && t.on == Some(h));
        if kind == Fault::Overrun && health_step {
            return;
        }
        let member = self.system.parts.get(source).cloned().unwrap_or_default();
        let fields = info
            .fields
            .iter()
            .map(|f| match f.as_str() {
                "kind__task_fault_kind" => Value::Choice {
                    index: kind.index(),
                    member: Rc::from(kind.member()),
                },
                "source__task_part" => Value::Choice {
                    index: source as u32,
                    member: Rc::from(member.as_str()),
                },
                _ => Value::Int(at),
            })
            .collect();
        self.deliver(h, Value::Record(Rc::new(RecordValue { info, fields })));
    }

    /// `c.dropped()` (LN-504).
    pub fn dropped(&self, receiver: &Value, span: Span) -> R<Value> {
        let i = self.index(receiver, span)?;
        Ok(Value::Int(self.conns[i].dropped))
    }

    /// The next time anything happens after `t`: a release, a publication
    /// becoming visible, a stopped job's fault, or a waiting event or
    /// interrupt whose separation has passed.
    fn next_event(&self, t: i64) -> Option<i64> {
        let mut next: Option<i64> = None;
        let mut consider = |at: i64| {
            if at > t {
                next = Some(next.map_or(at, |n: i64| n.min(at)));
            }
        };
        self.next_release
            .iter()
            .flatten()
            .for_each(|&at| consider(at));
        self.pending.iter().for_each(|p| consider(p.0));
        self.late.iter().for_each(|f| consider(f.0));
        for (k, task) in self.system.tasks.iter().enumerate() {
            let waiting = (task.interrupt && self.raised[k])
                || task.on.is_some_and(|c| !self.conns[c].queue.is_empty());
            if waiting {
                let at = self.last[k].map_or(t + 1, |l| (l + task.separation).max(t + 1));
                // An event task waits for a window of its partition too
                // (LN-2249).
                let at = match (&self.system.schedule, task.partition, task.on) {
                    (Some(s), Some(p), Some(_)) => s.next_fit(p, at, task.budget).unwrap_or(at),
                    _ => at,
                };
                consider(at);
            }
        }
        next
    }
}

/// What a debugger shows of a running system (`lane debug`, LN-1590): it
/// reads, never changes, but for putting back a copy it kept.
impl Live {
    /// The system it runs.
    pub fn system(&self) -> &System {
        &self.system
    }

    /// Which stretch of the run this is: it goes up by one each time a job
    /// starts and each time one ends, so two places in one stretch are in
    /// the same job, or between the same two jobs in the scenario.
    pub fn stretch(&self) -> u64 {
        self.stretch
    }

    /// What the run did of its coupling, counted per item of
    /// `taster::coupling::Index` (LN-2380).
    pub fn coupling_counts(&self) -> &[u64] {
        &self.coupling.counts
    }

    /// The task whose job is running, if one is.
    pub fn job(&self) -> Option<usize> {
        self.job
    }

    /// The logical time: the running job's release, or the scenario's
    /// time.
    pub fn now(&self) -> i64 {
        self.now
    }

    /// Task `k`'s step, by its index in the IR.
    pub fn step(&self, k: usize) -> u32 {
        self.steps[k]
    }

    /// Task `k`'s state, as its next job is given it, if it has one.
    pub fn state(&self, k: usize) -> Option<&Value> {
        self.states[k].as_ref()
    }

    /// Task `k`'s last release, if it has been released.
    pub fn last_release(&self, k: usize) -> Option<i64> {
        self.last[k]
    }

    /// When task `k` is next released, if anything says so yet: a
    /// periodic task's next period, or an interrupt raised or an event
    /// task's channel holding an item, once its separation has passed.
    pub fn next_release(&self, k: usize) -> Option<i64> {
        let task = &self.system.tasks[k];
        if task.every.is_some() {
            return self.next_release[k];
        }
        let waiting = (task.interrupt && self.raised[k])
            || task.on.is_some_and(|c| !self.conns[c].queue.is_empty());
        waiting.then(|| self.last[k].map_or(self.t, |l| (l + task.separation).max(self.t)))
    }

    /// Connection `i`'s value as a job released now reads it (a shared
    /// value).
    pub fn shared(&self, i: usize) -> &Value {
        &self.conns[i].value
    }

    /// Device `i`'s simulated word and its width in bytes (LN-561).
    pub fn device(&self, i: usize) -> (u64, u32) {
        (self.conns[i].word, self.conns[i].bytes)
    }

    /// Channel `i`'s items, oldest first, and how many it has dropped.
    pub fn channel(&self, i: usize) -> (&VecDeque<Value>, i64) {
        (&self.conns[i].queue, self.conns[i].dropped)
    }

    /// What has been published on shared value `i` and is not seen yet:
    /// when each becomes visible, in order, and the value (LN-503).
    pub fn publishing(&self, i: usize) -> Vec<(i64, &Value)> {
        let mut found: Vec<&(i64, u64, usize, Value)> =
            self.pending.iter().filter(|p| p.2 == i).collect();
        found.sort_by_key(|p| (p.0, p.1));
        found.into_iter().map(|p| (p.0, &p.3)).collect()
    }

    /// Every value it holds, for a debugger's measure of its copies.
    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.conns
            .iter()
            .flat_map(|c| std::iter::once(&c.value).chain(&c.queue))
            .chain(self.states.iter().flatten())
            .chain(self.pending.iter().map(|p| &p.3))
    }
}

/// The scenario `entry` of a test program, checked against the system it
/// drives (LN-1265): a procedure, each of whose parameters is one of the
/// system's connections, giving nothing or a status (R122). Its
/// connections, in order.
pub fn scenario<'p>(
    program: &'p Program,
    system: &System,
    entry: &str,
) -> Result<(&'p Function, Vec<usize>), Diagnostic> {
    let norm = entry.to_ascii_lowercase();
    let f = program
        .items
        .iter()
        .find_map(|i| match i {
            Item::Function(f) if f.name.norm == norm => Some(f),
            _ => None,
        })
        .ok_or_else(|| {
            Diagnostic::error(
                "L0623",
                Span::default(),
                format!("no procedure `{entry}` to start at"),
            )
        })?;
    if !f.is_procedure {
        return Err(Diagnostic::error(
            "L0623",
            f.name.span,
            format!(
                "`{}` is a function, and a scenario is a procedure",
                f.name.text
            ),
        )
        .with_help("a scenario acts on the system it tests (R37): write `procedure idled(raw_speed__rpm_i_shared range 0 .. 8000)`"));
    }
    let mut conns = Vec::new();
    for p in &f.params {
        let found = names::connection_of(&p.name.norm).and_then(|(kind, _)| {
            system
                .conns
                .iter()
                .position(|c| c.name == p.name.norm && c.kind == kind)
        });
        match found {
            Some(i) => conns.push(i),
            None => {
                return Err(Diagnostic::error(
                    "L0865",
                    p.name.span,
                    format!(
                        "the scenario `{}` takes `{}`, which is no shared value or channel of `{}`",
                        f.name.text, p.name.text, system.program
                    ),
                )
                .with_help("a scenario's parameters are the connections it feeds, reads, or watches, named as the bakery names them, as a step's are (LN-1265)"))
            }
        }
    }
    if f.result.is_some() {
        crate::start::exit_codes_of(program, f)?;
    }
    Ok((f, conns))
}

/// A starting value as the VM holds it.
fn value_of(vm: &Vm, v: &Initial) -> Value {
    match v {
        Initial::Number(n, _) => Value::Int(*n as i64),
        Initial::Flag(f) => Value::Bool(*f),
        Initial::Name(c) => {
            if let Some(v) = vm.global(c) {
                return v;
            }
            let suffix = format!(":{c}");
            vm.global_ending(&suffix).unwrap_or(Value::Null)
        }
    }
}

fn live<'v>(vm: &'v mut Vm) -> &'v mut Live {
    vm.process.tasks.as_mut().expect("running")
}

/// Run the test program's scenario `entry` on the VM, driving `system` in
/// logical time (LN-1265). What the steps and the scenario write, and
/// what is watched, goes to `out`. The exit status: the scenario's, or 0.
pub fn run_scenario(
    program: &Program,
    system: &System,
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn Write,
    process: crate::process::Process,
) -> Result<u8, Diagnostic> {
    let (f, args) = scenario(program, system, entry)?;
    let exit_codes = if f.result.is_some() {
        crate::start::exit_codes(program, f).unwrap_or_default()
    } else {
        Vec::new()
    };
    let ir = crate::ir::lower(program);
    let mut vm = Vm::new(&ir, base_dir, out);
    vm.process = process;
    vm.process.exit_codes = exit_codes;
    start(&mut vm, system)?;
    drive(&mut vm, ir.func_index[&f.name.norm], &args)
}

/// Give the module values theirs, then set `system` up on `vm`, at time
/// 0 with nothing released yet, for a scenario to drive (`drive`).
/// `lane run` and `lane debug` (LN-1590) both start a run so.
pub fn start(vm: &mut Vm, system: &System) -> R<()> {
    // The programs run alongside (LN-2164), each started on a VM of its
    // own, whose run is kept here between its turns.
    let routed = |side: usize, n: usize| -> Vec<bool> {
        (0..n)
            .map(|i| system.routes.iter().any(|r| r.from == (side, i)))
            .collect()
    };
    let mut partners = Vec::new();
    for (j, p) in system.partners.iter().enumerate() {
        let ir = p.ir.clone();
        let mut sink = std::io::sink();
        let dir = std::env::current_dir().unwrap_or_default();
        let mut pvm = Vm::new(&ir, dir, &mut sink);
        start(&mut pvm, &p.system)?;
        let mut live = pvm.process.tasks.take().expect("started");
        drop(pvm);
        live.routed = routed(j + 1, p.system.conns.len());
        partners.push(PartnerRun {
            ir,
            live: Some(live),
        });
    }
    vm.init_globals()?;
    let ir = vm.ir();
    let conns: Vec<ConnState> = system
        .conns
        .iter()
        .map(|c| ConnState {
            name: c.name.clone(),
            value: c.initial.as_ref().map_or(Value::Null, |v| value_of(vm, v)),
            queue: VecDeque::new(),
            capacity: c.capacity as usize,
            dropped: 0,
            watched: false,
            part: c.part,
            word: c.device.as_ref().map_or(0, |d| d.reset),
            bytes: c.device.as_ref().map_or(0, |d| d.bytes),
            fresh: false,
        })
        .collect();
    let states: Vec<Option<Value>> = system
        .tasks
        .iter()
        .map(|t| t.initial.as_ref().map(|v| value_of(vm, v)))
        .collect();
    let steps: Vec<u32> = system
        .tasks
        .iter()
        .map(|t| ir.func_index.get(&t.step).copied().expect("a checked step"))
        .collect();
    let fault_info = ir
        .records
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case("task_fault"))
        .cloned();
    let n = system.tasks.len();
    vm.process.tasks = Some(Box::new(Live {
        conns,
        now: 0,
        deadline: 0,
        pending: Vec::new(),
        seq: 0,
        sent: Vec::new(),
        health: system.health,
        fault_info,
        faults: Vec::new(),
        system: Rc::new(system.clone()),
        steps,
        states,
        order: system.by_priority(),
        next_release: system
            .tasks
            .iter()
            .map(|t| t.every.map(|(_, off)| off))
            .collect(),
        last: vec![None; n],
        raised: vec![false; n],
        overruns: vec![VecDeque::new(); n],
        late: Vec::new(),
        t: 0,
        in_job: false,
        trace: Vec::new(),
        job: None,
        stretch: 0,
        partners,
        routed: routed(0, system.conns.len()),
        outbox: Vec::new(),
        coupling: crate::taster::coupling::Counter::new(crate::taster::coupling::Index::new(
            system, None,
        )),
    }));
    Ok(())
}

/// Run the scenario, routine `index` of the program, given its
/// connections `conns` (as `scenario` found them), on a VM `start` set
/// up: the exit status, the scenario's or 0.
pub fn drive(vm: &mut Vm, index: u32, conns: &[usize]) -> R<u8> {
    let args = conns.iter().map(|&i| Value::Int(i as i64)).collect();
    let result = vm.call_step(index, args)?;
    // What the scenario did after its last `run_until` is written; nothing
    // else at that time runs.
    flush(vm)?;
    if let Some(Value::Choice { index, .. }) = result {
        vm.process.set_status(index);
    }
    Ok(vm.process.exit_status)
}

/// `run_until(t)`, called by the scenario: run every instant from now to
/// just before `t`, then let the scenario act at `t` (LN-1265).
pub fn run_until(vm: &mut Vm, args: Vec<Value>, span: Span) -> R<Option<Value>> {
    let until = match args.first() {
        Some(Value::Int(t)) => *t,
        Some(v) => {
            return Err(rt(
                "L1010",
                span,
                format!("expected a time, found a {}", v.kind()),
            ))
        }
        None => return Err(rt("L1010", span, "expected a time")),
    };
    let (mut t, in_job) = match vm.process.tasks.as_ref() {
        Some(l) => (l.t, l.in_job),
        None => {
            return Err(rt(
                "L1050",
                span,
                "`run_until` runs only in a test program's scenario",
            ))
        }
    };
    if in_job {
        return scenario_only("run_until", span);
    }
    if until < t {
        let unit = live(vm).system.base.clone();
        return Err(rt(
            "L0291",
            span,
            format!("`run_until` to {until} {unit}, and the run is already at {t}"),
        ));
    }
    if !live(vm).partners.is_empty() {
        return run_together(vm, t, until);
    }
    while t < until {
        instant(vm, t)?;
        t = live(vm).next_event(t).map_or(until, |n| n.min(until));
    }
    let l = live(vm);
    l.t = until;
    l.now = until;
    Ok(None)
}

/// Everything that happens at `t`: publications whose deadline has come,
/// the faults of jobs stopped at their budgets, and every job released
/// now, run to its end in priority order.
fn instant(vm: &mut Vm, t: i64) -> R<()> {
    due(vm, t)?;
    release(vm, t)
}

/// What becomes visible or arrives at `t`, and the faults of jobs stopped
/// at their budgets, reported now: the first half of an instant.
fn due(vm: &mut Vm, t: i64) -> R<()> {
    {
        let l = live(vm);
        let unit = l.system.base.clone();
        l.now = t;
        l.pending.sort_by_key(|(at, seq, _, _)| (*at, *seq));
        let due: Vec<(i64, u64, usize, Value)> =
            l.pending.iter().filter(|p| p.0 <= t).cloned().collect();
        l.pending.retain(|p| p.0 > t);
        for (_, _, i, v) in due {
            // An item another program sent over a link arrives (LN-1360).
            if l.system.conns[i].kind == ConnKind::Channel {
                l.deliver(i, v);
                continue;
            }
            if l.conns[i].watched {
                l.trace.push(format!(
                    "{t} {unit}: {} := {}",
                    l.conns[i].name,
                    v.display()
                ));
            }
            if l.routed[i] {
                l.outbox.push((t, i, v.clone()));
            }
            l.conns[i].value = v;
            l.conns[i].fresh = true;
            l.coupling.written(i);
        }
        // Jobs stopped at their budget, reported now (LN-508).
        l.late.sort_by_key(|(at, k)| (*at, *k));
        let due: Vec<usize> = l.late.iter().filter(|f| f.0 <= t).map(|f| f.1).collect();
        l.late.retain(|f| f.0 > t);
        for k in due {
            let part = l.system.tasks[k].part;
            l.report(t, Fault::Overrun, part);
        }
    }
    flush(vm)
}

/// Every job released at `t`, run to its end in priority order: the
/// second half of an instant.
fn release(vm: &mut Vm, t: i64) -> R<()> {
    let system = live(vm).system.clone();
    let order = live(vm).order.clone();
    let mut ran = vec![false; system.tasks.len()];
    loop {
        let ready = {
            let l = live(vm);
            order.iter().copied().find(|&k| {
                let task = &system.tasks[k];
                if ran[k] {
                    return false;
                }
                let spaced = l.last[k].is_none_or(|last| last + task.separation <= t);
                if task.every.is_some() {
                    l.next_release[k] == Some(t)
                } else if task.interrupt {
                    l.raised[k] && spaced
                } else if let Some(c) = task.on {
                    // Under a time table, in a window of its partition
                    // with room for its budget (LN-2249).
                    let open = match (&system.schedule, task.partition) {
                        (Some(s), Some(p)) => s.fits(p, t, task.budget),
                        _ => true,
                    };
                    spaced && open && !l.conns[c].queue.is_empty()
                } else {
                    false
                }
            })
        };
        let Some(k) = ready else { break };
        let task = &system.tasks[k];
        ran[k] = true;
        let (step, args, stopped, first_seq) = {
            let l = live(vm);
            l.last[k] = Some(t);
            l.raised[k] = false;
            if let Some((period, _)) = task.every {
                l.next_release[k] = Some(t + period);
            }
            // A job the scenario makes overrun is stopped at its end
            // (LN-508): its new state and its publications are dropped.
            let stopped = l.overruns[k].front().is_some_and(|&at| at <= t);
            if stopped {
                l.overruns[k].pop_front();
            }
            let mut args: Vec<Value> = Vec::new();
            if let Some(s) = l.states[k].clone() {
                args.push(s);
            }
            l.now = t;
            l.deadline = task.deadline;
            l.coupling.released(k);
            if let Some(c) = task.on {
                let item = l.conns[c].queue.pop_front();
                if item.is_some() {
                    l.coupling.read(c, k);
                }
                args.push(item.unwrap_or(Value::Null));
            }
            args.extend(task.args.iter().map(|&i| Value::Int(i as i64)));
            l.in_job = true;
            l.job = Some(k);
            l.stretch += 1;
            (l.steps[k], args, stopped, l.seq)
        };
        let result = vm.call_step(step, args);
        let l = live(vm);
        l.in_job = false;
        let result = result?;
        l.job = None;
        l.stretch += 1;
        if stopped {
            l.pending.retain(|p| p.1 < first_seq);
            l.late.push((t + task.budget, k));
        } else {
            l.states[k] = result;
        }
        flush(vm)?;
    }
    Ok(())
}

/// `run_until` with programs alongside (LN-2164): every instant of any of
/// them from `t` to just before `until`, each program's on its own VM.
fn run_together(vm: &mut Vm, mut t: i64, until: i64) -> R<Option<Value>> {
    let irs: Vec<Rc<crate::ir::Program>> = live(vm).partners.iter().map(|p| p.ir.clone()).collect();
    let bufs: Vec<Rc<RefCell<Vec<u8>>>> = irs.iter().map(|_| Rc::default()).collect();
    let mut outs: Vec<Buffer> = bufs.iter().map(|b| Buffer(b.clone())).collect();
    let dir = std::env::current_dir().unwrap_or_default();
    let mut pvms: Vec<Vm> = irs
        .iter()
        .zip(outs.iter_mut())
        .map(|(ir, out)| Vm::new(ir, dir.clone(), out))
        .collect();
    for p in &mut pvms {
        p.init_globals()?;
    }
    while t < until {
        due(vm, t)?;
        for (j, p) in pvms.iter_mut().enumerate() {
            turn(vm, p, j, &bufs[j], |p| due(p, t))?;
        }
        pass_on(live(vm));
        release(vm, t)?;
        for (j, p) in pvms.iter_mut().enumerate() {
            turn(vm, p, j, &bufs[j], |p| release(p, t))?;
        }
        pass_on(live(vm));
        let l = live(vm);
        let mut next = l.next_event(t);
        for pl in l.partners.iter().filter_map(|p| p.live.as_ref()) {
            if let Some(n) = pl.next_event(t) {
                next = Some(next.map_or(n, |m| m.min(n)));
            }
        }
        t = next.map_or(until, |n| n.min(until));
    }
    let l = live(vm);
    l.t = until;
    l.now = until;
    for pl in l.partners.iter_mut().filter_map(|p| p.live.as_mut()) {
        pl.t = until;
        pl.now = until;
    }
    Ok(None)
}

/// A turn of the program alongside `j` on its VM `p`: its run is lent to
/// it for `f`, and what it wrote, whole lines, goes to the output.
fn turn(
    vm: &mut Vm,
    p: &mut Vm,
    j: usize,
    buf: &RefCell<Vec<u8>>,
    f: impl FnOnce(&mut Vm) -> R<()>,
) -> R<()> {
    p.process.tasks = live(vm).partners[j].live.take();
    let result = f(p);
    live(vm).partners[j].live = p.process.tasks.take();
    let text = {
        let mut b = buf.borrow_mut();
        let end = b.iter().rposition(|&c| c == b'\n').map_or(0, |e| e + 1);
        b.drain(..end).collect::<Vec<u8>>()
    };
    for line in String::from_utf8_lossy(&text).lines() {
        vm.write_line(line)?;
    }
    result
}

/// Pass on what left each program over a link, to arrive at the other
/// end after the link's latency (LN-1360): a shared value as a
/// publication there, an item as one sent there.
fn pass_on(l: &mut Live) {
    let routes = l.system.routes.clone();
    let mut moving: Vec<(usize, i64, usize, Value)> = std::mem::take(&mut l.outbox)
        .into_iter()
        .map(|(at, i, v)| (0, at, i, v))
        .collect();
    for (j, p) in l.partners.iter_mut().enumerate() {
        if let Some(pl) = p.live.as_mut() {
            let out = std::mem::take(&mut pl.outbox);
            moving.extend(out.into_iter().map(|(at, i, v)| (j + 1, at, i, v)));
        }
    }
    for (side, at, i, v) in moving {
        for r in routes.iter().filter(|r| r.from == (side, i)) {
            let target: &mut Live = if r.to.0 == 0 {
                &mut *l
            } else {
                match l.partners.get_mut(r.to.0 - 1).and_then(|p| p.live.as_mut()) {
                    Some(pl) => pl,
                    None => continue,
                }
            };
            target
                .pending
                .push((at + r.latency, target.seq, r.to.1, v.clone()));
            target.seq += 1;
        }
    }
}

/// Write the faults reported and what the watched connections did, in
/// order.
fn flush(vm: &mut Vm) -> R<()> {
    let lines = {
        let l = live(vm);
        let system = l.system.clone();
        let unit = &system.base;
        for (at, kind, source) in std::mem::take(&mut l.faults) {
            let task = || {
                system
                    .tasks
                    .iter()
                    .find(|t| t.part == source)
                    .map_or("", |t| t.name.as_str())
            };
            let what = match kind {
                Fault::Overrun => format!("`{}` overran its budget and was stopped", task()),
                Fault::Dropped => format!(
                    "`{}` was full and dropped its oldest item, the first time",
                    system
                        .conns
                        .iter()
                        .find(|c| c.part == Some(source))
                        .map_or("", |c| c.name.as_str())
                ),
                Fault::Early => format!("`{}` was raised again while one was waiting", task()),
            };
            l.trace.push(format!(
                "{at} {unit}: fault: {what} ({}, {})",
                kind.member(),
                system.parts.get(source).map_or("", String::as_str)
            ));
        }
        let now = l.now;
        for (i, v) in std::mem::take(&mut l.sent) {
            let name = l.conns[i].name.clone();
            l.trace
                .push(format!("{now} {unit}: {name} <- {}", v.display()));
        }
        std::mem::take(&mut l.trace)
    };
    for line in lines {
        vm.write_line(&line)?;
    }
    Ok(())
}
