//! Time tables of partitions (LN-505, LN-2249): the second scheduling
//! policy, the ARINC 653 way. A `schedule` block gives a program's major
//! frame, which repeats from time 0; each `window` block gives one
//! stretch of it to a partition; each task names its partition. Inside a
//! partition, jobs run by the priorities LN-506 computes, as without a
//! table; the steps are the same code under both policies.
//!
//! Built as option (a) of LN-2250: the table places the releases. Every
//! periodic release falls in a window of its task's partition with room
//! for its budget before the window closes, checked here (L1408), so a
//! periodic job runs at its release exactly as under priorities alone
//! and logical execution time sees the same values. An event task's job
//! waits for a window of its partition with room for its budget, as an
//! ARINC 653 process waits for its partition's window. Interrupts and the
//! health step belong to no partition: they run whenever they are
//! released, above every partition (LN-2251).

use crate::bakery::{self, Bakery};
use crate::diag::Diagnostic;
use crate::span::Span;

use super::wiring::{TaskPlan, Times};

/// A program's time table, every time in the clock's unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    /// The `schedule` block's name.
    pub name: String,
    /// The major frame, which repeats from time 0.
    pub major_frame: i64,
    /// The partitions, in the order their first windows are written.
    pub partitions: Vec<String>,
    /// Each window: its partition (a position in `partitions`), and where
    /// it starts and ends in the frame; sorted by start, none overlapping.
    pub windows: Vec<(usize, i64, i64)>,
    /// Each window's block: its name and where it is written, in the
    /// order of `windows`.
    pub names: Vec<(String, Span)>,
}

impl Schedule {
    /// Whether a job of partition `p` that runs `len` can start at `t`:
    /// a window of `p` is open at `t` and stays open `len` more.
    pub fn fits(&self, p: usize, t: i64, len: i64) -> bool {
        let phase = t.rem_euclid(self.major_frame);
        self.windows
            .iter()
            .any(|&(q, s, e)| q == p && s <= phase && phase + len <= e)
    }

    /// The first time at or after `t` at which a job of partition `p`
    /// that runs `len` can start; `None` if no window of `p` holds it.
    pub fn next_fit(&self, p: usize, t: i64, len: i64) -> Option<i64> {
        let f = self.major_frame;
        let phase = t.rem_euclid(f);
        let base = t - phase;
        self.windows
            .iter()
            .filter(|&&(q, s, e)| q == p && e - s >= len)
            .map(|&(_, s, e)| {
                if phase <= e - len {
                    base + phase.max(s)
                } else {
                    base + f + s
                }
            })
            .min()
    }

    /// The windows of partition `p` that hold a job of `len`, as (start,
    /// last start) in the frame: what Oven tests a time against.
    pub fn starts(&self, p: usize, len: i64) -> Vec<(i64, i64)> {
        self.windows
            .iter()
            .filter(|&&(q, s, e)| q == p && e - s >= len)
            .map(|&(_, s, e)| (s, e - len))
            .collect()
    }
}

struct Report<'a> {
    file: &'a str,
    diags: Vec<Diagnostic>,
}

impl Report<'_> {
    fn error(&mut self, code: &'static str, span: Span, message: String, help: impl Into<String>) {
        let mut d = Diagnostic::error(code, span, message).with_help(help);
        d.file = Some(self.file.to_string());
        self.diags.push(d);
    }
}

