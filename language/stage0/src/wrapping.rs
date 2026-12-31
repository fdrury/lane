//! Wrapping ranges (LN-028, design notes 5.7 and 5.8): a whole number or
//! fixed-point value whose range is a circle, for headings and
//! free-running timers.
//!
//! ```text
//! variable heading__degrees_i range 0 .. 359__degrees_i wrapping := 0;
//! heading__degrees_i := heading__degrees_i +% turn__degrees_i;
//! variable error__degrees_i range -180__degrees_i .. 179__degrees_i :=
//!     shortest_difference(target__degrees_i, heading__degrees_i);
//! ```
//!
//! The range holds `high - low + 1` values (in steps of its delta, for
//! fixed point), its modulus. The rules:
//! - Its arithmetic is written `+%`, `-%` and `*%`, R63's "wraps around"
//!   convention, so every wrap shows where it happens. The other operand
//!   is a plain number of the same unit (a count for `*%`), or a wrapping
//!   value of the same range. The result is the exact sum, difference or
//!   product brought back onto the circle: `350 +% 20` is 10.
//! - Plain `+ - * / rem mod`, negation, `< <= > >=`, `minimum`, `maximum`
//!   and the other built-ins are errors on it (L1282): on a circle 350 is
//!   both 10 below 0 and 350 above it. `==` and `!=` are allowed.
//! - `shortest_difference(a, b)` is the signed way round from `b` to `a`,
//!   a plain number from `-(M / 2)` to `M - 1 - M / 2` (-180 to 179 for
//!   360 values; for a 32-bit timer, C's `(int32_t)(now - then)`).
//!   "Within 5 degrees" is `absolute_value(shortest_difference(a, b)) <=
//!   5__degrees_i`.
//! - A wrapping value becomes a plain one only by `to_plain(x)` (L1283
//!   without it): a reader sees where the circle is left. A plain value
//!   stored in a wrapping range is a store into a range like any other:
//!   proved, or checked when the program runs (L1020); it never wraps.
//!
//! **How it runs.** This pass runs before the checker, once the names
//! resolve: it checks the rules above and rewrites each wrapping operation
//! into the plain arithmetic it stands for, which every later pass (units,
//! ranges, the VM, native code) already knows. `a +% b` on `low .. high`
//! becomes `((a - low) + (b mod M)) mod M + low`, each part's interval
//! inside 64 bits, so the ranges prove it never overflows and native code
//! has no check (5.2a). That bounds the modulus: at most 2^61 values
//! (L1281), and at most 3_037_000_499 for `*%`, whose product must fit
//! (L1285). Compared: Ada's modular types (`mod 360`) start at 0 and
//! wrap their plain `+`; Rust's `Wrapping<T>` and `wrapping_add` and C's
//! unsigned arithmetic wrap only at a power of two, silently in C;
//! MATLAB's fixed point wraps by a setting on the object. Lane writes the
//! wrap in each operator and lets the range say the circle.

use std::collections::HashMap;

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::span::Span;
use crate::typed::{SymKind, Table};
use crate::types::Type;

/// The most values a wrapping range holds (L1281): three times the
/// modulus fits 64 bits, so each step of its arithmetic does.
pub const MOST: i128 = 1 << 61;

/// The most values a wrapping range holds for `*%` (L1285): `M * (M - 1)`
/// fits 64 bits.
pub const MOST_PRODUCT: i128 = 3_037_000_499;

/// The built-in that leaves the circle: `to_plain(heading__degrees_i)`.
pub const TO_PLAIN: &str = "to_plain";

/// The built-in giving the signed way round: `shortest_difference(a, b)`.
pub const SHORTEST: &str = "shortest_difference";

/// A wrapping range: its bounds in stored whole numbers (steps of the
/// delta 1/`den` for fixed point, `den` 0 for a whole number), and its
/// unit. Two circles are the same circle when their bounds and delta are:
/// a unit that differs is the unit checker's to report.
#[derive(Clone, Copy, Debug)]
struct Circle {
    low: i128,
    high: i128,
    den: u64,
    /// The unit, by its place in `Pass::units`.
    unit: usize,
}

impl PartialEq for Circle {
    fn eq(&self, o: &Circle) -> bool {
        (self.low, self.high, self.den) == (o.low, o.high, o.den)
    }
}

impl Circle {
    fn modulus(self) -> i128 {
        self.high - self.low + 1
    }
}

/// A circle's unit (`degrees_i`), and, for a reading scale (R101), the
/// unit of its differences (`ticks_i` for `stamp_ticks_i`).
#[derive(Clone, Debug)]
struct Unit {
    name: String,
    /// A reading's difference unit, by its place in `Pass::units`;
    /// `None` for a difference.
    diff: Option<usize>,
}

/// What an expression is: a value on a circle, or an array of them.
#[derive(Clone, Copy, Debug)]
struct Wrap {
    circle: Circle,
    array: bool,
}

