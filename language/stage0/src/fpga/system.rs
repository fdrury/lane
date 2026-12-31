//! A program's tasks as one FPGA module (design notes 11.1 and 13.12):
//! `lane fpga <file>` with no `--top`, on a program whose bakery block
//! has tasks.
//!
//! Each task's step is a module of its own, built as a function is (a
//! state machine when it loops), and the top module runs them side by
//! side, each its own process, with what the kernel does on a processor
//! made into logic:
//!
//! - **Time.** `tick__flag`, set for one clock cycle each unit of the
//!   program's clock (each microsecond for `release_microseconds`), is
//!   an instant; the first is time 0. Nothing is a clock of its own: a
//!   release is an enable on the one clock, as FPGA design wants.
//! - **Releases.** A periodic task counts ticks down to its next release;
//!   an event task starts when its channel holds an item and its
//!   separation has passed. A job starts in a cycle after the tick, so
//!   it sees what became visible at that instant.
//! - **Shared values** follow logical execution time (LN-503), as on the
//!   VM: each is a register, which a job reads as it was when the job
//!   started; what a job publishes waits in a register of its task's and
//!   becomes visible at the job's deadline, counted in ticks.
//! - **Channels** are FIFOs of their declared capacity: a send is
//!   delivered at once, and a full FIFO drops its oldest item (LN-504).
//! - **Budgets.** A job still running when its budget's ticks run out is
//!   stopped (its module reset): its task keeps its old state, nothing it
//!   published becomes visible, and `<task>__overran__flag` is set. A
//!   job still running when the next tick comes sets `<task>__late__flag`:
//!   from then on the circuit may differ from the VM (LN-2058).
//! - **Checks.** A step's kept check failing sets `fault__flag` and stops
//!   the system, as a failed check stops a Lane program.
//!
//! So a run on the circuit gives the VM's results (`lane run` of a test
//! program) whenever each job ends within the tick it started in.

use std::fmt::Write;

use super::exec::{self, ConnIn};
use super::graph::{self, Kind};
use super::{port_of, Design, Options, Port, PortInfo, Refusal};
use crate::bakery::Initial;
use crate::ir::Program;
use crate::names::ConnKind;
use crate::span::Span;
use crate::tasks::wiring::System;
use crate::types::Type;

/// A connection as the circuit holds it.
pub struct Conn {
    pub name: String,
    pub kind: Kind,
    pub channel: bool,
    pub capacity: usize,
    /// Written from outside the program: an input port.
    pub outside: bool,
    pub initial: i128,
    /// A channel's item, a value a field: one for a single value, three
    /// for the health step's `task_fault`.
    pub leaves: Vec<Kind>,
    /// A channel's member of `task_part` (LN-1301).
    pub part: Option<usize>,
}

/// A task: its step's module and its release.
pub struct Step {
    pub task: String,
    pub design: Design,
    pub every: Option<(i64, i64)>,
    pub on: Option<usize>,
    pub separation: i64,
    pub deadline: i64,
    pub budget: i64,
    /// 0 is the highest (LN-506).
    pub priority: usize,
    /// Its member of `task_part` (LN-1301).
    pub part: usize,
    /// An interrupt: released by `<task>__raise__flag`.
    pub interrupt: bool,
    /// The state's starting value, a value a field when it is a record
    /// (empty when the step has none): the module's first inputs, and
    /// its results.
    pub state: Vec<i128>,
    /// The step takes its channel's item: the module's next input.
    pub item: bool,
}

/// A program's tasks, synthesized.
pub struct SystemDesign {
    pub file: String,
    pub name: String,
    /// The unit a tick is.
    pub base: String,
    pub conns: Vec<Conn>,
    pub steps: Vec<Step>,
    /// The health step's fault channel (LN-508).
    pub health: Option<usize>,
    /// Each shared value that holds a record: a shared value a field,
    /// the first at the record's own place in `conns`, the others after
    /// the bakery's connections.
    pub records: Vec<RecordConn>,
}

/// A shared value that holds a record of single values.
pub struct RecordConn {
    pub name: String,
    /// The record type's name as declared, and its fields'.
    pub ty: String,
    pub fields: Vec<String>,
    /// Each field's shared value, by its place in `conns`.
    pub conns: Vec<usize>,
}

fn refuse(span: Span, message: String) -> Refusal {
    Refusal {
        code: "L1209",
        span,
        message,
    }
}

/// A bakery starting value as a number.
fn initial_value(prog: &Program, v: &Initial, what: &str) -> Result<i128, Refusal> {
    match v {
        Initial::Number(n, _) => Ok(i128::from(*n)),
        Initial::Flag(f) => Ok(i128::from(*f)),
        Initial::Name(c) => {
            let mut sink = std::io::sink();
            let mut vm = crate::vm::Vm::new(prog, std::path::PathBuf::new(), &mut sink);
            let value = vm
                .init_globals()
                .ok()
                .and_then(|_| vm.global(c).or_else(|| vm.global_ending(&format!(":{c}"))));
            match value {
                Some(crate::value::Value::Int(n)) => Ok(i128::from(n)),
                Some(crate::value::Value::Bool(b)) => Ok(i128::from(b)),
                Some(crate::value::Value::Char(ch)) => Ok(i128::from(ch)),
                Some(crate::value::Value::Choice { index, .. }) => Ok(i128::from(index)),
                _ => Err(refuse(
                    Span::default(),
                    format!("the starting value `{c}` of {what} is not a single value the FPGA target holds"),
                )),
            }
        }
    }
}

/// A starting state as numbers: one, or a record constant's fields
/// (each a single value) in their order.
fn initial_fields(prog: &Program, v: &Initial, what: &str) -> Result<Vec<i128>, Refusal> {
    if let Initial::Name(c) = v {
        let mut sink = std::io::sink();
        let mut vm = crate::vm::Vm::new(prog, std::path::PathBuf::new(), &mut sink);
        let value = vm
            .init_globals()
            .ok()
            .and_then(|_| vm.global(c).or_else(|| vm.global_ending(&format!(":{c}"))));
        if let Some(crate::value::Value::Record(r)) = value {
            return r
                .fields
                .iter()
                .map(|f| match f {
                    crate::value::Value::Int(n) => Ok(i128::from(*n)),
                    crate::value::Value::Bool(b) => Ok(i128::from(*b)),
                    crate::value::Value::Char(ch) => Ok(i128::from(*ch)),
                    crate::value::Value::Choice { index, .. } => Ok(i128::from(*index)),
                    _ => Err(refuse(
                        Span::default(),
                        format!("a field of the starting value `{c}` of {what} is not a single value the FPGA target holds"),
                    )),
                })
                .collect();
        }
    }
    Ok(vec![initial_value(prog, v, what)?])
}

