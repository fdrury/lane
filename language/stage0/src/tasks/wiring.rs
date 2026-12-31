//! The wiring: a program's tasks in its bakery against its code (section 6
//! of the concurrency proposal), and the system they make, ready to run.

use std::collections::HashMap;

use crate::ast::*;
use crate::bakery::{self, Bakery, Initial, Release};
use crate::diag::Diagnostic;
use crate::names::{self, ConnKind};
use crate::span::Span;

/// A program's tasks, checked against its code and ready to run: every
/// time in the clock's unit, and priorities computed (LN-506).
#[derive(Debug, Clone)]
pub struct System {
    /// The program's path in the bakery (LN-1261).
    pub program: String,
    /// The clock unit (LN-509).
    pub clock: String,
    /// The unit times are counted in: the clock's difference unit.
    pub base: String,
    /// In bakery order.
    pub tasks: Vec<TaskPlan>,
    /// In bakery order; a step's connection is its index here. The health
    /// step's fault channel, if any, comes last.
    pub conns: Vec<ConnPlan>,
    /// The health step's fault channel (LN-508): its index in `conns`.
    pub health: Option<usize>,
    /// The tasks that write each connection (publish or send), once each,
    /// in bakery order, through the procedures their steps pass it to.
    pub writers: Vec<Vec<usize>>,
    /// The tasks that read each connection (`latest`, `received`, or an
    /// event task released by it).
    pub readers: Vec<Vec<usize>>,
    /// The members of `task_part`, sorted (LN-1301).
    pub parts: Vec<String>,
    /// The programs a test program runs beside this one (LN-2164), joined
    /// by `tasks::link::join`.
    pub partners: Vec<Partner>,
    /// What the links between this program (0) and those (1 on) carry.
    pub routes: Vec<Route>,
    /// Its time table of partitions, if it has one (LN-505, LN-2249).
    pub schedule: Option<super::schedule::Schedule>,
}

/// A program run beside a tested one (LN-2164): its system and its code.
#[derive(Clone)]
pub struct Partner {
    pub system: System,
    pub ir: std::rc::Rc<crate::ir::Program>,
}

impl std::fmt::Debug for Partner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Partner")
            .field("system", &self.system)
            .finish_non_exhaustive()
    }
}

/// What a link carries between two programs run together (LN-1360): from
/// a connection of one to a connection of another, each a program (0 the
/// tested one, then each partner from 1) and a connection's index there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub link: String,
    pub from: (usize, usize),
    pub to: (usize, usize),
    /// In the clock's unit: how long after it leaves a value arrives.
    pub latency: i64,
}

/// The name of the health step's built-in fault channel (LN-508): no
/// program can write it (`#` is in no name), and it carries `task_fault`.
pub const HEALTH_CHANNEL: &str = "#health__task_fault_channel";

#[derive(Debug, Clone)]
pub struct TaskPlan {
    pub name: String,
    /// Its block's position in the bakery's `tasks`.
    pub block: usize,
    pub interrupt: bool,
    /// The step's name in the merged program.
    pub step: String,
    pub initial: Option<Initial>,
    /// Released by a channel: its index, and the step takes its item.
    pub on: Option<usize>,
    /// Periodic: the period and the first release.
    pub every: Option<(i64, i64)>,
    /// The shortest time between releases (an event task, an interrupt).
    pub separation: i64,
    pub deadline: i64,
    /// Enforced by the kernel (LN-508); on the VM, a job the script makes
    /// overrun is reported when it runs out; `lane timing` checks each
    /// step's WCET against it.
    pub budget: i64,
    /// 0 is the highest (LN-506).
    pub priority: usize,
    /// Its member of `task_part` (LN-1301): a position in `parts`.
    pub part: usize,
    /// The connection each of the step's connection parameters names, in
    /// order.
    pub args: Vec<usize>,
    /// Under a time table (LN-505, LN-2249), its partition: a position in
    /// the schedule's `partitions`.
    pub partition: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct ConnPlan {
    pub name: String,
    pub kind: ConnKind,
    pub capacity: u64,
    pub initial: Option<Initial>,
    pub outside: bool,
    /// The range a whole-number item is declared with, where known.
    pub range: Option<(i128, i128)>,
    /// A channel's member of `task_part` (LN-1301): a position in
    /// `parts`.
    pub part: Option<usize>,
    /// A device's register, as the bakery wires it (LN-561): what the VM
    /// simulates.
    pub device: Option<crate::devices::wire::Wired>,
    /// A link carries it to another program, or outside (LN-1360): the
    /// link's name. The link is its reader.
    pub link_out: Option<String>,
    /// A link carries it from another program (LN-1360): the link's name
    /// and the program. The link is its writer.
    pub link_in: Option<(String, String)>,
}

impl System {
    /// The tasks from highest priority to lowest (LN-506).
    pub fn by_priority(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.tasks.len()).collect();
        order.sort_by_key(|&k| self.tasks[k].priority);
        order
    }
}

struct Wiring<'a> {
    program: &'a Program,
    file: &'a str,
    diags: Vec<Diagnostic>,
    /// Every routine by its name in the merged program.
    routines: HashMap<String, &'a Function>,
    /// Every module-level constant by its name in the merged program.
    constants: HashMap<String, &'a Decl>,
}