/// Does the program write a wrapping range, or call one of its built-ins?
/// Only then does `lower` run, so other programs pay nothing.
fn present(program: &Program) -> bool {
    struct Find(bool);
    impl crate::walk::VisitMut for Find {
        fn expr(&mut self, e: &mut Expr) {
            match &e.kind {
                ExprKind::Call { callee: n, .. } | ExprKind::MethodCall { method: n, .. }
                    if n.norm == TO_PLAIN || n.norm == SHORTEST =>
                {
                    self.0 = true;
                }
                _ => crate::walk::walk_expr(self, e),
            }
        }
        fn stmt(&mut self, s: &mut Stmt) {
            if let StmtKind::Decl(d) = &s.kind {
                self.0 |= wraps(&d.range).is_some();
            }
            crate::walk::walk_stmt(self, s);
        }
    }
    let mut found = false;
    for item in program
        .items
        .iter()
        .chain(program.imported.iter().map(|i| &i.item))
    {
        found |= match item {
            Item::Decl(d) => wraps(&d.range).is_some(),
            Item::Function(f) => {
                wraps(&f.result_range).is_some()
                    || f.params.iter().any(|p| wraps(&p.range).is_some())
            }
            Item::Record(r) => r.fields.iter().any(|f| wraps(&f.range).is_some()),
            Item::Outcome(o) => o
                .members
                .iter()
                .any(|m| m.payloads.iter().any(|p| wraps(&p.range).is_some())),
            _ => false,
        };
    }
    if found {
        return true;
    }
    // The walk needs `&mut`; a clone of the functions is cheap next to
    // checking them, and only programs without a wrapping declaration get here.
    let mut f = Find(false);
    let mut items: Vec<Item> = program
        .items
        .iter()
        .filter(|i| matches!(i, Item::Function(_)))
        .cloned()
        .collect();
    crate::walk::walk_items(&mut f, &mut items);
    f.0
}

/// The word `wrapping` of a declared range, if written.
fn wraps(r: &Option<RangeSpec>) -> Option<Span> {
    match r {
        Some(RangeSpec::Bounds { wrapping, .. }) => *wrapping,
        _ => None,
    }
}

/// Check every wrapping range and its uses, and rewrite its arithmetic
/// and built-ins into plain arithmetic (see the module comment).
pub fn lower(program: &mut Program) -> Vec<Diagnostic> {
    if !present(program) {
        return Vec::new();
    }
    let table = crate::typed::analyse(program);
    // Each reading scale's difference unit (R101), by name.
    let readings = program
        .items
        .iter()
        .chain(program.imported.iter().map(|i| &i.item))
        .filter_map(|i| match i {
            Item::Unit(u) => u
                .reading_of
                .as_ref()
                .map(|of| (u.name.norm.clone(), of.norm.clone())),
            _ => None,
        })
        .collect();
    let mut p = Pass {
        table,
        circles: HashMap::new(),
        params: HashMap::new(),
        result: None,
        diags: Vec::new(),
        file: None,
        units: Vec::new(),
        readings,
    };
    p.declarations(program);
    let mut items = std::mem::take(&mut program.items);
    for item in &mut items {
        match item {
            Item::Decl(d) => p.decl(d),
            Item::Function(f) => p.function(f),
            _ => {}
        }
    }
    program.items = items;
    p.diags
}

struct Pass {
    table: Table,
    /// Every wrapping declaration, by the span and name it declares.
    circles: HashMap<(Span, String), Circle>,
    /// Each routine's parameters' circles, by the routine's name's span.
    params: HashMap<Span, Vec<Option<Circle>>>,
    /// The circle of the result of the routine being rewritten.
    result: Option<Circle>,
    diags: Vec<Diagnostic>,
    /// The recipe a declaration being checked is in.
    file: Option<String>,
    /// The circles' units, each once.
    units: Vec<Unit>,
    /// Each reading scale's difference unit, by name.
    readings: HashMap<String, String>,
}

impl Pass {
    /// A circle as a message writes it: `0 .. 359__degrees_i wrapping`.
    fn show(&self, c: Circle) -> String {
        let at = |k: i128| {
            if c.den == 0 {
                show_int(k)
            } else {
                crate::fixed::show(k, c.den)
            }
        };
        format!(
            "{} .. {}__{} wrapping",
            at(c.low),
            at(c.high),
            self.units[c.unit].name
        )
    }

    /// The place of a unit in `units`, added if new.
    fn unit(&mut self, name: &str) -> usize {
        if let Some(i) = self.units.iter().position(|u| u.name == name) {
            return i;
        }
        let base = crate::names::number_unit(name).unwrap_or(name);
        let letter = &name[base.len()..];
        let diff = self
            .readings
            .get(base)
            .map(|d| format!("{d}{letter}"))
            .map(|d| self.unit(&d));
        self.units.push(Unit {
            name: name.to_string(),
            diff,
        });
        self.units.len() - 1
    }

    fn error(&mut self, code: &'static str, at: Span, msg: String, help: String) {
        let mut d = Diagnostic::error(code, at, msg).with_help(help);
        d.file.clone_from(&self.file);
        self.diags.push(d);
    }

    // ----- declarations ---------------------------------------------------