/// A task's state register or its step's result: `<task>__state`, or
/// `<task>__state_<j>` a field when the state is a record.
pub(crate) fn state_name(task: &str, what: &str, j: usize, fields: usize) -> String {
    if fields == 1 {
        format!("{task}__{what}")
    } else {
        format!("{task}__{what}_{j}")
    }
}

/// Synthesizes every task of `system` and the module that runs them.
pub fn synthesize_system(
    ast: &crate::ast::Program,
    prog: &Program,
    system: &System,
    file: &str,
    options: &Options,
) -> Result<SystemDesign, Refusal> {
    // A time table of partitions (LN-505, LN-2249) gates releases by
    // windows, which the circuit doesn't have: refused rather than built
    // as if every task ran by its priority alone (LN-2253).
    if let Some(table) = &system.schedule {
        return Err(refuse(
            Span::default(),
            format!(
                "`{}` runs its tasks by the time table `{}`, which the FPGA target doesn't build yet: its circuit would run them by their priorities alone",
                system.program, table.name
            ),
        ));
    }
    // Each connection's interval: its declared range, or its type as the
    // first step that names it gives it.
    let mut kinds: Vec<Option<Kind>> = system
        .conns
        .iter()
        .map(|c| c.range.map(|(lo, hi)| Kind::Num(lo, hi)))
        .collect();
    // A record a connection carries, as the first step that names it
    // gives it.
    let mut records_of: Vec<Option<Type>> = vec![None; system.conns.len()];
    for t in &system.tasks {
        let Some(&index) = prog.func_index.get(&t.step.to_ascii_lowercase()) else {
            continue;
        };
        let func = &prog.funcs[index as usize];
        let first = func.params as usize - t.args.len();
        for (j, &c) in t.args.iter().enumerate() {
            let slot = &func.locals[first + j];
            if let (None, Type::Connection(_, inner)) = (kinds[c], &slot.ty) {
                kinds[c] = exec::kind_of(prog, inner, slot.range);
                if matches!(**inner, Type::Record(_)) && records_of[c].is_none() {
                    records_of[c] = Some((**inner).clone());
                }
            }
        }
    }
    let mut conns = Vec::new();
    // The fields of a record shared value but the first, after the
    // bakery's connections; and each record shared value.
    let mut extra: Vec<Conn> = Vec::new();
    let mut records: Vec<(u32, RecordConn)> = Vec::new();
    for (k, c) in system.conns.iter().enumerate() {
        if c.kind == ConnKind::Device || c.device.is_some() {
            return Err(refuse(
                Span::default(),
                format!(
                    "`{}` is a device register, which the FPGA target doesn't build yet",
                    c.name
                ),
            ));
        }
        if system.writers[k].len() > 1 {
            return Err(refuse(
                Span::default(),
                format!(
                    "`{}` is written by {} tasks; the FPGA target builds a connection with one writer",
                    c.name,
                    system.writers[k].len()
                ),
            ));
        }
        // The health step's channel carries `task_fault`: its kind (a
        // member of `task_fault_kind`), its source (of `task_part`), and
        // when.
        let fault = [
            Kind::Num(0, 2),
            Kind::Num(0, (system.parts.len() as i128 - 1).max(0)),
            Kind::Num(0, i128::from(i64::MAX)),
        ];
        if system.health == Some(k) {
            kinds[k] = Some(fault[0]);
        }
        // A channel whose item is a record of single values: a FIFO
        // register a field, each item's fields sent and taken together.
        if let (None, Some(ty), ConnKind::Channel, false, false) = (
            kinds[k],
            &records_of[k],
            c.kind,
            c.outside,
            system.health == Some(k),
        ) {
            let info = PortInfo { ast, func: None };
            let mut ports = Vec::new();
            let mut arrays = Vec::new();
            let name = c.name.replace('#', "");
            let p = port_of(
                prog,
                &info,
                &name,
                ty,
                None,
                Span::default(),
                &mut ports,
                &mut arrays,
                false,
                0,
            )?;
            let single = |q: &exec::ParamIn| matches!(q, exec::ParamIn::Scalar(..));
            if let exec::ParamIn::Record(_, fs) = &p {
                if arrays.is_empty() && fs.len() > 1 && fs.iter().all(single) {
                    let leaves: Vec<Kind> = ports.iter().map(|p| p.kind).collect();
                    conns.push(Conn {
                        name,
                        kind: leaves[0],
                        channel: true,
                        capacity: c.capacity.max(1) as usize,
                        outside: false,
                        initial: 0,
                        leaves,
                        part: c.part,
                    });
                    continue;
                }
            }
        }
        // A shared value holding a record of single values: a shared value
        // a field, each published and seen together.
        if let (None, Some(ty), ConnKind::Shared, false) =
            (kinds[k], &records_of[k], c.kind, c.outside)
        {
            let info = PortInfo { ast, func: None };
            let mut ports = Vec::new();
            let mut arrays = Vec::new();
            let name = c.name.replace('#', "");
            let p = port_of(
                prog,
                &info,
                &name,
                ty,
                None,
                Span::default(),
                &mut ports,
                &mut arrays,
                false,
                0,
            )?;
            let single = |q: &exec::ParamIn| matches!(q, exec::ParamIn::Scalar(..));
            if let exec::ParamIn::Record(rt, fs) = &p {
                if arrays.is_empty() && !fs.is_empty() && fs.iter().all(single) {
                    let initial = match &c.initial {
                        Some(v) => initial_fields(prog, v, &format!("`{}`", c.name))?,
                        None => vec![0; ports.len()],
                    };
                    if initial.len() != ports.len() {
                        return Err(refuse(
                            Span::default(),
                            format!(
                                "`{}`'s starting value has {} value(s), its record {}",
                                c.name,
                                initial.len(),
                                ports.len()
                            ),
                        ));
                    }
                    let Type::Record(r) = ty else { unreachable!() };
                    let mut group = Vec::new();
                    for (j, port) in ports.iter().enumerate() {
                        let at = if j == 0 {
                            k
                        } else {
                            system.conns.len() + extra.len()
                        };
                        group.push(at);
                        let conn = Conn {
                            name: port.name.clone(),
                            kind: port.kind,
                            channel: false,
                            capacity: 1,
                            outside: false,
                            initial: initial[j],
                            leaves: vec![port.kind],
                            part: c.part,
                        };
                        if j == 0 {
                            conns.push(conn);
                        } else {
                            extra.push(conn);
                        }
                    }
                    records.push((
                        *rt,
                        RecordConn {
                            name: name.clone(),
                            ty: prog.record_types[*rt as usize].name.text.clone(),
                            fields: info.fields(r).into_iter().map(|f| f.0).collect(),
                            conns: group,
                        },
                    ));
                    continue;
                }
            }
        }
        let Some(kind) = kinds[k] else {
            return Err(refuse(
                Span::default(),
                format!(
                    "`{}` carries a type the FPGA target doesn't hold as one value",
                    c.name
                ),
            ));
        };
        let initial = match &c.initial {
            Some(v) => initial_value(prog, v, &format!("`{}`", c.name))?,
            None => 0,
        };
        conns.push(Conn {
            // `#health__task_fault_channel` is no Verilog name.
            name: c.name.replace('#', ""),
            kind,
            channel: c.kind == ConnKind::Channel,
            capacity: c.capacity.max(1) as usize,
            outside: c.outside,
            initial,
            leaves: if system.health == Some(k) {
                fault.to_vec()
            } else {
                vec![kind]
            },
            part: c.part,
        });
    }
    conns.extend(extra);
    let mut conn_ins: Vec<ConnIn> = conns
        .iter()
        .map(|c| ConnIn {
            name: c.name.clone(),
            kind: c.kind,
            fields: None,
            item: (c.channel && c.leaves.len() > 1).then(|| c.leaves.clone()),
        })
        .collect();
    for (rt, r) in &records {
        conn_ins[r.conns[0]].fields = Some((*rt, r.conns.iter().map(|&i| i as u32).collect()));
    }
    // The bakery's connection a field's shared value belongs to.
    let owner = |i: usize| -> usize {
        records
            .iter()
            .find(|(_, r)| r.conns.contains(&i))
            .map_or(i, |(_, r)| r.conns[0])
    };
    let mut steps = Vec::new();
    for t in &system.tasks {
        if let Some((period, _)) = t.every {
            if t.deadline > period {
                return Err(refuse(
                    Span::default(),
                    format!(
                        "`{}` has a deadline longer than its period, which the FPGA target doesn't build yet",
                        t.name
                    ),
                ));
            }
        }
        let design = synthesize_step(ast, prog, t, &conn_ins, file, options)?;
        let state = match &t.initial {
            Some(v) => initial_fields(prog, v, &format!("`{}`'s state", t.name))?,
            None => Vec::new(),
        };
        if !state.is_empty() && state.len() != design.outputs.len() {
            // The step's state and its starting value disagree; the
            // checker refuses this first.
            return Err(refuse(
                Span::default(),
                format!(
                    "`{}`'s starting state has {} value(s), its step's state {}",
                    t.name,
                    state.len(),
                    design.outputs.len()
                ),
            ));
        }
        for e in &design.machine.events {
            if !system.writers[owner(e.conn as usize)].contains(&steps.len()) {
                // The wiring knows every writer; this can't happen.
                return Err(refuse(
                    Span::default(),
                    format!(
                        "`{}` writes a connection the wiring doesn't give it",
                        t.name
                    ),
                ));
            }
        }
        steps.push(Step {
            task: t.name.clone(),
            design,
            every: t.every,
            on: t.on,
            separation: t.separation,
            deadline: t.deadline,
            budget: t.budget,
            priority: t.priority,
            part: t.part,
            interrupt: t.interrupt,
            state,
            item: t.on.is_some(),
        });
    }
    Ok(SystemDesign {
        file: file.to_string(),
        name: system
            .program
            .rsplit("::")
            .next()
            .unwrap_or(&system.program)
            .to_string(),
        base: system.base.clone(),
        conns,
        steps,
        health: system.health,
        records: records.into_iter().map(|(_, r)| r).collect(),
    })
}

