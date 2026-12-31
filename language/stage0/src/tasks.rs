//! Tasks (LN-500 to LN-512): the rules of connections in source, the
//! wiring of a program's tasks against its bakery, and running the tasks
//! on the VM in logical time (`tasks/run.rs`).
//!
//! **A task is a step** (LN-500): one procedure, given the task's state
//! and giving the new state, called once per release. Tasks, interrupt
//! handlers, shared values, and channels are declared in the bakery
//! (LN-501, `bakery.rs`); the `.lane` code has no task syntax. A step's
//! connections are its parameters, named as the bakery names them, with
//! `_shared` or `_channel` last (LN-512):
//!
//! ```text
//! procedure controlled__brake_state(old__brake_state,
//!         pedal__pedal_reading_shared,
//!         faults__fault_event_channel) {
//!     constant PEDAL__PEDAL_READING := latest(pedal__pedal_reading_shared);
//!     ...
//!     send(faults__fault_event_channel, EVENT__FAULT_EVENT);
//!     return new__brake_state;
//! }
//! ```
//!
//! **Connections are not values** (section 3.4 of the proposal): a
//! connection is a procedure's parameter, used by the four built-ins
//! (`latest`, `publish`, `send`, `received`), by a channel's `.dropped()`
//! (LN-504), and passed on to a procedure whose parameter is the same
//! kind of connection carrying the same thing. It is never stored,
//! returned, compared, written, or given to a function (L0854). So the
//! compiler always knows which step uses which connection, which is all
//! of Rust's `Send` and `Sync` that Lane needs: every value crosses
//! between tasks by copy.
//!
//! **The wiring** (section 6) is checked when the program with tasks is
//! loaded with its bakery (`check_wiring`): each step's signature against
//! its block (L0859), each connection with exactly one writer and at least
//! one reader (L0856, L0857), what it carries the same everywhere (L0858),
//! and the times: every one converts exactly to the clock, and each
//! deadline is within its period or separation, from which priorities are
//! computed (L0863, LN-506), two of one deadline as the bakery's `above`
//! orders them (L1270, L1271, LN-1512, `tasks/priority.rs`).
//!
//! How others do it: Ada's Ravenscar profile declares tasks in code and
//! shares data through protected objects; AUTOSAR OS and ARINC 653 declare
//! the task set in configuration tables, as Lane's bakery does, and
//! communicate by sampling (latest value) and queuing ports, which are
//! Lane's shared values and channels. RTIC computes ceilings from the
//! wiring when compiling, as Lane does.

use std::collections::HashMap;

use crate::ast::*;
use crate::builtins;
use crate::diag::Diagnostic;
use crate::names::{self, ConnKind};
use crate::span::Span;

pub mod link;
mod priority;
pub mod run;
pub mod schedule;
pub mod wiring;

pub use wiring::{check_wiring, System};

/// The types a program with tasks reads besides the language's own
/// recipe (`process::RECIPE`): the parts of its system, and what its
/// health step is told (LN-508, LN-1301). `clock` is the program's clock
/// unit, which a fault's time is in; `parts` the members of `task_part`
/// (`parts`), none for a program with no task.
pub fn recipe(clock: &str, parts: &[String]) -> String {
    if parts.is_empty() {
        return String::new();
    }
    let members: String = parts.iter().map(|m| format!("    {m},\n")).collect();
    format!(
        "
// The parts of the program's system, named from its bakery (LN-1301):
// each task, interrupt, and health step by its name, and each channel by
// its name's description (`faults` for `faults__fault_event_channel`).
// Reordering the bakery changes nothing.
choice task_part {{
{members}}}

// What a program's health step is told (LN-508): the kind of fault, its
// source, and when. The source is the task, interrupt, or health step of
// a job stopped at its budget or an interrupt raised again while one
// waits, and the channel of a first drop.
choice task_fault_kind {{
    OVERRUN__TASK_FAULT_KIND,
    DROPPED__TASK_FAULT_KIND,
    EARLY__TASK_FAULT_KIND,
}}

record task_fault {{
    kind__task_fault_kind;
    source__task_part;
    at__{clock}_i range 0 .. 9_223_372_036_854_775_807__{clock}_i;
}}
"
    )
}