    fn declarations(&mut self, program: &Program) {
        let items: Vec<(&Item, bool)> = program
            .items
            .iter()
            .map(|i| (i, false))
            .chain(program.imported.iter().map(|i| (&i.item, true)))
            .collect();
        for (item, imported) in items {
            match item {
                Item::Decl(d) => self.declare(d, !imported),
                Item::Function(f) => {
                    let quiet = imported;
                    let mut ps = Vec::new();
                    for prm in &f.params {
                        ps.push(self.circle(&prm.name, &prm.range, &prm.delta, !quiet));
                    }
                    self.params.insert(f.name.span, ps);
                    if let Some(c) = self.circle(&f.name, &f.result_range, &f.result_delta, !quiet)
                    {
                        self.circles.insert((f.name.span, f.name.norm.clone()), c);
                    }
                    if !imported {
                        self.block_decls(&f.body);
                    }
                }
                Item::Record(r) => {
                    self.file.clone_from(&r.file);
                    for fd in &r.fields {
                        self.circle(&fd.name, &fd.range, &fd.delta, true);
                    }
                    self.file = None;
                }
                Item::Outcome(o) => {
                    self.file.clone_from(&o.file);
                    for m in &o.members {
                        for pl in &m.payloads {
                            if let Some(at) = wraps(&pl.range) {
                                self.nowhere(at, "an outcome's payload");
                            }
                        }
                    }
                    self.file = None;
                }
                _ => {}
            }
        }
    }