/// A task's step as a module, `<task>__step`: its state and item are
/// input ports, as a function's parameters are; `latest` of a shared
/// value and `release_time()` are inputs too, and each publication and
/// send is an output with a flag (design notes 13.12).
fn synthesize_step(
    ast: &crate::ast::Program,
    prog: &Program,
    task: &crate::tasks::wiring::TaskPlan,
    conns: &[ConnIn],
    file: &str,
    options: &Options,
) -> Result<Design, Refusal> {
    let norm = task.step.to_ascii_lowercase();
    let Some(&index) = prog.func_index.get(&norm) else {
        return Err(refuse(
            Span::default(),
            format!(
                "`{}`'s step `{}` is not in the program",
                task.name, task.step
            ),
        ));
    };
    let func = &prog.funcs[index as usize];
    let info = PortInfo {
        ast,
        func: ast.items.iter().find_map(|i| match i {
            crate::ast::Item::Function(f) if f.name.norm == norm => Some(f),
            _ => None,
        }),
    };
    let first_conn = func.params as usize - task.args.len();
    let mut inputs = Vec::new();
    let mut arrays = Vec::new();
    let mut params = Vec::new();
    for k in 0..func.params as usize {
        let slot = &func.locals[k];
        if k >= first_conn {
            params.push(exec::ParamIn::Conn(task.args[k - first_conn] as u32));
            continue;
        }
        let p = port_of(
            prog,
            &info,
            &slot.name.text,
            &slot.ty,
            slot.range,
            slot.name.span,
            &mut inputs,
            &mut arrays,
            false,
            0,
        )?;
        // The state, and a channel's item, may be a record of single
        // values (the health step's `task_fault`): an input a field.
        let item = task.on.is_some() && k == task.initial.is_some() as usize;
        let state = task.initial.is_some() && k == 0;
        let single = |q: &exec::ParamIn| matches!(q, exec::ParamIn::Scalar(..));
        let fields = match &p {
            exec::ParamIn::Record(_, fs) if item || state => fs.iter().all(single),
            q => single(q),
        };
        if !fields {
            return Err(refuse(
                slot.name.span,
                format!(
                    "`{}` of the step `{}` is not a single value (or, as the state or item, a record of them), which the FPGA target doesn't build for a task yet",
                    slot.name.text, func.name
                ),
            ));
        }
        params.push(p);
    }
    super::check_types(prog, index, true)?;
    let mut ctx = exec::Ctx::new(prog, index, params, options);
    ctx.for_step(conns.to_vec(), inputs.len() as u32);
    let machine = ctx.machine()?;
    if machine.graph.too_wide {
        return Err(Refusal {
            code: "L1204",
            span: func.span,
            message: format!(
                "a value in `{}` needs more than 128 bits, which the FPGA target does not support",
                func.name
            ),
        });
    }
    for (name, kind) in &machine.extra_inputs {
        inputs.push(Port {
            name: name.clone(),
            kind: *kind,
        });
    }
    let mut outputs = Vec::new();
    if func.gives {
        let mut no_arrays = Vec::new();
        let p = port_of(
            prog,
            &info,
            &func.name,
            &func.ty,
            func.result_range,
            func.span,
            &mut outputs,
            &mut no_arrays,
            true,
            0,
        )?;
        let single = |q: &exec::ParamIn| matches!(q, exec::ParamIn::Scalar(..));
        let fields = match &p {
            exec::ParamIn::Record(_, fs) => fs.iter().all(single),
            q => single(q),
        };
        if !fields {
            return Err(refuse(
                func.span,
                format!(
                    "the state `{}` gives is not a single value or a record of them, which the FPGA target doesn't build for a task yet",
                    func.name
                ),
            ));
        }
    }
    Ok(Design {
        file: file.to_string(),
        top: format!("{}__step", task.name),
        inputs,
        arrays,
        outputs,
        result_array: None,
        machine,
        ram_from: options.ram_from,
        conn_names: conns.iter().map(|c| c.name.clone()).collect(),
        timing: Vec::new(),
    })
}