/// Find an item by the name the bakery writes: its own, or, for an item
/// of a module that the program file doesn't import, `module:name`.
pub fn by_bakery_name<'a, T>(
    all: &'a HashMap<String, T>,
    name: &str,
) -> Option<(&'a String, &'a T)> {
    if let Some(found) = all.get_key_value(name) {
        return Some(found);
    }
    let suffix = format!(":{name}");
    let mut found = all.iter().filter(|(k, _)| k.ends_with(&suffix));
    match (found.next(), found.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

impl<'a> Wiring<'a> {
    fn in_bakery(
        &mut self,
        code: &'static str,
        span: Span,
        message: String,
        help: impl Into<String>,
    ) {
        let mut d = Diagnostic::error(code, span, message).with_help(help);
        d.file = Some(self.file.to_string());
        self.diags.push(d);
    }

    fn constant(&self, name: &str) -> Option<&'a Decl> {
        by_bakery_name(&self.constants, name).map(|(_, d)| *d)
    }

    /// The whole-number value of a constant known when compiling.
    fn value_of(&self, n: &Name) -> Option<i128> {
        let d = self.constant(&n.norm)?;
        match &d.init {
            Some(Init::Expr(e)) => self.fold(e),
            _ => None,
        }
    }

    fn fold(&self, e: &Expr) -> Option<i128> {
        let value_of = |n: &Name| self.value_of(n);
        crate::check::fold_constant(e, &value_of).and_then(|r| r.ok())
    }

    fn range(&self, r: &Option<RangeSpec>) -> Option<(i128, i128)> {
        match r {
            Some(RangeSpec::Bounds { low, high, .. }) => Some((self.fold(low)?, self.fold(high)?)),
            _ => None,
        }
    }

    /// Whether a starting value suits a value named with `unit` (and a
    /// whole number's `range`): a number for a whole number, a flag for a
    /// flag, a constant named with the same unit.
    fn initial_fits(
        &mut self,
        at: &bakery::Written<Initial>,
        unit: &str,
        range: Option<(i128, i128)>,
        what: &str,
    ) {
        let whole = names::letter(unit) == Some('i');
        // A starting number other than 0 carries its name (LN-1144), and
        // its name is the value's.
        let mine = unit.strip_suffix("_shared").unwrap_or(unit);
        let problem = match &at.value {
            Initial::Number(n, None) if *n != 0 && whole => Some(format!(
                "{what} starts at `{n}`, a number without its name: write `{n}__{mine}` (LN-1144)"
            )),
            Initial::Number(n, Some(u)) if whole && u.as_str() != mine => Some(format!(
                "{what} is `__{unit}`, and `{n}__{u}` is a number of another unit"
            )),
            Initial::Number(n, _) if whole => match range {
                Some((lo, hi)) if i128::from(*n) < lo || i128::from(*n) > hi => Some(format!(
                    "{what} starts at {n}, outside its range {lo} to {hi}"
                )),
                _ => None,
            },
            Initial::Number(..) => Some(format!(
                "{what} carries `__{unit}`, and a bare number starts only a whole number (`_i`)"
            )),
            Initial::Flag(_) if unit == "flag" => None,
            Initial::Flag(_) => Some(format!("{what} carries `__{unit}`, not a flag")),
            Initial::Name(c) => match self.constant(c) {
                None => Some(format!(
                    "`{}` is not a constant of the program",
                    c.to_ascii_uppercase()
                )),
                Some(d) => {
                    let theirs = names::unit(&d.name.norm).unwrap_or("");
                    if theirs != unit {
                        Some(format!(
                            "`{}` is `__{theirs}`, and {what} is `__{unit}`",
                            d.name.text
                        ))
                    } else {
                        let v = match &d.init {
                            Some(Init::Expr(e)) => self.fold(e),
                            _ => None,
                        };
                        match (v, range) {
                            (Some(v), Some((lo, hi))) if v < lo || v > hi => Some(format!(
                                "`{}` is {v}, outside the range {lo} to {hi} of {what}",
                                d.name.text
                            )),
                            _ => None,
                        }
                    }
                }
            },
        };
        if let Some(message) = problem {
            self.in_bakery(
                "L0858",
                at.span,
                message,
                "a starting value is a constant of the program with the same type and unit, or a whole number or flag that fits: the step and its connections agree on what they carry (section 6 of the concurrency proposal)",
            );
        }
    }

    fn range_differs(&mut self, here: &Param, first: &Param, conn: &str) {
        let (a, b) = (self.range(&first.range), self.range(&here.range));
        let same = match (a, b) {
            (Some(a), Some(b)) => a == b,
            _ => crate::project::same_range(&first.range, &here.range),
        };
        if !same {
            let shown = |r: Option<(i128, i128)>| {
                r.map_or("no range".to_string(), |(lo, hi)| {
                    format!("the range {lo} to {hi}")
                })
            };
            self.diags.push(
                Diagnostic::error(
                    "L0858",
                    here.name.span,
                    format!(
                        "`{conn}` is declared with {} here, and with {} where `{}` first takes it",
                        shown(b),
                        shown(a),
                        first.name.text
                    ),
                )
                .with_help("every step that touches a connection declares what it carries with the same range: the writer proves each value is in it, and the reader relies on it (section 5.1 of the concurrency proposal)"),
            );
        }
    }
}

/// Check the tasks of the bakery's program `shown` (LN-1261) against its
/// code (section 6 of the concurrency proposal), and give the system to
/// run. `file` is the bakery's, for the diagnostics in it.
pub fn check_wiring(
    b: &Bakery,
    file: &str,
    program: &Program,
    shown: &str,
    test_file: Option<u16>,
) -> (Option<System>, Vec<Diagnostic>) {
    let Some(clock) = b.program(shown).and_then(|p| p.clock.as_ref()) else {
        return (None, Vec::new());
    };
    // The program's own blocks, each with its place in the bakery.
    let blocks: Vec<(usize, &bakery::Task)> = b
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.program.value == shown)
        .collect();
    let connections: Vec<&bakery::Connection> = b.connections_of(shown).collect();
    let parts = super::parts(b, shown);
    let part = |name: &str| {
        let m = super::part_member(name);
        parts.iter().position(|p| *p == m)
    };
    let mut w = Wiring {
        program,
        file,
        diags: Vec::new(),
        routines: HashMap::new(),
        constants: HashMap::new(),
    };
    for item in &program.items {
        match item {
            Item::Function(f) => {
                w.routines.insert(f.name.norm.clone(), f);
            }
            Item::Decl(d) if d.is_const => {
                w.constants.insert(d.name.norm.clone(), d);
            }
            // R53: no globals in a program with tasks, so no data races.
            Item::Decl(d) => w.diags.push(
                Diagnostic::error(
                    "L0864",
                    d.name.span,
                    format!(
                        "`{}` is a module-level variable, and a program with tasks has none",
                        d.name.text
                    ),
                )
                .with_help("tasks share data only through shared values and channels, so no two jobs ever touch one variable (R53): keep it in a task's state, passed to its step and given back"),
            ),
            _ => {}
        }
    }
    let Some(times) = Times::new(w.program, &clock.value) else {
        w.in_bakery(
            "L0863",
            clock.span,
            format!("the clock `{}` is not a unit the recipes declare", clock.value),
            "declare it in a recipe, a reading of a unit of time: `unit release_microseconds is reading of microseconds;` (LN-509, R101)",
        );
        return (None, w.diags);
    };
    let convert = |w: &mut Wiring, d: &bakery::Duration| -> i64 {
        match times.ticks(d) {
            Ok(t) => t,
            Err(why) => {
                w.in_bakery(
                    "L0863",
                    d.span,
                    why,
                    format!("every time in the bakery converts exactly to the clock's unit, `{}`: write it in a unit that does (R25)", times.base),
                );
                0
            }
        }
    };
    let mut conns: Vec<ConnPlan> = connections
        .iter()
        .map(|c| ConnPlan {
            name: c.name.value.clone(),
            kind: c.kind,
            capacity: c.capacity,
            initial: c.initial.as_ref().map(|i| i.value.clone()),
            outside: c.outside,
            range: None,
            part: match c.kind {
                ConnKind::Channel => part(&c.name.value),
                ConnKind::Shared | ConnKind::Device => None,
            },
            device: program
                .devices
                .iter()
                .find(|d| d.name == c.name.value)
                .cloned(),
            link_out: super::link::out_of(b, shown, &c.name.value).map(|l| l.name.value.clone()),
            link_in: super::link::into(b, shown, &c.name.value)
                .map(|(l, p)| (l.name.value.clone(), p)),
        })
        .collect();
    // The health step's fault channel, after the bakery's (LN-508).
    let mut health = None;
    for (_, t) in &blocks {
        if let Release::Faults { capacity, .. } = &t.release {
            health = Some(conns.len());
            conns.push(ConnPlan {
                name: HEALTH_CHANNEL.to_string(),
                kind: ConnKind::Channel,
                capacity: *capacity,
                initial: None,
                outside: false,
                range: None,
                part: None,
                device: None,
                link_out: None,
                link_in: None,
            });
        }
    }
    let conn_index = |name: &str| connections.iter().position(|c| c.name.value == name);
    // The parameter that first names each connection, for its range.
    let mut first_param: Vec<Option<&Param>> = vec![None; conns.len()];
    let mut tasks: Vec<TaskPlan> = Vec::new();
    // Each connection's writers and readers: (task, where).
    let mut writers: Vec<Vec<(usize, Span)>> = vec![Vec::new(); conns.len()];
    let mut readers: Vec<Vec<(usize, Span)>> = vec![Vec::new(); conns.len()];
    for (k, &(block, t)) in blocks.iter().enumerate() {
        let deadline = convert(&mut w, &t.deadline);
        let budget = convert(&mut w, &t.budget);
        let spacing = convert(&mut w, t.spacing());
        let what = if matches!(t.release, Release::Every { .. }) {
            "period"
        } else {
            "separation"
        };
        if deadline > spacing && spacing > 0 {
            w.in_bakery(
                "L0863",
                t.deadline.span,
                format!("{} `{}`'s deadline is longer than its {what}", t.kind(), t.name.value),
                format!("a deadline is at most the {what}, so each job ends before the next is released; priorities come from deadlines, the shorter first (LN-506)"),
            );
        }
        if budget > deadline && deadline > 0 {
            w.in_bakery(
                "L0863",
                t.budget.span,
                format!(
                    "{} `{}`'s budget is longer than its deadline",
                    t.kind(),
                    t.name.value
                ),
                "a job runs at most its budget, which ends before its deadline (LN-510)",
            );
        }
        let (every, on, separation) = match &t.release {
            Release::Every { offset, .. } => {
                let off = offset.as_ref().map_or(0, |o| convert(&mut w, o));
                (Some((spacing, off)), None, 0)
            }
            Release::On { channel, .. } => match conn_index(&channel.value) {
                Some(i) if conns[i].kind == ConnKind::Channel => (None, Some(i), spacing),
                _ => {
                    w.in_bakery(
                        "L0857",
                        channel.span,
                        format!(
                            "task `{}` is released `on` `{}`, which is no channel of the bakery",
                            t.name.value, channel.value
                        ),
                        "declare the channel, `channel faults__fault_event_channel {`, with its `capacity`",
                    );
                    (None, None, spacing)
                }
            },
            Release::Vector { .. } => (None, None, spacing),
            Release::Faults { .. } => (None, health, spacing),
        };
        let mut plan = TaskPlan {
            name: t.name.value.clone(),
            block,
            interrupt: t.interrupt,
            step: t.step.value.clone(),
            initial: t.initial.as_ref().map(|i| i.value.clone()),
            on,
            every,
            separation,
            deadline,
            budget,
            priority: 0,
            part: part(&t.name.value).unwrap_or(0),
            args: Vec::new(),
            partition: None,
        };
        // The step and its signature (L0859).
        let step = by_bakery_name(&w.routines, &t.step.value).map(|(n, f)| (n.clone(), *f));
        let Some((step_name, f)) = step else {
            w.in_bakery(
                "L0859",
                t.step.span,
                format!("`{}` is not a procedure of the program", t.step.value),
                "a step is a procedure of the program's file, or of a module it imports with `use local` (LN-500)",
            );
            tasks.push(plan);
            continue;
        };
        plan.step = step_name;
        let shown = format!("the {} `{}` in the bakery", t.kind(), t.name.value);
        let signature = |w: &mut Wiring, at: Span, message: String, help: &str| {
            w.diags.push(
                Diagnostic::error("L0859", at, message)
                    .with_help(format!("{help} ({shown} names it, LN-500)")),
            );
        };
        if !f.is_procedure {
            signature(
                &mut w,
                f.name.span,
                format!("the step `{}` is a function", f.name.text),
                "a step acts on the world, so it is a procedure (R37)",
            );
        }
        let mut params = f.params.iter().peekable();
        let not_conn = |p: &&Param| names::connection_of(&p.name.norm).is_none();
        // The state: first, and given back.
        match (&t.initial, &f.result) {
            (Some(init), Some(result)) => {
                let result_unit = names::unit(&result.norm).unwrap_or("").to_string();
                match params.next_if(not_conn) {
                    Some(p) if names::unit(&p.name.norm) == Some(result_unit.as_str()) => {
                        let range = w.range(&p.range);
                        w.initial_fits(init, &result_unit, range, &format!("the state of `{}`", t.name.value));
                    }
                    Some(p) => signature(
                        &mut w,
                        p.name.span,
                        format!("the step `{}` gives `__{result_unit}`, and its first parameter `{}` is not one", f.name.text, p.name.text),
                        "a step takes the old state first and gives the new one, of the same type: `procedure filtered__pedal_filter(old__pedal_filter, ...)`",
                    ),
                    None => signature(
                        &mut w,
                        f.name.span,
                        format!("the step `{}` takes no state first", f.name.text),
                        "a task with `initial` has a state: its step takes the old state first and gives the new one",
                    ),
                }
            }
            (Some(init), None) => w.in_bakery(
                "L0859",
                init.span,
                format!(
                    "`{}` has a starting state, and its step `{}` gives none",
                    t.name.value, f.name.text
                ),
                "a step with state takes the old state first and gives the new one; a task whose step has no state has no `initial`",
            ),
            (None, Some(result)) => {
                // Its state parameter is taken as one, so it is reported once.
                let unit = names::unit(&result.norm);
                params.next_if(|p| not_conn(p) && names::unit(&p.name.norm) == unit);
                signature(
                    &mut w,
                    f.name.span,
                    format!("the step `{}` gives `{}`, and its task has no `initial`", f.name.text, result.text),
                    "a step gives its task's new state: give the task its starting state, `initial: START__PEDAL_FILTER,`, or make the step give nothing",
                );
            }
            (None, None) => {}
        }
        // An event task's item, after the state.
        if let Some(i) = on {
            let carried = names::connection_of(&conns[i].name)
                .map(|(_, u)| u.to_string())
                .unwrap_or_default();
            match params.next_if(not_conn) {
                Some(p) if names::unit(&p.name.norm) == Some(carried.as_str()) => {
                    readers[i].push((k, p.name.span));
                    match first_param[i] {
                        Some(q) => w.range_differs(p, q, &conns[i].name),
                        None => first_param[i] = Some(p),
                    }
                }
                Some(p) => w.diags.push(
                    Diagnostic::error(
                        "L0858",
                        p.name.span,
                        format!(
                            "`{}` is released by `{}`, which carries `__{carried}`, and its step takes `{}`",
                            t.name.value, conns[i].name, p.name.text
                        ),
                    )
                    .with_help("an event task's step takes the channel's item after its state, of the type the channel carries (section 3.6 of the concurrency proposal)"),
                ),
                None => signature(
                    &mut w,
                    f.name.span,
                    format!("the step `{}` takes no item of `{}`", f.name.text, conns[i].name),
                    "a task released `on` a channel takes one item per release, after its state: `procedure logged__fault_log(old__fault_log, event__fault_event)`",
                ),
            }
        }
        // The rest: connections, each the bakery's (L0859).
        for p in params {
            let Some((kind, _)) = names::connection_of(&p.name.norm) else {
                signature(
                    &mut w,
                    p.name.span,
                    format!("the step `{}` takes `{}`, which is neither its state, an item, nor a connection", f.name.text, p.name.text),
                    "a step takes its state, an event task's item, and connections named as the bakery names them: the runtime has nothing else to give it",
                );
                continue;
            };
            match conn_index(&p.name.norm) {
                Some(i) if conns[i].kind == kind => {
                    plan.args.push(i);
                    match first_param[i] {
                        Some(q) => w.range_differs(p, q, &conns[i].name),
                        None => first_param[i] = Some(p),
                    }
                }
                _ => {
                    signature(
                        &mut w,
                        p.name.span,
                        format!("`{}` names no {} of the bakery", p.name.text, kind.noun()),
                        &format!("wiring is by name: declare `{} {} {{` in the bakery, or name the parameter as the bakery names its connection", kind.word(), p.name.text),
                    );
                    plan.args.push(usize::MAX);
                }
            }
        }
        // Who writes and who reads each connection, through the procedures
        // the step passes them to.
        let mapping: Vec<(String, usize)> = f
            .params
            .iter()
            .filter_map(|p| conn_index(&p.name.norm).map(|i| (p.name.norm.clone(), i)))
            .collect();
        let mut seen = Vec::new();
        w.uses(f, &mapping, k, &mut writers, &mut readers, &mut seen);
        tasks.push(plan);
    }
    // LN-1265: a test program's own routines name the system's
    // connections, with their ranges, and write only what the world
    // outside writes.
    if let Some(test) = test_file {
        for item in &program.items {
            let Item::Function(f) = item else { continue };
            if f.name.span.file != test {
                continue;
            }
            w.scenario_routine(f, shown, &conns, &first_param, &tasks, &parts);
        }
    }
    // Ranges and starting values (L0858).
    for (i, c) in connections.iter().enumerate() {
        conns[i].range = first_param[i].and_then(|p| w.range(&p.range));
        if let Some(init) = &c.initial {
            let unit = names::connection_of(&c.name.value)
                .map_or("", |(_, u)| u)
                .to_string();
            let range = conns[i].range;
            w.initial_fits(init, &unit, range, &format!("`{}`", c.name.value));
        }
    }
    // One writer, and someone reads (L0856, L0857).
    for (i, c) in connections.iter().enumerate() {
        let name = &c.name.value;
        let task = |k: usize| blocks[k].1.name.value.clone();
        let distinct = |v: &[(usize, Span)]| {
            let mut out: Vec<(usize, Span)> = Vec::new();
            for &(k, s) in v {
                if !out.iter().any(|(j, _)| *j == k) {
                    out.push((k, s));
                }
            }
            out
        };
        let ws = distinct(&writers[i]);
        let rs = distinct(&readers[i]);
        // LN-563: one task uses each register, but a set-and-clear one,
        // which several may write; nothing else is asked of a device (the
        // hardware writes and reads it too).
        if c.kind == ConnKind::Device {
            let mut users = ws.clone();
            for &(k, s) in &rs {
                if !users.iter().any(|(j, _)| *j == k) {
                    users.push((k, s));
                }
            }
            users.sort_by_key(|(k, _)| *k);
            let shared_ok = conns[i].device.as_ref().is_some_and(|d| d.set_and_clear);
            if users.len() > 1 && !shared_ok {
                let register = conns[i]
                    .device
                    .as_ref()
                    .map_or(name.clone(), |d| d.register.clone());
                w.diags.push(
                    Diagnostic::error(
                        "L1265",
                        users[1].1,
                        format!(
                            "the register `{register}` is used by `{}` and by `{}`",
                            task(users[0].0),
                            task(users[1].0)
                        ),
                    )
                    .with_help("one task uses each register (LN-563), so no read-modify-write is ever interleaved: the other tasks send its owner what they want done on a channel; only a write-only register the target file marks `set_and_clear: true` may be written by several"),
                );
            }
            if ws.is_empty() && rs.is_empty() {
                w.in_bakery(
                    "L0857",
                    c.name.span,
                    format!("no step uses `{name}`"),
                    "every device is used by a step: wire its user, or remove it (R100: no dead code)",
                );
            }
            continue;
        }
        match c.kind {
            ConnKind::Shared if ws.len() > 1 => w.diags.push(
                Diagnostic::error("L0856", ws[1].1, format!("`{name}` is published by `{}` and by `{}`", task(ws[0].0), task(ws[1].0)))
                    .with_help("a shared value has one writer (LN-502): the others send it what they want changed on a channel, and the writer keeps the value in its state"),
            ),
            ConnKind::Channel if rs.len() > 1 => w.diags.push(
                Diagnostic::error("L0856", rs[1].1, format!("`{name}` is received by `{}` and by `{}`", task(rs[0].0), task(rs[1].0)))
                    .with_help("a channel has one receiver (LN-502): give each receiver a channel of its own"),
            ),
            _ => {}
        }
        if c.outside && !ws.is_empty() {
            w.diags.push(
                Diagnostic::error("L0856", ws[0].1, format!("`{name}` is written from outside the program, and `{}` writes it too", task(ws[0].0)))
                    .with_help("a connection with `outside: true` has one writer, the world outside (a register, or on the VM a test program's scenario): remove `outside`, or the step's write"),
            );
        }
        // LN-1360: a link is the one writer of its reading end, and the
        // reader of its writing end.
        let (link_in, link_out) = (&conns[i].link_in, &conns[i].link_out);
        if let (Some((link, from)), Some(&(k, at))) = (link_in, ws.first()) {
            w.diags.push(
                Diagnostic::error("L0856", at, format!("`{name}` is sent by `{from}` over the link `{link}`, and `{}` writes it too", task(k)))
                    .with_help("a connection has one writer (LN-502), and the link is this one's: remove the step's write, or the link"),
            );
        }
        if let (Some(link), true) = (link_out, ws.is_empty()) {
            w.in_bakery(
                "L0857",
                c.name.span,
                format!("`{name}` is carried by the link `{link}`, and no step writes it"),
                "a link carries what a step of its program publishes or sends: wire the writer, or remove the link (R100: no dead code)",
            );
        }
        if link_in.is_some() || link_out.is_some() {
            if link_in.is_some() && rs.is_empty() {
                w.in_bakery(
                    "L0857",
                    c.name.span,
                    format!("no step uses `{name}`"),
                    "every connection is read by a step: wire its reader, or remove it and its link (R100: no dead code)",
                );
            }
            continue;
        }
        if ws.is_empty() && !c.outside && !rs.is_empty() {
            w.diags.push(
                Diagnostic::error("L0857", rs[0].1, format!("`{}` reads `{name}`, and nothing writes it", task(rs[0].0)))
                    .with_help(format!("a step publishes or sends to it, the bakery says it is written from outside the program, `outside: true,` in `{} {name} {{`, or a `link` brings it from another program (LN-1360)", c.kind.word())),
            );
        }
        if rs.is_empty() {
            let message = if ws.is_empty() {
                format!("no step uses `{name}`")
            } else {
                format!("`{}` writes `{name}`, and nothing reads it", task(ws[0].0))
            };
            w.in_bakery(
                "L0857",
                c.name.span,
                message,
                "every connection is read by a step: wire its reader, or remove it (R100: no dead code)",
            );
        }
    }
    // Priorities: every interrupt above every task, then the shorter
    // deadline first, two of one deadline as `above` orders them (LN-506,
    // LN-1512).
    let order = super::priority::assign(&blocks, &mut tasks, file, shown);
    w.diags.extend(order);
    // A time table of partitions, if the program has one (LN-505,
    // LN-2249): each task's partition, and its releases in its windows.
    let (schedule, diags) = super::schedule::plan(b, shown, file, &times, &mut tasks);
    w.diags.extend(diags);
    let ok = !w
        .diags
        .iter()
        .any(|d| d.severity == crate::diag::Severity::Error);
    let distinct = |v: &[(usize, Span)]| {
        let mut out: Vec<usize> = v.iter().map(|(k, _)| *k).collect();
        out.sort_unstable();
        out.dedup();
        out
    };
    let writers = writers.iter().map(|v| distinct(v)).collect();
    let readers = readers.iter().map(|v| distinct(v)).collect();
    let system = ok.then(|| System {
        program: shown.to_string(),
        clock: clock.value.clone(),
        base: times.base.clone(),
        tasks,
        conns,
        health,
        writers,
        readers,
        parts,
        partners: Vec::new(),
        routes: Vec::new(),
        schedule,
    });
    (system, w.diags)
}

