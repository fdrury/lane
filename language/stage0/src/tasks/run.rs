//! Running a program with tasks on the VM, in logical time (section 7.2
//! of the concurrency proposal).
//!
//! `lane run brake.lane --script brake.script` releases each job at its
//! time, in time order, and runs it to its end, in priority order at one
//! instant (LN-506). Every job takes no logical time. Shared values follow
//! logical execution time (LN-503): a job reads them as they were at its
//! release, and what it publishes becomes visible at its deadline; at one
//! instant, publications come before releases. Channels deliver at once
//! (LN-503), and a full channel drops its oldest item and counts it
//! (LN-504). So what each job computes depends only on the release
//! times, which the bakery fixes, and never on how long anything took: a
//! run on the host is evidence about the target's results (not its
//! timing) whenever every deadline is met.
//!
//! The script (`read_script`) is written in the bakery's form. It says how
//! long the run lasts, feeds the connections the bakery marks `outside`,
//! raises interrupts, and names connections to watch, whose values are
//! written as they change:
//!
//! ```text
//! run {
//!     until__milliseconds: 50,
//! }
//!
//! publish raw_speed__rpm_i_shared {
//!     at__milliseconds: 0,
//!     value: 800,
//! }
//!
//! interrupt overspeed {
//!     at__microseconds: 30_500,
//! }
//!
//! overrun speed_input {
//!     at__milliseconds: 20,
//! }
//!
//! watch throttle__percent_i_shared {
//! }
//! ```
//!
//! **Faults** (LN-508, section 4.4). The VM has no real time, so a job
//! overruns only when the script says so (`overrun`): the first job of
//! that task released at or after the time runs, then is stopped at its
//! end, before it returns, as the kernel's budget timer would stop it.
//! Its new state is dropped and the task keeps its old one, nothing it
//! published becomes visible (under logical execution time a publication
//! waits for the deadline, which a stopped job never reaches), and what
//! it sent stays sent (channels deliver at once). The fault is reported
//! when the budget runs out, at its release plus its budget. A channel's
//! first drop (LN-504) and an interrupt raised again while one is waiting
//! (LN-1267) are reported at once. Each fault is written to the output,
//! and goes to the health step on its built-in fault channel, if the
//! bakery declares one (`health monitor { ... }`): an event task whose
//! item is a `Task_Fault` (`tasks::recipe`).
//!
//! Native code doesn't run tasks yet (LN-511): Lane's kernel, Oven, isn't
//! built, so `lane build` refuses a program with tasks (L0701).

use std::collections::VecDeque;
use std::io::Write;

use super::wiring::{by_bakery_name, System, Times};
use crate::ast::{Item, Program};
use crate::bakery::{self, Initial};
use crate::diag::Diagnostic;
use crate::names::{self, ConnKind};
use crate::span::Span;
use crate::value::{rt, RecordInfo, RecordValue, Value, R};
use std::rc::Rc;

/// The connections of a running system, and the job that runs now: what
/// the concurrency built-ins see (`builtins::run`).
pub struct Live {
    conns: Vec<ConnState>,
    /// The current job's release (LN-509).
    now: i64,
    /// The current job's deadline, from its release.
    deadline: i64,
    /// Publications waiting for their deadline (LN-503): when they become
    /// visible, in order, the connection, and the value.
    pending: Vec<(i64, u64, usize, Value)>,
    seq: u64,
    /// What a watched channel was sent, to write when the job ends.
    sent: Vec<(usize, Value)>,
    /// The health step's fault channel (LN-508), if the bakery has one.
    health: Option<usize>,
    /// Each connection's member of `Task_Part`, a channel's (LN-1301).
    parts_of_conns: Vec<Option<usize>>,
    /// `Task_Fault`, as the VM holds a record of it.
    fault_info: Option<Rc<RecordInfo>>,
    /// Faults reported since the last were written: (when, kind, its
    /// source's member of `Task_Part`).
    faults: Vec<(i64, Fault, usize)>,
    /// The members of `Task_Part` (LN-1301).
    parts: Vec<String>,
}