/// Each item a step sends on channel `k` in a cycle, in order: its
/// events, a field each (one for a single value).
pub(crate) fn sends_of(s: &Step, k: usize) -> Vec<Vec<usize>> {
    let mut sends: Vec<(u32, u32, usize)> = s
        .design
        .machine
        .events
        .iter()
        .enumerate()
        .filter(|(_, e)| e.send && e.conn as usize == k)
        .map(|(j, e)| (e.slot, e.leaf, j))
        .collect();
    sends.sort();
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (slot, _, j) in sends {
        match out.last_mut() {
            Some(last) if s.design.machine.events[last[0]].slot == slot => last.push(j),
            _ => out.push(vec![j]),
        }
    }
    out
}

/// The bits of an unsigned counter that holds `n`.
fn counter_bits(n: i64) -> u32 {
    graph::unsigned_width(i128::from(n.max(1)))
}

fn range_of(kind: Kind) -> String {
    match kind {
        Kind::Flag => String::new(),
        Kind::Num(lo, hi) if lo >= 0 => format!("[{}:0] ", graph::unsigned_width(hi) - 1),
        k => format!("signed [{}:0] ", k.width() - 1),
    }
}

fn width_of(kind: Kind) -> u32 {
    match kind {
        Kind::Flag => 1,
        Kind::Num(lo, hi) if lo >= 0 => graph::unsigned_width(hi),
        k => k.width(),
    }
}

/// The names of a step module's output for an event: its flag and its
/// value.
pub fn event_names(conn: &str, e: &exec::EventPort) -> (String, String) {
    if e.send && e.leaves > 1 {
        (
            format!("{conn}__send{}_f{}__flag", e.slot, e.leaf),
            format!("{conn}__send{}_f{}", e.slot, e.leaf),
        )
    } else if e.send {
        (
            format!("{conn}__send{}__flag", e.slot),
            format!("{conn}__send{}", e.slot),
        )
    } else {
        (format!("{conn}__publish__flag"), format!("{conn}__publish"))
    }
}

impl SystemDesign {
    pub fn verilog(&self) -> String {
        let mut v = String::new();
        for s in &self.steps {
            v.push_str(&s.design.verilog());
            v.push('\n');
        }
        self.top(&mut v);
        v
    }