    fn block_decls(&mut self, b: &Block) {
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Decl(d) => self.declare(d, true),
                StmtKind::Context { arms, default, .. } => {
                    for a in arms {
                        self.block_decls(&a.body);
                    }
                    if let Some(d) = default {
                        self.block_decls(d);
                    }
                }
                StmtKind::On { branches, .. } => {
                    for br in branches {
                        self.block_decls(&br.body);
                    }
                }
                _ => {}
            }
        }
    }

    fn declare(&mut self, d: &Decl, report: bool) {
        if d.is_const {
            // A constant takes no range at all (L0721).
            return;
        }
        self.circle(&d.name, &d.range, &d.delta, report);
    }

    fn nowhere(&mut self, at: Span, what: &str) {
        self.error(
            "L1280",
            at,
            format!("{what} can't have a wrapping range"),
            "a wrapping range goes on a whole number or fixed-point variable, parameter, \
             result, or record field (`range 0 .. 359__degrees_i wrapping`, LN-028)"
                .into(),
        );
    }

    /// The circle a declaration's range gives, recorded under its name;
    /// `None` for a plain range, or a wrapping one with an error.
    fn circle(
        &mut self,
        name: &Name,
        range: &Option<RangeSpec>,
        delta: &Option<Delta>,
        report: bool,
    ) -> Option<Circle> {
        let Some(RangeSpec::Bounds {
            low,
            high,
            wrapping: Some(at),
            ..
        }) = range
        else {
            return None;
        };
        let unit = crate::names::unit(&name.norm).unwrap_or("");
        let letter = crate::names::letter(unit);
        let kind = crate::names::collection(unit).is_none() && matches!(letter, Some('i' | 'q'));
        if !kind || unit.ends_with("_n") {
            if report {
                let what = if unit.ends_with("_n") && kind {
                    format!("`{}`, which may be null,", name.text)
                } else {
                    format!(
                        "`{}`, which isn't a whole number or fixed point,",
                        name.text
                    )
                };
                self.nowhere(*at, &what);
            }
            return None;
        }
        let den = match (letter, delta) {
            (Some('q'), Some(d)) => crate::fixed::den(d).ok()?,
            // A missing delta is L0303.
            (Some('q'), None) => return None,
            _ => 0,
        };
        let bound = |e: &Expr, t: &Table| -> Option<i128> {
            if den == 0 {
                crate::ranges::fold(e, &|n: &Name| t.sym(n).and_then(|s| s.value))
                    .and_then(|v| v.to_i128())
            } else {
                crate::fixed::stored(e, den).ok()
            }
        };
        // Bounds that don't fold are L0722's.
        let (lo, hi) = (bound(low, &self.table)?, bound(high, &self.table)?);
        let unit = self.unit(unit);
        let c = Circle {
            low: lo,
            high: hi,
            den,
            unit,
        };
        let bad = if hi <= lo {
            Some("its high bound must be above its low bound: a circle of one value never moves")
        } else if c.modulus() > MOST || lo < i128::from(i64::MIN) || hi > i128::from(i64::MAX) {
            Some("a wrapping range holds at most 2^61 values, inside 64 bits")
        } else {
            None
        };
        if let Some(why) = bad {
            if report {
                self.error(
                    "L1281",
                    *at,
                    format!("`{}` can't wrap on {}: {why}", name.text, self.show(c)),
                    "write a range of at least two values, at most 2^61 (a 32-bit timer's \
                     `range 0 .. 4_294_967_295__ticks_i wrapping` fits)"
                        .into(),
                );
            }
            return None;
        }
        self.circles.insert((name.span, name.norm.clone()), c);
        Some(c)
    }

    /// The circle a name stands for, through its symbol.
    fn named(&self, n: &Name) -> Option<Circle> {
        let s = self.table.sym(n)?;
        self.circles.get(&(s.span, s.norm.clone())).copied()
    }

    /// The parameters' circles of the routine a call names.
    fn params_of(&self, callee: &Name) -> Option<&Vec<Option<Circle>>> {
        let s = self.table.sym(callee)?;
        matches!(s.kind, SymKind::Function { .. })
            .then(|| self.params.get(&s.span))
            .flatten()
    }

    // ----- what an expression is -------------------------------------------

    fn is_array(&self, e: &Expr) -> bool {
        matches!(self.table.ty(e).present(), Type::Array(..))
    }

    fn wrap_of(&self, e: &Expr) -> Option<Wrap> {
        let circle = match &e.kind {
            ExprKind::Name(n) | ExprKind::Index { base: n, .. } => self.named(n),
            ExprKind::Field { field, .. } => self.named(field),
            ExprKind::Element { base, .. } => self.wrap_of(base).map(|w| w.circle),
            ExprKind::Call { callee, .. } => self.named(callee),
            ExprKind::MethodCall { method, .. } => self.named(method),
            ExprKind::Binary {
                op: op @ (BinOp::WrapAdd | BinOp::WrapSub | BinOp::WrapMul),
                lhs,
                rhs,
            } => {
                let (l, r) = (self.wrap_of(lhs), self.wrap_of(rhs));
                let mut c = l.or(r)?.circle;
                // A reading minus a reading is a difference (R101).
                if let (BinOp::WrapSub, Some(_), Some(_), Some(d)) =
                    (op, l, r, self.units[c.unit].diff)
                {
                    c.unit = d;
                }
                Some(c)
            }
            _ => None,
        }?;
        Some(Wrap {
            circle,
            array: self.is_array(e),
        })
    }

    // ----- statements -------------------------------------------------------

    fn function(&mut self, f: &mut Function) {
        self.result = self.named(&f.name);
        for e in f
            .requires
            .iter_mut()
            .chain(f.ensures.iter_mut())
            .chain(f.decreases.iter_mut())
        {
            self.expr(e);
        }
        self.block(&mut f.body);
        self.result = None;
    }

    fn block(&mut self, b: &mut Block) {
        for p in &mut b.proofs {
            self.expr(&mut p.expr);
        }
        for s in &mut b.stmts {
            self.stmt(s);
        }
    }

    fn decl(&mut self, d: &mut Decl) {
        let dest = self.named(&d.name);
        if let Some(init) = &mut d.init {
            self.init(dest, &d.name.text, init);
        }
    }

    fn init(&mut self, dest: Option<Circle>, what: &str, init: &mut Init) {
        match init {
            Init::Expr(e) => self.store(dest, what, e),
            Init::List { items, .. } => {
                for i in items {
                    self.init(dest, what, i);
                }
            }
            Init::Fill { value, .. } => self.store(dest, what, value),
        }
    }

    /// A value stored where `dest` (a circle or a plain range) is wanted.
    fn store(&mut self, dest: Option<Circle>, what: &str, e: &mut Expr) {
        if let Some(w) = self.wrap_of(e) {
            match dest {
                Some(c) if c == w.circle => {}
                Some(c) => self.error(
                    "L1283",
                    e.span,
                    format!(
                        "a value on the circle {} is stored in `{what}`, on the circle {}",
                        self.show(w.circle),
                        self.show(c)
                    ),
                    format!(
                        "leave the first circle first, `to_plain({})`, which is checked against the second",
                        crate::units::show(e)
                    ),
                ),
                None => self.error(
                    "L1283",
                    e.span,
                    format!(
                        "a value on the circle {} is stored in `{what}`, a plain range",
                        self.show(w.circle)
                    ),
                    format!(
                        "write `to_plain({})`: a wrapping value leaves its circle only where that is written (LN-028)",
                        crate::units::show(e)
                    ),
                ),
            }
        }
        self.expr(e);
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => {
                let dest = self.wrap_of(target).map(|w| w.circle);
                let what = crate::units::show(target);
                self.expr(target);
                self.store(dest, &what, value);
            }
            StmtKind::AssignList { target, init } => {
                let dest = self.wrap_of(target).map(|w| w.circle);
                let what = crate::units::show(target);
                self.expr(target);
                self.init(dest, &what, init);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => self.expr(e),
            StmtKind::Return { value, cond } => {
                if let Some(v) = value {
                    self.store(self.result, "the result", v);
                }
                if let Some(c) = cond {
                    self.expr(c);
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
                if let Some(fe) = each {
                    // An item of an array on a circle is on it too.
                    if let Some(w) = self.wrap_of(&fe.array) {
                        if let Some(sym) = self.table.sym(&fe.item) {
                            self.circles.insert((sym.span, sym.norm.clone()), w.circle);
                        }
                    }
                    self.expr(&mut fe.array);
                }
                for a in arms {
                    self.expr(&mut a.cond);
                    self.block(&mut a.body);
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
                    self.block(&mut b.body);
                }
            }
        }
    }

    // ----- expressions ------------------------------------------------------

    /// Check `e` and its parts, and rewrite its wrapping operations.
    fn expr(&mut self, e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Binary { op, lhs, rhs } => {
                let op = *op;
                let (l, r) = (self.wrap_of(lhs), self.wrap_of(rhs));
                self.expr(lhs);
                self.expr(rhs);
                if l.is_none() && r.is_none() {
                    return;
                }
                self.binary(e, op, l, r);
            }
            ExprKind::Unary { op, operand } => {
                let w = self.wrap_of(operand);
                let op = *op;
                self.expr(operand);
                if let (Some(w), UnOp::Neg) = (w, op) {
                    let shown = crate::units::show(operand);
                    self.plain_use(
                        e.span,
                        "negated",
                        w,
                        format!("write `0 -% {shown}`, the point opposite on the circle"),
                    );
                }
            }
            ExprKind::Call { callee, .. } => {
                let callee = callee.clone();
                self.call(e, &callee, false);
            }
            ExprKind::MethodCall { method, .. } => {
                let method = method.clone();
                self.call(e, &method, true);
            }
            ExprKind::RecordLit { ty, fields, .. } => {
                let rec = ty.norm.clone();
                for f in fields {
                    let dest = self
                        .table
                        .field(&rec, &f.name.norm)
                        .map(|id| self.table.symbol(id))
                        .and_then(|s| self.circles.get(&(s.span, s.norm.clone())).copied());
                    let what = f.name.text.clone();
                    self.init(dest, &what, &mut f.init);
                }
            }
            _ => {
                struct Down<'a>(&'a mut Pass);
                impl crate::walk::VisitMut for Down<'_> {
                    fn expr(&mut self, e: &mut Expr) {
                        self.0.expr(e);
                    }
                }
                // The parts, each checked and rewritten by `expr`.
                let mut d = Down(self);
                crate::walk::walk_expr(&mut d, e);
            }
        }
    }

    fn plain_use(&mut self, at: Span, how: &str, w: Wrap, help: String) {
        self.error(
            "L1282",
            at,
            format!(
                "a value on the circle {} is {how}: on a circle no point is below another, \
                 and plain arithmetic would hide where it wraps",
                self.show(w.circle)
            ),
            help,
        );
    }

    fn binary(&mut self, e: &mut Expr, op: BinOp, l: Option<Wrap>, r: Option<Wrap>) {
        let w = l.or(r).expect("one side wraps");
        if let (Some(a), Some(b)) = (l, r) {
            if a.circle != b.circle {
                self.error(
                    "L1284",
                    e.span,
                    format!(
                        "`{}` joins the circles {} and {}",
                        op.symbol(),
                        self.show(a.circle),
                        self.show(b.circle)
                    ),
                    "both sides of a wrapping operation are on one circle, or one side is a \
                     plain number: write `to_plain(x)` for the other"
                        .into(),
                );
                return;
            }
        }
        match op {
            BinOp::WrapAdd | BinOp::WrapSub | BinOp::WrapMul => {
                if l.is_some_and(|x| x.array) || r.is_some_and(|x| x.array) {
                    self.error(
                        "L1287",
                        e.span,
                        format!("`{}` of a whole array on a circle isn't built", op.symbol()),
                        "write it for each item, in a for-each (LN-028)".into(),
                    );
                    return;
                }
                if op == BinOp::WrapMul && (w.circle.den != 0 || w.circle.modulus() > MOST_PRODUCT)
                {
                    let why = if w.circle.den != 0 {
                        "on a fixed-point circle".to_string()
                    } else {
                        format!(
                            "on a circle of {} values, more than 3_037_000_499, whose product could pass 64 bits",
                            w.circle.modulus()
                        )
                    };
                    self.error(
                        "L1285",
                        e.span,
                        format!("`*%` {why} isn't built"),
                        "use a circle of at most 3_037_000_499 whole numbers, or `+%` in a loop"
                            .into(),
                    );
                    return;
                }
                let diff = self.units[w.circle.unit].diff;
                if let Some(d) = diff {
                    let wrong = match op {
                        BinOp::WrapAdd if l.is_some() && r.is_some() => Some("adds two readings"),
                        BinOp::WrapMul => Some("scales a reading"),
                        BinOp::WrapSub if l.is_none() => {
                            Some("subtracts a reading from a plain number")
                        }
                        _ => None,
                    };
                    if let Some(wrong) = wrong {
                        let diff = self.units[d].name.clone();
                        self.error(
                            "L1288",
                            e.span,
                            format!(
                                "`{}` {wrong} on the circle {}",
                                op.symbol(),
                                self.show(w.circle)
                            ),
                            format!(
                                "a reading's 0 is a choice of scale (R101): add or subtract a \
                                 difference (`__{diff}`) to a reading, or subtract two readings \
                                 for a difference"
                            ),
                        );
                        return;
                    }
                }
                let unit = self.units[w.circle.unit].name.clone();
                let result = match diff {
                    Some(d) if op == BinOp::WrapSub && l.is_some() && r.is_some() => {
                        self.units[d].name.clone()
                    }
                    _ => unit.clone(),
                };
                let diff_name = diff.map(|d| self.units[d].name.clone());
                let lw = Lw {
                    c: w.circle,
                    unit: &unit,
                    reading: diff.is_some(),
                    diff: diff_name.as_deref(),
                    result: &result,
                    span: e.span,
                };
                let ExprKind::Binary { lhs, rhs, .. } = &mut e.kind else {
                    return;
                };
                let (a, b) = (take(lhs), take(rhs));
                e.kind = into_kind(lw.op(op, (a, l.is_some()), (b, r.is_some())));
            }
            BinOp::Eq | BinOp::Ne => {}
            _ => {
                let help = match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul => format!(
                        "write `{}%`, which wraps on the circle, or `to_plain(x)` to leave it first",
                        op.symbol()
                    ),
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                        "to ask whether two points are near, write `absolute_value(shortest_difference(a, b)) <= limit`; \
                         to compare plain numbers, `to_plain(a)`"
                            .into()
                    }
                    _ => "write `to_plain(x)` to leave the circle first".into(),
                };
                let how = match op {
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                        format!("ordered by `{}`", op.symbol())
                    }
                    _ => format!("an operand of plain `{}`", op.symbol()),
                };
                self.plain_use(e.span, &how, w, help);
            }
        }
    }

    fn call(&mut self, e: &mut Expr, callee: &Name, method: bool) {
        // The arguments, the receiver first.
        let args: Vec<&Expr> = match &e.kind {
            ExprKind::Call { args, .. } => args.iter().collect(),
            ExprKind::MethodCall { receiver, args, .. } => {
                std::iter::once(&**receiver).chain(args.iter()).collect()
            }
            _ => return,
        };
        let wraps: Vec<Option<Wrap>> = args.iter().map(|a| self.wrap_of(a)).collect();
        let user = self.params_of(callee).cloned();
        let builtin = user.is_none()
            && self
                .table
                .sym(callee)
                .map_or(true, |s| s.kind == SymKind::Builtin);
        let ours = builtin && (callee.norm == TO_PLAIN || callee.norm == SHORTEST);
        // Rewrite the arguments first.
        match &mut e.kind {
            ExprKind::Call { args, .. } => {
                for a in args.iter_mut() {
                    self.expr(a);
                }
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                self.expr(receiver);
                for a in args.iter_mut() {
                    self.expr(a);
                }
            }
            _ => {}
        }
        if ours {
            self.ours(e, callee, &wraps);
            return;
        }
        let _ = method;
        if let Some(ps) = user {
            for (i, w) in wraps.iter().enumerate() {
                let Some(w) = w else { continue };
                let dest = ps.get(i).copied().flatten();
                if dest != Some(w.circle) {
                    let at = arg_span(e, i);
                    let what = match dest {
                        Some(c) => format!("a parameter on the circle {}", self.show(c)),
                        None => "a plain parameter".to_string(),
                    };
                    self.error(
                        "L1283",
                        at,
                        format!(
                            "a value on the circle {} is passed to {what} of `{}`",
                            self.show(w.circle),
                            callee.text
                        ),
                        "write `to_plain(x)`: a wrapping value leaves its circle only where that is written (LN-028)".into(),
                    );
                }
            }
        } else if builtin {
            if let Some(w) = wraps.iter().flatten().next() {
                let help = match callee.norm.as_str() {
                    "minimum" | "maximum" => {
                        "on a circle no point is the least: compare `shortest_difference(a, b)` with 0, or `to_plain(x)` each"
                            .into()
                    }
                    _ => format!("write `{}(to_plain(x))`", callee.text),
                };
                self.plain_use(
                    e.span,
                    &format!("an argument of `{}`", callee.text),
                    *w,
                    help,
                );
            }
        }
    }

    /// `to_plain(x)` and `shortest_difference(a, b)`.
    fn ours(&mut self, e: &mut Expr, callee: &Name, wraps: &[Option<Wrap>]) {
        let mut args: Vec<Expr> = match &mut e.kind {
            ExprKind::Call { args, .. } => std::mem::take(args),
            ExprKind::MethodCall { receiver, args, .. } => {
                let mut v = vec![take(receiver)];
                v.append(args);
                v
            }
            _ => return,
        };
        let want = if callee.norm == TO_PLAIN { 1 } else { 2 };
        if args.len() != want {
            self.error(
                "L1286",
                e.span,
                format!(
                    "`{}` takes {want} argument{}",
                    callee.text,
                    if want == 1 { "" } else { "s" }
                ),
                if want == 1 {
                    "write `to_plain(heading__degrees_i)`".into()
                } else {
                    "write `shortest_difference(target__degrees_i, heading__degrees_i)`".into()
                },
            );
            // Something the checker reads without a cascade.
            e.kind = args
                .pop()
                .map_or(ExprKind::Int("0".to_string().into()), into_kind);
            return;
        }
        if wraps.iter().any(|w| w.is_some_and(|w| w.array)) {
            self.error(
                "L1287",
                e.span,
                format!("`{}` of a whole array on a circle isn't built", callee.text),
                "write it for each item, in a for-each (LN-028)".into(),
            );
            e.kind = into_kind(args.swap_remove(0));
            return;
        }
        if callee.norm == TO_PLAIN {
            if wraps[0].is_none() {
                let shown = crate::units::show(&args[0]);
                self.error(
                    "L1286",
                    e.span,
                    format!(
                        "`to_plain({shown})` has nothing to leave: `{shown}` isn't on a circle"
                    ),
                    format!(
                        "write `{shown}`; `to_plain` takes a value of a wrapping range (LN-028)"
                    ),
                );
            }
            e.kind = into_kind(args.swap_remove(0));
            return;
        }
        // `shortest_difference(a, b)`.
        let (a, b) = (wraps[0], wraps[1]);
        let circle = match (a, b) {
            (Some(x), Some(y)) if x.circle != y.circle => {
                self.error(
                    "L1284",
                    e.span,
                    format!(
                        "`shortest_difference` joins the circles {} and {}",
                        self.show(x.circle),
                        self.show(y.circle)
                    ),
                    "both points are on one circle".into(),
                );
                None
            }
            (Some(x), _) | (None, Some(x)) => Some(x.circle),
            (None, None) => {
                self.error(
                    "L1286",
                    e.span,
                    "`shortest_difference` of two plain numbers has no circle to go round".into(),
                    "give it a value of a wrapping range, or write `a - b`".into(),
                );
                None
            }
        };
        let (b_expr, a_expr) = (args.pop().expect("two"), args.pop().expect("two"));
        let Some(c) = circle else {
            e.kind = into_kind(a_expr);
            return;
        };
        let unit = self.units[c.unit].name.clone();
        let diff_name = self.units[c.unit].diff.map(|d| self.units[d].name.clone());
        let lw = Lw {
            c,
            unit: &unit,
            reading: diff_name.is_some(),
            diff: diff_name.as_deref(),
            result: &unit,
            span: e.span,
        };
        e.kind = into_kind(lw.shortest((a_expr, a.is_some()), (b_expr, b.is_some())));
    }
}