/// What the runtime tells the health step (LN-508): the members of
/// `Task_Fault_Kind`, in order (`tasks::recipe`).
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
    /// Its member of `Task_Fault_Kind`.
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

    /// Run a concurrency built-in (`builtins::TASK_BUILTINS`).
    pub fn call(&mut self, name: &str, args: Vec<Value>, span: Span) -> R<Option<Value>> {
        let mut args = args.into_iter();
        match name {
            "release_time" | "clock_time" => Ok(Some(Value::Int(self.now))),
            "latest" => {
                let i = self.index(&args.next().unwrap_or(Value::Null), span)?;
                Ok(Some(self.conns[i].value.clone()))
            }
            "received" => {
                let i = self.index(&args.next().unwrap_or(Value::Null), span)?;
                Ok(Some(self.conns[i].queue.pop_front().unwrap_or(Value::Null)))
            }
            "publish" => {
                let i = self.index(&args.next().unwrap_or(Value::Null), span)?;
                let v = args.next().unwrap_or(Value::Null).kept();
                self.pending
                    .push((self.now + self.deadline, self.seq, i, v));
                self.seq += 1;
                Ok(None)
            }
            "send" => {
                let i = self.index(&args.next().unwrap_or(Value::Null), span)?;
                let v = args.next().unwrap_or(Value::Null).kept();
                self.deliver(i, v);
                Ok(None)
            }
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
        let c = &mut self.conns[i];
        if c.watched {
            self.sent.push((i, v.clone()));
        }
        let c = &mut self.conns[i];
        c.queue.push_back(v);
        if c.queue.len() > c.capacity {
            c.queue.pop_front();
            c.dropped += 1;
            if c.dropped == 1 && Some(i) != self.health {
                let part = self.parts_of_conns[i].unwrap_or(0);
                self.report(self.now, Fault::Dropped, part);
            }
        }
    }

    /// Report a fault at `at` (LN-508): written to the output, and sent to
    /// the health step, if there is one. `source` is its member of
    /// `Task_Part` (LN-1301).
    fn report(&mut self, at: i64, kind: Fault, source: usize) {
        self.faults.push((at, kind, source));
        let member = self.parts.get(source).cloned().unwrap_or_default();
        let (Some(h), Some(info)) = (self.health, self.fault_info.clone()) else {
            return;
        };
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
}

/// What a script does at one time.
#[derive(Debug, Clone)]
enum Feed {
    Publish(usize, Initial),
    Send(usize, Initial),
    Interrupt(usize),
    /// The task's next job overruns its budget (LN-508).
    Overrun(usize),
}

/// A test script, checked: how long the run lasts (exclusive), what it
/// feeds and when, in the clock's unit, and what it watches.
#[derive(Debug, Clone)]
pub struct Script {
    pub until: i64,
    feeds: Vec<(i64, Feed)>,
    watched: Vec<usize>,
}

const SCRIPT_HELP: &str = "a script is blocks of `key: value` pairs, as the bakery is: `run { until__milliseconds: 50, }`, `publish speed__rpm_i_shared { at__milliseconds: 5, value: 800, }`, `send commands__command_channel { at__milliseconds: 9, value: START__COMMAND, }`, `interrupt wheel_edge { at__microseconds: 250, }`, `overrun speed_input { at__milliseconds: 20, }`, and `watch throttle__percent_i_shared { }` (section 7.2 of the concurrency proposal)";

/// Read and check a test script against the system it drives (L0865).
/// Diagnostics carry no file: the caller names the script's.
pub fn read_script(
    source: &str,
    system: &System,
    program: &Program,
) -> (Option<Script>, Vec<Diagnostic>) {
    let (blocks, mut diags) = bakery::read_blocks(source);
    let bad = |diags: &mut Vec<Diagnostic>, span: Span, message: String, help: &str| {
        diags.push(Diagnostic::error("L0865", span, message).with_help(help));
    };
    let Some(times) = Times::new(program, &system.clock) else {
        return (None, diags);
    };
    let mut until = None;
    let mut feeds = Vec::new();
    let mut watched = Vec::new();
    for b in &blocks {
        let name = b.name.as_ref().map(|n| n.value.join("::"));
        let time = |key: &str| -> Option<(bakery::Duration, Span)> {
            b.pairs.iter().find_map(|p| {
                let unit = p.key.value.strip_prefix(key)?.strip_prefix("__")?;
                match p.value.value {
                    bakery::Value::Number(count) => Some((
                        bakery::Duration {
                            count,
                            unit: unit.to_string(),
                            span: p.key.span.to(p.value.span),
                        },
                        p.key.span,
                    )),
                    _ => None,
                }
            })
        };
        let ticks =
            |diags: &mut Vec<Diagnostic>, key: &str| -> Option<i64> {
                let Some((d, _)) = time(key) else {
                    diags.push(
                        Diagnostic::error(
                            "L0865",
                            b.kind.span,
                            format!("this `{}` block needs `{key}__<unit>`", b.kind.value),
                        )
                        .with_help(format!("a time names its unit: `{key}__milliseconds: 5,`")),
                    );
                    return None;
                };
                match times.ticks(&d) {
                    Ok(t) => Some(t),
                    Err(why) => {
                        diags.push(Diagnostic::error("L0865", d.span, why).with_help(
                            "a script's times convert exactly to the clock's unit (R25)",
                        ));
                        None
                    }
                }
            };
        let value = |diags: &mut Vec<Diagnostic>| -> Option<Initial> {
            let p = b.pairs.iter().find(|p| p.key.value == "value");
            match p.map(|p| &p.value.value) {
                Some(bakery::Value::Number(n)) => Some(Initial::Number(*n)),
                Some(bakery::Value::Flag(f)) => Some(Initial::Flag(*f)),
                Some(bakery::Value::Name(n)) => Some(Initial::Name(n.clone())),
                _ => {
                    diags.push(
                        Diagnostic::error("L0865", b.kind.span, format!("this `{}` block needs a `value`", b.kind.value))
                            .with_help("a value is a whole number, `true` or `false`, or the name of a constant of the program"),
                    );
                    None
                }
            }
        };
        let conn = |diags: &mut Vec<Diagnostic>, want: ConnKind| -> Option<usize> {
            let n = name.as_deref().unwrap_or("");
            let span = b.name.as_ref().map_or(b.kind.span, |n| n.span);
            match system.conns.iter().position(|c| c.name == n) {
                Some(i) if system.conns[i].kind != want => {
                    diags.push(
                        Diagnostic::error(
                            "L0865",
                            span,
                            format!(
                                "`{n}` is a {}, and `{}` writes a {}",
                                system.conns[i].kind.noun(),
                                b.kind.value,
                                want.noun()
                            ),
                        )
                        .with_help(SCRIPT_HELP),
                    );
                    None
                }
                Some(i) if !system.conns[i].outside && b.kind.value != "watch" => {
                    diags.push(Diagnostic::error("L0865", span, format!("`{n}` is written by a step, so a script can't write it too")).with_help("a script feeds only the connections the bakery marks `outside: true,`: each connection has one writer (LN-502)"));
                    None
                }
                Some(i) => Some(i),
                None => {
                    diags.push(
                        Diagnostic::error(
                            "L0865",
                            span,
                            format!("`{n}` is no shared value or channel of the bakery"),
                        )
                        .with_help(SCRIPT_HELP),
                    );
                    None
                }
            }
        };
        match b.kind.value.as_str() {
            "run" => {
                if until.is_some() {
                    bad(
                        &mut diags,
                        b.kind.span,
                        "a script has one `run` block".into(),
                        SCRIPT_HELP,
                    );
                }
                until = ticks(&mut diags, "until");
            }
            "publish" | "send" => {
                let want = if b.kind.value == "send" {
                    ConnKind::Channel
                } else {
                    ConnKind::Shared
                };
                let (Some(i), Some(at), Some(v)) = (
                    conn(&mut diags, want),
                    ticks(&mut diags, "at"),
                    value(&mut diags),
                ) else {
                    continue;
                };
                if let Some(why) =
                    value_problem(&v, &system.conns[i].name, system.conns[i].range, program)
                {
                    let span = b
                        .pairs
                        .iter()
                        .find(|p| p.key.value == "value")
                        .map_or(b.kind.span, |p| p.value.span);
                    bad(&mut diags, span, why, "a value is a constant of the program with the type and unit the connection carries, or a whole number in its range");
                    continue;
                }
                feeds.push((
                    at,
                    if want == ConnKind::Shared {
                        Feed::Publish(i, v)
                    } else {
                        Feed::Send(i, v)
                    },
                ));
            }
            "interrupt" => {
                let n = name.clone().unwrap_or_default();
                let Some(k) = system.tasks.iter().position(|t| t.interrupt && t.name == n) else {
                    let span = b.name.as_ref().map_or(b.kind.span, |n| n.span);
                    bad(
                        &mut diags,
                        span,
                        format!("`{n}` is no interrupt of the bakery"),
                        SCRIPT_HELP,
                    );
                    continue;
                };
                if let Some(at) = ticks(&mut diags, "at") {
                    feeds.push((at, Feed::Interrupt(k)));
                }
            }
            "overrun" => {
                let n = name.clone().unwrap_or_default();
                let Some(k) = system.tasks.iter().position(|t| t.name == n) else {
                    let span = b.name.as_ref().map_or(b.kind.span, |n| n.span);
                    bad(
                        &mut diags,
                        span,
                        format!("`{n}` is no task, interrupt, or health step of the bakery"),
                        SCRIPT_HELP,
                    );
                    continue;
                };
                if let Some(at) = ticks(&mut diags, "at") {
                    feeds.push((at, Feed::Overrun(k)));
                }
            }
            "watch" => {
                let n = name.clone().unwrap_or_default();
                match system.conns.iter().position(|c| c.name == n) {
                    Some(i) => watched.push(i),
                    None => {
                        let span = b.name.as_ref().map_or(b.kind.span, |n| n.span);
                        bad(
                            &mut diags,
                            span,
                            format!("`{n}` is no shared value or channel of the bakery"),
                            SCRIPT_HELP,
                        );
                    }
                }
            }
            other => bad(
                &mut diags,
                b.kind.span,
                format!("`{other}` is not a kind of script block"),
                SCRIPT_HELP,
            ),
        }
    }
    let Some(until) = until else {
        if !diags.iter().any(|d| d.message.contains("`run`")) {
            diags.push(
                Diagnostic::error("L0865", Span::default(), "the script has no `run` block".to_string())
                    .with_help("say how long the run lasts: `run {`, then `    until__milliseconds: 50,`, then `}`"),
            );
        }
        return (None, diags);
    };
    // Stable: feeds at one time happen in the order written.
    feeds.sort_by_key(|(at, _)| *at);
    let ok = diags.is_empty();
    (
        ok.then_some(Script {
            until,
            feeds,
            watched,
        }),
        diags,
    )
}

/// Why a value written in a script doesn't suit the connection `conn`.
fn value_problem(
    v: &Initial,
    conn: &str,
    range: Option<(i128, i128)>,
    program: &Program,
) -> Option<String> {
    let unit = names::connection_of(conn).map_or("", |(_, u)| u);
    match v {
        Initial::Number(n) => {
            if names::letter(unit) != Some('i') {
                return Some(format!(
                    "`{conn}` carries `__{unit}`, and a bare number is only a whole number (`_i`)"
                ));
            }
            match range {
                Some((lo, hi)) if i128::from(*n) < lo || i128::from(*n) > hi => {
                    Some(format!("{n} is outside the range {lo} to {hi} of `{conn}`"))
                }
                _ => None,
            }
        }
        Initial::Flag(_) => {
            (unit != "flag").then(|| format!("`{conn}` carries `__{unit}`, not a flag"))
        }
        Initial::Name(c) => {
            let constants: std::collections::HashMap<String, &crate::ast::Decl> = program
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Decl(d) if d.is_const => Some((d.name.norm.clone(), d)),
                    _ => None,
                })
                .collect();
            match by_bakery_name(&constants, c) {
                None => Some(format!(
                    "`{}` is not a constant of the program",
                    c.to_ascii_uppercase()
                )),
                Some((_, d)) => {
                    let theirs = names::unit(&d.name.norm).unwrap_or("");
                    (theirs != unit).then(|| {
                        format!(
                            "`{}` is `__{theirs}`, and `{conn}` carries `__{unit}`",
                            d.name.text
                        )
                    })
                }
            }
        }
    }
}