    fn top(&self, v: &mut String) {
        let n = &self.name;
        let _ = writeln!(
            v,
            "// Generated by `lane fpga` from `{}`, the tasks of program `{n}` (design notes 13.12).",
            self.file
        );
        let _ = writeln!(v, "// Verilog-2005, synthesizable. Do not edit.");
        let _ = writeln!(
            v,
            "// Set `tick__flag` for one clock cycle each {}: each is an instant, the first",
            self.base.trim_end_matches('s')
        );
        let _ = writeln!(
            v,
            "// time 0. Each task is a process of its own, started by its release (an enable,"
        );
        let _ = writeln!(
            v,
            "// not a clock); shared values follow logical execution time, visible at the"
        );
        let _ = writeln!(
            v,
            "// publishing job's deadline; channels are FIFOs that drop their oldest item when full."
        );
        for s in &self.steps {
            let release = match (s.every, s.on) {
                (Some((p, f)), _) => format!("every {p} tick(s), first at {f}"),
                (None, Some(c)) => format!(
                    "on `{}`, at least {} tick(s) apart",
                    self.conns[c].name, s.separation
                ),
                _ if s.interrupt => format!(
                    "an interrupt, by `{}__raise__flag`, at least {} tick(s) apart",
                    s.task, s.separation
                ),
                _ => "never".to_string(),
            };
            let _ = writeln!(
                v,
                "//   task `{}`: {release}; deadline {}, budget {} tick(s); {} cycle(s) a job at most{}",
                s.task,
                s.deadline,
                s.budget,
                if s.design.sequential() {
                    "a state machine, some".to_string()
                } else {
                    "combinational, 1".to_string()
                },
                ""
            );
        }
        let mut ports = vec![
            "    input wire clock".to_string(),
            "    input wire reset__flag".to_string(),
            "    input wire tick__flag".to_string(),
        ];
        for c in &self.conns {
            let r = range_of(c.kind);
            match (c.channel, c.outside) {
                (false, true) => ports.push(format!("    input wire {r}{}", c.name)),
                (false, false) => {
                    ports.push(format!("    output reg {r}{}", c.name));
                    ports.push(format!("    output reg {}__new__flag", c.name));
                }
                (true, true) => {
                    ports.push(format!("    input wire {r}{}__data", c.name));
                    ports.push(format!("    input wire {}__push__flag", c.name));
                }
                (true, false) => {}
            }
        }
        for s in self.steps.iter().filter(|s| s.interrupt) {
            ports.push(format!("    input wire {}__raise__flag", s.task));
        }
        for s in &self.steps {
            ports.push(format!("    output reg {}__overran__flag", s.task));
            ports.push(format!("    output reg {}__late__flag", s.task));
        }
        ports.push("    output reg fault__flag".to_string());
        let _ = writeln!(v, "module {n} (\n{}\n);", ports.join(",\n"));
        let _ = writeln!(v, "    reg [63:0] ticks;");
        let _ = writeln!(v, "    reg [63:0] instant;");
        let _ = writeln!(v, "    always @(posedge clock) begin");
        let _ = writeln!(
            v,
            "        if (reset__flag) begin ticks <= 64'd0; instant <= 64'd0; end"
        );
        let _ = writeln!(
            v,
            "        else if (tick__flag) begin instant <= ticks; ticks <= ticks + 64'd1; end"
        );
        let _ = writeln!(v, "    end");
        // Each task's wires, then the FIFOs (which need every start), then
        // each task's registers.
        for c in self.conns.iter().filter(|c| c.channel) {
            Self::fifo_regs(c, v);
        }
        for s in &self.steps {
            self.task_wires(s, v);
        }
        for (k, c) in self.conns.iter().enumerate() {
            if c.channel {
                self.fifo(k, c, v);
            }
        }
        for s in &self.steps {
            self.task_logic(s, v);
        }
        // Shared values: visible at the writer's deadline.
        for (k, c) in self.conns.iter().enumerate() {
            if c.channel || c.outside {
                continue;
            }
            let w = width_of(c.kind);
            let _ = writeln!(v, "    always @(posedge clock) begin");
            let _ = writeln!(v, "        {}__new__flag <= 1'b0;", c.name);
            let _ = writeln!(
                v,
                "        if (reset__flag) {} <= {};",
                c.name,
                literal(w, c.initial)
            );
            for s in &self.steps {
                if s.design
                    .machine
                    .events
                    .iter()
                    .any(|e| !e.send && e.conn as usize == k)
                {
                    let t = &s.task;
                    let _ = writeln!(
                        v,
                        "        else if (tick__flag && !fault__flag && {t}__deadline_left == 1 && {t}__pending_{k}__flag) begin"
                    );
                    let _ = writeln!(v, "            {} <= {t}__pending_{k};", c.name);
                    let _ = writeln!(v, "            {}__new__flag <= 1'b1;", c.name);
                    let _ = writeln!(v, "        end");
                }
            }
            let _ = writeln!(v, "    end");
        }
        // A failed check stops the system.
        let mut faults: Vec<String> = Vec::new();
        for s in &self.steps {
            if !s.design.checks().is_empty() {
                faults.push(format!("{}__fault", s.task));
            }
        }
        let _ = writeln!(v, "    always @(posedge clock) begin");
        let _ = writeln!(v, "        if (reset__flag) fault__flag <= 1'b0;");
        if !faults.is_empty() {
            let _ = writeln!(
                v,
                "        else if ({}) fault__flag <= 1'b1;",
                faults.join(" || ")
            );
        }
        let _ = writeln!(v, "    end");
        let _ = writeln!(v, "endmodule");
    }

    /// The value a step's input has now: the state, the channel's oldest
    /// item, the time, or a shared value.
    fn input_now(&self, s: &Step, p: &Port, index: usize) -> String {
        let t = &s.task;
        let k = s.state.len();
        if index < k {
            return state_name(t, "state", index, k);
        }
        let c = s.on.map(|c| &self.conns[c]);
        if let Some(c) = c.filter(|c| s.item && index >= k && index < k + c.leaves.len()) {
            return Self::q(c, "q", 0, index - k);
        }
        if p.name == "release_time" {
            "instant".to_string()
        } else {
            p.name.clone()
        }
    }

    /// The value a step's input gets: in the cycle a job starts, the
    /// value now; after it, the value seen then.
    fn input_source(&self, s: &Step, p: &Port, index: usize) -> String {
        let now = self.input_now(s, p, index);
        if index < s.state.len() {
            return now;
        }
        format!("({}__start ? {now} : {}__seen_{index})", s.task, s.task)
    }

    fn task_wires(&self, s: &Step, v: &mut String) {
        let t = &s.task;
        let d = &s.design;
        let m = &d.machine;
        let seq = d.sequential();
        let _ = writeln!(v, "    // Task `{t}`.");
        let _ = writeln!(v, "    wire {t}__start;");
        let _ = writeln!(v, "    wire {t}__busy;");
        let _ = writeln!(v, "    wire {t}__done;");
        let _ = writeln!(v, "    wire {t}__fault;");
        let _ = writeln!(v, "    reg {t}__kill;");
        if s.every.is_some() {
            let _ = writeln!(v, "    reg {t}__released;");
        } else {
            let bits = counter_bits(s.separation);
            let _ = writeln!(v, "    reg [{}:0] {t}__spacing_left;", bits - 1);
            let _ = writeln!(v, "    reg {t}__ran;");
        }
        if s.interrupt {
            let _ = writeln!(v, "    reg {t}__raised;");
            let _ = writeln!(v, "    reg {t}__early;");
        }
        let ns = s.state.len();
        for j in 0..ns {
            let p = &d.inputs[j];
            let _ = writeln!(
                v,
                "    reg {}{};",
                range_of(p.kind),
                state_name(t, "state", j, ns)
            );
            let o = &d.outputs[j];
            let _ = writeln!(
                v,
                "    wire {}{};",
                range_of(o.kind),
                state_name(t, "result", j, ns)
            );
        }
        for (i, p) in d.inputs.iter().enumerate() {
            if i < ns {
                continue;
            }
            let _ = writeln!(v, "    reg {}{t}__seen_{i};", range_of(p.kind));
        }
        for (k, e) in m.events.iter().enumerate() {
            let _ = writeln!(v, "    wire {t}__event{k}__flag;");
            let _ = writeln!(v, "    wire {}{t}__event{k};", range_of(e.kind));
        }
        // Declared before the instance uses them.
        let mut pre = String::new();
        if !d.checks().is_empty() {
            let _ = writeln!(pre, "    wire {t}__fault_out;");
        }
        for k in 0..m.events.len() {
            let _ = writeln!(pre, "    wire {t}__event{k}__flag_out;");
        }
        v.push_str(&pre);
        // The job's events count only while it runs: a combinational
        // step runs in the cycle it starts.
        let mut conns = Vec::new();
        if seq {
            conns.push("        .clock(clock)".to_string());
            conns.push(format!("        .reset__flag(reset__flag || {t}__kill)"));
            conns.push(format!("        .start__flag({t}__start)"));
        }
        for (i, p) in d.inputs.iter().enumerate() {
            conns.push(format!(
                "        .{}({})",
                p.name,
                self.input_source(s, p, i)
            ));
        }
        for j in 0..s.state.len() {
            conns.push(format!(
                "        .{}({})",
                d.outputs[j].name,
                state_name(t, "result", j, s.state.len())
            ));
        }
        if seq {
            conns.push(format!("        .busy__flag({t}__busy)"));
            conns.push(format!("        .done__flag({t}__done)"));
        }
        if !d.checks().is_empty() {
            conns.push(format!("        .fault__flag({t}__fault_out)"));
        }
        for (k, e) in m.events.iter().enumerate() {
            let (f, data) = event_names(&self.conns[e.conn as usize].name, e);
            conns.push(format!("        .{f}({t}__event{k}__flag_out)"));
            conns.push(format!("        .{data}({t}__event{k})"));
        }
        let _ = writeln!(v, "    {t}__step {t}__job (");
        let _ = writeln!(v, "{}\n    );", conns.join(",\n"));
        let gate = if seq {
            String::new()
        } else {
            format!(" && {t}__start")
        };
        for k in 0..m.events.len() {
            let _ = writeln!(
                v,
                "    assign {t}__event{k}__flag = {t}__event{k}__flag_out{gate};"
            );
        }
        if !seq {
            let _ = writeln!(v, "    assign {t}__busy = 1'b0;");
            let _ = writeln!(v, "    assign {t}__done = {t}__start;");
        }
        if d.checks().is_empty() {
            let _ = writeln!(v, "    assign {t}__fault = 1'b0;");
        } else {
            let _ = writeln!(v, "    assign {t}__fault = {t}__fault_out{gate};");
        }
    }

