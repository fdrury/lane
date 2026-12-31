//! `lane timing` (section 4.3 of the concurrency proposal): each step's
//! WCET against its task's budget, each task's priority and worst-case
//! response time against its deadline, and each function's WCET against
//! its budget in the target block (LN-1315).
//!
//! **Response times.** Fixed priorities, from deadlines (LN-506): every
//! interrupt above every task, then the shorter deadline first. A job's
//! response time is the smallest R with
//!
//!   R = C + B + the sum, over each higher priority task j, of
//!       ceiling(R / T_j) * C_j
//!
//! where C is the task's budget (the kernel stops a job at its budget,
//! LN-508, so even a wrong WCET can't make another task late), T_j a
//! higher task's period or separation, and B the longest a lower priority
//! job can hold a lock it needs: only a channel with several senders has
//! one, held for one `send`, with a ceiling at the highest priority among
//! its senders and receiver (section 3.8). A separate check shows each
//! step's WCET within its budget. So there are two arguments, and either
//! alone would catch a mistake in the other.
//!
//! **Data and control coupling** (section 5.3, LN-1311): the report also
//! lists each connection with its writers and readers, when a reader sees
//! it, and the steps that read the clock (LN-509): with the tasks' table
//! (releases and priorities), that is the system's coupling, in one place.
//!
//! How others do it: MAST, Cheddar, and SymTA/S compute the same
//! response times from a task model written apart from the code; AUTOSAR
//! tools take execution times from aiT or measurement. Lane takes the task
//! model from the bakery and the execution times from its own analysis.

use std::fmt::Write as _;

use super::{Costs, Wcet};
use crate::bakery::{Bakery, Release};
use crate::diag::{Diagnostic, Severity};
use crate::project::Loaded;
use crate::span::Span;
use crate::tasks::System;

/// The timing model `lane timing` uses: a bakery target's, or the
/// defaults.
pub struct Model {
    /// The target block's name, or `the abstract core`.
    pub name: String,
    pub costs: Costs,
    /// `cycles_per__<unit>`: (cycles, unit, where written).
    pub speed: Option<(u64, String, Span)>,
    /// `budget_<function>: <time>,`: each function's budget on this
    /// target (LN-1315), as written.
    pub budgets: Vec<(crate::bakery::Written<String>, crate::bakery::Duration)>,
}

/// The model of the target named `target`, or, with none named, of the
/// bakery's first target that gives one; the abstract core's otherwise.
pub fn model(bakery: Option<&Bakery>, target: Option<&str>) -> Result<Model, String> {
    let blocks = bakery.map_or(&[][..], |b| &b.targets[..]);
    let block = match target {
        Some(name) => Some(
            blocks
                .iter()
                .find(|t| t.name.value == name.to_ascii_lowercase())
                .ok_or_else(|| {
                    let names: Vec<String> = blocks
                        .iter()
                        .map(|t| format!("`{}`", t.name.value))
                        .collect();
                    if names.is_empty() {
                        format!("unknown target `{name}`: the bakery has no `target` blocks")
                    } else {
                        format!(
                            "unknown target `{name}`: the bakery's targets are {}",
                            names.join(", ")
                        )
                    }
                })?,
        ),
        None => blocks
            .iter()
            .find(|t| t.speed.is_some() || !t.costs.is_empty() || !t.budgets.is_empty()),
    };
    let mut costs = Costs::defaults();
    let Some(b) = block else {
        return Ok(Model {
            name: "the abstract core".into(),
            costs,
            speed: None,
            budgets: Vec::new(),
        });
    };
    for (op, n) in &b.costs {
        costs.set(&op.value, *n);
    }
    Ok(Model {
        name: format!("target {}", b.name.value),
        costs,
        speed: b.speed.as_ref().map(|d| (d.count, d.unit.clone(), d.span)),
        budgets: b.budgets.clone(),
    })
}

/// A table of columns, each as wide as its widest cell.
struct Table {
    rows: Vec<Vec<String>>,
}

impl Table {
    fn new(header: &[&str]) -> Table {
        Table {
            rows: vec![header.iter().map(|h| h.to_string()).collect()],
        }
    }

    fn row(&mut self, cells: Vec<String>) {
        self.rows.push(cells);
    }

