//! `read_device` and `write_device` (LN-561, LN-562, LN-573), made into
//! what the rest of the compiler already checks and runs, before anything
//! else reads the program.
//!
//! A read gives the register's read record, so it is the whole value of a
//! declaration, an assignment, or a `return`, whose name says that record,
//! as `decoded`'s value is (5.9):
//!
//! ```text
//! constant NOW__TIMER1_CONTROL := read_device(control__timer1_control_device);
//! ```
//!
//! becomes `decoded(read_device(control__timer1_control_device),
//! timer1_control)`, where the inner `read_device` is the one access: a
//! load of exactly the register's width that gives its bytes, least
//! significant first. A write takes a whole write record:
//!
//! ```text
//! write_device(control__timer1_control_device, timer1_control_setting {
//!     ...
//! });
//! ```
//!
//! becomes `write_device(control__timer1_control_device,
//! encoded(timer1_control_setting { ... }, timer1_control))`, whose
//! `write_device` is one store of exactly the register's width. So a
//! register's fields are decoded and encoded by the same Lane functions
//! `decoded` and `encoded` give (`bitpack.rs`), on the VM and natively,
//! and the record literal names every field (R87, L0806): nothing is
//! masked or kept behind the program's back (LN-562).
//!
//! A read discarded with `null :=` is the access alone. In a test
//! program's scenario (LN-1265) the two are the device's side: a write
//! takes a read record, which the program reads next, and a read gives
//! the write record the program last wrote.

use std::collections::HashSet;

use crate::ast::*;
use crate::bitpack::{self, Layouts};
use crate::diag::Diagnostic;
use crate::names::{self, ConnKind};
use crate::span::Span;
use crate::walk::{self, VisitMut};

use super::wire::Wired;

/// The built-in that reads a register, and the one that writes it.
pub const READ: &str = "read_device";
pub const WRITE: &str = "write_device";

fn is_call(e: &Expr, name: &str) -> bool {
    matches!(&e.kind, ExprKind::Call { callee, .. } if callee.norm == name)
}

/// Whether the program reads or writes a register anywhere.
fn uses_devices(program: &Program) -> bool {
    struct Find(bool);
    impl VisitMut for Find {
        fn expr(&mut self, e: &mut Expr) {
            if is_call(e, READ) || is_call(e, WRITE) {
                self.0 = true;
            }
            walk::walk_expr(self, e);
        }
    }
    let mut f = Find(false);
    let mut items = program.items.clone();
    walk::walk_items(&mut f, &mut items);
    f.0
}

/// The name whose unit gives an expression's type (as `bitpack.rs` reads
/// it).
fn last_name(e: &Expr) -> Option<&Name> {
    match &e.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Index { base, .. } => Some(base),
        ExprKind::Field { field, .. } => Some(field),
        ExprKind::Call { callee, .. } => Some(callee),
        ExprKind::MethodCall { method, .. } => Some(method),
        ExprKind::Element { base, .. } => last_name(base),
        _ => None,
    }
}

fn name(text: &str, span: Span) -> Name {
    Name {
        text: text.to_string(),
        norm: text.to_ascii_lowercase(),
        span,
        id: NodeId::NONE,
    }
}

fn call(callee: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Call {
            callee: name(callee, span),
            args,
        },
        span,
        id: NodeId::NONE,
    }
}

/// `access[first .. first + bytes - 1]`: the access's bytes as a view of
/// the register's width, so the proofs know the frame `decoded` takes is
/// exactly as long as its encoding (LN-601). The access gives exactly
/// that many, so the view is the whole of it.
fn whole_frame(access: Expr, bytes: u32) -> Expr {
    let span = access.span;
    let end = match bytes {
        1 => "first".to_string(),
        n => format!("first + {}__count_i", n - 1),
    };
    let text = format!("frame__byte[first .. {end}]");
    let mut diags = Vec::new();
    let mut tokens = crate::lexer::lex(&text, &mut diags, &mut Vec::new());
    for t in &mut tokens {
        t.span = span;
    }
    let mut p = crate::parser::Parser::new(&tokens);
    match p.expr() {
        Ok(mut view) if diags.is_empty() && p.diags.is_empty() => {
            if let ExprKind::View { base, .. } = &mut view.kind {
                **base = access;
                return view;
            }
            access
        }
        _ => access,
    }
}