    fn task_logic(&self, s: &Step, v: &mut String) {
        let t = &s.task;
        let d = &s.design;
        let m = &d.machine;
        let dl_bits = counter_bits(s.deadline);
        let bud_bits = counter_bits(s.budget);
        let _ = writeln!(v, "    reg [{}:0] {t}__deadline_left;", dl_bits - 1);
        let _ = writeln!(v, "    reg [{}:0] {t}__budget_left;", bud_bits - 1);
        match (s.every, s.on) {
            (Some((period, first)), _) => {
                let bits = counter_bits(period.max(first));
                let _ = writeln!(v, "    reg [{}:0] {t}__next;", bits - 1);
                let _ = writeln!(
                    v,
                    "    assign {t}__start = {t}__released && !{t}__busy && !tick__flag && !fault__flag;"
                );
                let _ = writeln!(v, "    always @(posedge clock) begin");
                let _ = writeln!(v, "        if (reset__flag) begin");
                let _ = writeln!(v, "            {t}__next <= {bits}'d{first};");
                let _ = writeln!(v, "            {t}__released <= 1'b0;");
                let _ = writeln!(v, "        end else begin");
                let _ = writeln!(v, "            if ({t}__start) {t}__released <= 1'b0;");
                let _ = writeln!(v, "            if (tick__flag) begin");
                let _ = writeln!(v, "                if ({t}__next == {bits}'d0) begin");
                let _ = writeln!(v, "                    {t}__released <= 1'b1;");
                let _ = writeln!(
                    v,
                    "                    {t}__next <= {bits}'d{};",
                    period - 1
                );
                let _ = writeln!(
                    v,
                    "                end else {t}__next <= {t}__next - {bits}'d1;"
                );
                let _ = writeln!(v, "            end");
                let _ = writeln!(v, "        end");
                let _ = writeln!(v, "    end");
            }
            (None, Some(c)) => {
                let cn = &self.conns[c].name;
                let bits = counter_bits(s.separation);
                // A writer of the channel above this task in priority runs
                // first at an instant, as on the VM (LN-506): this task
                // waits while one is released and not done.
                let mut first = String::new();
                for w in &self.steps {
                    let writes = w
                        .design
                        .machine
                        .events
                        .iter()
                        .any(|e| e.send && e.conn as usize == c);
                    if writes && w.priority < s.priority {
                        if w.every.is_some() {
                            let _ = write!(first, " && !{}__released", w.task);
                        }
                        if w.interrupt {
                            let _ = write!(
                                first,
                                " && !({0}__raised && {0}__spacing_left == 0 && !{0}__ran)",
                                w.task
                            );
                        }
                        let _ = write!(first, " && !{}__busy", w.task);
                    }
                }
                let _ = writeln!(
                    v,
                    "    assign {t}__start = {cn}__count != 0 && {t}__spacing_left == 0 && !{t}__ran && !{t}__busy && !tick__flag && !fault__flag{first};"
                );
                let _ = writeln!(v, "    always @(posedge clock) begin");
                let _ = writeln!(v, "        if (reset__flag) begin");
                let _ = writeln!(v, "            {t}__spacing_left <= {bits}'d0;");
                let _ = writeln!(v, "            {t}__ran <= 1'b0;");
                let _ = writeln!(v, "        end else if ({t}__start) begin");
                let _ = writeln!(
                    v,
                    "            {t}__spacing_left <= {bits}'d{};",
                    s.separation
                );
                let _ = writeln!(v, "            {t}__ran <= 1'b1;");
                let _ = writeln!(v, "        end else if (tick__flag) begin");
                let _ = writeln!(v, "            {t}__ran <= 1'b0;");
                let _ = writeln!(
                    v,
                    "            if ({t}__spacing_left != 0) {t}__spacing_left <= {t}__spacing_left - {bits}'d1;"
                );
                let _ = writeln!(v, "        end");
                let _ = writeln!(v, "    end");
            }
            _ if s.interrupt => {
                // Raised by its flag; raised again while one waits, the
                // two are handled once, and the health step is told
                // (LN-1267).
                let bits = counter_bits(s.separation);
                let _ = writeln!(
                    v,
                    "    assign {t}__start = {t}__raised && {t}__spacing_left == 0 && !{t}__ran && !{t}__busy && !tick__flag && !fault__flag;"
                );
                let _ = writeln!(v, "    always @(posedge clock) begin");
                let _ = writeln!(v, "        {t}__early <= 1'b0;");
                let _ = writeln!(v, "        if (reset__flag) begin");
                let _ = writeln!(v, "            {t}__raised <= 1'b0;");
                let _ = writeln!(v, "            {t}__spacing_left <= {bits}'d0;");
                let _ = writeln!(v, "            {t}__ran <= 1'b0;");
                let _ = writeln!(v, "        end else begin");
                let _ = writeln!(v, "            if ({t}__raise__flag) begin");
                let _ = writeln!(
                    v,
                    "                if ({t}__raised && !{t}__start) {t}__early <= 1'b1;"
                );
                let _ = writeln!(v, "                {t}__raised <= 1'b1;");
                let _ = writeln!(
                    v,
                    "            end else if ({t}__start) {t}__raised <= 1'b0;"
                );
                let _ = writeln!(v, "            if ({t}__start) begin");
                let _ = writeln!(
                    v,
                    "                {t}__spacing_left <= {bits}'d{};",
                    s.separation
                );
                let _ = writeln!(v, "                {t}__ran <= 1'b1;");
                let _ = writeln!(v, "            end else if (tick__flag) begin");
                let _ = writeln!(v, "                {t}__ran <= 1'b0;");
                let _ = writeln!(
                    v,
                    "                if ({t}__spacing_left != 0) {t}__spacing_left <= {t}__spacing_left - {bits}'d1;"
                );
                let _ = writeln!(v, "            end");
                let _ = writeln!(v, "        end");
                let _ = writeln!(v, "    end");
            }
            _ => {
                let _ = writeln!(v, "    assign {t}__start = 1'b0;");
            }
        }
        // What the job saw when it started, its deadline and budget, its
        // state, and what it publishes.
        let _ = writeln!(v, "    always @(posedge clock) begin");
        let _ = writeln!(v, "        {t}__kill <= 1'b0;");
        let _ = writeln!(v, "        if (reset__flag) begin");
        let _ = writeln!(v, "            {t}__deadline_left <= {dl_bits}'d0;");
        let _ = writeln!(v, "            {t}__budget_left <= {bud_bits}'d0;");
        let _ = writeln!(v, "            {t}__overran__flag <= 1'b0;");
        let _ = writeln!(v, "            {t}__late__flag <= 1'b0;");
        for (j, &init) in s.state.iter().enumerate() {
            let w = width_of(d.inputs[j].kind);
            let _ = writeln!(
                v,
                "            {} <= {};",
                state_name(t, "state", j, s.state.len()),
                literal(w, init)
            );
        }
        let _ = writeln!(v, "        end else begin");
        let _ = writeln!(v, "            if ({t}__start) begin");
        for (i, p) in d.inputs.iter().enumerate() {
            if i < s.state.len() {
                continue;
            }
            let now = self.input_now(s, p, i);
            let _ = writeln!(v, "                {t}__seen_{i} <= {now};");
        }
        let _ = writeln!(
            v,
            "                {t}__deadline_left <= {dl_bits}'d{};",
            s.deadline
        );
        let _ = writeln!(
            v,
            "                {t}__budget_left <= {bud_bits}'d{};",
            s.budget
        );
        let _ = writeln!(v, "            end else if (tick__flag) begin");
        let _ = writeln!(
            v,
            "                if ({t}__deadline_left != 0) {t}__deadline_left <= {t}__deadline_left - {dl_bits}'d1;"
        );
        let _ = writeln!(
            v,
            "                if ({t}__budget_left != 0) {t}__budget_left <= {t}__budget_left - {bud_bits}'d1;"
        );
        let _ = writeln!(
            v,
            "                if ({t}__budget_left == 1 && {t}__busy && !{t}__done) begin"
        );
        let _ = writeln!(v, "                    {t}__kill <= 1'b1;");
        let _ = writeln!(v, "                    {t}__overran__flag <= 1'b1;");
        let _ = writeln!(v, "                end");
        // A job still running, or not yet started, when the next tick
        // comes: the circuit may differ from the VM (LN-2058).
        let waiting = if s.every.is_some() {
            format!(" || {t}__released")
        } else {
            String::new()
        };
        let _ = writeln!(
            v,
            "                if (({t}__busy && !{t}__done){waiting}) {t}__late__flag <= 1'b1;"
        );
        let _ = writeln!(v, "            end");
        for j in 0..s.state.len() {
            let n = s.state.len();
            let _ = writeln!(
                v,
                "            if ({t}__done && !{t}__fault && !{t}__kill) {} <= {};",
                state_name(t, "state", j, n),
                state_name(t, "result", j, n)
            );
        }
        let _ = writeln!(v, "        end");
        let _ = writeln!(v, "    end");
        // Each shared value the task publishes: the last publication of
        // the job, waiting for its deadline.
        let mut published: Vec<u32> = m
            .events
            .iter()
            .filter(|e| !e.send)
            .map(|e| e.conn)
            .collect();
        published.sort();
        published.dedup();
        for c in published {
            let conn = &self.conns[c as usize];
            let (k, _) = m
                .events
                .iter()
                .enumerate()
                .find(|(_, e)| !e.send && e.conn == c)
                .unwrap();
            let _ = writeln!(v, "    reg {}{t}__pending_{c};", range_of(conn.kind));
            let _ = writeln!(v, "    reg {t}__pending_{c}__flag;");
            let _ = writeln!(v, "    always @(posedge clock) begin");
            let _ = writeln!(
                v,
                "        if (reset__flag || {t}__kill) {t}__pending_{c}__flag <= 1'b0;"
            );
            let _ = writeln!(v, "        else if ({t}__event{k}__flag) begin");
            let _ = writeln!(v, "            {t}__pending_{c} <= {t}__event{k};");
            let _ = writeln!(v, "            {t}__pending_{c}__flag <= 1'b1;");
            let _ = writeln!(
                v,
                "        end else if ({t}__start || (tick__flag && {t}__deadline_left == 1)) {t}__pending_{c}__flag <= 1'b0;"
            );
            let _ = writeln!(v, "    end");
        }
    }