/// The member of `task_part` a task, interrupt, or health step named
/// `name` is, or a channel whose name is `name` (LN-1301): its name, or
/// the channel's description before `__`, in capitals.
pub fn part_member(name: &str) -> String {
    let base = match names::connection_of(name) {
        Some(_) => name.split_once("__").map_or(name, |(d, _)| d),
        None => name,
    };
    format!("{}__TASK_PART", base.to_ascii_uppercase())
}

/// The members of the program `shown`'s `task_part` (LN-1301), sorted so
/// the bakery's order changes nothing: its tasks, interrupts, health
/// step, and channels. A shared value is never a fault's source, so it
/// has none.
pub fn parts(b: &crate::bakery::Bakery, shown: &str) -> Vec<String> {
    let tasks = b
        .tasks
        .iter()
        .filter(|t| t.program.value == shown)
        .map(|t| part_member(&t.name.value));
    let channels = b
        .connections_of(shown)
        .filter(|c| c.kind == ConnKind::Channel)
        .map(|c| part_member(&c.name.value));
    let mut all: Vec<String> = tasks.chain(channels).collect();
    all.sort();
    all.dedup();
    all
}

/// The help every L0854 ends with.
const NOT_A_VALUE: &str = "a connection is a step's parameter, used by `latest`, `publish`, `send`, and `received`, by a channel's `.dropped()`, a device by `read_device` and `write_device`, and passed on to a procedure whose parameter is the same connection; it is never stored, returned, compared, or written (section 3.4 of the concurrency proposal)";

/// Check where connections stand in a program's source (L0854) and how
/// the concurrency built-ins use them (L0855). `clock` is the bakery's
/// clock unit, which `release_time()` and `clock_time()` need.
pub fn check_source(program: &Program, clock: Option<&str>) -> Vec<Diagnostic> {
    let mut c = Source {
        diags: Vec::new(),
        signatures: HashMap::new(),
        clock: clock.is_some(),
        uses: Vec::new(),
        test_file: program.test_file,
        in_test: false,
    };
    let imported = program.imported.iter().map(|i| &i.item);
    for item in program.items.iter().chain(imported) {
        if let Item::Function(f) = item {
            let params = f.params.iter().map(|p| p.name.norm.clone()).collect();
            c.signatures
                .insert(f.name.norm.clone(), (f.is_procedure, params));
        }
    }
    for item in &program.items {
        match item {
            Item::Decl(d) => {
                c.declared(&d.name, "a module-level value");
                if let Some(init) = &d.init {
                    c.init(init);
                }
            }
            Item::Record(r) => {
                for f in &r.fields {
                    c.declared(&f.name, "a record's field");
                }
            }
            Item::Function(f) => c.function(f),
            _ => {}
        }
    }
    c.diags
}

struct Source {
    diags: Vec<Diagnostic>,
    /// Every function and procedure: whether it is a procedure, and its
    /// parameters' names.
    signatures: HashMap<String, (bool, Vec<String>)>,
    clock: bool,
    /// The current routine's uses of its connections: (connection, a
    /// write?, where).
    uses: Vec<(String, bool, Span)>,
    /// A test program's own file (LN-1265).
    test_file: Option<u16>,
    /// The current routine is in it, so it may drive the system.
    in_test: bool,
}

impl Source {
    fn not_a_value(&mut self, span: Span, message: String) {
        self.diags
            .push(Diagnostic::error("L0854", span, message).with_help(NOT_A_VALUE));
    }

    /// L0865: a scenario built-in where only a test program's scenario
    /// may stand, or written wrong (LN-1265).
    fn scenario_misuse(&mut self, span: Span, message: String, help: impl Into<String>) {
        self.diags
            .push(Diagnostic::error("L0865", span, message).with_help(help));
    }

    fn misuse(&mut self, span: Span, message: String, help: impl Into<String>) {
        self.diags
            .push(Diagnostic::error("L0855", span, message).with_help(help));
    }

    /// A declared name that would hold a connection.
    fn declared(&mut self, name: &Name, what: &str) {
        if let Some((kind, _)) = names::connection_of(&name.norm) {
            self.not_a_value(
                name.span,
                format!(
                    "`{}` would hold a {}, and {what} can't: a connection is not a value",
                    name.text,
                    kind.noun()
                ),
            );
        }
    }