/// Make each read and write of a register in `program` into an access and
/// a `decoded` or `encoded`, and check them (L1263, L1264).
pub fn expand(program: &mut Program) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let devices = program.devices.clone();
    let root = program.public.is_none();
    if !uses_devices(program) && (devices.is_empty() || !root) {
        return diags;
    }
    let (layouts, _) = bitpack::check(&program.items);
    // Each device's records against its encodings, once, for the program
    // the bakery wires (a module may not see the device's recipe).
    if root {
        for w in devices.iter().filter(|w| !w.broken) {
            check_records(w, &layouts, &mut diags);
        }
    }
    let mut x = Expander {
        devices: &devices,
        layouts: &layouts,
        diags: Vec::new(),
        scenario: false,
        result: None,
        handled: HashSet::new(),
    };
    for item in &mut program.items {
        if let Item::Function(f) = item {
            x.scenario = program.test_file == Some(f.name.span.file);
            x.result = f.result.as_ref().map(|n| n.norm.clone());
            walk::walk_function(&mut x, f);
        }
    }
    diags.append(&mut x.diags);
    diags
}

/// Whether a register's record has a layout at its boundary that suits
/// it: its width, least significant byte and bit first.
fn usable(w: &Wired, layouts: &Layouts, record: &str) -> bool {
    matches!(
        layouts.get(&(w.boundary.clone(), record.to_string())),
        Some(Some(l)) if l.bytes == w.bytes && !l.msb_first && !l.zero_is_msb
    )
}

fn check_records(w: &Wired, layouts: &Layouts, diags: &mut Vec<Diagnostic>) {
    let mut report = |message: String, help: String| {
        let mut d = Diagnostic::error("L1263", w.span, message).with_help(help);
        d.file = Some(w.file.clone());
        diags.push(d);
    };
    for (what, record) in [("reads", &w.reads), ("writes", &w.writes)] {
        let Some(record) = record else { continue };
        match layouts.get(&(w.boundary.clone(), record.clone())) {
            None => report(
                format!(
                    "the register `{}` {what} `{record}`, which has no encoding at `{}`",
                    w.register, w.boundary
                ),
                format!("a register's records are encoded at its boundary in a recipe the program sees, `encoding {record} {} {{ byte[{}], ... }}`; `lane import svd` writes them with the target file (LN-560)", w.boundary, w.bytes),
            ),
            // Its encoding has errors, reported where it is.
            Some(None) => {}
            Some(Some(l)) if l.bytes != w.bytes => report(
                format!(
                    "the encoding of `{record}` at `{}` is {} byte{}, and the register `{}` is {} bit{} wide",
                    w.boundary,
                    l.bytes,
                    if l.bytes == 1 { "" } else { "s" },
                    w.register,
                    w.bytes * 8,
                    if w.bytes == 1 { "" } else { "s" },
                ),
                format!("one access of the register's width reads or writes the whole frame (proposal 4.3): write `byte[{}]`", w.bytes),
            ),
            Some(Some(l)) if l.msb_first || l.zero_is_msb => report(
                format!(
                    "the encoding of `{record}` at `{}` doesn't number the register's bits from its least significant",
                    w.boundary
                ),
                "a register is one word, and its bit p is position p, as datasheets and SVD number it: write `LEAST_SIGNIFICANT_FIRST__BYTE_ORDER` and `ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING` (LN-1874)".to_string(),
            ),
            Some(Some(_)) => {}
        }
    }
}

struct Expander<'a> {
    devices: &'a [Wired],
    layouts: &'a Layouts,
    diags: Vec<Diagnostic>,
    /// The routine is a test program's scenario's (LN-1265): the device's
    /// side.
    scenario: bool,
    /// The routine's result name (`return read_device(...)`).
    result: Option<String>,
    /// The calls made into accesses, by where they are written.
    handled: HashSet<Span>,
}