    /// A FIFO register's name: item `i`'s leaf `j` (a record item, such
    /// as the health step's `task_fault`, is a register a field).
    fn q(c: &Conn, what: &str, i: usize, j: usize) -> String {
        if c.leaves.len() == 1 {
            format!("{}__{what}{i}", c.name)
        } else {
            format!("{}__{what}{i}_f{j}", c.name)
        }
    }

    fn fifo_regs(c: &Conn, v: &mut String) {
        let n = &c.name;
        let cb = graph::unsigned_width(c.capacity as i128);
        for i in 0..c.capacity {
            for (j, kind) in c.leaves.iter().enumerate() {
                let r = range_of(*kind);
                let _ = writeln!(v, "    reg {r}{};", Self::q(c, "q", i, j));
                let _ = writeln!(v, "    reg {r}{};", Self::q(c, "n", i, j));
            }
        }
        let _ = writeln!(v, "    reg [{}:0] {n}__count;", cb - 1);
        let _ = writeln!(v, "    reg [{}:0] {n}__ncount;", cb - 1);
        // A drop this cycle, whether one came before, and the first, told
        // to the health step a cycle later (LN-504, LN-508).
        let _ = writeln!(v, "    reg {n}__ndrop;");
        let _ = writeln!(v, "    reg {n}__dropped;");
        let _ = writeln!(v, "    reg {n}__drop_first;");
    }