    fn write(&self, out: &mut String) {
        let n = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let widths: Vec<usize> = (0..n)
            .map(|k| {
                self.rows
                    .iter()
                    .map(|r| r.get(k).map_or(0, |c| c.chars().count()))
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        for r in &self.rows {
            let mut line = String::from("  ");
            for (k, c) in r.iter().enumerate() {
                if k + 1 == r.len() {
                    line.push_str(c);
                } else {
                    let pad = widths[k] - c.chars().count() + 2;
                    line.push_str(c);
                    line.push_str(&" ".repeat(pad));
                }
            }
            let _ = writeln!(out, "{}", line.trim_end());
        }
    }
}

/// One task's timing.
struct Row {
    /// Its WCET in cycles, and in the clock's unit (rounded up).
    wcet: Result<(u128, i64), super::Why>,
    period: i64,
    blocking: i64,
    /// Under a time table, the longest an event job waits for a window
    /// of its partition before its release; `None` if none holds it.
    wait: Option<i64>,
    /// `None`: more than its deadline.
    response: Option<i64>,
}

/// The whole report, and its diagnostics: L0873 (a deadline not shown
/// met), L0874 (a WCET over its budget), L0875 (a step's WCET with no
/// bound), L1436 (a function's WCET over its budget in the target block,
/// or with no bound). Warnings, or errors in a proven build (R115). A
/// function budget naming no function (L1437) or in a unit the core's
/// speed doesn't convert (L1438) is an error.
pub fn analyse(loaded: &Loaded, model: &Model, proven: bool) -> (String, Vec<Diagnostic>) {
    let mut out = String::new();
    let mut diags = Vec::new();
    let program = &loaded.program;
    let ir = crate::ir::lower(program);
    let mut w = Wcet::new(&ir, &model.costs, &program.ranges);
    let place = |s: Span| -> String {
        let file = loaded
            .sources
            .files
            .get(s.file as usize)
            .map_or(String::new(), |f| f.path.replace('\\', "/"));
        let file = file.rsplit('/').next().unwrap_or("").to_string();
        format!("{file}:{}", s.line)
    };
    let severity = if proven {
        Severity::Error
    } else {
        Severity::Warning
    };
    let diag = |code: &'static str, span: Span, message: String, help: String| {
        let mut d = Diagnostic::error(code, span, message).with_help(help);
        d.severity = severity;
        d
    };
    let costs = if model.costs.changed == 0 {
        "the cost table's defaults".to_string()
    } else {
        format!(
            "the cost table with {} opcode{} changed",
            model.costs.changed,
            if model.costs.changed == 1 { "" } else { "s" }
        )
    };
    let system = loaded.system.as_ref();
    let bakery = loaded.bakery.as_ref();
    // Cycles to the clock's unit: (cycles in one unit, the clock's units
    // in one unit as a fraction).
    let mut speed: Option<(u128, u128)> = None;
    match (system, &model.speed) {
        (Some(s), Some((count, unit, span))) => {
            let times = crate::tasks::wiring::Times::new(program, &s.clock);
            match times.as_ref().and_then(|t| t.ratio(unit)) {
                Some((num, den)) => {
                    // One unit is num/den clock units, so a clock unit
                    // holds count * den / num cycles.
                    speed = Some((u128::from(*count) * den as u128, num as u128));
                    let _ = writeln!(
                        out,
                        "program {}: {} (cycles_per__{unit}: {count}, {costs}); times in {}",
                        s.program, model.name, s.base
                    );
                }
                None => {
                    let mut d = Diagnostic::error(
                        "L0876",
                        *span,
                        format!("`cycles_per__{unit}`: `{unit}` is not a unit of time the clock's `{}` converts to", s.base),
                    )
                    .with_help("a core's speed is its cycles in one unit of time the recipes declare, of the clock's kind: `cycles_per__microseconds: 100,` (LN-510)");
                    d.file = bakery.map(|(_, f)| f.clone());
                    diags.push(d);
                    return (out, diags);
                }
            }
        }
        (Some(s), None) => {
            speed = Some((1, 1));
            let _ = writeln!(
                out,
                "program {}: {}: 1 cycle per {} (no `cycles_per__<unit>` given), {costs}; times in {}",
                s.program, model.name, s.base, s.base
            );
        }
        (None, _) => {
            let _ = writeln!(out, "{}: {costs}; WCET in cycles", model.name);
        }
    }
    let ticks = |cycles: u128| -> i64 {
        let (per, num) = speed.unwrap_or((1, 1));
        // cycles / (per / num), rounded up.
        let t = (cycles.saturating_mul(num)).div_ceil(per.max(1));
        i64::try_from(t).unwrap_or(i64::MAX)
    };
    if let (Some(s), Some((b, file))) = (system, bakery) {
        tasks(
            s,
            b,
            file,
            &ir,
            &mut w,
            &model.costs,
            &ticks,
            &place,
            &diag,
            &mut out,
            &mut diags,
        );
    }
    // Every function the program writes, and the loops' bounds.
    let _ = writeln!(out, "\nfunctions (WCET in cycles)");
    let mut t = Table::new(&["function", "WCET", "where"]);
    let mut shown: Vec<(String, u32)> = ir
        .funcs
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.name.starts_with('#'))
        .map(|(k, f)| (f.name.clone(), k as u32))
        .collect();
    shown.sort();
    for (name, k) in &shown {
        let cell = match w.of(*k) {
            Ok(c) => c.to_string(),
            Err(why) => format!("unbounded: {} ({})", why.message, place(why.span)),
        };
        t.row(vec![name.clone(), cell, place(ir.funcs[*k as usize].span)]);
    }
    t.write(&mut out);
    function_budgets(
        loaded, model, &ir, &mut w, &shown, &place, &diag, &mut out, &mut diags,
    );
    let mut used = w.used.clone();
    used.retain(|u| !u.name.starts_with('#'));
    if !used.is_empty() {
        used.sort_by_key(|u| (u.span.file, u.span.line, u.span.col));
        let _ = writeln!(out, "\nloops (the most passes on one entry)");
        let mut t = Table::new(&["loop", "function", "passes", "bound by"]);
        for u in &used {
            t.row(vec![
                format!("{} ({})", u.name, place(u.span)),
                ir.funcs[u.func as usize].name.clone(),
                u.passes.to_string(),
                u.how.clone(),
            ]);
        }
        t.write(&mut out);
    }
    (out, diags)
}