    fn function(&mut self, f: &Function) {
        self.uses.clear();
        self.in_test = self.test_file == Some(f.name.span.file);
        if let Some(r) = &f.result {
            if names::connection_of(&r.norm).is_some() {
                self.not_a_value(
                    r.span,
                    format!(
                        "`{}` would give a connection, and nothing gives one",
                        r.text
                    ),
                );
            }
        }
        for p in &f.params {
            if !f.is_procedure && names::connection_of(&p.name.norm).is_some() {
                self.diags.push(
                    Diagnostic::error(
                        "L0854",
                        p.name.span,
                        format!(
                            "function `{}` can't take the connection `{}`",
                            f.name.text, p.name.text
                        ),
                    )
                    .with_help("a connection acts on the world, so only a procedure takes one (LN-015, R37): make it a procedure, or pass it the value `latest` gives"),
                );
            }
            if names::connection_of(&p.name.norm).is_some() && !p.dims.is_empty() {
                self.not_a_value(
                    p.name.span,
                    format!("`{}` is a connection, and has no sizes", p.name.text),
                );
            }
        }
        for e in f.requires.iter().chain(&f.ensures).chain(&f.decreases) {
            self.expr(e);
        }
        self.block(&f.body);
        // A step may not both read and write one connection: it has its
        // state for that (section 3.4). A scenario is the world outside,
        // which may read back what it wrote.
        let mut uses = std::mem::take(&mut self.uses);
        if self.in_test {
            uses.clear();
        }
        for (k, (conn, write, span)) in uses.iter().enumerate() {
            if uses[..k].iter().any(|(c, w, _)| c == conn && w != write) {
                let (what, other) = match names::connection_of(conn) {
                    Some((ConnKind::Channel, _)) => ("sends on and receives from", "a step sends to another task's channel; what it keeps for itself goes in its state"),
                    _ => ("publishes and reads", "keep the value in the step's state instead: one writer publishes it, other steps read it"),
                };
                self.misuse(*span, format!("`{}` {what} `{conn}`", f.name.text), other);
                break;
            }
        }
    }

    fn block(&mut self, b: &Block) {
        for p in &b.proofs {
            self.expr(&p.expr);
        }
        for s in &b.stmts {
            self.stmt(s);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Decl(d) => {
                self.declared(&d.name, "a variable or constant");
                if let Some(i) = &d.init {
                    self.init(i);
                }
            }
            StmtKind::Assign { target, value } => {
                self.expr(target);
                self.expr(value);
            }
            StmtKind::AssignList { target, init } => {
                self.expr(target);
                self.init(init);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => self.expr(e),
            StmtKind::Return { value, cond } => {
                for e in value.iter().chain(cond) {
                    self.expr(e);
                }
            }
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                if let Some(c) = cond {
                    self.expr(c);
                }
            }
            StmtKind::Context {
                each,
                arms,
                default,
                ..
            } => {
                if let Some(e) = each {
                    self.expr(&e.array);
                }
                for a in arms {
                    self.expr(&a.cond);
                    self.block(&a.body);
                }
                if let Some(d) = default {
                    self.block(d);
                }
            }
            StmtKind::On {
                value, branches, ..
            } => {
                self.expr(value);
                for b in branches {
                    self.block(&b.body);
                }
            }
        }
    }

    fn init(&mut self, i: &Init) {
        match i {
            Init::Expr(e) | Init::Fill { value: e, .. } => self.expr(e),
            Init::List { items, .. } => {
                for it in items {
                    self.init(it);
                }
            }
        }
    }

