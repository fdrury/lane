//! Definite assignment (R112): a variable may be declared with no value
//! (`variable space__count_i_n;`), and the compiler proves, along every
//! path in statement order, that it is assigned before anything reads it.
//!
//! The rule is Java's and C#'s "definitely assigned", with Rust's
//! treatment of partial writes:
//! - Only `x := ...;` (or `x := { ... };`, R113) assigns `x`. Writing an
//!   element or a field (`x[first] := 1__count_i;`, `x.f := 1__count_i;`) needs `x` already
//!   assigned, as reading it does, so a variable is never half assigned.
//! - Every use of the name is a read: in an expression, a condition, an
//!   index, `.capacity()`, or the right side of its own assignment.
//! - After a context, a variable is assigned if it is on every way out:
//!   each `leave` of it, skipping it (an `if` arm list with no `else`, or
//!   a `for` with no items), and falling off its end. A `return` or a
//!   `restart` leaves nothing behind for the lines after it.
//! - A context's body is checked once, from the state before the context:
//!   a later pass starts with at least as much assigned, so a read that is
//!   safe on the first pass is safe on every pass, and an assignment later
//!   in the body never counts for a read earlier in it.
//! - A constant still needs its value (the parser says so, L0629), and so
//!   does a module-level variable, which every procedure may read.
//!
//! A read that may come first is L0628, naming the read and a path on
//! which nothing assigned the variable. After checking, `lower` gives each
//! such variable a starting value of its type, which is never read, so
//! the VM runs unchanged; the native back end reserves the storage
//! without writing it (`Decl::no_value`).

use std::collections::HashMap;

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::names;
use crate::span::Span;

/// Why a variable may still be unassigned on some path here.
#[derive(Debug, Clone)]
enum Why {
    /// Nothing has assigned it since its declaration.
    Declared,
    /// No arm of the context was taken (no `else`).
    Skipped { context: String, line: u32 },
    /// The for-each had no items.
    NoItems { context: String, line: u32 },
    /// The context was left at this line before it was assigned.
    Left { context: String, line: u32 },
    /// A for-each went on from this line to its next item, or to its end.
    Next { context: String, line: u32 },
    /// The context's body can end without `leave` (an error reported
    /// elsewhere, L0502).
    FellOff { context: String, line: u32 },
}

/// The variables still unassigned, each with a path that shows it;
/// `None` where no path arrives (after `return`, `leave`, `restart`).
type State = Option<HashMap<String, Why>>;

/// A variable declared with no value, while it is in scope.
struct Var {
    text: String,
    line: u32,
}

/// A context being checked: its name, and the states it is left in, each
/// with the path that leaves it.
struct Frame {
    name: String,
    /// A for-each, which ends at a `restart` when its items run out.
    each: bool,
    exits: Vec<(HashMap<String, Why>, Why)>,
}

#[derive(Default)]
struct Analysis {
    vars: HashMap<String, Var>,
    scopes: Vec<Vec<String>>,
    frames: Vec<Frame>,
    diags: Vec<Diagnostic>,
}

/// Check every function of the program, and every module-level variable.
pub fn check(program: &Program) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for item in &program.items {
        match item {
            Item::Decl(d) if d.init.is_none() && !d.is_const => diags.push(
                Diagnostic::error(
                    "L0629",
                    d.name.span,
                    format!("module-level variable `{}` needs its value", d.name.text),
                )
                .with_help(format!(
                    "write `variable {} := ...;`: any procedure may read it, so no path can show it assigned first; only a variable in a block may be declared with no value (R112)",
                    d.name.text
                )),
            ),
            Item::Function(f) => {
                let mut a = Analysis::default();
                a.block(&f.body, Some(HashMap::new()));
                diags.extend(a.diags);
            }
            _ => {}
        }
    }
    diags
}