    /// A channel's FIFO: `capacity` registers, the oldest first. In one
    /// cycle its reader may take the oldest item, then each send is put
    /// in order, a full FIFO dropping its oldest item first (LN-504).
    /// The health step's channel takes the faults: a job stopped at its
    /// budget, then a channel's first drop.
    fn fifo(&self, k: usize, c: &Conn, v: &mut String) {
        let n = &c.name;
        let cap = c.capacity;
        let cb = graph::unsigned_width(cap as i128);
        let _ = writeln!(v, "    // Channel `{n}`: a FIFO of {cap} item(s).");
        // The pushes, in order: from outside, then the writer's sends.
        let mut pushes: Vec<(String, Vec<String>)> = Vec::new();
        if c.outside {
            pushes.push((format!("{n}__push__flag"), vec![format!("{n}__data")]));
        }
        for s in &self.steps {
            for slot in sends_of(s, k) {
                pushes.push((
                    format!("{}__event{}__flag", s.task, slot[0]),
                    slot.iter()
                        .map(|j| format!("{}__event{j}", s.task))
                        .collect(),
                ));
            }
        }
        if self.health == Some(k) {
            for s in self.steps.iter().filter(|s| s.interrupt) {
                pushes.push((
                    format!("{}__early", s.task),
                    vec![
                        "2'd2".to_string(),
                        s.part.to_string(),
                        "instant".to_string(),
                    ],
                ));
            }
            for s in &self.steps {
                pushes.push((
                    format!("{}__kill", s.task),
                    vec![
                        "2'd0".to_string(),
                        s.part.to_string(),
                        "instant".to_string(),
                    ],
                ));
            }
            for (j, other) in self.conns.iter().enumerate() {
                if other.channel && self.health != Some(j) {
                    pushes.push((
                        format!("{}__drop_first", other.name),
                        vec![
                            "2'd1".to_string(),
                            other.part.unwrap_or(0).to_string(),
                            "instant".to_string(),
                        ],
                    ));
                }
            }
        }
        let reader = self.steps.iter().find(|s| s.on == Some(k));
        let leaves = c.leaves.len();
        let shift = |v: &mut String| {
            for i in 0..cap {
                for j in 0..leaves {
                    if i + 1 < cap {
                        let _ = writeln!(
                            v,
                            "            {} = {};",
                            Self::q(c, "n", i, j),
                            Self::q(c, "n", i + 1, j)
                        );
                    } else {
                        let _ = writeln!(v, "            {} = 0;", Self::q(c, "n", i, j));
                    }
                }
            }
        };
        let _ = writeln!(v, "    always @(*) begin");
        for i in 0..cap {
            for j in 0..leaves {
                let _ = writeln!(
                    v,
                    "        {} = {};",
                    Self::q(c, "n", i, j),
                    Self::q(c, "q", i, j)
                );
            }
        }
        let _ = writeln!(v, "        {n}__ncount = {n}__count;");
        let _ = writeln!(v, "        {n}__ndrop = 1'b0;");
        if let Some(rd) = reader {
            let _ = writeln!(v, "        if ({}__start) begin", rd.task);
            shift(v);
            let _ = writeln!(v, "            {n}__ncount = {n}__ncount - {cb}'d1;");
            let _ = writeln!(v, "        end");
        }
        for (flag, data) in &pushes {
            let _ = writeln!(v, "        if ({flag}) begin");
            let _ = writeln!(v, "            if ({n}__ncount == {cb}'d{cap}) begin");
            shift(v);
            let _ = writeln!(v, "            {n}__ncount = {n}__ncount - {cb}'d1;");
            let _ = writeln!(v, "            {n}__ndrop = 1'b1;");
            let _ = writeln!(v, "            end");
            let _ = writeln!(v, "            case ({n}__ncount)");
            for i in 0..cap {
                let _ = write!(v, "                {cb}'d{i}: begin");
                for (j, d) in data.iter().enumerate() {
                    let _ = write!(v, " {} = {d};", Self::q(c, "n", i, j));
                }
                let _ = writeln!(v, " end");
            }
            let _ = writeln!(v, "                default: begin end");
            let _ = writeln!(v, "            endcase");
            let _ = writeln!(v, "            {n}__ncount = {n}__ncount + {cb}'d1;");
            let _ = writeln!(v, "        end");
        }
        let _ = writeln!(v, "    end");
        let _ = writeln!(v, "    always @(posedge clock) begin");
        let _ = writeln!(v, "        if (reset__flag) begin");
        let _ = writeln!(v, "            {n}__count <= {cb}'d0;");
        let _ = writeln!(v, "            {n}__dropped <= 1'b0;");
        let _ = writeln!(v, "            {n}__drop_first <= 1'b0;");
        for i in 0..cap {
            for j in 0..leaves {
                let _ = writeln!(v, "            {} <= 0;", Self::q(c, "q", i, j));
            }
        }
        let _ = writeln!(v, "        end else begin");
        let _ = writeln!(v, "            {n}__count <= {n}__ncount;");
        let _ = writeln!(
            v,
            "            {n}__drop_first <= {n}__ndrop && !{n}__dropped;"
        );
        let _ = writeln!(v, "            if ({n}__ndrop) {n}__dropped <= 1'b1;");
        for i in 0..cap {
            for j in 0..leaves {
                let _ = writeln!(
                    v,
                    "            {} <= {};",
                    Self::q(c, "q", i, j),
                    Self::q(c, "n", i, j)
                );
            }
        }
        let _ = writeln!(v, "        end");
        let _ = writeln!(v, "    end");
    }
}

/// A constant of `w` bits.
fn literal(w: u32, v: i128) -> String {
    let bits = if w >= 128 {
        v as u128
    } else {
        (v as u128) & ((1u128 << w) - 1)
    };
    format!("{w}'h{bits:x}")
}