impl VisitMut for Expander<'_> {
    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Decl(d) => {
                if let Some(Init::Expr(value)) = &mut d.init {
                    if is_call(value, READ) {
                        let dest = d.name.norm.clone();
                        self.read(value, Some(&dest));
                    }
                }
            }
            StmtKind::Assign { target, value } if is_call(value, READ) => {
                let dest = last_name(target).map(|n| n.norm.clone());
                match dest {
                    Some(dest) => self.read(value, Some(&dest)),
                    None => self.misplaced(value),
                }
            }
            StmtKind::Return {
                value: Some(value), ..
            } if is_call(value, READ) => match self.result.clone() {
                Some(dest) => self.read(value, Some(&dest)),
                None => self.misplaced(value),
            },
            StmtKind::Discard(value) if is_call(value, READ) => self.read(value, None),
            StmtKind::Call(value) if is_call(value, WRITE) => self.write(value),
            _ => {}
        }
        walk::walk_stmt(self, s);
    }

    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        if (is_call(e, READ) || is_call(e, WRITE)) && !self.handled.contains(&e.span) {
            self.misplaced(e);
        }
    }
}

impl Expander<'_> {
    fn error(&mut self, span: Span, message: String, help: impl Into<String>) {
        self.diags
            .push(Diagnostic::error("L1264", span, message).with_help(help));
    }

    /// A read or write anywhere but where it may stand.
    fn misplaced(&mut self, e: &Expr) {
        self.handled.insert(e.span);
        let (message, help) = if is_call(e, READ) {
            (
                "`read_device` gives the register's read record, so it stands alone",
                "make it the whole value of a declaration, an assignment, or a `return`, whose name says the read record, `constant NOW__TIMER1_CONTROL := read_device(control__timer1_control_device);`, or discard it, `null := read_device(...);`: one access a statement, in source order (LN-561)",
            )
        } else {
            (
                "`write_device` is a statement of its own",
                "write `write_device(control__timer1_control_device, timer1_control_setting { ... });` on its own: one access a statement, in source order (LN-561)",
            )
        };
        self.error(e.span, message.to_string(), help);
    }

    /// The device a call names first, if it names one (`tasks.rs` reports
    /// a first argument that isn't a device, L0855).
    fn device(&mut self, e: &Expr) -> Option<Wired> {
        let ExprKind::Call { args, callee } = &e.kind else {
            return None;
        };
        let Some(ExprKind::Name(n)) = args.first().map(|a| &a.kind) else {
            return None;
        };
        let (kind, unit) = names::connection_of(&n.norm)?;
        if kind != ConnKind::Device {
            return None;
        }
        if let Some(w) = self.devices.iter().find(|w| w.name == n.norm) {
            // A device whose wiring failed is reported where it is wired.
            return (!w.broken).then(|| w.clone());
        }
        // A procedure a step passes the device to may name it otherwise,
        // with the same record (`tasks.rs`): every device it may be is one
        // kind of register.
        let same: Vec<&Wired> = self
            .devices
            .iter()
            .filter(|w| names::connection_of(&w.name).is_some_and(|(_, u)| u == unit))
            .collect();
        if same.iter().any(|w| w.broken) {
            return None;
        }
        match same.as_slice() {
            [] => {
                self.diags.push(
                    Diagnostic::error(
                        "L1263",
                        n.span,
                        format!("`{}` names no device of the bakery", n.text),
                    )
                    .with_help(format!("a register is wired by name in the bakery, `device {} {{` with `program:` and `register:` (LN-561); a procedure a step passes it to takes it by a name with the same record", n.norm)),
                );
                None
            }
            [first, rest @ ..] => {
                let kind_of = |w: &Wired| {
                    (
                        w.boundary.clone(),
                        w.reads.clone(),
                        w.writes.clone(),
                        w.bytes,
                    )
                };
                if rest.iter().any(|w| kind_of(w) != kind_of(first)) {
                    self.error(
                        n.span,
                        format!(
                            "`{}` could be `{}` or `{}`, registers of different kinds",
                            n.text, first.name, rest[0].name
                        ),
                        format!("name the parameter as the bakery names the device, so `{}` knows which register it reaches", callee.text),
                    );
                    return None;
                }
                Some((*first).clone())
            }
        }
    }

    /// `read_device(d)`, stored into `dest` (lowercased), or discarded.
    fn read(&mut self, e: &mut Expr, dest: Option<&str>) {
        self.handled.insert(e.span);
        let Some(w) = self.device(e) else { return };
        let (want, why) = if self.scenario {
            (
                w.writes.clone(),
                format!("the program never writes `{}`: a scenario sets what it reads with `write_device`", w.register),
            )
        } else {
            (
                w.reads.clone(),
                format!("`{}` is write-only, so a read gives nothing", w.register),
            )
        };
        let Some(record) = want else {
            self.error(
                e.span,
                why,
                "a register names the record a read gives, `reads:`, only if it can be read (LN-562)",
            );
            return;
        };
        let Some(dest) = dest else {
            // The access alone: its value is dropped.
            return;
        };
        let unit = names::unit(dest).unwrap_or("");
        let given = unit.strip_suffix("_n").unwrap_or(unit);
        if given != record {
            self.error(
                e.span,
                format!(
                    "`read_device` of `{}` gives a `{record}`, and `{dest}` is a `{given}`",
                    w.name
                ),
                format!(
                    "store the read in a name of its record, `constant NOW__{} := read_device(...);` (LN-562)",
                    record.to_ascii_uppercase()
                ),
            );
            return;
        }
        if !usable(&w, self.layouts, &record) {
            return; // L1263, reported once for the device.
        }
        let span = e.span;
        let access = std::mem::replace(e, call("null", Vec::new(), span));
        let access = whole_frame(access, w.bytes);
        *e = call(
            "decoded",
            vec![
                access,
                Expr {
                    kind: ExprKind::Name(name(&w.boundary, span)),
                    span,
                    id: NodeId::NONE,
                },
            ],
            span,
        );
    }

    /// `write_device(d, value)`.
    fn write(&mut self, e: &mut Expr) {
        self.handled.insert(e.span);
        let Some(w) = self.device(e) else { return };
        let (want, why) = if self.scenario {
            (
                w.reads.clone(),
                format!("the program never reads `{}`: a scenario reads what it wrote with `read_device`", w.register),
            )
        } else {
            (
                w.writes.clone(),
                format!("`{}` is read-only, so nothing is written to it", w.register),
            )
        };
        let Some(record) = want else {
            self.error(
                e.span,
                why,
                "a register names the record a write takes, `writes:`, only if it can be written (LN-562)",
            );
            return;
        };
        let span = e.span;
        let ExprKind::Call { args, .. } = &mut e.kind else {
            return;
        };
        if args.len() != 2 {
            return; // The checker counts a built-in's arguments.
        }
        let given = match &args[1].kind {
            ExprKind::RecordLit { ty, .. } => Some(ty.norm.clone()),
            _ => last_name(&args[1]).map(|n| names::unit(&n.norm).unwrap_or("").to_string()),
        };
        if let Some(given) = given.filter(|g| *g != record) {
            let help = if w.reads.as_deref() == Some(given.as_str()) && !self.scenario {
                format!("a read gives a `{given}`, and a write takes a `{record}`: build the write record, naming every field, and copy each field you keep from the read by name (LN-562)")
            } else {
                format!("write a whole `{record}`, every field named: `{record} {{ ... }}` (R87, LN-562)")
            };
            self.error(
                args[1].span,
                format!(
                    "`write_device` of `{}` takes a `{record}`, and this is a `{given}`",
                    w.name
                ),
                help,
            );
            return;
        }
        if !usable(&w, self.layouts, &record) {
            return;
        }
        let value = std::mem::replace(&mut args[1], call("null", Vec::new(), span));
        let vspan = value.span;
        args[1] = call(
            "encoded",
            vec![
                value,
                Expr {
                    kind: ExprKind::Name(name(&w.boundary, vspan)),
                    span: vspan,
                    id: NodeId::NONE,
                },
            ],
            vspan,
        );
    }
}