/// The span of a call's `i`th argument, the receiver first.
fn arg_span(e: &Expr, i: usize) -> Span {
    match &e.kind {
        ExprKind::Call { args, .. } => args.get(i).map_or(e.span, |a| a.span),
        ExprKind::MethodCall { receiver, args, .. } => {
            if i == 0 {
                receiver.span
            } else {
                args.get(i - 1).map_or(e.span, |a| a.span)
            }
        }
        _ => e.span,
    }
}

/// An expression's kind, taken out of it (`Expr` has a `Drop`).
fn into_kind(mut e: Expr) -> ExprKind {
    std::mem::replace(&mut e.kind, ExprKind::Null)
}

fn take(b: &mut Box<Expr>) -> Expr {
    let span = b.span;
    std::mem::replace(&mut **b, Expr::new(ExprKind::Null, span))
}

// ----- the plain arithmetic a wrapping operation stands for -------------------

/// What the rewriting of one operation needs: the circle, its unit's name
/// (`degrees_i`), whether that unit is a reading scale (R101), and the
/// unit of the result's offset (a reading minus a reading is a
/// difference).
struct Lw<'a> {
    c: Circle,
    unit: &'a str,
    reading: bool,
    /// A reading's difference unit, which a plain operand has.
    diff: Option<&'a str>,
    result: &'a str,
    span: Span,
}