/// The time table of the bakery's program `shown`, if it has one, checked
/// against its tasks (`tasks`, built from the blocks of `b.tasks` their
/// `block` names), whose partitions it fills in.
pub fn plan(
    b: &Bakery,
    shown: &str,
    file: &str,
    times: &Times,
    tasks: &mut [TaskPlan],
) -> (Option<Schedule>, Vec<Diagnostic>) {
    let mut r = Report {
        file,
        diags: Vec::new(),
    };
    let schedules: Vec<&bakery::Schedule> = b
        .schedules
        .iter()
        .filter(|s| s.program.value == shown)
        .collect();
    let windows: Vec<&bakery::Window> = b
        .windows
        .iter()
        .filter(|w| w.program.value == shown)
        .collect();
    let named = |k: &TaskPlan| b.tasks.get(k.block).and_then(|t| t.partition.clone());
    let Some(schedule) = schedules.first() else {
        for w in &windows {
            r.error(
                "L1403",
                w.name.span,
                format!("the window `{}` is in no time table: `{shown}` has no `schedule`", w.name.value),
                format!("a window is a stretch of a program's major frame (LN-2249): add `schedule frame {{ program: {shown}, major_frame: 20__milliseconds_i, }}`, or remove the window"),
            );
        }
        for k in tasks.iter() {
            if let Some(p) = named(k) {
                r.error(
                    "L1403",
                    p.span,
                    format!("task `{}` names the partition `{}`, and `{shown}` has no `schedule`", k.name, p.value),
                    format!("partitions are a time table's (LN-505, LN-2249): add a `schedule` block for `{shown}` and its windows, or remove `partition`, and the task runs by its priority alone"),
                );
            }
        }
        return (None, r.diags);
    };
    if let Some(second) = schedules.get(1) {
        r.error(
            "L1404",
            second.name.span,
            format!("`{shown}` has two time tables, `{}` and `{}`", schedule.name.value, second.name.value),
            "a program runs by one major frame (LN-2249): keep one `schedule` block, and give each window to it",
        );
    }
    let ticks = |r: &mut Report, d: &bakery::Duration| -> Option<i64> {
        match times.ticks(d) {
            Ok(t) => Some(t),
            Err(why) => {
                r.error(
                    "L0863",
                    d.span,
                    why,
                    format!("every time in the bakery converts exactly to the clock's unit, `{}`: write it in a unit that does (R25)", times.base),
                );
                None
            }
        }
    };
    let Some(frame) = ticks(&mut r, &schedule.major_frame) else {
        return (None, r.diags);
    };
    let mut partitions: Vec<String> = Vec::new();
    let mut placed: Vec<(usize, i64, i64, &bakery::Window)> = Vec::new();
    for w in &windows {
        let (Some(s), Some(d)) = (ticks(&mut r, &w.offset), ticks(&mut r, &w.duration)) else {
            continue;
        };
        if s + d > frame {
            r.error(
                "L1405",
                w.duration.span,
                format!(
                    "the window `{}` ends at {} {}, after the major frame of {frame} {}",
                    w.name.value,
                    s + d,
                    times.base,
                    times.base
                ),
                "each window lies inside the major frame, which repeats (LN-2249): make its offset plus its duration at most the frame",
            );
            continue;
        }
        let p = match partitions.iter().position(|q| *q == w.partition.value) {
            Some(p) => p,
            None => {
                partitions.push(w.partition.value.clone());
                partitions.len() - 1
            }
        };
        placed.push((p, s, s + d, w));
    }
    placed.sort_by_key(|&(_, s, e, _)| (s, e));
    for pair in placed.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if b.1 < a.2 {
            r.error(
                "L1405",
                b.3.offset.span,
                format!(
                    "the windows `{}` and `{}` overlap: `{}` starts at {} {}, before `{}` ends at {} {}",
                    a.3.name.value, b.3.name.value, b.3.name.value, b.1, times.base, a.3.name.value, a.2, times.base
                ),
                "one partition runs at a time (LN-2249): move a window so each starts at or after the one before it ends",
            );
        }
    }
    let schedule = Schedule {
        name: schedule.name.value.clone(),
        major_frame: frame,
        partitions,
        windows: placed.iter().map(|&(p, s, e, _)| (p, s, e)).collect(),
        names: placed
            .iter()
            .map(|(_, _, _, w)| (w.name.value.clone(), w.name.span))
            .collect(),
    };
    for k in tasks.iter_mut() {
        let Some(block) = b.tasks.get(k.block) else {
            continue;
        };
        // Interrupts and the health step are above every partition
        // (LN-2251); an interrupt block takes no `partition`.
        if k.interrupt || block.kind() == "health" {
            continue;
        }
        let Some(p) = &block.partition else {
            r.error(
                "L1406",
                block.name.span,
                format!("task `{}` names no partition, and `{shown}` runs by the time table `{}`", k.name, schedule.name),
                format!(
                    "under a time table every task runs in a partition's windows (LN-2249): write `partition: {},` in its block",
                    schedule.partitions.first().map_or("control", String::as_str)
                ),
            );
            continue;
        };
        let Some(at) = schedule.partitions.iter().position(|q| *q == p.value) else {
            r.error(
                "L1406",
                p.span,
                format!("task `{}` runs in the partition `{}`, which has no window", k.name, p.value),
                format!(
                    "a partition is named by its windows (LN-2249): add `window {}_window {{ program: {shown}, partition: {}, offset: ..., duration: ..., }}`, or name one of {}",
                    p.value,
                    p.value,
                    schedule.partitions.iter().map(|q| format!("`{q}`")).collect::<Vec<_>>().join(", ")
                ),
            );
            continue;
        };
        k.partition = Some(at);
        match k.every {
            Some((period, offset)) => {
                if period <= 0 || frame % period != 0 {
                    r.error(
                        "L1407",
                        block.spacing().span,
                        format!(
                            "task `{}`'s period, {period} {}, doesn't divide the major frame of {frame} {}",
                            k.name, times.base, times.base
                        ),
                        "each frame repeats the same releases, so every period divides the major frame (LN-2249): make the frame a multiple of the period",
                    );
                    continue;
                }
                let mut r_at = offset;
                while r_at < offset + frame {
                    if !schedule.fits(at, r_at, k.budget) {
                        r.error(
                            "L1408",
                            p.span,
                            format!(
                                "task `{}` is released at {r_at} {}, when no window of `{}` is open for its budget of {} {}",
                                k.name, times.base, p.value, k.budget, times.base
                            ),
                            "the time table places each periodic release in a window of its partition, with room for its budget before the window closes (LN-2250): move the window, or the task's offset",
                        );
                        break;
                    }
                    r_at += period;
                }
            }
            None => {
                if schedule.next_fit(at, 0, k.budget).is_none() {
                    r.error(
                        "L1409",
                        p.span,
                        format!(
                            "task `{}`'s budget of {} {} is longer than every window of `{}`",
                            k.name, k.budget, times.base, p.value
                        ),
                        "a job runs inside one window of its partition (LN-2249): make a window at least as long as the budget",
                    );
                }
            }
        }
    }
    (Some(schedule), r.diags)
}
