//! Oven, Lane's own kernel (LN-511, decided (c): Lane's kernel first,
//! AUTOSAR Classic later), on a native target: phase 1, logical time.
//!
//! A test program's scenario drives a program with tasks (LN-1265). On the
//! VM, `tasks/run.rs` runs it; here the same run is compiled into the
//! executable, so `lane build idle_speed_test.lane` writes a program that
//! prints, byte for byte, what `lane run idle_speed_test.lane` does
//! (`tests.rs` checks every task program the VM tests run, and the
//! examples).
//!
//! **What is generated from the bakery, as data** ([`Tables`]): the task
//! table (each task's kind, period, offset, deadline, budget, separation,
//! the channel that releases it, its member of `task_part`), the priority
//! order (LN-506, LN-1512), the connection table (each connection's kind,
//! capacity, starting value and name), and the fault texts. These are
//! plain numbers and text, the same for every target: the x86-64 kernel
//! (`codegen/oven.rs`) reads them, and a Thumb-2 one with SysTick would
//! read the same.
//!
//! **What is generated as native code** (`codegen/oven.rs`, decision
//! LN-2240): the dispatcher, the instant (publications that become
//! visible, then the faults of jobs stopped at their budget, then every job
//! released now, in priority order), the publication queue of logical
//! execution time (LN-503), the channels' rings that drop their oldest
//! item (LN-504), interrupts raised by the scenario and held until their
//! separation passes (LN-507), budgets and the health step (LN-508), and
//! one small routine per task that calls its step. Lane can't hold the
//! kernel's state today: it has no module-level variables, no value of
//! "any connection's type", and no call of a routine chosen at run time,
//! so each of those is generated per program instead (LN-2240 lists the
//! options).
//!
//! **The clock is logical** (LN-2241): time moves only when the scenario
//! says `run_until(t)`, as on the VM, so a run is the same on every
//! machine and can be compared with the VM's byte for byte. The kernel's
//! only host calls are the output routine it shares with the rest of the
//! program (`runtime.rs`): it touches no clock, thread, or timer of the
//! host. A real-time mode driven by a host or SysTick timer is LN-2242.

use crate::bakery::Initial;
use crate::names::ConnKind;
use crate::tasks::run::Fault;
use crate::tasks::System;

#[cfg(test)]
pub(crate) mod tests;

/// How a task is released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Every `period`, from `offset`.
    Periodic,
    /// When the scenario raises it, at most once per `separation`.
    Interrupt,
    /// When its channel holds an item, at most once per `separation`.
    Event,
}

/// A row of the task table, in bakery order.
#[derive(Debug, Clone)]
pub struct TaskRow {
    pub name: String,
    pub kind: Kind,
    pub period: i64,
    pub offset: i64,
    pub deadline: i64,
    pub budget: i64,
    pub separation: i64,
    /// The channel that releases an event task.
    pub on: Option<usize>,
    /// Its member of `task_part`: a position in [`Tables::parts`].
    pub part: usize,
    /// Its step, by its lowercased name in the program.
    pub step: String,
    pub initial: Option<Initial>,
    /// The connection each of the step's connection parameters names.
    pub args: Vec<usize>,
}

/// A row of the connection table, in the system's order (the health
/// step's fault channel last).
#[derive(Debug, Clone)]
pub struct ConnRow {
    pub name: String,
    pub kind: ConnKind,
    /// A channel's capacity (1 for a shared value).
    pub capacity: u64,
    pub initial: Option<Initial>,
    /// A channel's member of `task_part`.
    pub part: Option<usize>,
}

/// The kernel's tables, from the system the bakery and the program make
/// (`tasks::check_wiring`): everything Oven needs to know of a program, as
/// data.
#[derive(Debug, Clone)]
pub struct Tables {
    /// The unit times are counted in, as the VM writes it.
    pub base: String,
    pub tasks: Vec<TaskRow>,
    /// The tasks, from highest priority to lowest (LN-506).
    pub order: Vec<usize>,
    pub conns: Vec<ConnRow>,
    /// The health step's fault channel, if the program has a health step.
    pub health: Option<usize>,
    /// The members of `task_part`, in order.
    pub parts: Vec<String>,
}