impl Analysis {
    fn block(&mut self, b: &Block, mut st: State) -> State {
        self.scopes.push(Vec::new());
        // A loop's proof lines read where its block starts (LN-206).
        for p in b.loop_proofs() {
            self.read(&p.expr, &mut st);
        }
        for s in &b.stmts {
            st = self.stmt(s, st);
            // A predicate reads its variable once it has a value (LN-546);
            // one declared with none is checked at its stores instead.
            if let StmtKind::Decl(d) = &s.kind {
                if d.init.is_some() {
                    for p in b.predicates_of(d) {
                        self.read(&p.expr, &mut st);
                    }
                }
            }
        }
        for n in self.scopes.pop().unwrap_or_default() {
            self.vars.remove(&n);
            if let Some(m) = &mut st {
                m.remove(&n);
            }
        }
        st
    }

    fn stmt(&mut self, s: &Stmt, mut st: State) -> State {
        match &s.kind {
            StmtKind::Decl(d) => {
                for dim in &d.dims {
                    self.read(dim, &mut st);
                }
                match &d.init {
                    Some(init) => self.read_init(init, &mut st),
                    None if !d.is_const => {
                        self.vars.insert(
                            d.name.norm.clone(),
                            Var {
                                text: d.name.text.clone(),
                                line: d.name.span.line,
                            },
                        );
                        if let Some(scope) = self.scopes.last_mut() {
                            scope.push(d.name.norm.clone());
                        }
                        if let Some(m) = &mut st {
                            m.insert(d.name.norm.clone(), Why::Declared);
                        }
                    }
                    None => {}
                }
                st
            }
            StmtKind::Assign { target, value } => {
                self.read(value, &mut st);
                self.store(target, &mut st);
                st
            }
            StmtKind::AssignList { target, init } => {
                self.read_init(init, &mut st);
                self.store(target, &mut st);
                st
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => {
                self.read(e, &mut st);
                st
            }
            StmtKind::Return { value, cond } => {
                if let Some(c) = cond {
                    self.read(c, &mut st);
                }
                if let Some(v) = value {
                    self.read(v, &mut st);
                }
                if cond.is_some() {
                    st
                } else {
                    None
                }
            }
            StmtKind::Leave { target, cond } => {
                if let Some(c) = cond {
                    self.read(c, &mut st);
                }
                if let Some(m) = &st {
                    let why = Why::Left {
                        context: target.text.clone(),
                        line: s.span.line,
                    };
                    if let Some(f) = self.frames.iter_mut().rev().find(|f| f.name == target.norm) {
                        f.exits.push((m.clone(), why));
                    }
                }
                if cond.is_some() {
                    st
                } else {
                    None
                }
            }
            StmtKind::Restart { target, cond } => {
                // A restart goes back to the context's start with at least
                // what was assigned when it was first entered; a for-each's
                // also ends it when its items run out.
                if let Some(c) = cond {
                    self.read(c, &mut st);
                }
                if let Some(m) = &st {
                    let why = Why::Next {
                        context: target.text.clone(),
                        line: s.span.line,
                    };
                    if let Some(f) = self.frames.iter_mut().rev().find(|f| f.name == target.norm) {
                        if f.each {
                            f.exits.push((m.clone(), why));
                        }
                    }
                }
                if cond.is_some() {
                    st
                } else {
                    None
                }
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                ..
            } => {
                let line = name.span.line;
                let mut exits = Vec::new();
                if let Some(fe) = each {
                    self.read(&fe.array, &mut st);
                    if let Some(m) = &st {
                        exits.push((
                            m.clone(),
                            Why::NoItems {
                                context: name.text.clone(),
                                line,
                            },
                        ));
                    }
                }
                for arm in arms {
                    self.read(&arm.cond, &mut st);
                }
                self.frames.push(Frame {
                    name: name.norm.clone(),
                    each: each.is_some(),
                    exits,
                });
                let fell = |context: &Name| Why::FellOff {
                    context: context.text.clone(),
                    line,
                };
                for arm in arms {
                    let end = self.block(&arm.body, st.clone());
                    self.fall_off(end, fell(name));
                }
                match default {
                    Some(d) => {
                        let end = self.block(d, st.clone());
                        self.fall_off(end, fell(name));
                    }
                    None if !arms.is_empty() => {
                        if let Some(m) = &st {
                            let why = Why::Skipped {
                                context: name.text.clone(),
                                line,
                            };
                            if let Some(f) = self.frames.last_mut() {
                                f.exits.push((m.clone(), why));
                            }
                        }
                    }
                    None => {}
                }
                let frame = self.frames.pop().expect("frame");
                self.join(frame.exits)
            }
            StmtKind::On {
                name,
                value,
                branches,
                ..
            } => {
                self.read(value, &mut st);
                self.frames.push(Frame {
                    name: name.norm.clone(),
                    each: false,
                    exits: Vec::new(),
                });
                for b in branches {
                    let end = self.block(&b.body, st.clone());
                    self.fall_off(
                        end,
                        Why::FellOff {
                            context: name.text.clone(),
                            line: name.span.line,
                        },
                    );
                }
                let frame = self.frames.pop().expect("frame");
                self.join(frame.exits)
            }
        }
    }

    /// A body that reaches its end leaves its context there (L0502 reports
    /// it; it is counted so nothing else is).
    fn fall_off(&mut self, end: State, why: Why) {
        if let (Some(m), Some(f)) = (end, self.frames.last_mut()) {
            f.exits.push((m, why));
        }
    }

    /// The state after a context: a variable is assigned only if every way
    /// out assigned it. Where some way out did and another didn't, that
    /// way out is the path the message shows.
    fn join(&self, exits: Vec<(HashMap<String, Why>, Why)>) -> State {
        if exits.is_empty() {
            return None;
        }
        let mut out: HashMap<String, Why> = HashMap::new();
        for (m, _) in &exits {
            for n in m.keys() {
                if out.contains_key(n) || !self.vars.contains_key(n) {
                    continue;
                }
                let assigned_somewhere = exits.iter().any(|(o, _)| !o.contains_key(n));
                let (why, way) = exits
                    .iter()
                    .find_map(|(o, w)| o.get(n).map(|why| (why, w)))
                    .expect("found above");
                let why = match why {
                    Why::Declared if assigned_somewhere => way.clone(),
                    other => other.clone(),
                };
                out.insert(n.clone(), why);
            }
        }
        Some(out)
    }

    /// `target := ...`: assigns a variable named alone; writing into an
    /// element or a field reads the variable first.
    fn store(&mut self, target: &Expr, st: &mut State) {
        match &target.kind {
            ExprKind::Name(n) => {
                if let Some(m) = st {
                    m.remove(&n.norm);
                }
            }
            _ => {
                // An element or a field: the variable must be whole first.
                if let Some(root) = root_name(target) {
                    self.name(root, st, true);
                }
                self.read(target, st);
            }
        }
    }

    fn read_init(&mut self, init: &Init, st: &mut State) {
        match init {
            Init::Expr(e) | Init::Fill { value: e, .. } => self.read(e, st),
            Init::List { items, .. } => {
                for i in items {
                    self.read_init(i, st);
                }
            }
        }
    }

    /// A read of `n`; `part` when it is the variable whose element or
    /// field is written.
    fn name(&mut self, n: &Name, st: &mut State, part: bool) {
        let Some(m) = st else { return };
        let Some(why) = m.remove(&n.norm) else {
            return;
        };
        // Reported once; from here on it counts as assigned.
        let Some(var) = self.vars.get(&n.norm) else {
            return;
        };
        let (path, fix) = match &why {
            Why::Declared if part => (
                format!(
                    "nothing assigns it between its declaration (line {}) and here, and writing an element or a field needs the whole variable assigned",
                    var.line
                ),
                format!(
                    "assign it whole first (`{} := {{ all := ... }};` for an array, R113)",
                    var.text
                ),
            ),
            Why::Declared => (
                format!(
                    "nothing assigns it between its declaration (line {}) and here",
                    var.line
                ),
                "assign it before this line".to_string(),
            ),
            Why::Skipped { context, line } => (
                format!("when no arm of `{context}` (line {line}) is taken, nothing assigns it"),
                format!("assign it in an `else` arm of `{context}` too, or before `{context}`"),
            ),
            Why::NoItems { context, line } => (
                format!("when `{context}` (line {line}) has no items, its body never runs to assign it"),
                format!("assign it before `{context}`"),
            ),
            Why::Left { context, line } => (
                format!("on the path that leaves `{context}` at line {line}, nothing has assigned it"),
                format!("assign it before that `leave`, or before `{context}`"),
            ),
            Why::Next { context, line } => (
                format!("on the path that goes on from line {line} to the next item of `{context}`, or past its last, nothing has assigned it"),
                format!("assign it before that `restart`, or before `{context}`"),
            ),
            Why::FellOff { context, line } => (
                format!("when the body of `{context}` (line {line}) reaches its end, nothing has assigned it"),
                format!("assign it on that path, or before `{context}`"),
            ),
        };
        self.diags.push(
            Diagnostic::error(
                "L0628",
                n.span,
                format!(
                    "`{}` may be read here before it is assigned: {path}",
                    var.text
                ),
            )
            .with_help(format!(
                "{fix}, or give it its value where it is declared (line {}); a variable declared with no value must be assigned on every path before it is read (R112)",
                var.line
            )),
        );
    }

    fn read(&mut self, e: &Expr, st: &mut State) {
        match &e.kind {
            ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
            ExprKind::Name(n) => self.name(n, st, false),
            ExprKind::Index { base, indices } => {
                self.name(base, st, false);
                for i in indices {
                    self.read(i, st);
                }
            }
            ExprKind::Call { args, .. } => {
                for a in args {
                    self.read(a, st);
                }
            }
            ExprKind::Holes { parts, .. } => {
                for h in HolePart::values(parts) {
                    self.read(h, st);
                }
            }
            ExprKind::Length { base, .. }
            | ExprKind::DimLength { base, .. }
            | ExprKind::Transposed { base, .. } => self.read(base, st),
            ExprKind::Unary { operand, .. } => self.read(operand, st),
            ExprKind::Binary { .. } => {
                for operand in e.operands() {
                    self.read(operand, st);
                }
            }
            ExprKind::Field { base, .. } => self.read(base, st),
            ExprKind::Element { base, indices } => {
                self.read(base, st);
                for i in indices {
                    self.read(i, st);
                }
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                self.read(receiver, st);
                for a in args {
                    self.read(a, st);
                }
            }
            ExprKind::RecordLit { fields, .. } => {
                for f in fields {
                    self.read_init(&f.init, st);
                }
            }
            ExprKind::IsNull { value, .. } => self.read(value, st),
            ExprKind::Last { length } => self.read(length, st),
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                self.read(base, st);
                self.read(start, st);
                if let Some(l) = length {
                    self.read(l, st);
                }
                for part in rest {
                    self.read(&part.start, st);
                    if let Some(l) = part.count() {
                        self.read(l, st);
                    }
                }
            }
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.read(value, st)
            }
            ExprKind::Int(_)
            | ExprKind::Bits(_)
            | ExprKind::Bool(_)
            | ExprKind::Decimal(_)
            | ExprKind::Float { .. }
            | ExprKind::Str(_)
            | ExprKind::Restarts(_)
            | ExprKind::Stop { .. }
            | ExprKind::Null
            | ExprKind::First => {}
        }
    }
}