/// Each function's WCET against its budget in the target block
/// (LN-1315): `budget_filtered__rpm_i: 50__microseconds_i,` holds every
/// function so named (by its name, or its last part after the module's)
/// to 50 microseconds on this target's core. The budget becomes cycles
/// by the core's speed, `cycles_per__<unit>`, or, with none, by the
/// program's clock at one cycle per unit, as for steps; the WCET must be
/// at most that many cycles (L1436). A name no function has is L1437,
/// with the nearest; a unit that doesn't convert is L1438.
#[allow(clippy::too_many_arguments)]
fn function_budgets(
    loaded: &Loaded,
    model: &Model,
    ir: &crate::ir::Program,
    w: &mut Wcet,
    shown: &[(String, u32)],
    place: &dyn Fn(Span) -> String,
    diag: &dyn Fn(&'static str, Span, String, String) -> Diagnostic,
    out: &mut String,
    diags: &mut Vec<Diagnostic>,
) {
    if model.budgets.is_empty() {
        return;
    }
    let file = loaded.bakery.as_ref().map(|(_, f)| f.clone());
    let in_bakery = |mut d: Diagnostic| {
        d.file = file.clone();
        d
    };
    let short = |name: &str| name.rsplit(':').next().unwrap_or(name).to_string();
    // The core's speed: cycles in one unit, and the unit; or one cycle
    // per unit of the program's clock.
    let speed: Option<(u64, String)> = match (&model.speed, loaded.system.as_ref()) {
        (Some((count, unit, _)), _) => Some((*count, unit.clone())),
        (None, Some(s)) => Some((1, s.base.clone())),
        (None, None) => None,
    };
    let scales = crate::units::Scales::new(&loaded.program);
    let _ = writeln!(out, "\nfunction budgets ({}, LN-1315)", model.name);
    let mut t = Table::new(&[
        "function",
        "WCET cycles",
        "budget",
        "budget cycles",
        "verdict",
    ]);
    for (name, budget) in &model.budgets {
        let matched: Vec<&(String, u32)> = shown
            .iter()
            .filter(|(n, _)| *n == name.value || short(n) == name.value)
            .collect();
        if matched.is_empty() {
            let mut names: Vec<String> = shown.iter().map(|(n, _)| short(n)).collect();
            names.sort();
            names.dedup();
            let help = match crate::bakery::nearest(&name.value, names.iter().map(String::as_str)) {
                Some(n) => format!("did you mean `budget_{n}`? (`lane timing` lists every function)"),
                None => "a budget names a function of the program, as `lane timing`'s table of functions writes it: `budget_filtered__rpm_i: 50__microseconds_i,`".to_string(),
            };
            diags.push(in_bakery(
                Diagnostic::error(
                    "L1437",
                    name.span,
                    format!("`budget_{}` names no function of the program", name.value),
                )
                .with_help(help),
            ));
            continue;
        }
        // The budget in cycles, as a fraction: count * num / den units
        // of the speed, each `per` cycles.
        let cycles = speed.as_ref().and_then(|(per, unit)| {
            let (num, add, den) = scales.conversion(&budget.unit, unit)?;
            (add == 0 && num > 0 && den > 0).then(|| {
                (
                    u128::from(budget.count) * num as u128 * u128::from(*per),
                    den as u128,
                )
            })
        });
        let Some((top, den)) = cycles else {
            let help = match &speed {
                Some((_, unit)) => format!("a function's budget is a time in a unit the recipes declare that converts to the core's `{unit}`: `budget_{}: 50__{unit}_i,` (LN-1315)", name.value),
                None => "a time becomes cycles by the core's speed: give the target `cycles_per__microseconds: 100,` (LN-510)".to_string(),
            };
            let message = match &speed {
                Some((_, unit)) => format!(
                    "`budget_{}`: `{}` is not a unit of time that converts to `{unit}`",
                    name.value, budget.unit
                ),
                None => format!(
                    "`budget_{}` is a time, and {} gives no speed to turn it into cycles",
                    name.value, model.name
                ),
            };
            diags.push(in_bakery(
                Diagnostic::error("L1438", budget.span, message).with_help(help),
            ));
            continue;
        };
        // Rounded down: a WCET within the budget's whole cycles.
        let allowed = top / den.max(1);
        for (n, k) in matched {
            let shown_budget = format!("{} {}", budget.count, budget.unit);
            let (cell, verdict) = match w.of(*k) {
                Ok(c) if c <= allowed => (c.to_string(), "covered".to_string()),
                Ok(c) => {
                    diags.push(in_bakery(diag(
                        "L1436",
                        budget.span,
                        format!(
                            "the function `{}` may run {c} cycles, more than its budget of {shown_budget} ({allowed} cycles on {})",
                            short(n),
                            model.name
                        ),
                        format!("its WCET is the longest path through it ({}): give it a larger budget in the target block, or make it do less on its longest path (`lane timing` lists its loops)", place(ir.funcs[*k as usize].span)),
                    )));
                    (c.to_string(), "OVER BUDGET".to_string())
                }
                Err(why) => {
                    diags.push(in_bakery(diag(
                        "L1436",
                        budget.span,
                        format!(
                            "the function `{}` has a budget of {shown_budget}, and its WCET has no bound: {}",
                            short(n),
                            why.message
                        ),
                        format!("every loop it runs needs a bound from the source ({}): a for-each, `.restarts() < N`, a counter, or a `-- decreases` line (section 4.1 of the concurrency proposal)", place(why.span)),
                    )));
                    ("-".to_string(), "UNBOUNDED".to_string())
                }
            };
            t.row(vec![
                n.clone(),
                cell,
                shown_budget,
                allowed.to_string(),
                verdict,
            ]);
        }
    }
    t.write(out);
}

/// L0875: the WCET of the step `shown` of the task `task` has no bound,
/// `why` (an error; a caller may make it a warning).
fn no_bound(why: &super::Why, shown: &str, kind: &str, task: &str) -> Diagnostic {
    Diagnostic::error(
        "L0875",
        why.span,
        format!("the WCET of the step `{shown}` has no bound: {}", why.message),
    )
    .with_help(format!("every loop a step runs needs a bound from the source: a for-each, `.restarts() < N`, a counter, or a `-- decreases` line (section 4.1 of the concurrency proposal); {kind} `{task}` names the step"))
}

/// The steps of a program with tasks whose WCET has no bound (L0875):
/// what `lane check` reports, since it needs no timing model, only the
/// loops' bounds (LN-1310). Warnings, or errors in a proven build (R115);
/// `lane timing` reports this and the rest.
pub fn unbounded_steps(loaded: &Loaded, proven: bool) -> Vec<Diagnostic> {
    let (Some(s), Some((b, _))) = (loaded.system.as_ref(), loaded.bakery.as_ref()) else {
        return Vec::new();
    };
    let ir = crate::ir::lower(&loaded.program);
    let costs = Costs::defaults();
    let mut w = Wcet::new(&ir, &costs, &loaded.program.ranges);
    let mut diags = Vec::new();
    for t in &s.tasks {
        let Some(&f) = ir.func_index.get(&t.step) else {
            continue;
        };
        if let Err(why) = w.of(f) {
            let shown = t.step.rsplit(':').next().unwrap_or(&t.step);
            let mut d = no_bound(&why, shown, b.tasks[t.block].kind(), &t.name);
            if !proven {
                d.severity = Severity::Warning;
            }
            diags.push(d);
        }
    }
    diags
}

/// The tasks' tables: steps against budgets, response times against
/// deadlines, and the connections between them.
#[allow(clippy::too_many_arguments)]
fn tasks(
    s: &System,
    b: &Bakery,
    file: &str,
    ir: &crate::ir::Program,
    w: &mut Wcet,
    costs: &Costs,
    ticks: &dyn Fn(u128) -> i64,
    place: &dyn Fn(Span) -> String,
    diag: &dyn Fn(&'static str, Span, String, String) -> Diagnostic,
    out: &mut String,
    diags: &mut Vec<Diagnostic>,
) {
    let in_bakery = |mut d: Diagnostic| {
        d.file = Some(file.to_string());
        d
    };
    let order = s.by_priority();
    // The time a sender holds a channel's lock: one `send`.
    let lock = ticks(u128::from(costs.of("builtin")));
    let mut rows: Vec<Row> = Vec::new();
    for t in &s.tasks {
        let wcet = match ir.func_index.get(&t.step) {
            Some(&f) => w.of(f).map(|c| (c, ticks(c))),
            None => Err(super::Why {
                span: Span::default(),
                message: format!("`{}` is not lowered", t.step),
            }),
        };
        let period = t.every.map_or(t.separation, |(p, _)| p);
        rows.push(Row {
            wcet,
            period,
            blocking: 0,
            wait: Some(0),
            response: None,
        });
    }
    // Blocking: a lower priority sender holding the lock of a channel with
    // several senders whose ceiling is at least this task's priority.
    for &k in &order {
        let p = s.tasks[k].priority;
        let mut blocking = 0;
        for (c, senders) in s.writers.iter().enumerate() {
            if senders.len() < 2 {
                continue;
            }
            let ceiling = senders
                .iter()
                .chain(&s.readers[c])
                .map(|&j| s.tasks[j].priority)
                .min()
                .unwrap_or(usize::MAX);
            if ceiling <= p && senders.iter().any(|&j| s.tasks[j].priority > p) {
                blocking = blocking.max(lock);
            }
        }
        rows[k].blocking = blocking;
    }
    // Response times, highest priority first.
    for (rank, &k) in order.iter().enumerate() {
        let t = &s.tasks[k];
        let own = t.budget.saturating_add(rows[k].blocking);
        let mut r = own;
        let response = loop {
            let mut next = own;
            for &j in &order[..rank] {
                let tj = &s.tasks[j];
                let releases = (r + rows[j].period - 1) / rows[j].period.max(1);
                next = next.saturating_add(releases.saturating_mul(tj.budget));
            }
            if next > t.deadline {
                break None;
            }
            if next == r {
                break Some(r);
            }
            r = next;
        };
        rows[k].response = response;
        // Under a time table, an event task of a partition is released
        // only in a window of it with room for its budget, so what it
        // answers waits first (LN-2253): the longest such wait, from just
        // after one window's last start that holds the budget to the next
        // window's first. Its deadline counts from its release, as the
        // kernel checks it; the wait is shown beside. A periodic release
        // is already in such a window (L1408).
        rows[k].wait = match (&s.schedule, t.every, t.partition) {
            (Some(table), None, Some(p)) => window_wait(table, p, t.budget),
            _ => Some(0),
        };
    }
    // Steps against budgets.
    let _ = writeln!(
        out,
        "\nsteps (WCET in cycles, and in the clock's unit rounded up)"
    );
    let mut tb = Table::new(&["step", "task", "WCET cycles", "WCET", "budget", "verdict"]);
    for (k, t) in s.tasks.iter().enumerate() {
        let shown = t.step.rsplit(':').next().unwrap_or(&t.step).to_string();
        let block = &b.tasks[t.block];
        let (cycles, time, verdict) = match &rows[k].wcet {
            Ok((c, tk)) if *tk <= t.budget => {
                (c.to_string(), tk.to_string(), "covered".to_string())
            }
            Ok((c, tk)) => {
                diags.push(in_bakery(diag(
                    "L0874",
                    block.budget.span,
                    format!(
                        "the step `{shown}` may run {tk} {}, longer than {} `{}`'s budget of {}",
                        s.base,
                        block.kind(),
                        t.name,
                        t.budget
                    ),
                    format!("its WCET is {c} cycles on {}: give the task a larger budget, or make the step do less on its longest path (`lane timing` lists its loops); the kernel stops a job at its budget (LN-508)", "this target"),
                )));
                (c.to_string(), tk.to_string(), "OVER BUDGET".to_string())
            }
            Err(why) => {
                let mut d = no_bound(why, &shown, block.kind(), &t.name);
                d.severity = diag("L0875", why.span, String::new(), String::new()).severity;
                diags.push(d);
                ("-".into(), "-".into(), "UNBOUNDED".to_string())
            }
        };
        tb.row(vec![
            shown,
            t.name.clone(),
            cycles,
            time,
            t.budget.to_string(),
            verdict,
        ]);
    }
    tb.write(out);
    // Tasks by priority.
    let _ = writeln!(out, "\ntasks, highest priority first");
    let tabled = s.schedule.is_some();
    let mut header = vec![
        "name", "kind", "priority", "release", "deadline", "budget", "blocking", "response",
        "verdict",
    ];
    if tabled {
        header.push("from arrival");
    }
    let mut tt = Table::new(&header);
    let mut load: f64 = 0.0;
    for (rank, &k) in order.iter().enumerate() {
        let t = &s.tasks[k];
        let block = &b.tasks[t.block];
        load += t.budget as f64 / rows[k].period.max(1) as f64;
        let release = match &block.release {
            Release::Every { .. } => {
                let (period, offset) = t.every.unwrap_or((0, 0));
                if offset > 0 {
                    format!("every {period}, from {offset}")
                } else {
                    format!("every {period}")
                }
            }
            Release::On { channel, .. } => format!("on {}, {} apart", channel.value, t.separation),
            Release::Vector { vector, .. } => {
                format!("vector {}, {} apart", vector.value, t.separation)
            }
            Release::Faults { .. } => format!("each fault, {} apart", t.separation),
        };
        let (response, verdict) = match rows[k].response {
            Some(r) => (r.to_string(), "met".to_string()),
            None => {
                diags.push(in_bakery(diag(
                    "L0873",
                    block.deadline.span,
                    format!(
                        "{} `{}` may miss its deadline of {} {}: its response time is longer",
                        block.kind(),
                        t.name,
                        t.deadline,
                        s.base
                    ),
                    "a response time counts the task's budget, the longest a lower priority job holds a lock it needs, and the budgets of the higher priority jobs released meanwhile (section 4.3 of the concurrency proposal): give it a longer deadline, or the tasks above it smaller budgets or longer periods".to_string(),
                )));
                (format!("> {}", t.deadline), "MAY MISS".to_string())
            }
        };
        let mut cells = vec![
            t.name.clone(),
            block.kind().to_string(),
            (rank + 1).to_string(),
            release,
            t.deadline.to_string(),
            t.budget.to_string(),
            rows[k].blocking.to_string(),
            response,
            verdict,
        ];
        if tabled {
            // What an event waits for its partition's window, then the
            // job's response.
            cells.push(match (rows[k].wait, rows[k].response) {
                (Some(0), Some(r)) => r.to_string(),
                (Some(w), Some(r)) => format!("{} ({w} for a window)", r.saturating_add(w)),
                (Some(w), None) => format!("> {} ({w} for a window)", t.deadline.saturating_add(w)),
                (None, _) => "no window holds it".to_string(),
            });
        }
        tt.row(cells);
    }
    tt.write(out);
    let _ = writeln!(
        out,
        "\nthe budgets use {:.2} of the processor; a job's own blocking is one `send` on a channel with several senders ({lock} {})",
        load, s.base
    );
    if let Some(table) = &s.schedule {
        windows(s, table, &in_bakery, diag, out, diags);
    }
    coupling(s, b, ir, place, out);
}

/// Under a time table (LN-505, LN-2249), each window against the
/// budgets of every job it may have to hold (LN-2252 (b), L1432): the
/// periodic jobs of its partition released in it, in the frame where
/// they are most (over the frames until the releases repeat, or, past
/// 10,000 frames, as many as its length holds); the event jobs of its
/// partition that may wait for it, arriving since its partition's last
/// window closed, at most what their channel holds plus what arrives in
/// the window; and interrupts and the health step, which belong to no
/// partition and run above every one (LN-2251 (a)), released in it.
/// The tasks' table shows, beside each response, an event task's longest
/// wait for its window (LN-2253).
fn windows(
    s: &System,
    table: &crate::tasks::schedule::Schedule,
    in_bakery: &dyn Fn(Diagnostic) -> Diagnostic,
    diag: &dyn Fn(&'static str, Span, String, String) -> Diagnostic,
    out: &mut String,
    diags: &mut Vec<Diagnostic>,
) {
    let frame = table.major_frame.max(1);
    // The frames until every periodic release repeats.
    let mut frames: Option<i64> = Some(1);
    for t in &s.tasks {
        if let (Some(n), Some((period, _))) = (frames, t.every) {
            let whole = n.checked_mul(frame);
            frames = whole
                .and_then(|w| {
                    let g = gcd(w, period.max(1));
                    (w / g).checked_mul(period.max(1))
                })
                .map(|l| l / frame)
                .filter(|&n| n <= 10_000);
        }
    }
    // Releases of a task every `period` from `offset` in [a, b).
    let released = |period: i64, offset: i64, a: i64, b: i64| -> i64 {
        let period = period.max(1);
        let a = a.max(offset);
        if b <= a {
            return 0;
        }
        ceil_div(b - offset, period) - ceil_div(a - offset, period)
    };
    let _ = writeln!(
        out,
        "\nwindows of the time table `{}` (a {frame} {} frame), against the budgets of the jobs each may hold",
        table.name, s.base
    );
    let mut tw = Table::new(&["window", "partition", "start", "end", "budgets", "verdict"]);
    for (k, &(p, start, end)) in table.windows.iter().enumerate() {
        let length = end - start;
        // Since the partition's window before this one closed.
        let since = table
            .windows
            .iter()
            .filter(|&&(q, _, _)| q == p)
            .map(|&(_, _, e)| if e <= start { e } else { e - frame })
            .filter(|&e| e <= start)
            .max()
            .unwrap_or(end - frame);
        let mut most: i64 = 0;
        let periodic = |n: i64| -> i64 {
            let base = n * frame;
            s.tasks
                .iter()
                .filter(|t| t.partition == Some(p) || t.partition.is_none())
                .filter_map(|t| {
                    let (period, offset) = t.every?;
                    let jobs = match frames {
                        Some(_) => released(period, offset, base + start, base + end),
                        None => ceil_div(length, period.max(1)),
                    };
                    Some(jobs.saturating_mul(t.budget))
                })
                .fold(0i64, |a, b| a.saturating_add(b))
        };
        for n in 0..frames.unwrap_or(1) {
            most = most.max(periodic(n));
        }
        for t in s.tasks.iter().filter(|t| t.every.is_none()) {
            let separation = t.separation.max(1);
            let jobs = if t.partition == Some(p) {
                let waiting = ceil_div(end - since, separation);
                let held =
                    t.on.and_then(|c| s.conns.get(c))
                        .map_or(i64::MAX, |c| i64::try_from(c.capacity).unwrap_or(i64::MAX));
                waiting.min(held.saturating_add(ceil_div(length, separation)))
            } else if t.partition.is_none() {
                ceil_div(length, separation)
            } else {
                0
            };
            most = most.saturating_add(jobs.saturating_mul(t.budget));
        }
        let (name, span) = table
            .names
            .get(k)
            .cloned()
            .unwrap_or_else(|| (format!("window {k}"), Span::default()));
        let partition = table.partitions.get(p).cloned().unwrap_or_default();
        let verdict = if most <= length {
            "fits".to_string()
        } else {
            diags.push(in_bakery(diag(
                "L1432",
                span,
                format!(
                    "the window `{name}` of `{partition}` is {length} {}, and the jobs it may hold have budgets of {most} {}",
                    s.base, s.base
                ),
                "the jobs of one window share it (LN-2252): its partition's periodic jobs released in it, its event jobs that may wait for it, and interrupts and the health step, which run above every partition, are counted; give the partition a longer window or another, or its tasks smaller budgets or longer periods".to_string(),
            )));
            "MAY OVERRUN".to_string()
        };
        tw.row(vec![
            name,
            partition,
            start.to_string(),
            end.to_string(),
            most.to_string(),
            verdict,
        ]);
    }
    tw.write(out);
    let _ = writeln!(
        out,
        "a response counts from the job's release, as its deadline does; under the time table an event task is released only in a window of its partition with room for its budget, so `from arrival` adds the longest wait for one (LN-2253)"
    );
}

/// The longest an event job of partition `p` that runs `budget` may wait
/// for a window of `p` with room for it: from just after a window's last
/// start that holds the budget to the next such window's start, over
/// the frame, which repeats. `None` if no window holds it (L1409).
fn window_wait(table: &crate::tasks::schedule::Schedule, p: usize, budget: i64) -> Option<i64> {
    let frame = table.major_frame.max(1);
    let starts = table.starts(p, budget);
    let mut most: Option<i64> = None;
    for &(_, last) in &starts {
        let next = starts
            .iter()
            .map(|&(first, _)| if first > last { first } else { first + frame })
            .min()?;
        let w = next - last;
        most = Some(most.map_or(w, |m| m.max(w)));
    }
    most
}

/// `a / b` rounded up, for `a` at least 0 and `b` above 0.
fn ceil_div(a: i64, b: i64) -> i64 {
    a / b + i64::from(a % b != 0)
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.abs().max(1)
    } else {
        gcd(b, a % b)
    }
}

/// Data and control coupling between tasks (section 5.3): each
/// connection with its writers and readers and when a reader sees it,
/// and the steps that read the clock (LN-509).
fn coupling(
    s: &System,
    b: &Bakery,
    ir: &crate::ir::Program,
    place: &dyn Fn(Span) -> String,
    out: &mut String,
) {
    let names = |v: &[usize]| -> String {
        let n: Vec<&str> = v.iter().map(|&k| s.tasks[k].name.as_str()).collect();
        n.join(", ")
    };
    // A task's rate: its period, or the shortest time between releases.
    let rates = |v: &[usize]| -> String {
        let r: Vec<String> = v
            .iter()
            .map(|&k| {
                let t = &s.tasks[k];
                match t.every {
                    Some((p, _)) => format!("{p}"),
                    None => format!(">={}", t.separation),
                }
            })
            .collect();
        r.join(", ")
    };
    let _ = writeln!(out, "\nconnections (data coupling)");
    let mut t = Table::new(&[
        "connection",
        "kind",
        "carries",
        "written by",
        "read by",
        "seen",
        "rates (written / read)",
    ]);
    for (c, conn) in s.conns.iter().enumerate() {
        let health = Some(c) == s.health;
        let name = if health {
            "the fault channel".to_string()
        } else {
            conn.name.clone()
        };
        let mut writers = if health {
            "the runtime".to_string()
        } else if conn.outside {
            "outside the program".to_string()
        } else {
            names(&s.writers[c])
        };
        // A link's ends (LN-1360): the link writes or reads it.
        if let Some((link, from)) = &conn.link_in {
            writers = format!("link {link} from {from}");
        }
        let mut readers = names(&s.readers[c]);
        if let Some(link) = &conn.link_out {
            let to = format!("link {link}");
            readers = if readers.is_empty() {
                to
            } else {
                format!("{readers}, {to}")
            };
        }
        let carries = if health {
            "task_fault".to_string()
        } else {
            crate::names::connection_of(&conn.name)
                .map_or(String::new(), |(_, item)| item.to_string())
        };
        let carries = match conn.range {
            Some((lo, hi)) => format!("{carries} {lo} .. {hi}"),
            None => carries,
        };
        let (kind, seen) = match conn.kind {
            crate::names::ConnKind::Shared => ("shared", "at the writer's deadline".to_string()),
            crate::names::ConnKind::Channel => {
                ("channel", format!("at once, {} items", conn.capacity))
            }
            crate::names::ConnKind::Device => ("device", "at each access".to_string()),
        };
        t.row(vec![
            name,
            kind.to_string(),
            carries,
            writers,
            readers,
            seen,
            format!("{} / {}", rates(&s.writers[c]), rates(&s.readers[c])),
        ]);
    }
    t.write(out);
    // Control coupling: what releases each task, and who may preempt whom.
    let _ = writeln!(
        out,
        "\nreleases (control coupling), highest priority first: a job may preempt any job below it"
    );
    let mut r = Table::new(&["task", "released by", "above"]);
    let order = s.by_priority();
    for (rank, &k) in order.iter().enumerate() {
        let task = &s.tasks[k];
        let block = &b.tasks[task.block];
        let by = match &block.release {
            Release::Every { .. } => {
                let (p, off) = task.every.unwrap_or((0, 0));
                format!("the clock, every {p} from {off}")
            }
            Release::On { channel, .. } => format!("an item on {}", channel.value),
            Release::Vector { vector, .. } => format!("interrupt {}", vector.value),
            Release::Faults { .. } => "a fault (the runtime)".to_string(),
        };
        let below: Vec<&str> = order[rank + 1..]
            .iter()
            .map(|&j| s.tasks[j].name.as_str())
            .collect();
        let above = match &block.above {
            Some(a) => format!("{} (`above: {}`)", below.join(", "), a.value),
            None => below.join(", "),
        };
        r.row(vec![task.name.clone(), by, above]);
    }
    r.write(out);
    sooner_on_a_target(s, out);
    // The steps, and the procedures they call, that read the clock.
    let mut readers: Vec<String> = Vec::new();
    for task in &s.tasks {
        let Some(&f) = ir.func_index.get(&task.step) else {
            continue;
        };
        for (what, at) in clock_reads(ir, f) {
            readers.push(format!(
                "  {} (`{}`) reads {what} at {}",
                task.name,
                b.tasks[task.block].step.value,
                place(ir.spans[at as usize])
            ));
        }
    }
    let _ = writeln!(
        out,
        "\nthe clock (LN-509): `release_time()` is the same on every run; `clock_time()` is not"
    );
    if readers.is_empty() {
        let _ = writeln!(out, "  no step reads it");
    }
    for r in readers {
        let _ = writeln!(out, "{r}");
    }
}

/// The channels a target may deliver sooner than the VM (LN-1266,
/// LN-2353): on the VM every job runs to its end at its release, in no
/// time, so a job never sees an item sent after it started; on a target
/// a job of a task above the receiver may preempt a running receiver's
/// job and send, and that job's next `received` takes the item. Only a
/// receiver that takes items with `received` can (an event task's item is
/// its parameter, taken at its release), and only from a sender above it.
fn sooner_on_a_target(s: &System, out: &mut String) {
    let mut notes: Vec<String> = Vec::new();
    for (c, conn) in s.conns.iter().enumerate() {
        if conn.kind != crate::names::ConnKind::Channel || Some(c) == s.health {
            continue;
        }
        for &r in &s.readers[c] {
            let receiver = &s.tasks[r];
            if receiver.on == Some(c) {
                continue;
            }
            let above: Vec<&str> = s.writers[c]
                .iter()
                .filter(|&&j| s.tasks[j].priority < receiver.priority)
                .map(|&j| s.tasks[j].name.as_str())
                .collect();
            if above.is_empty() {
                continue;
            }
            notes.push(format!(
                "  {}: on a target, {} may send while a job of `{}` runs, and that job's `received` may take the item; on the VM it never does",
                conn.name,
                above
                    .iter()
                    .map(|n| format!("`{n}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
                receiver.name
            ));
        }
    }
    if notes.is_empty() {
        return;
    }
    let _ = writeln!(
        out,
        "\nchannels a target may deliver sooner than the VM (LN-1266): every job runs in no time on the VM"
    );
    for n in notes {
        let _ = writeln!(out, "{n}");
    }
}

/// Where function `f`, and every function it calls, reads the clock:
/// `release_time()` or `clock_time()`, and the instruction.
fn clock_reads(ir: &crate::ir::Program, f: u32) -> Vec<(&'static str, u32)> {
    let mut seen = vec![f];
    let mut out = Vec::new();
    let mut k = 0;
    while k < seen.len() {
        let info = &ir.funcs[seen[k] as usize];
        for at in info.entry..info.end {
            match ir.code[at as usize] {
                crate::ir::Op::CallBuiltin(crate::ir::Builtin::Task(t), _) => {
                    match crate::builtins::TASK_BUILTINS[t as usize] {
                        "release_time" => out.push(("`release_time()`", at)),
                        "clock_time" => out.push(("`clock_time()`", at)),
                        _ => {}
                    }
                }
                crate::ir::Op::Call(g, ..) if !seen.contains(&g) => seen.push(g),
                _ => {}
            }
        }
        k += 1;
    }
    out
}