impl Lw<'_> {
    fn bin(&self, op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
        Expr::new(
            ExprKind::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            self.span,
        )
    }

    /// The stored whole number `k` as a literal of the circle: a whole
    /// number, or a fixed-point decimal at its delta, which the unit
    /// checker reads as it reads a written one; named in `unit` if given.
    fn lit(&self, k: i128, unit: Option<&str>) -> Expr {
        let digits = if self.c.den == 0 {
            k.unsigned_abs().to_string()
        } else {
            crate::fixed::show(
                i128::try_from(k.unsigned_abs()).unwrap_or(i128::MAX),
                self.c.den,
            )
        };
        let num = match unit {
            Some(u) => crate::lexer::Num::named(digits, u),
            None => digits.into(),
        };
        let kind = if self.c.den == 0 {
            ExprKind::Int(num)
        } else {
            ExprKind::Decimal(num)
        };
        let e = Expr::new(kind, self.span);
        if k < 0 {
            Expr::new(
                ExprKind::Unary {
                    op: UnOp::Neg,
                    operand: Box::new(e),
                },
                self.span,
            )
        } else {
            e
        }
    }

    /// `e + k` (or `e - |k|`), or `e` for 0.
    fn plus(&self, e: Expr, k: i128) -> Expr {
        match k {
            0 => e,
            k if k < 0 => self.bin(BinOp::Sub, e, self.lit(-k, None)),
            k => self.bin(BinOp::Add, e, self.lit(k, None)),
        }
    }

    /// A reading's 0, `0__stamp_ticks_i`: subtracted, it makes a reading a
    /// difference; added, a difference a reading (R101).
    fn zero(&self) -> Expr {
        self.lit(0, Some(self.unit))
    }

    /// A number written in the circle's unit or bare, as stored whole
    /// numbers: one in another unit is left for the unit checker.
    fn written(&self, e: &Expr) -> Option<i128> {
        let unit = match &e.kind {
            ExprKind::Int(n) | ExprKind::Decimal(n) => n.unit.as_deref(),
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => match &operand.kind {
                ExprKind::Int(n) | ExprKind::Decimal(n) => n.unit.as_deref(),
                _ => return None,
            },
            _ => return None,
        };
        if unit.is_some_and(|u| u != self.unit && Some(u) != self.diff) {
            return None;
        }
        if self.c.den == 0 {
            match &e.kind {
                ExprKind::Int(n) => n.replace('_', "").parse().ok(),
                ExprKind::Unary { operand, .. } => match &operand.kind {
                    ExprKind::Int(n) => n.replace('_', "").parse::<i128>().ok().map(|k| -k),
                    _ => None,
                },
                _ => None,
            }
        } else {
            crate::fixed::stored(e, self.c.den).ok()
        }
    }

    /// `x mod M`: any number brought to 0 .. M - 1.
    fn residue(&self, e: Expr) -> Expr {
        self.bin(BinOp::Mod, e, self.lit(self.c.modulus(), None))
    }

    /// An operand as a term in 0 .. M - 1 and the offset it stands for:
    /// the value is `term + offset`, modulo M. On the circle, `x - low`
    /// (a difference, even for a reading) and `low`; a plain number,
    /// `x mod M` and 0.
    fn term(&self, e: Expr, on: bool) -> (Expr, i128) {
        if !on {
            // A number written in the circle's unit (or a reading's
            // difference unit) is brought onto the circle now: a decimal
            // alone would have no delta (L0305).
            if let Some(k) = self.written(&e) {
                return (self.lit(k.rem_euclid(self.c.modulus()), None), 0);
            }
            return (self.residue(e), 0);
        }
        let e = if self.reading {
            self.bin(BinOp::Sub, e, self.zero())
        } else {
            e
        };
        (self.plus(e, -self.c.low), self.c.low)
    }

    /// `(A mod M) + low`: back on the circle, in the result's unit.
    fn back(&self, a: Expr) -> Expr {
        let m = self.residue(a);
        // A reading's offset is added back even at 0, which makes the
        // difference a reading again; a difference of two readings stays a
        // difference.
        let back = self.plus(m, self.c.low);
        if self.reading && self.result == self.unit {
            self.bin(BinOp::Add, back, self.zero())
        } else {
            back
        }
    }

    /// `a op b` brought onto the circle: `(A mod M) + low`, where `A` is
    /// the terms' sum, difference, or product with the offsets folded into
    /// one constant in 0 .. M - 1. Every part's interval is inside 64
    /// bits (`MOST`, `MOST_PRODUCT`).
    fn op(&self, op: BinOp, (a, a_on): (Expr, bool), (b, b_on): (Expr, bool)) -> Expr {
        let m = self.c.modulus();
        let sum = match op {
            BinOp::WrapMul => {
                // A product needs each side's whole residue: `x mod M`, or
                // `x` itself on a circle from 0.
                let whole = |e: Expr, on: bool| {
                    if on && self.c.low == 0 {
                        e
                    } else {
                        self.residue(e)
                    }
                };
                let p = self.bin(BinOp::Mul, whole(a, a_on), whole(b, b_on));
                self.plus(p, (-self.c.low).rem_euclid(m))
            }
            _ => {
                let ((ta, oa), (tb, ob)) = (self.term(a, a_on), self.term(b, b_on));
                let (o, k) = if op == BinOp::WrapAdd {
                    (BinOp::Add, oa + ob - self.c.low)
                } else {
                    (BinOp::Sub, oa - ob - self.c.low)
                };
                self.plus(self.bin(o, ta, tb), k.rem_euclid(m))
            }
        };
        self.back(sum)
    }

    /// `shortest_difference(a, b)`: `((a - b + H) mod M) - H` for `H = M /
    /// 2`, from `-H` to `M - 1 - H`, a plain difference.
    fn shortest(&self, (a, a_on): (Expr, bool), (b, b_on): (Expr, bool)) -> Expr {
        let (m, h) = (self.c.modulus(), self.c.modulus() / 2);
        let ((ta, oa), (tb, ob)) = (self.term(a, a_on), self.term(b, b_on));
        let diff = self.plus(self.bin(BinOp::Sub, ta, tb), (oa - ob + h).rem_euclid(m));
        self.plus(self.residue(diff), -h)
    }
}

/// A whole number with its sign and `_` between groups of three.
fn show_int(k: i128) -> String {
    let digits = crate::lexer::show_int(&k.unsigned_abs().to_string());
    if k < 0 {
        format!("-{digits}")
    } else {
        digits
    }
}