/// The variable a place belongs to: `x` in `x`, `x[i]`, `x.f`, `x.f[i]`.
fn root_name(e: &Expr) -> Option<&Name> {
    match &e.kind {
        ExprKind::Name(n) | ExprKind::Index { base: n, .. } => Some(n),
        ExprKind::Field { base, .. }
        | ExprKind::Element { base, .. }
        | ExprKind::View { base, .. } => root_name(base),
        _ => None,
    }
}

// ----- after checking: a starting value nobody reads ---------------------------

/// The types a starting value is made from.
struct Types {
    /// Records by lowercased name, with their name as declared.
    records: HashMap<String, Name>,
    /// Each choice's first member.
    choices: HashMap<String, Name>,
    /// Named text types (R95).
    texts: Vec<String>,
    /// The binary32 units (LN-620): a float's zero has its name's width.
    widths: crate::floats::Widths,
}

/// Give every variable declared with no value a starting value of its
/// type, for the engines: it is never read (the checker proved it), and
/// it keeps the VM's assignment rules (text padding, bit-pattern widths,
/// array sizes) as a declared value does. The native
/// back end reserves the storage without writing it (`no_value`).
pub fn lower(program: &mut Program) {
    let mut types = Types {
        records: HashMap::new(),
        choices: HashMap::new(),
        texts: Vec::new(),
        widths: crate::floats::Widths::of(&program.items),
    };
    for item in &program.items {
        match item {
            Item::Record(r) => {
                types.records.insert(r.name.norm.clone(), r.name.clone());
            }
            Item::Choice(c) => {
                if let Some(m) = c.members.first() {
                    types.choices.insert(c.name.norm.clone(), m.clone());
                }
            }
            Item::TextType(t) => types.texts.push(t.name.norm.clone()),
            _ => {}
        }
    }
    for item in &mut program.items {
        if let Item::Function(f) = item {
            lower_block(&mut f.body, &types);
        }
    }
}