    /// A connection where only a connection may stand: the first argument
    /// of a built-in, a method's receiver, or a procedure's argument.
    fn connection_at(&self, e: &Expr) -> Option<(ConnKind, String, Name)> {
        match &e.kind {
            ExprKind::Name(n) => {
                names::connection_of(&n.norm).map(|(k, inner)| (k, inner.to_string(), n.clone()))
            }
            _ => None,
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Name(n) => {
                if let Some((kind, _)) = names::connection_of(&n.norm) {
                    self.not_a_value(
                        n.span,
                        format!(
                            "`{}` is a {}, not a value: it can't be used here",
                            n.text,
                            kind.noun()
                        ),
                    );
                }
            }
            ExprKind::Call { callee, args } => self.call(callee, args, e.span),
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                let dropped = method.norm == "dropped";
                if dropped && self.connection_at(receiver).is_some() {
                    // L0855 if it isn't a channel (`check.rs`).
                } else if !dropped && builtins::Method::find(&method.norm).is_none() {
                    // `x.f(args)` is `f(x, args)` (R85).
                    let mut all = vec![(**receiver).clone()];
                    all.extend(args.iter().cloned());
                    self.call(method, &all, e.span);
                    return;
                } else {
                    self.expr(receiver);
                }
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::Index { indices, .. } => {
                for i in indices {
                    self.expr(i);
                }
            }
            ExprKind::Holes { parts, .. } => {
                for p in parts {
                    match p {
                        HolePart::Value(v) | HolePart::Formatted(v, _) => self.expr(v),
                        _ => {}
                    }
                }
            }
            ExprKind::Length { base, .. }
            | ExprKind::DimLength { base, .. }
            | ExprKind::Transposed { base, .. }
            | ExprKind::Field { base, .. }
            | ExprKind::Last { length: base } => self.expr(base),
            ExprKind::Unary { operand, .. } => self.expr(operand),
            ExprKind::IsNull { value, .. }
            | ExprKind::Convert { value, .. }
            | ExprKind::RangeCheck { value, .. } => self.expr(value),
            ExprKind::Binary { .. } => {
                for o in e.operands() {
                    self.expr(o);
                }
            }
            ExprKind::Element { base, indices } => {
                self.expr(base);
                for i in indices {
                    self.expr(i);
                }
            }
            ExprKind::RecordLit { fields, .. } => {
                for f in fields {
                    self.init(&f.init);
                }
            }
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                self.expr(base);
                self.expr(start);
                if let Some(l) = length {
                    self.expr(l);
                }
                for p in rest {
                    self.expr(&p.start);
                    if let Some(Some(l)) = &p.length {
                        self.expr(l);
                    }
                }
            }
            ExprKind::Named { base, parts } => {
                self.expr(base);
                let _ = parts;
            }
            ExprKind::Int(_)
            | ExprKind::Bits(_)
            | ExprKind::Bool(_)
            | ExprKind::Decimal(_)
            | ExprKind::Float { .. }
            | ExprKind::Str(_)
            | ExprKind::Restarts(_)
            | ExprKind::Null
            | ExprKind::First
            | ExprKind::Stop { .. } => {}
        }
    }

    fn call(&mut self, callee: &Name, args: &[Expr], span: Span) {
        let norm = callee.norm.as_str();
        if matches!(norm, "release_time" | "clock_time") && !self.clock {
            self.misuse(
                span,
                format!("`{}()` reads the clock, and the bakery names none", callee.text),
                "a program with tasks names its clock in its bakery block, `clock: release_microseconds,`: the unit, a reading from the recipes, that times are in (LN-509)",
            );
        }
        // LN-1265: the scenario built-ins, only in a test program's own
        // routines.
        if builtins::SCENARIO_BUILTINS.contains(&norm) {
            if !self.in_test {
                let help = if self.test_file.is_some() {
                    "only the test program's own file drives the system: a step of the program it tests runs as the bakery says"
                } else {
                    "a test program drives a program with tasks: declare it in the bakery, `program idle_speed_test {`, then `    tests: idle_speed,` and `    main: idled,`, and call it from its scenario (LN-1265)"
                };
                self.scenario_misuse(
                    span,
                    format!(
                        "`{}` is a test program's: only its scenario drives the system",
                        callee.text
                    ),
                    help,
                );
            }
            match (norm, args.first()) {
                ("watch", Some(a)) => {
                    if self.connection_at(a).is_none() {
                        self.scenario_misuse(
                            a.span,
                            "`watch` takes a shared value or channel: a parameter that names one".to_string(),
                            "name the connection as the bakery does: `watch(demand__percent_i_shared);`",
                        );
                        self.expr(a);
                    }
                }
                ("raise" | "overrun", Some(a)) => {
                    let member =
                        matches!(&a.kind, ExprKind::Name(n) if n.norm.ends_with("__task_part"));
                    if !member {
                        self.scenario_misuse(
                            a.span,
                            format!("`{norm}` names the part of the system it acts on: a member of `task_part`, written out"),
                            format!("write the member the bakery's name gives: `{norm}(OVERSPEED_SWITCH__TASK_PART);` for `overspeed_switch` (LN-1301)"),
                        );
                    }
                }
                (_, Some(a)) => self.expr(a),
                _ => {}
            }
            return;
        }
        if norm == "received" && self.in_test {
            self.scenario_misuse(
                span,
                "a scenario doesn't take a channel's items: `received` is its receiver's".to_string(),
                "watch the channel instead, `watch(faults__fault_event_channel);`, which writes each item sent on it (LN-1265)",
            );
        }
        // LN-561: a register, through its two built-ins. A step may read
        // and write one register: that is a read-modify-write, which one
        // task per register makes safe (LN-563).
        if builtins::DEVICE_BUILTINS.contains(&norm) {
            match args.first().map(|a| (a, self.connection_at(a))) {
                Some((_, Some((ConnKind::Device, _, _)))) => {}
                Some((_, Some((kind, _, n)))) => self.misuse(
                    n.span,
                    format!("`{norm}` takes a device, and `{}` is a {}", n.text, kind.noun()),
                    "a shared value is read with `latest` and written with `publish`; a channel's items go with `send` and come with `received`",
                ),
                Some((a, None)) => {
                    self.misuse(
                        a.span,
                        format!("`{norm}` takes a device first: a step's parameter that names one"),
                        format!("name the device as the bakery does, with `_device` last: `{norm}(control__timer1_control_device, ...)` (LN-561)"),
                    );
                    self.expr(a);
                }
                None => {}
            }
            for a in args.iter().skip(1) {
                self.expr(a);
            }
            return;
        }
        if builtins::CONNECTION_BUILTINS.contains(&norm) {
            let (want, write) = match norm {
                "latest" => (ConnKind::Shared, false),
                "publish" => (ConnKind::Shared, true),
                "send" => (ConnKind::Channel, true),
                _ => (ConnKind::Channel, false),
            };
            match args.first().map(|a| (a, self.connection_at(a))) {
                Some((_, Some((kind, _, n)))) if kind == want => {
                    self.uses.push((n.norm.clone(), write, n.span));
                }
                Some((_, Some((kind, _, n)))) => {
                    let fix = match norm {
                        _ if kind == ConnKind::Device => "a device is read with `read_device` and written with `write_device` (LN-561)",
                        "latest" => "a channel's items are taken with `received`, oldest first",
                        "publish" => "an item goes on a channel with `send`",
                        "send" => "a shared value is written with `publish`",
                        _ => "a shared value is read with `latest`",
                    };
                    self.misuse(
                        n.span,
                        format!(
                            "`{norm}` takes a {}, and `{}` is a {}",
                            want.noun(),
                            n.text,
                            kind.noun()
                        ),
                        fix,
                    );
                }
                Some((a, None)) => {
                    self.misuse(
                        a.span,
                        format!("`{norm}` takes a {} first: a step's parameter that names one", want.noun()),
                        format!("name the connection as the bakery does, with `_{}` last: `{norm}(speed__metres_per_second_i_{}, ...)`", want.word(), want.word()),
                    );
                    self.expr(a);
                }
                None => {}
            }
            for a in args.iter().skip(1) {
                self.expr(a);
            }
            return;
        }
        let params = self.signatures.get(norm).cloned();
        for (k, a) in args.iter().enumerate() {
            let Some((kind, inner, n)) = self.connection_at(a) else {
                self.expr(a);
                continue;
            };
            let target = params.as_ref().and_then(|(procedure, ps)| {
                ps.get(k).map(|p| {
                    (
                        *procedure,
                        p.clone(),
                        names::connection_of(p).map(|(k, i)| (k, i.to_string())),
                    )
                })
            });
            match target {
                Some((true, _, Some((pk, pi)))) if pk == kind && pi == inner => {}
                Some((true, p, _)) => self.not_a_value(
                    n.span,
                    format!(
                        "`{}` is a {} of `{inner}`, and the parameter `{p}` of `{}` is not",
                        n.text,
                        kind.noun(),
                        callee.text
                    ),
                ),
                Some((false, _, _)) => {} // L0854 at the function's parameter.
                None => self.not_a_value(
                    n.span,
                    format!(
                        "`{}` is a {}, and `{}` takes no connection",
                        n.text,
                        kind.noun(),
                        callee.text
                    ),
                ),
            }
        }
    }
}