impl<'a> Wiring<'a> {
    /// A test program's routine (LN-1265): each connection it takes is
    /// one of the system's, with the range the steps declare (L0865,
    /// L0858); it publishes and sends only to connections the world
    /// outside writes; it raises only an interrupt, and makes only a task
    /// overrun.
    fn scenario_routine(
        &mut self,
        f: &Function,
        shown: &str,
        conns: &[ConnPlan],
        first_param: &[Option<&Param>],
        tasks: &[TaskPlan],
        parts: &[String],
    ) {
        let bad = |w: &mut Wiring, span: Span, message: String, help: &str| {
            w.diags
                .push(Diagnostic::error("L0865", span, message).with_help(help));
        };
        for p in &f.params {
            let Some((kind, _)) = names::connection_of(&p.name.norm) else {
                continue;
            };
            match conns.iter().position(|c| c.name == p.name.norm && c.kind == kind) {
                Some(i) => {
                    if let Some(q) = first_param[i] {
                        self.range_differs(p, q, &conns[i].name);
                    }
                }
                None => bad(
                    self,
                    p.name.span,
                    format!("`{}` names no {} of `{shown}`", p.name.text, kind.noun()),
                    "a test program's routines take the connections of the program it tests, named as its bakery names them (LN-1265)",
                ),
            }
        }
        let mut calls: Vec<(Vec<&Expr>, Name)> = Vec::new();
        visit_calls(&f.body, &mut |c| calls.push(c));
        for (args, callee) in calls {
            let first = args.first().copied();
            match (callee.norm.as_str(), first.map(|a| &a.kind)) {
                ("publish" | "send", Some(ExprKind::Name(n))) => {
                    // A linked value's writer is another program, which
                    // the scenario plays unless it runs too (LN-2164).
                    let found = conns.iter().find(|c| c.name == n.norm);
                    if found.is_some_and(|c| !c.outside && c.link_in.is_none()) {
                        bad(
                            self,
                            n.span,
                            format!("`{}` is written by a step of `{shown}`, so the scenario can't write it too", n.text),
                            "a scenario is the world outside: it writes only the connections the bakery marks `outside: true,`, since each connection has one writer (LN-502); `watch` or `latest` reads the others",
                        );
                    }
                }
                ("raise" | "overrun", Some(ExprKind::Name(n))) => {
                    let member = n.norm.to_ascii_uppercase();
                    let part = parts.iter().position(|p| *p == member);
                    let task = part.and_then(|p| tasks.iter().find(|t| t.part == p));
                    let interrupts: Vec<String> = tasks
                        .iter()
                        .filter(|t| t.interrupt)
                        .map(|t| format!("`{}`", parts[t.part]))
                        .collect();
                    match (callee.norm.as_str(), task) {
                        ("raise", Some(t)) if t.interrupt => {}
                        ("overrun", Some(_)) => {}
                        ("raise", _) => bad(
                            self,
                            n.span,
                            format!("`raise` raises an interrupt of `{shown}`, and `{}` is not one", n.text),
                            &if interrupts.is_empty() {
                                format!("`{shown}` has no `interrupt` block")
                            } else {
                                format!("its interrupts are {}", interrupts.join(", "))
                            },
                        ),
                        _ => bad(
                            self,
                            n.span,
                            format!("`overrun` makes a task's job overrun, and `{}` is no task, interrupt, or health step of `{shown}`", n.text),
                            "name the task as `task_part` does: `overrun(IDLE_CONTROL__TASK_PART);` for `idle_control` (LN-1301)",
                        ),
                    }
                }
                _ => {}
            }
        }
    }