fn lower_block(b: &mut Block, types: &Types) {
    for s in &mut b.stmts {
        match &mut s.kind {
            StmtKind::Decl(d) if d.init.is_none() => {
                d.init = Some(starting(d, types));
                d.no_value = true;
            }
            StmtKind::Context { arms, default, .. } => {
                for a in arms {
                    lower_block(&mut a.body, types);
                }
                if let Some(d) = default {
                    lower_block(d, types);
                }
            }
            StmtKind::On { branches, .. } => {
                for br in branches {
                    lower_block(&mut br.body, types);
                }
            }
            _ => {}
        }
    }
}

/// The starting value of a declaration with none: the type's zero, filled
/// through an array, or an empty collection.
fn starting(d: &Decl, types: &Types) -> Init {
    let span = d.span;
    if names::collection_of(&d.name.norm).is_some() {
        return Init::List {
            items: Vec::new(),
            keys: Vec::new(),
            open: span,
            close: span,
        };
    }
    // Text starts empty (LN-195), of the capacity its size gives.
    if names::is_text_unit(&d.name.norm) && d.dims.len() == 1 {
        return Init::Expr(Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Str(String::new()),
            span,
        });
    }
    let value = zero(&d.name.norm, span, types);
    if d.dims.is_empty() {
        Init::Expr(value)
    } else {
        Init::Fill { value, span }
    }
}