/// A starting value as the VM holds it.
fn value_of(vm: &crate::vm::Vm, v: &Initial) -> Value {
    match v {
        Initial::Number(n) => Value::Int(*n as i64),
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

/// Run `system` on the VM in logical time, fed by `script` (section 7.2).
/// Watched connections and what the steps write go to `out`.
pub fn run(
    program: &Program,
    system: &System,
    script: &Script,
    base_dir: std::path::PathBuf,
    out: &mut dyn Write,
    process: crate::process::Process,
) -> Result<(), Diagnostic> {
    let ir = crate::ir::lower(program);
    let mut trace: Vec<String> = Vec::new();
    let mut vm = crate::vm::Vm::new(&ir, base_dir, out);
    vm.process = process;
    vm.init_globals()?;
    let conns: Vec<ConnState> = system
        .conns
        .iter()
        .enumerate()
        .map(|(i, c)| ConnState {
            name: c.name.clone(),
            value: c.initial.as_ref().map_or(Value::Null, |v| value_of(&vm, v)),
            queue: VecDeque::new(),
            capacity: c.capacity as usize,
            dropped: 0,
            watched: script.watched.contains(&i),
        })
        .collect();
    let mut states: Vec<Option<Value>> = system
        .tasks
        .iter()
        .map(|t| t.initial.as_ref().map(|v| value_of(&vm, v)))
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
    vm.process.tasks = Some(Box::new(Live {
        conns,
        now: 0,
        deadline: 0,
        pending: Vec::new(),
        seq: 0,
        sent: Vec::new(),
        health: system.health,
        parts_of_conns: system.conns.iter().map(|c| c.part).collect(),
        fault_info,
        faults: Vec::new(),
        parts: system.parts.clone(),
    }));
    let order = system.by_priority();
    let n = system.tasks.len();
    let mut next_release: Vec<Option<i64>> = system
        .tasks
        .iter()
        .map(|t| t.every.map(|(_, off)| off))
        .collect();
    let mut last: Vec<Option<i64>> = vec![None; n];
    let mut raised: Vec<bool> = vec![false; n];
    // Each task's coming overruns, in time order (LN-508), and the faults
    // of stopped jobs, reported when their budgets run out.
    let mut overruns: Vec<VecDeque<i64>> = vec![VecDeque::new(); n];
    let mut late: Vec<(i64, usize)> = Vec::new();
    let mut feed = 0;
    let mut t: i64 = 0;
    let unit = system.base.clone();
    fn live<'v>(vm: &'v mut crate::vm::Vm) -> &'v mut Live {
        vm.process.tasks.as_mut().expect("running")
    }
    while t < script.until {
        // Publications whose deadline has come, before any release now.
        {
            let l = live(&mut vm);
            l.pending.sort_by_key(|(at, seq, _, _)| (*at, *seq));
            let due: Vec<(i64, u64, usize, Value)> =
                l.pending.iter().filter(|p| p.0 <= t).cloned().collect();
            l.pending.retain(|p| p.0 > t);
            for (_, _, i, v) in due {
                if l.conns[i].watched {
                    trace.push(format!(
                        "{t} {unit}: {} := {}",
                        l.conns[i].name,
                        v.display()
                    ));
                }
                l.conns[i].value = v;
            }
        }
        // Jobs stopped at their budget, reported now (LN-508).
        {
            let l = live(&mut vm);
            l.now = t;
            late.sort_by_key(|(at, k)| (*at, *k));
            let due: Vec<usize> = late.iter().filter(|f| f.0 <= t).map(|f| f.1).collect();
            late.retain(|f| f.0 > t);
            for k in due {
                l.report(t, Fault::Overrun, system.tasks[k].part);
            }
        }
        // What the script feeds now: from outside, so at once.
        while feed < script.feeds.len() && script.feeds[feed].0 <= t {
            match &script.feeds[feed].1 {
                Feed::Publish(i, v) => {
                    let v = value_of(&vm, v);
                    let l = live(&mut vm);
                    if l.conns[*i].watched {
                        trace.push(format!(
                            "{t} {unit}: {} := {}",
                            l.conns[*i].name,
                            v.display()
                        ));
                    }
                    l.conns[*i].value = v;
                }
                Feed::Send(i, v) => {
                    let v = value_of(&vm, v);
                    live(&mut vm).deliver(*i, v);
                }
                Feed::Interrupt(k) => {
                    // Raised again while one waits: handled once, so it is
                    // a fault (LN-1267).
                    if raised[*k] {
                        let l = live(&mut vm);
                        l.now = t;
                        l.report(t, Fault::Early, system.tasks[*k].part);
                    }
                    raised[*k] = true;
                }
                Feed::Overrun(k) => overruns[*k].push_back(script.feeds[feed].0),
            }
            feed += 1;
        }
        flush(&mut vm, &mut trace, t, &unit, system)?;
        // Every job released now, run to its end in priority order.
        let mut ran = vec![false; n];
        loop {
            let ready = order.iter().copied().find(|&k| {
                let task = &system.tasks[k];
                if ran[k] {
                    return false;
                }
                let spaced = last[k].is_none_or(|l| l + task.separation <= t);
                if task.every.is_some() {
                    next_release[k] == Some(t)
                } else if task.interrupt {
                    raised[k] && spaced
                } else if let Some(c) = task.on {
                    spaced
                        && !vm.process.tasks.as_ref().expect("running").conns[c]
                            .queue
                            .is_empty()
                } else {
                    false
                }
            });
            let Some(k) = ready else { break };
            let task = &system.tasks[k];
            ran[k] = true;
            last[k] = Some(t);
            raised[k] = false;
            if let Some((period, _)) = task.every {
                next_release[k] = Some(t + period);
            }
            // A job the script makes overrun is stopped at its end
            // (LN-508): its new state and its publications are dropped.
            let stopped = overruns[k].front().is_some_and(|&at| at <= t);
            if stopped {
                overruns[k].pop_front();
            }
            let mut args: Vec<Value> = Vec::new();
            if let Some(s) = states[k].clone() {
                args.push(s);
            }
            let first_seq = live(&mut vm).seq;
            {
                let l = live(&mut vm);
                l.now = t;
                l.deadline = task.deadline;
                if let Some(c) = task.on {
                    args.push(l.conns[c].queue.pop_front().unwrap_or(Value::Null));
                }
            }
            args.extend(task.args.iter().map(|&i| Value::Int(i as i64)));
            let result = vm.call_step(steps[k], args)?;
            if stopped {
                live(&mut vm).pending.retain(|p| p.1 < first_seq);
                late.push((t + task.budget, k));
            } else {
                states[k] = result;
            }
            flush(&mut vm, &mut trace, t, &unit, system)?;
        }
        // The next time anything happens.
        let l = vm.process.tasks.as_ref().expect("running");
        let mut next: Option<i64> = None;
        let mut consider = |at: i64| {
            if at > t {
                next = Some(next.map_or(at, |n: i64| n.min(at)));
            }
        };
        next_release.iter().flatten().for_each(|&at| consider(at));
        l.pending.iter().for_each(|p| consider(p.0));
        late.iter().for_each(|f| consider(f.0));
        if let Some((at, _)) = script.feeds.get(feed) {
            consider(*at);
        }
        for k in 0..n {
            let task = &system.tasks[k];
            let waiting = (task.interrupt && raised[k])
                || task.on.is_some_and(|c| !l.conns[c].queue.is_empty());
            if waiting {
                consider(last[k].map_or(t + 1, |l| (l + task.separation).max(t + 1)));
            }
        }
        match next {
            Some(at) => t = at,
            None => break,
        }
    }
    let _ = trace;
    Ok(())
}

/// Write the faults reported and what the watched connections did, in
/// order.
fn flush(
    vm: &mut crate::vm::Vm,
    trace: &mut Vec<String>,
    t: i64,
    unit: &str,
    system: &System,
) -> Result<(), Diagnostic> {
    let faults = std::mem::take(&mut vm.process.tasks.as_mut().expect("running").faults);
    for (at, kind, source) in faults {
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
        trace.push(format!(
            "{at} {unit}: fault: {what} ({}, {})",
            kind.member(),
            system.parts.get(source).map_or("", String::as_str)
        ));
    }
    let sent = std::mem::take(&mut vm.process.tasks.as_mut().expect("running").sent);
    for (i, v) in sent {
        let name = vm.process.tasks.as_ref().expect("running").conns[i]
            .name
            .clone();
        trace.push(format!("{t} {unit}: {name} <- {}", v.display()));
    }
    for line in trace.drain(..) {
        vm.write_line(&line)?;
    }
    Ok(())
}