/// Why Oven can't run a system yet (L1400).
pub fn unsupported(system: &System) -> Option<String> {
    if !system.partners.is_empty() {
        return Some(format!(
            "`{}` runs with {} beside it (`with:`, LN-2164), and Oven runs one program at a time (LN-2243)",
            system.program,
            system
                .partners
                .iter()
                .map(|p| format!("`{}`", p.system.program))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if let Some(c) = system.conns.iter().find(|c| c.device.is_some()) {
        return Some(format!(
            "`{}` is a device register (LN-561), which Oven doesn't simulate yet (LN-2243)",
            c.name
        ));
    }
    if let Some(c) = system
        .conns
        .iter()
        .find(|c| c.link_in.is_some() || c.link_out.is_some())
    {
        return Some(format!(
            "`{}` is carried by a link (LN-1360), which Oven doesn't carry yet (LN-2243)",
            c.name
        ));
    }
    None
}

impl Tables {
    /// The tables of `system`.
    pub fn of(system: &System) -> Tables {
        let tasks = system
            .tasks
            .iter()
            .map(|t| {
                let kind = if t.every.is_some() {
                    Kind::Periodic
                } else if t.interrupt {
                    Kind::Interrupt
                } else {
                    Kind::Event
                };
                let (period, offset) = t.every.unwrap_or((0, 0));
                TaskRow {
                    name: t.name.clone(),
                    kind,
                    period,
                    offset,
                    deadline: t.deadline,
                    budget: t.budget,
                    separation: t.separation,
                    on: t.on,
                    part: t.part,
                    step: t.step.clone(),
                    initial: t.initial.clone(),
                    args: t.args.clone(),
                }
            })
            .collect();
        let conns = system
            .conns
            .iter()
            .map(|c| ConnRow {
                name: c.name.clone(),
                kind: c.kind,
                capacity: if c.kind == ConnKind::Channel {
                    c.capacity.max(1)
                } else {
                    1
                },
                initial: c.initial.clone(),
                part: c.part,
            })
            .collect();
        Tables {
            base: system.base.clone(),
            tasks,
            order: system.by_priority(),
            conns,
            health: system.health,
            parts: system.parts.clone(),
        }
    }

    /// What a fault line says after its time and unit, `fault: ...`, as
    /// `tasks::run::flush` writes it, with its newline.
    pub fn fault_text(&self, kind: Fault, source: usize) -> String {
        let task = || {
            self.tasks
                .iter()
                .find(|t| t.part == source)
                .map_or("", |t| t.name.as_str())
        };
        let what = match kind {
            Fault::Overrun => format!("`{}` overran its budget and was stopped", task()),
            Fault::Dropped => format!(
                "`{}` was full and dropped its oldest item, the first time",
                self.conns
                    .iter()
                    .find(|c| c.part == Some(source))
                    .map_or("", |c| c.name.as_str())
            ),
            Fault::Early => format!("`{}` was raised again while one was waiting", task()),
        };
        format!(
            "fault: {what} ({}, {})\n",
            kind.member(),
            self.parts.get(source).map_or("", String::as_str)
        )
    }

    /// The task table as data: per task, its kind (0 periodic, 1
    /// interrupt, 2 event), period, offset, deadline, budget, separation,
    /// and releasing channel (-1 for none), as little-endian 64-bit words,
    /// [`TASK_WORDS`] a row.
    pub fn task_words(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for t in &self.tasks {
            let kind = match t.kind {
                Kind::Periodic => 0,
                Kind::Interrupt => 1,
                Kind::Event => 2,
            };
            for w in [
                kind,
                t.period,
                t.offset,
                t.deadline,
                t.budget,
                t.separation,
                t.on.map_or(-1, |c| c as i64),
            ] {
                out.extend_from_slice(&w.to_le_bytes());
            }
        }
        out
    }
}

/// Words in a row of [`Tables::task_words`].
pub const TASK_WORDS: usize = 7;
/// The column of each field in a row of the task table.
pub const COL_PERIOD: usize = 1;
pub const COL_OFFSET: usize = 2;
pub const COL_DEADLINE: usize = 3;
pub const COL_BUDGET: usize = 4;
pub const COL_SEPARATION: usize = 5;