    /// Note each connection `f` writes and reads, `mapping` giving the
    /// connection each of its parameters is, through the procedures it
    /// passes connections on to.
    fn uses(
        &self,
        f: &'a Function,
        mapping: &[(String, usize)],
        task: usize,
        writers: &mut [Vec<(usize, Span)>],
        readers: &mut [Vec<(usize, Span)>],
        seen: &mut Vec<(String, Vec<(String, usize)>)>,
    ) {
        let key = (f.name.norm.clone(), mapping.to_vec());
        if seen.contains(&key) {
            return;
        }
        seen.push(key);
        let mut calls: Vec<(Vec<&'a Expr>, Name)> = Vec::new();
        visit_calls(&f.body, &mut |c| calls.push(c));
        for (args, callee) in calls {
            let conn_of = |a: &Expr| match &a.kind {
                ExprKind::Name(n) => mapping.iter().find(|(p, _)| *p == n.norm).map(|(_, i)| *i),
                _ => None,
            };
            let first = args.first().and_then(|a| conn_of(a).map(|i| (i, a.span)));
            match callee.norm.as_str() {
                "publish" | "send" => {
                    if let Some((i, span)) = first {
                        writers[i].push((task, span));
                    }
                }
                "latest" | "received" | "read_device" => {
                    if let Some((i, span)) = first {
                        readers[i].push((task, span));
                    }
                }
                "write_device" => {
                    if let Some((i, span)) = first {
                        writers[i].push((task, span));
                    }
                }
                other => {
                    let Some(g) = self.routines.get(other).copied() else {
                        continue;
                    };
                    let inner: Vec<(String, usize)> = g
                        .params
                        .iter()
                        .zip(&args)
                        .filter_map(|(p, a)| conn_of(a).map(|i| (p.name.norm.clone(), i)))
                        .collect();
                    if !inner.is_empty() {
                        self.uses(g, &inner, task, writers, readers, seen);
                    }
                }
            }
        }
    }
}

/// Every call in a block: its arguments (a method call's receiver first)
/// and what it calls.
/// The connections a test program's own routines (file 0) publish to or
/// send on, by name, and where (LN-2164).
pub fn scenario_writes(program: &Program) -> Vec<(String, Span)> {
    let mut out = Vec::new();
    for item in &program.items {
        let Item::Function(f) = item else { continue };
        if f.name.span.file != 0 {
            continue;
        }
        visit_calls(&f.body, &mut |(args, callee)| {
            if let ("publish" | "send", Some(ExprKind::Name(n))) =
                (callee.norm.as_str(), args.first().map(|a| &a.kind))
            {
                out.push((n.norm.clone(), n.span));
            }
        });
    }
    out
}

fn visit_calls<'a>(b: &'a Block, out: &mut dyn FnMut((Vec<&'a Expr>, Name))) {
    fn expr<'a>(e: &'a Expr, out: &mut dyn FnMut((Vec<&'a Expr>, Name))) {
        match &e.kind {
            ExprKind::Call { callee, args } => {
                out((args.iter().collect(), callee.clone()));
                for a in args {
                    expr(a, out);
                }
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                let mut all = vec![&**receiver];
                all.extend(args.iter());
                out((all, method.clone()));
                expr(receiver, out);
                for a in args {
                    expr(a, out);
                }
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                expr(lhs, out);
                expr(rhs, out);
            }
            ExprKind::Unary { operand: x, .. }
            | ExprKind::Field { base: x, .. }
            | ExprKind::IsNull { value: x, .. }
            | ExprKind::Convert { value: x, .. }
            | ExprKind::RangeCheck { value: x, .. }
            | ExprKind::Length { base: x, .. } => expr(x, out),
            ExprKind::Index { indices, .. } => {
                for i in indices {
                    expr(i, out);
                }
            }
            ExprKind::Element { base, indices } => {
                expr(base, out);
                for i in indices {
                    expr(i, out);
                }
            }
            ExprKind::RecordLit { fields, .. } => {
                for f in fields {
                    init(&f.init, out);
                }
            }
            ExprKind::View { base, start, .. } => {
                expr(base, out);
                expr(start, out);
            }
            _ => {}
        }
    }
    fn init<'a>(i: &'a Init, out: &mut dyn FnMut((Vec<&'a Expr>, Name))) {
        match i {
            Init::Expr(e) | Init::Fill { value: e, .. } => expr(e, out),
            Init::List { items, .. } => {
                for it in items {
                    init(it, out);
                }
            }
        }
    }
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Decl(d) => {
                if let Some(i) = &d.init {
                    init(i, out);
                }
            }
            StmtKind::Assign { target, value } => {
                expr(target, out);
                expr(value, out);
            }
            StmtKind::AssignList { init: i, .. } => init(i, out),
            StmtKind::Call(e) | StmtKind::Discard(e) => expr(e, out),
            StmtKind::Return { value, cond } => {
                for e in value.iter().chain(cond) {
                    expr(e, out);
                }
            }
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                if let Some(c) = cond {
                    expr(c, out);
                }
            }
            StmtKind::Context {
                each,
                arms,
                default,
                ..
            } => {
                if let Some(e) = each {
                    expr(&e.array, out);
                }
                for a in arms {
                    expr(&a.cond, out);
                    visit_calls(&a.body, out);
                }
                if let Some(d) = default {
                    visit_calls(d, out);
                }
            }
            StmtKind::On {
                value, branches, ..
            } => {
                expr(value, out);
                for br in branches {
                    visit_calls(&br.body, out);
                }
            }
        }
    }
}

/// The clock's unit and how times convert to it.
pub struct Times {
    /// The unit times are counted in: the clock's difference unit, or the
    /// clock itself if it is no reading.
    pub base: String,
    scales: crate::units::Scales,
}

impl Times {
    pub fn new(program: &Program, clock: &str) -> Option<Times> {
        let decl = program.items.iter().find_map(|i| match i {
            Item::Unit(u) if u.name.norm == clock => Some(u),
            _ => None,
        })?;
        let base = decl
            .reading_of
            .as_ref()
            .map_or(clock.to_string(), |r| r.norm.clone());
        Some(Times {
            base,
            scales: crate::units::Scales::new(program),
        })
    }

    /// How many of the clock's units one `unit` is, as a fraction
    /// (numerator, denominator), if it is a unit of the same kind.
    pub fn ratio(&self, unit: &str) -> Option<(i64, i64)> {
        let (num, add, den) = self.scales.conversion(unit, &self.base)?;
        (add == 0 && num > 0 && den > 0).then_some((num, den))
    }

    /// A time in the clock's unit, exactly, or why it can't be.
    pub fn ticks(&self, d: &bakery::Duration) -> Result<i64, String> {
        let Some((num, add, den)) = self.scales.conversion(&d.unit, &self.base) else {
            return Err(format!(
                "`{}` is not a unit the recipes declare that converts to the clock's `{}`",
                d.unit, self.base
            ));
        };
        let n = i128::from(d.count) * i128::from(num) + i128::from(add);
        if add != 0 || n % i128::from(den) != 0 {
            return Err(format!(
                "{} {} is not a whole number of {}",
                d.count, d.unit, self.base
            ));
        }
        i64::try_from(n / i128::from(den))
            .map_err(|_| format!("{} {} is too long for the clock", d.count, d.unit))
    }
}