/// The zero of the type a value name gives: `0`, `false`, a space, `0x0`,
/// the first member of a choice, a record with every field empty, empty
/// text, or `null`.
fn zero(norm: &str, span: Span, types: &Types) -> Expr {
    let kind = match names::unit(norm) {
        None => ExprKind::Int("0".into()),
        Some(unit) => {
            if let Some(r) = types.records.get(unit) {
                ExprKind::RecordLit {
                    ty: r.clone(),
                    fields: Vec::new(),
                    close: span,
                }
            } else if let Some(m) = types.choices.get(unit) {
                ExprKind::Name(m.clone())
            } else if types.texts.iter().any(|t| t == unit) {
                ExprKind::Str(String::new())
            } else if names::nullable_base(unit).is_some() {
                ExprKind::Null
            } else {
                match unit {
                    "flag" => ExprKind::Bool(false),
                    "character" => ExprKind::Str(" ".into()),
                    "text" => ExprKind::Str(String::new()),
                    "bits8" | "bits16" | "bits32" | "bits64" | "byte" => ExprKind::Bits(0),
                    // A float's zero is the float `0.0`, never the whole
                    // number `0`: the engines keep the two apart, and a
                    // float stored over a whole number stops (L1010,
                    // LN-902).
                    _ if crate::floats::is_float_name(norm) => ExprKind::Float {
                        digits: "0.0".into(),
                        single: types.widths.of_name(norm) == Some(crate::floats::Width::B32),
                    },
                    _ => ExprKind::Int("0".into()),
                }
            }
        }
    };
    Expr {
        id: crate::ast::NodeId::NONE,
        kind,
        span,
    }
}
