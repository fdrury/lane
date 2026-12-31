//! The typed, resolved tree (LN-320, LN-325): every name resolved once,
//! every expression typed once.
//!
//! `analyse` runs on the program as the engines will see it, after
//! lowering (named dimensions, sizes, arrays indexed by a choice,
//! outcomes, unit conversions). In one walk it
//! 1. numbers every expression and name (`NodeId`);
//! 2. gives every declaration a symbol (`Symbol`): constants, variables,
//!    parameters, for-each items, results, functions and procedures,
//!    built-ins, choice members, contexts, record fields, and the types
//!    of the recipes;
//! 3. resolves every use of a name to its symbol;
//! 4. records the static type (`types::Type`) of every expression, and of
//!    every declaration on its symbol.
//!
//! The result is a side table keyed by node (`Table`), as rustc keeps its
//! type tables beside the HIR rather than in it: the tree keeps the shape
//! the parser and the lowerings give it, and every later pass reads names
//! and types from the table instead of working them out again: the range
//! checker (`ranges.rs`), the VM compiler (`vm.rs`), and native code
//! generation (`native/codegen.rs`). The typing rules are design notes
//! 4.8; the operators' and built-ins' rules are in `types.rs`.
//!
//! A program with errors still gets a table (the range checker reads it),
//! with `Type::Unknown` where a type can't be known; a checked program has
//! none (the tests check every program they run, `assert_complete`).
//!
//! The scoping rules are the checker's: a module-level value or function
//! is visible everywhere; a parameter in its function; a local from its
//! declaration (after its starting value) to the end of its block; a
//! for-each item in its context's body; a context's name inside the
//! context; a function's result, under the function's name, in its
//! `ensures`. Names are never shadowed (the checker refuses that), so a
//! name resolves to one symbol wherever it is.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::*;
use crate::builtins::{self, Method};
use crate::names::{self, CollKind};
use crate::span::Span;
use crate::types::{self, Coll, Dim, Type, Width};

/// A symbol's number in `Table::symbols`.
pub type SymbolId = u32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymKind {
    Constant,
    Variable,
    Param,
    /// A for-each item (R76).
    Item,
    /// A function's result, as its `ensures` names it (R66).
    Result,
    Function {
        procedure: bool,
    },
    Builtin,
    /// A choice member (R80), at its position.
    Member {
        position: u32,
    },
    Context,
    /// A record field (R79), at its position.
    Field {
        position: u32,
    },
    Record,
    Choice,
    TextType,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    /// Lowercased.
    pub norm: String,
    /// As declared.
    pub text: String,
    pub kind: SymKind,
    /// The value's type; a function's result (`Void` for none); a type's
    /// own type (`Record`, `Choice`, a named text's characters).
    pub ty: Type,
    /// Declared at module level (or a function, a member, a type).
    pub global: bool,
    pub span: Span,
    /// The record a field belongs to; the choice a member belongs to.
    pub owner: Option<SymbolId>,
    /// A whole-number constant's value, folded when compiling.
    pub value: Option<crate::semantics::Huge>,
}

/// Names and types of a program, by node.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub symbols: Vec<Symbol>,
    /// By node: the symbol a name declares or uses.
    names: Vec<Option<SymbolId>>,
    /// By node: an expression's type.
    types: Vec<Type>,
    /// Module-level values, functions, built-ins, and members, by name.
    globals: HashMap<String, SymbolId>,
    /// Records, choices, and named text types, by name.
    type_names: HashMap<String, SymbolId>,
    /// Each record's fields, in order.
    fields: HashMap<SymbolId, Vec<SymbolId>>,
}

const UNKNOWN: Type = Type::Unknown;

impl Table {
    /// The symbol `name` declares or refers to.
    pub fn symbol_of(&self, name: &Name) -> Option<SymbolId> {
        self.names.get(name.id.index()).copied().flatten()
    }

    pub fn symbol(&self, id: SymbolId) -> &Symbol {
        &self.symbols[id as usize]
    }

    /// The symbol `name` declares or refers to.
    pub fn sym(&self, name: &Name) -> Option<&Symbol> {
        self.symbol_of(name).map(|s| self.symbol(s))
    }

    /// The static type of `e` (`Unknown` for a node built after the table).
    pub fn ty(&self, e: &Expr) -> &Type {
        self.types.get(e.id.index()).unwrap_or(&UNKNOWN)
    }

    /// A module-level value, function, built-in, or member, by name.
    pub fn global(&self, norm: &str) -> Option<SymbolId> {
        self.globals.get(norm).copied()
    }

    /// A record, choice, or named text type, by name.
    pub fn type_named(&self, norm: &str) -> Option<SymbolId> {
        self.type_names.get(norm).copied()
    }

    /// A record's fields, in order.
    pub fn fields(&self, record: &str) -> &[SymbolId] {
        self.type_names
            .get(record)
            .and_then(|r| self.fields.get(r))
            .map_or(&[], |f| f.as_slice())
    }

    /// The field `field` of `record`, if it has one.
    pub fn field(&self, record: &str, field: &str) -> Option<SymbolId> {
        self.fields(record)
            .iter()
            .copied()
            .find(|&f| self.symbol(f).norm == field)
    }

    /// Every expression's type is known (a checked program). Gives the
    /// first expression whose type isn't, by span.
    /// Does any expression of `program` hold a float (R59)?
    #[cfg(test)]
    pub fn uses_floats(&self, program: &Program) -> bool {
        let mut found = false;
        let mut v = |e: &Expr| {
            let t = self.ty(e);
            found |= matches!(t.present(), Type::Float | Type::Float32)
                || matches!(t, Type::Array(elem, _) if matches!(elem.present(), Type::Float | Type::Float32));
        };
        each_expr(program, &mut v);
        found
    }

    /// Whether the program computes with fixed point (LN-108): a name, a
    /// field, or a call whose unit ends in `_q`.
    pub fn uses_fixed(&self, program: &Program) -> bool {
        let mut found = false;
        let mut v = |e: &Expr| {
            found |= match &e.kind {
                ExprKind::Name(n) | ExprKind::Index { base: n, .. } => {
                    crate::fixed::is_fixed_name(&n.norm)
                }
                ExprKind::Field { field, .. } => crate::fixed::is_fixed_name(&field.norm),
                ExprKind::Call { callee, .. } => crate::fixed::is_fixed_name(&callee.norm),
                _ => false,
            };
        };
        each_expr(program, &mut v);
        found
    }

    pub fn first_unknown(&self, program: &Program) -> Option<Span> {
        let mut found = None;
        let mut v = |e: &Expr| {
            if found.is_none() && !self.ty(e).is_known() {
                found = Some(e.span);
            }
        };
        each_expr(program, &mut v);
        found
    }
}

/// Number, resolve, and type `program` (see the module comment).
pub fn analyse(program: &mut Program) -> Table {
    let mut next = 1u32;
    number_program(program, &mut next);
    // A `range ?` local holds 128 bits once a 128-bit value is stored in
    // it (LN-1403, LN-1570), and 256 once a 256-bit one is: typed again
    // until no more of them are found, each walk finding at least one more
    // or a wider one, or none. So does one whose calculated range passes
    // what it holds (LN-1753, LN-1940), found by the ranges.
    let mut wide = program.wide_calculated.clone();
    loop {
        let mut t = Typer::new(next as usize);
        t.widths = crate::floats::Widths::of(&program.items);
        t.wide_calc = wide.clone();
        t.program(program);
        let before = wide.clone();
        for &(span, w) in &t.found_wide {
            let held = wide.entry(span).or_insert(w);
            if *held < w {
                *held = w;
            }
        }
        if wide == before {
            return t.table;
        }
    }
}

/// `t` with each whole number in it held in at least `w` bits (LN-1403,
/// LN-1940): a value, a nullable one, an array's elements, a collection's
/// items and values.
pub fn widened(t: Type, w: Width) -> Type {
    match t {
        Type::Whole => Type::Wide(w),
        Type::Wide(v) => Type::Wide(v.max(w)),
        Type::Nullable(t) => Type::Nullable(Box::new(widened(*t, w))),
        Type::Array(e, dims) => Type::Array(Box::new(widened(*e, w)), dims),
        Type::Collection(c) => {
            let mut c = (*c).clone();
            c.item = widened(c.item, w);
            c.value = c.value.map(|v| widened(v, w));
            Type::Collection(Rc::new(c))
        }
        t => t,
    }
}

/// Does `t` hold a whole number beyond 64 bits anywhere (LN-1403)?
pub fn holds_wide(t: &Type) -> bool {
    wide_width(t).is_some()
}

/// The widest whole number beyond 64 bits `t` holds anywhere (LN-1403,
/// LN-1940): a value, a nullable one, an array's elements, a collection's
/// items and values.
pub fn wide_width(t: &Type) -> Option<Width> {
    match t {
        Type::Wide(w) => Some(*w),
        Type::Nullable(t) | Type::Array(t, _) => wide_width(t),
        Type::Collection(c) => wide_width(&c.item).max(c.value.as_ref().and_then(wide_width)),
        _ => None,
    }
}

/// The type a whole-number literal or constant of value `v` has: 64 bits,
/// or the narrowest width beyond that holds it (LN-1403, LN-1940); one
/// beyond every width (refused where it is written) the widest.
pub fn whole_type(v: crate::semantics::Huge) -> Type {
    match Width::of_range(v, v) {
        None => Type::Whole,
        Some(w) => Type::Wide(w.unwrap_or(Width::MAX)),
    }
}

// ---------------------------------------------------------------------------
// Numbering
// ---------------------------------------------------------------------------

fn num_name(n: &mut Name, next: &mut u32) {
    n.id = NodeId(*next);
    *next += 1;
}

fn number_program(program: &mut Program, next: &mut u32) {
    for item in program
        .imported
        .iter_mut()
        .map(|i| &mut i.item)
        .chain(program.items.iter_mut())
    {
        number_item(item, next);
    }
}

fn number_item(item: &mut Item, next: &mut u32) {
    match item {
        Item::Decl(d) => number_decl(d, next),
        Item::Function(f) => {
            num_name(&mut f.name, next);
            if let Some(r) = &mut f.result {
                num_name(r, next);
            }
            for p in &mut f.params {
                num_name(&mut p.name, next);
                for d in p.dims.iter_mut().flatten() {
                    number_expr(d, next);
                }
                number_range(&mut p.range, next);
            }
            number_range(&mut f.result_range, next);
            for d in f.result_dims.iter_mut().flatten() {
                number_expr(d, next);
            }
            for e in f
                .requires
                .iter_mut()
                .chain(f.ensures.iter_mut())
                .chain(f.decreases.iter_mut())
                .chain(f.recursion.iter_mut())
            {
                number_expr(e, next);
            }
            number_block(&mut f.body, next);
        }
        Item::Record(r) => {
            num_name(&mut r.name, next);
            for f in &mut r.fields {
                num_name(&mut f.name, next);
                for d in &mut f.dims {
                    number_expr(d, next);
                }
                number_range(&mut f.range, next);
            }
        }
        Item::Choice(c) => {
            num_name(&mut c.name, next);
            for m in &mut c.members {
                num_name(m, next);
            }
        }
        Item::TextType(t) => {
            num_name(&mut t.name, next);
            number_expr(&mut t.size, next);
        }
        Item::Unit(_) | Item::Outcome(_) | Item::Encoding(_) => {}
    }
}

fn number_range(r: &mut Option<RangeSpec>, next: &mut u32) {
    if let Some(RangeSpec::Bounds { low, high, .. }) = r {
        number_expr(low, next);
        number_expr(high, next);
    }
}

fn number_decl(d: &mut Decl, next: &mut u32) {
    num_name(&mut d.name, next);
    for e in &mut d.dims {
        number_expr(e, next);
    }
    number_range(&mut d.range, next);
    if let Some(i) = &mut d.init {
        number_init(i, next);
    }
}

fn number_init(i: &mut Init, next: &mut u32) {
    match i {
        Init::Expr(e) | Init::Fill { value: e, .. } => number_expr(e, next),
        Init::List { items, .. } => {
            for i in items {
                number_init(i, next);
            }
        }
    }
}

fn number_block(b: &mut Block, next: &mut u32) {
    for p in &mut b.proofs {
        number_expr(&mut p.expr, next);
    }
    for s in &mut b.stmts {
        number_stmt(s, next);
    }
}

fn number_stmt(s: &mut Stmt, next: &mut u32) {
    match &mut s.kind {
        StmtKind::Decl(d) => number_decl(d, next),
        StmtKind::Assign { target, value } => {
            number_expr(target, next);
            number_expr(value, next);
        }
        StmtKind::AssignList { target, init } => {
            number_expr(target, next);
            number_init(init, next);
        }
        StmtKind::Call(e) | StmtKind::Discard(e) => number_expr(e, next),
        StmtKind::Return { value, cond } => {
            for e in value.iter_mut().chain(cond.iter_mut()) {
                number_expr(e, next);
            }
        }
        StmtKind::Leave { target, cond } | StmtKind::Restart { target, cond } => {
            num_name(target, next);
            if let Some(c) = cond {
                number_expr(c, next);
            }
        }
        StmtKind::Context {
            name,
            each,
            arms,
            default,
            end_name,
        } => {
            num_name(name, next);
            num_name(end_name, next);
            if let Some(fe) = each {
                num_name(&mut fe.item, next);
                number_expr(&mut fe.array, next);
            }
            for a in arms {
                number_expr(&mut a.cond, next);
                number_block(&mut a.body, next);
            }
            if let Some(d) = default {
                number_block(d, next);
            }
        }
        StmtKind::On {
            name,
            value,
            branches,
            end_name,
        } => {
            num_name(name, next);
            num_name(end_name, next);
            number_expr(value, next);
            for b in branches {
                for l in &mut b.labels {
                    if let OnLabel::Member(m) = l {
                        num_name(m, next);
                    }
                }
                number_block(&mut b.body, next);
            }
        }
    }
}

fn number_expr(e: &mut Expr, next: &mut u32) {
    e.id = NodeId(*next);
    *next += 1;
    match &mut e.kind {
        ExprKind::Int(_)
        | ExprKind::Bits(_)
        | ExprKind::Bool(_)
        | ExprKind::Decimal(_)
        | ExprKind::Float { .. }
        | ExprKind::Str(_)
        | ExprKind::Stop { .. }
        | ExprKind::Null
        | ExprKind::First => {}
        ExprKind::Name(n) | ExprKind::Restarts(n) => num_name(n, next),
        ExprKind::Holes { parts, .. } => {
            for h in HolePart::values_mut(parts) {
                number_expr(h, next);
            }
        }
        ExprKind::Index { base, indices } => {
            num_name(base, next);
            for i in indices {
                number_expr(i, next);
            }
        }
        ExprKind::Call { callee, args } => {
            num_name(callee, next);
            for a in args {
                number_expr(a, next);
            }
        }
        ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. }
        | ExprKind::Transposed { base, .. } => number_expr(base, next),
        ExprKind::Unary { operand, .. } => number_expr(operand, next),
        // A chain's nodes are numbered down its left side in a loop, then
        // its operands in order (LN-758): the order the recursion had.
        ExprKind::Binary { .. } => {
            let mut rights: Vec<&mut Expr> = Vec::new();
            let mut cur: &mut Expr = e;
            while let ExprKind::Binary { lhs, rhs, .. } = &mut cur.kind {
                rights.push(rhs);
                cur = lhs;
                if !matches!(cur.kind, ExprKind::Binary { .. }) {
                    number_expr(cur, next);
                    break;
                }
                cur.id = NodeId(*next);
                *next += 1;
            }
            for r in rights.into_iter().rev() {
                number_expr(r, next);
            }
        }
        ExprKind::Field { base, field } => {
            number_expr(base, next);
            num_name(field, next);
        }
        ExprKind::Element { base, indices } => {
            number_expr(base, next);
            for i in indices {
                number_expr(i, next);
            }
        }
        ExprKind::MethodCall {
            receiver,
            method,
            args,
        } => {
            number_expr(receiver, next);
            num_name(method, next);
            for a in args {
                number_expr(a, next);
            }
        }
        ExprKind::RecordLit { ty, fields, .. } => {
            num_name(ty, next);
            for f in fields {
                num_name(&mut f.name, next);
                number_init(&mut f.init, next);
            }
        }
        ExprKind::IsNull { value, .. } => number_expr(value, next),
        ExprKind::Last { length } => number_expr(length, next),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            number_expr(base, next);
            number_expr(start, next);
            if let Some(l) = length {
                number_expr(l, next);
            }
            for p in rest {
                number_expr(&mut p.start, next);
                if let Some(Some(l)) = &mut p.length {
                    number_expr(l, next);
                }
            }
        }
        ExprKind::Named { base, parts } => {
            number_expr(base, next);
            for p in parts {
                for e in p.exprs_mut() {
                    number_expr(e, next);
                }
            }
        }
        ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
            number_expr(value, next)
        }
    }
}

/// Call `f` on every expression of the program.
pub fn each_expr(program: &Program, f: &mut dyn FnMut(&Expr)) {
    fn expr(e: &Expr, f: &mut dyn FnMut(&Expr)) {
        f(e);
        match &e.kind {
            ExprKind::Holes { parts, .. } => {
                for h in HolePart::values(parts) {
                    expr(h, f);
                }
            }
            ExprKind::Index { indices, .. } => indices.iter().for_each(|i| expr(i, f)),
            ExprKind::Call { args, .. } => args.iter().for_each(|a| expr(a, f)),
            ExprKind::Length { base, .. }
            | ExprKind::DimLength { base, .. }
            | ExprKind::Transposed { base, .. }
            | ExprKind::Unary { operand: base, .. }
            | ExprKind::Field { base, .. }
            | ExprKind::IsNull { value: base, .. }
            | ExprKind::Last { length: base }
            | ExprKind::Convert { value: base, .. }
            | ExprKind::RangeCheck { value: base, .. } => expr(base, f),
            ExprKind::Binary { .. } => {
                // The nodes of a chain, then its operands (LN-758).
                let (_, nodes) = e.chain();
                for n in nodes.iter().rev().skip(1) {
                    f(n);
                }
                for o in e.operands() {
                    expr(o, f);
                }
            }
            ExprKind::Element { base, indices } => {
                expr(base, f);
                indices.iter().for_each(|i| expr(i, f));
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                expr(receiver, f);
                args.iter().for_each(|a| expr(a, f));
            }
            ExprKind::RecordLit { fields, .. } => {
                for fi in fields {
                    init(&fi.init, f);
                }
            }
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                expr(base, f);
                expr(start, f);
                if let Some(l) = length {
                    expr(l, f);
                }
                for p in rest {
                    expr(&p.start, f);
                    if let Some(l) = p.count() {
                        expr(l, f);
                    }
                }
            }
            _ => {}
        }
    }
    fn init(i: &Init, f: &mut dyn FnMut(&Expr)) {
        match i {
            Init::Expr(e) | Init::Fill { value: e, .. } => expr(e, f),
            Init::List { items, .. } => items.iter().for_each(|i| init(i, f)),
        }
    }
    fn block(b: &Block, f: &mut dyn FnMut(&Expr)) {
        for p in &b.proofs {
            expr(&p.expr, f);
        }
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Decl(d) => {
                    if let Some(i) = &d.init {
                        init(i, f);
                    }
                }
                StmtKind::Assign { target, value } => {
                    expr(target, f);
                    expr(value, f);
                }
                StmtKind::AssignList { target, init: i } => {
                    expr(target, f);
                    init(i, f);
                }
                StmtKind::Call(e) | StmtKind::Discard(e) => expr(e, f),
                StmtKind::Return { value, cond } => {
                    value.iter().chain(cond.iter()).for_each(|e| expr(e, f));
                }
                StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                    cond.iter().for_each(|e| expr(e, f));
                }
                StmtKind::Context {
                    each,
                    arms,
                    default,
                    ..
                } => {
                    if let Some(fe) = each {
                        expr(&fe.array, f);
                    }
                    for a in arms {
                        expr(&a.cond, f);
                        block(&a.body, f);
                    }
                    if let Some(d) = default {
                        block(d, f);
                    }
                }
                StmtKind::On {
                    value, branches, ..
                } => {
                    expr(value, f);
                    for b in branches {
                        block(&b.body, f);
                    }
                }
            }
        }
    }
    for item in &program.items {
        match item {
            Item::Decl(d) => {
                if let Some(i) = &d.init {
                    init(i, f);
                }
            }
            Item::Function(func) => {
                for e in func.entry_proofs().chain(&func.ensures) {
                    expr(e, f);
                }
                block(&func.body, f);
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Resolving and typing
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Pending,
    Typing,
    Done,
}

struct FnInfo<'p> {
    ast: &'p Function,
    status: Status,
    /// Imported: only its signature is this program's.
    imported: bool,
}

/// One function's scopes while typing its body.
#[derive(Default)]
struct Frame {
    scopes: Vec<HashMap<String, SymbolId>>,
    contexts: Vec<SymbolId>,
    /// The first `return value`'s type, for a result typed by its returns.
    returned: Option<Type>,
    /// The function's result as its name (and range) gives it.
    result: Option<Type>,
}

struct Typer<'p> {
    table: Table,
    functions: HashMap<SymbolId, FnInfo<'p>>,
    /// Records, by name: their declarations (fields are typed once every
    /// type is known).
    records: Vec<(SymbolId, &'p RecordDecl)>,
    frame: Frame,
    /// The binary32 units (LN-620).
    widths: crate::floats::Widths,
    /// The `range ?` locals (by their names' spans) that a wider value is
    /// stored in, found by an earlier walk (LN-1403, LN-1940), or by the
    /// ranges, and the width they hold.
    wide_calc: HashMap<Span, Width>,
    /// Those found by this walk.
    found_wide: Vec<(Span, Width)>,
    /// The `range ?` locals, by symbol: their names' spans.
    calculated: HashMap<SymbolId, Span>,
}

impl<'p> Typer<'p> {
    fn new(nodes: usize) -> Self {
        Typer {
            table: Table {
                symbols: Vec::new(),
                names: vec![None; nodes],
                types: vec![Type::Unknown; nodes],
                globals: HashMap::new(),
                type_names: HashMap::new(),
                fields: HashMap::new(),
            },
            functions: HashMap::new(),
            records: Vec::new(),
            frame: Frame::default(),
            widths: crate::floats::Widths::default(),
            wide_calc: HashMap::new(),
            found_wide: Vec::new(),
            calculated: HashMap::new(),
        }
    }

    /// The width a declared range needs beyond 64 bits (LN-1403,
    /// LN-1940): the whole numbers it covers are held in it. A range
    /// beyond the widest is refused (L0722) and held in the widest.
    fn wide_range(&self, r: &Option<RangeSpec>) -> Option<Width> {
        let Some(RangeSpec::Bounds { low, high, .. }) = r else {
            return None;
        };
        let need = |e: &Expr| self.fold(e).map_or(0, |v| v.min_width());
        let need = need(low).max(need(high));
        (need > 64).then(|| Width::holding(need).unwrap_or(Width::MAX))
    }

    /// `t` as the declared range `r` holds it (LN-1403).
    fn ranged(&self, t: Type, r: &Option<RangeSpec>) -> Type {
        match self.wide_range(r) {
            Some(w) => widened(t, w),
            None => t,
        }
    }

    /// A store of a value of type `value` into `target` (an assignment): a
    /// `range ?` local that takes a wider value holds as many bits
    /// (LN-1403, LN-1940), and `parse_integer()` stored into a whole number
    /// beyond 64 bits parses as many bits (LN-1571).
    fn stored(&mut self, target: &Expr, want: &Type, value: &'p Expr, got: &Type) {
        if let Some(w) = wide_width(got) {
            let base = match &target.kind {
                ExprKind::Name(n) => Some(n),
                ExprKind::Index { base, .. } => Some(base),
                _ => None,
            };
            if let Some(id) = base.and_then(|n| self.table.symbol_of(n)) {
                if let Some(span) = self.calculated.get(&id) {
                    if wide_width(&self.table.symbols[id as usize].ty) < Some(w) {
                        self.found_wide.push((*span, w));
                    }
                }
            }
        }
        self.parse_wide(want, value);
    }

    /// A value stored straight where a whole number beyond 64 bits is
    /// held (a declaration's value, an assignment, a `return` from such a
    /// function, an argument for such a parameter): `x.parse_integer()`
    /// parses as many bits (LN-1571), and arithmetic is done in as many
    /// (LN-1572, LN-1940), so `big__count_i := a__count_i * b__count_i;`
    /// of two 64-bit numbers can't overflow at 64 bits.
    fn parse_wide(&mut self, want: &Type, value: &'p Expr) {
        let Type::Wide(w) = *want.present() else {
            return;
        };
        // Through the range check the ranges put around it.
        let mut wrappers = Vec::new();
        let mut v = value;
        while let ExprKind::RangeCheck { value: inner, .. } = &v.kind {
            wrappers.push(v);
            v = inner;
        }
        if let ExprKind::MethodCall { method, .. } = &v.kind {
            if Method::find(&method.norm) == Some(Method::ParseInteger) {
                for e in wrappers.into_iter().chain(std::iter::once(v)) {
                    self.set_ty(e, Type::Nullable(Box::new(Type::Wide(w))));
                }
                return;
            }
        }
        if self.widen_arithmetic(v, w) {
            for e in wrappers {
                let t = widened(self.table.ty(e).clone(), w);
                self.set_ty(e, t);
            }
        }
    }

    /// Arithmetic whose result is stored where `w` bits are held, done in
    /// `w` bits (LN-1572, LN-1940): `+`, `-`, `*`, `/`, `rem`, `mod`,
    /// negation and a unit conversion of whole numbers, and the same
    /// operations among their operands, all the way down (`big := (a * b)
    /// + c;` multiplies in `w` bits too), as Ada's universal integer
    /// arithmetic is exact; not into a call's arguments, which are typed
    /// where they stand. An operation already wider stays as wide.
    /// Whether `e` is now one done in at least `w` bits.
    fn widen_arithmetic(&mut self, e: &Expr, w: Width) -> bool {
        let whole = matches!(self.table.ty(e), Type::Whole | Type::Wide(_));
        let to = match self.table.ty(e) {
            Type::Wide(v) => Type::Wide((*v).max(w)),
            _ => Type::Wide(w),
        };
        match &e.kind {
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) | BinOp::Rem | BinOp::Mod,
                lhs,
                rhs,
            } if whole => {
                self.widen_arithmetic(lhs, w);
                self.widen_arithmetic(rhs, w);
                self.set_ty(e, to);
                true
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } if whole => {
                self.widen_arithmetic(operand, w);
                self.set_ty(e, to);
                true
            }
            ExprKind::Convert { value, .. } if whole => {
                self.widen_arithmetic(value, w);
                self.set_ty(e, to);
                true
            }
            _ => false,
        }
    }

    /// The arguments of a call of a routine of this program (`id`) that
    /// go to a whole-number parameter beyond 64 bits: stored straight
    /// there (LN-1572).
    fn wide_arguments(&mut self, id: SymbolId, args: impl IntoIterator<Item = &'p Expr>) {
        let Some(f) = self.functions.get(&id).map(|i| i.ast) else {
            return;
        };
        for (p, a) in f.params.iter().zip(args) {
            if let (true, Some(w)) = (p.dims.is_empty(), self.wide_range(&p.range)) {
                self.parse_wide(&Type::Wide(w), a);
            }
        }
    }

    fn add(&mut self, name: &Name, kind: SymKind, ty: Type, global: bool) -> SymbolId {
        let id = self.table.symbols.len() as SymbolId;
        self.table.symbols.push(Symbol {
            norm: name.norm.clone(),
            text: name.text.clone(),
            kind,
            ty,
            global,
            span: name.span,
            owner: None,
            value: None,
        });
        self.bind(name, id);
        id
    }

    fn bind(&mut self, name: &Name, id: SymbolId) {
        if let Some(slot) = self.table.names.get_mut(name.id.index()) {
            if name.id != NodeId::NONE {
                *slot = Some(id);
            }
        }
    }

    fn set_ty(&mut self, e: &Expr, ty: Type) -> Type {
        if e.id != NodeId::NONE {
            if let Some(slot) = self.table.types.get_mut(e.id.index()) {
                *slot = ty.clone();
            }
        }
        ty
    }

    // ----- declarations of the whole program --------------------------------

    fn program(&mut self, program: &'p Program) {
        let imported: Vec<&'p Item> = program.imported.iter().map(|i| &i.item).collect();
        let all: Vec<(&'p Item, bool)> = imported
            .iter()
            .map(|i| (*i, true))
            .chain(program.items.iter().map(|i| (i, false)))
            .collect();
        // Types first: their names, then choice members.
        for &(item, _) in &all {
            match item {
                Item::Record(r) => {
                    if !self.table.type_names.contains_key(&r.name.norm) {
                        let id = self.add(
                            &r.name,
                            SymKind::Record,
                            Type::Record(Rc::from(r.name.norm.as_str())),
                            true,
                        );
                        self.table.type_names.insert(r.name.norm.clone(), id);
                        self.records.push((id, r));
                    }
                }
                Item::Choice(c) => {
                    if self.table.type_names.contains_key(&c.name.norm) {
                        continue;
                    }
                    let ty = Type::Choice(Rc::from(c.name.norm.as_str()));
                    let id = self.add(&c.name, SymKind::Choice, ty.clone(), true);
                    self.table.type_names.insert(c.name.norm.clone(), id);
                    for (k, m) in c.members.iter().enumerate() {
                        let mid =
                            self.add(m, SymKind::Member { position: k as u32 }, ty.clone(), true);
                        self.table.symbols[mid as usize].owner = Some(id);
                        self.table.globals.entry(m.norm.clone()).or_insert(mid);
                    }
                }
                _ => {}
            }
        }
        // Built-ins, then the program's functions and module-level values.
        for b in builtins::ALL {
            let id = self.table.symbols.len() as SymbolId;
            self.table.symbols.push(Symbol {
                norm: b.name.to_string(),
                text: b.name.to_string(),
                kind: SymKind::Builtin,
                ty: Type::Unknown,
                global: true,
                span: Span::default(),
                owner: None,
                value: None,
            });
            self.table.globals.insert(b.name.to_string(), id);
        }
        for &(item, imported) in &all {
            if let Item::Function(f) = item {
                let id = self.add(
                    &f.name,
                    SymKind::Function {
                        procedure: f.is_procedure,
                    },
                    Type::Unknown,
                    true,
                );
                self.table.globals.insert(f.name.norm.clone(), id);
                self.functions.insert(
                    id,
                    FnInfo {
                        ast: f,
                        status: Status::Pending,
                        imported,
                    },
                );
            }
        }
        // Named text types' sizes need constants, and constants may need
        // nothing but earlier constants: module-level values in order.
        let mut globals: Vec<(&'p Decl, SymbolId, bool)> = Vec::new();
        for &(item, imported) in &all {
            if let Item::Decl(d) = item {
                let kind = if d.is_const {
                    SymKind::Constant
                } else {
                    SymKind::Variable
                };
                let id = self.add(&d.name, kind, Type::Unknown, true);
                self.table.globals.insert(d.name.norm.clone(), id);
                if d.is_const {
                    if let Some(Init::Expr(e)) = &d.init {
                        let v = self.fold(e);
                        self.table.symbols[id as usize].value = v;
                    }
                }
                globals.push((d, id, imported));
            }
        }
        for &(item, _) in &all {
            if let Item::TextType(t) = item {
                if self.table.type_names.contains_key(&t.name.norm) {
                    continue;
                }
                let n = self.fold(&t.size).and_then(|v| u64::try_from(v).ok());
                let dim = n.map_or(Dim::Dynamic, Dim::Fixed);
                let id = self.add(&t.name, SymKind::TextType, Type::Text(dim), true);
                self.table.type_names.insert(t.name.norm.clone(), id);
                self.expr(&t.size);
            }
        }
        // Record fields, now that every type's name is known.
        for (rid, r) in std::mem::take(&mut self.records) {
            let mut ids = Vec::new();
            for (k, f) in r.fields.iter().enumerate() {
                let dims: Vec<Dim> = f.dims.iter().map(|d| self.dim(d)).collect();
                let ty = self
                    .name_type(&f.name.norm, dims, &None)
                    .unwrap_or(Type::Unknown);
                let ty = self.ranged(ty, &f.range);
                let id = self.add(&f.name, SymKind::Field { position: k as u32 }, ty, true);
                self.table.symbols[id as usize].owner = Some(rid);
                ids.push(id);
                for d in &f.dims {
                    self.expr(d);
                }
                self.range(&f.range);
            }
            self.table.fields.insert(rid, ids);
        }
        // Module-level values: their types, from their names or values.
        for (d, id, imported) in globals {
            let dims: Vec<Dim> = d.dims.iter().map(|x| self.dim(x)).collect();
            let named = self
                .name_type(&d.name.norm, dims.clone(), &d.order)
                .map(|t| self.ranged(t, &d.range));
            // A constant beyond 64 bits (LN-1403): as wide as its value.
            let named = match (named, d.is_const, self.wide_value(id)) {
                (Some(t), true, Some(w)) => Some(widened(t, w)),
                (t, _, _) => t,
            };
            if let Some(t) = &named {
                self.table.symbols[id as usize].ty = t.clone();
            }
            for x in &d.dims {
                self.expr(x);
            }
            self.range(&d.range);
            if imported && named.is_some() {
                continue;
            }
            let value = d.init.as_ref().map(|i| self.init(i));
            if let (Some(t), Some(Init::Expr(e))) = (&named, &d.init) {
                self.parse_wide(t, e);
            }
            if let (Some(t), Some(v), true) = (&named, &value, d.is_const) {
                // A constant array with an item beyond 64 bits (LN-1403).
                if let Some(w) = wide_width(v).filter(|w| wide_width(t) < Some(*w)) {
                    self.table.symbols[id as usize].ty = widened(t.clone(), w);
                }
            }
            if named.is_none() {
                let t = value.map_or(Type::Unknown, |v| v.array(dims));
                self.table.symbols[id as usize].ty = t;
            }
        }
        // Every function's body (a call may have typed one already).
        let ids: Vec<SymbolId> = {
            let mut v: Vec<SymbolId> = self.functions.keys().copied().collect();
            v.sort_unstable();
            v
        };
        for id in ids {
            if !self.functions[&id].imported {
                self.function(id);
            }
        }
    }

    /// A function's result type: from its name (and the sizes worked out
    /// from its `return`s, `sizes.rs`), or, for an array whose sizes are
    /// known only when the program runs, from its first `return`.
    fn function(&mut self, id: SymbolId) -> Type {
        let Some(info) = self.functions.get(&id) else {
            return Type::Unknown;
        };
        match info.status {
            Status::Done => return self.table.symbols[id as usize].ty.clone(),
            // A recursive call (R5, LN-065): the type its name gives,
            // known before the body (an array sized only by its
            // `return`s is known after, so it is unknown here).
            Status::Typing => return self.table.symbols[id as usize].ty.clone(),
            Status::Pending => {}
        }
        let (f, imported) = (info.ast, info.imported);
        self.functions.get_mut(&id).expect("listed").status = Status::Typing;
        let saved = std::mem::take(&mut self.frame);
        self.frame.scopes.push(HashMap::new());
        let mut params = Vec::new();
        for p in &f.params {
            let dims: Vec<Dim> = p
                .dims
                .iter()
                .map(|d| d.as_ref().map_or(Dim::Dynamic, |d| self.dim(d)))
                .collect();
            let ty = self
                .name_type(&p.name.norm, dims, &p.order)
                .unwrap_or(Type::Whole);
            let ty = self.ranged(ty, &p.range);
            params.push(ty.clone());
            let pid = self.add(&p.name, SymKind::Param, ty, false);
            self.declare(&p.name.norm, pid);
            for d in p.dims.iter().flatten() {
                self.expr(d);
            }
            self.range(&p.range);
        }
        self.range(&f.result_range);
        let named = if f.result.is_none() {
            Some(Type::Void)
        } else {
            let dims = f
                .result_dims
                .as_ref()
                .map(|ds| ds.iter().map(|d| self.dim(d)).collect::<Vec<_>>());
            match (dims, self.unit_type_of(&f.name.norm, &f.result_order)) {
                (Some(dims), Some(t)) => Some(self.with_dims(&f.name.norm, t, dims)),
                (None, Some(t)) => Some(t),
                _ => None,
            }
            .map(|t| self.ranged(t, &f.result_range))
        };
        for d in f.result_dims.iter().flatten() {
            self.expr(d);
        }
        // A result typed by its name is known before the body, so a
        // recursive call inside it has its type and doesn't loop.
        if let Some(t) = &named {
            self.table.symbols[id as usize].ty = t.clone();
        }
        self.frame.result.clone_from(&named);
        if !imported {
            for c in f.entry_proofs() {
                self.expr(c);
            }
            self.block(&f.body);
        }
        let returned = self.frame.returned.take();
        let ty = match (&named, returned) {
            // An array the name can't size (`f__count_i` giving `[n]`
            // counts, text whose length is known when it runs).
            (Some(t), Some(r)) if f.result_dims.is_none() && r.rank() > 0 && t.rank() == 0 => r,
            // Text whose capacity only its `return`s give.
            (Some(Type::Text(Dim::Dynamic)), Some(r @ Type::Text(_)))
                if f.result_dims.is_none() =>
            {
                r
            }
            (Some(Type::Array(e, d)), Some(r))
                if f.result_dims.is_none() && d.iter().all(|x| *x == Dim::Dynamic) =>
            {
                match r {
                    Type::Array(re, rd) if re == *e && rd.len() == d.len() => Type::Array(re, rd),
                    _ => Type::Array(e.clone(), d.clone()),
                }
            }
            (Some(t), _) => t.clone(),
            (None, Some(r)) => r,
            (None, None) => Type::Unknown,
        };
        self.table.symbols[id as usize].ty = ty.clone();
        // `ensures` names the result by the function's name.
        if !imported && !f.ensures.is_empty() {
            self.frame.scopes.push(HashMap::new());
            if let Some(r) = &f.result {
                let rid = self.add(r, SymKind::Result, ty.clone(), false);
                self.declare(&r.norm, rid);
            }
            for c in &f.ensures {
                self.expr(c);
            }
            self.frame.scopes.pop();
        }
        self.frame = saved;
        self.functions.get_mut(&id).expect("listed").status = Status::Done;
        let _ = params;
        ty
    }

    // ----- names and their types --------------------------------------------

    fn declare(&mut self, norm: &str, id: SymbolId) {
        if let Some(s) = self.frame.scopes.last_mut() {
            s.insert(norm.to_string(), id);
        }
    }

    /// The value `norm` names here: a local, a parameter, a module-level
    /// value, a member, a function, or a built-in.
    fn lookup(&self, norm: &str) -> Option<SymbolId> {
        for s in self.frame.scopes.iter().rev() {
            if let Some(&id) = s.get(norm) {
                return Some(id);
            }
        }
        self.table.globals.get(norm).copied()
    }

    fn resolve(&mut self, name: &Name) -> Option<SymbolId> {
        let id = self.lookup(&name.norm)?;
        self.bind(name, id);
        Some(id)
    }

    /// The enclosing context `name` names.
    fn resolve_context(&mut self, name: &Name) -> Option<SymbolId> {
        let id = self
            .frame
            .contexts
            .iter()
            .rev()
            .copied()
            .find(|&c| self.table.symbols[c as usize].norm == name.norm)?;
        self.bind(name, id);
        Some(id)
    }

    fn value_of(&self, norm: &str) -> Option<crate::semantics::Huge> {
        let id = self.lookup(norm)?;
        let s = &self.table.symbols[id as usize];
        matches!(s.kind, SymKind::Constant)
            .then_some(s.value)
            .flatten()
    }

    fn fold(&self, e: &Expr) -> Option<crate::semantics::Huge> {
        let value_of = |n: &Name| self.value_of(&n.norm);
        crate::check::fold_whole(e, &value_of).and_then(|r| r.ok())
    }

    /// A declared size: known when compiling, or not.
    fn dim(&self, e: &Expr) -> Dim {
        match self
            .fold(e)
            .and_then(|v| v.to_i128())
            .and_then(|v| u64::try_from(v).ok())
        {
            Some(n) => Dim::Fixed(n),
            None => Dim::Dynamic,
        }
    }

    /// The type a unit gives one value (R1, R3): a collection, a named
    /// text type, a record, a choice, a nullable one of those (R82), or a
    /// plain unit.
    fn unit_type(&self, unit: &str) -> Type {
        if let Some((kind, inner)) = names::connection(unit) {
            return Type::Connection(kind, Box::new(self.unit_type(inner)));
        }
        if let Some((kind, inner)) = names::collection(unit) {
            let (item, value) = match kind {
                CollKind::Map => match names::map_parts(inner) {
                    Some((k, v)) => (self.unit_type(k), Some(self.unit_type(v))),
                    None => (Type::Unknown, Some(Type::Unknown)),
                },
                _ => (self.unit_type(inner), None),
            };
            return Type::Collection(Rc::new(Coll {
                kind,
                item,
                value,
                order: None,
                capacity: None,
            }));
        }
        if let Some(&id) = self.table.type_names.get(unit) {
            return self.table.symbols[id as usize].ty.clone();
        }
        if let Some(base) = names::nullable_base(unit) {
            return Type::Nullable(Box::new(self.unit_type(&base)));
        }
        match unit {
            "flag" => Type::Flag,
            "character" => Type::Character,
            "text" => Type::Text(Dim::Dynamic),
            "bits8" => Type::Bits(8),
            "bits16" => Type::Bits(16),
            "bits32" => Type::Bits(32),
            "bits64" => Type::Bits(64),
            "byte" => Type::Byte,
            // A fixed-point value is its stored whole number (LN-108).
            u if u.ends_with("_i") || u.ends_with("_q") => Type::Whole,
            // LN-620: binary32 where the unit's recipe says `float 32`.
            u if u.ends_with("_f") => match self.widths.of_unit(u) {
                Some(crate::floats::Width::B32) => Type::Float32,
                _ => Type::Float,
            },
            _ => Type::Unknown,
        }
    }

    /// The type a name's unit gives it (with a set's order), before any
    /// sizes; `None` for a name without a unit.
    fn unit_type_of(&self, norm: &str, order: &Option<OrderSpec>) -> Option<Type> {
        let unit = names::unit(norm)?;
        Some(match self.unit_type(unit) {
            Type::Collection(c) if order.is_some() => {
                let mut c = (*c).clone();
                c.order = OrderSpec::text(order);
                Type::Collection(Rc::new(c))
            }
            t => t,
        })
    }

    /// `t` (the type a name's unit gives) with the declared sizes `dims`:
    /// a collection's capacity; text's characters (`__text[20__count_i]`); more
    /// dimensions around a named text's characters; the elements of any
    /// other array. A nullable text's `n` is the whole text's; any other
    /// nullable array holds nullable elements.
    fn with_dims(&self, norm: &str, t: Type, dims: Vec<Dim>) -> Type {
        if dims.is_empty() {
            return t;
        }
        let unit = names::unit(norm).unwrap_or("");
        let base_unit = names::nullable_base(unit).unwrap_or_else(|| unit.to_string());
        let plain_text = base_unit == "text";
        // Text's capacity is its last size; more sizes before it are
        // refused (L0243), and typed as an array of texts.
        let text = |dims: Vec<Dim>| {
            let mut dims = dims;
            let cap = dims.pop().unwrap_or(Dim::Dynamic);
            let t = Type::Text(cap);
            if dims.is_empty() {
                t
            } else {
                t.array(dims)
            }
        };
        match t {
            Type::Collection(c) => {
                let mut c = (*c).clone();
                c.capacity = match dims.first() {
                    Some(Dim::Fixed(n)) => Some(*n),
                    _ => None,
                };
                Type::Collection(Rc::new(c))
            }
            Type::Nullable(_) if plain_text => Type::Nullable(Box::new(text(dims))),
            _ if plain_text => text(dims),
            t => t.array(dims),
        }
    }

    /// The type of a declared name with `dims` (and a set's `order`).
    fn name_type(&self, norm: &str, dims: Vec<Dim>, order: &Option<OrderSpec>) -> Option<Type> {
        let t = self.unit_type_of(norm, order)?;
        Some(self.with_dims(norm, t, dims))
    }

    // ----- statements -------------------------------------------------------

    fn range(&mut self, r: &'p Option<RangeSpec>) {
        if let Some(RangeSpec::Bounds { low, high, .. }) = r {
            self.expr(low);
            self.expr(high);
        }
    }

    fn block(&mut self, b: &'p Block) {
        self.frame.scopes.push(HashMap::new());
        // A loop's proof lines see what is in scope where its block starts.
        for p in b.loop_proofs() {
            self.expr(&p.expr);
        }
        for s in &b.stmts {
            self.stmt(s);
            // A variable's predicate sees the variable (LN-546).
            if let StmtKind::Decl(d) = &s.kind {
                for p in b.predicates_of(d) {
                    self.expr(&p.expr);
                }
            }
        }
        self.frame.scopes.pop();
    }

    /// The type an initializer gives: a value, `{ all := v }` (one element),
    /// or a list (its first item, one dimension more).
    fn init(&mut self, i: &'p Init) -> Type {
        match i {
            Init::Expr(e) => self.expr(e),
            Init::Fill { value, .. } => self.expr(value),
            Init::List { items, .. } => {
                let mut first = None;
                let mut wide = None;
                for it in items {
                    let t = self.init(it);
                    wide = wide.max(wide_width(&t));
                    first.get_or_insert(t);
                }
                // A list with an item beyond 64 bits holds as many as its
                // widest (LN-1403).
                if let Some(w) = wide {
                    first = first.map(|t| widened(t, w));
                }
                let n = items.len() as u64;
                match first {
                    Some(t) => t.array(vec![Dim::Fixed(n)]),
                    None => Type::Unknown,
                }
            }
        }
    }

    /// A local declaration: its value is typed before its name exists.
    fn decl(&mut self, d: &'p Decl) {
        for x in &d.dims {
            self.expr(x);
        }
        self.range(&d.range);
        let dims: Vec<Dim> = d.dims.iter().map(|x| self.dim(x)).collect();
        let value = d.init.as_ref().map(|i| (self.init(i), i));
        let calculated = matches!(d.range, Some(RangeSpec::Calculated { .. }));
        let named = self
            .name_type(&d.name.norm, dims.clone(), &d.order)
            .map(|t| self.ranged(t, &d.range))
            .map(|t| {
                // Beyond 64 bits (LN-1403, LN-1940): a constant or a `range
                // ?` local whose value is, or a `range ?` local a later
                // store or its calculated range makes one.
                let from_value = if d.is_const || calculated {
                    value.as_ref().and_then(|(v, _)| wide_width(v))
                } else {
                    None
                };
                let later = if calculated {
                    self.wide_calc.get(&d.name.span).copied()
                } else {
                    None
                };
                match from_value.max(later) {
                    Some(w) => widened(t, w),
                    None => t,
                }
            });
        if let (Some(t), Some((_, Init::Expr(e)))) = (&named, &value) {
            self.parse_wide(t, e);
        }
        let ty = match named {
            Some(t) => t,
            None => match value {
                // A name without a unit takes its value's type.
                Some((t, Init::Fill { .. })) => t.array(dims),
                Some((t, Init::List { .. })) if !dims.is_empty() => match t {
                    Type::Array(e, _) => Type::Array(e, dims),
                    t => t,
                },
                Some((t, Init::Expr(_))) if !dims.is_empty() && t.rank() == 0 => t.array(dims),
                Some((t, _)) => t,
                None => Type::Unknown,
            },
        };
        let kind = if d.is_const {
            SymKind::Constant
        } else {
            SymKind::Variable
        };
        if calculated && wide_width(&ty) < Some(Width::MAX) {
            // Its name's span, so a later wider store finds it.
            let id = self.table.symbols.len() as SymbolId;
            self.calculated.insert(id, d.name.span);
        }
        let id = self.add(&d.name, kind, ty, false);
        if d.is_const {
            if let Some(Init::Expr(e)) = &d.init {
                let v = self.fold(e);
                self.table.symbols[id as usize].value = v;
            }
        }
        self.declare(&d.name.norm, id);
    }

    /// The width a module-level constant's folded value needs beyond 64
    /// bits (LN-1403, LN-1940).
    fn wide_value(&self, id: SymbolId) -> Option<Width> {
        match whole_type(self.table.symbols[id as usize].value?) {
            Type::Wide(w) => Some(w),
            _ => None,
        }
    }

    fn context(&mut self, name: &Name, end: &Name) -> SymbolId {
        let id = self.add(name, SymKind::Context, Type::Void, false);
        self.bind(end, id);
        self.frame.contexts.push(id);
        id
    }

    fn stmt(&mut self, s: &'p Stmt) {
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => {
                let want = self.expr(target);
                let got = self.expr(value);
                self.stored(target, &want, value, &got);
            }
            StmtKind::AssignList { target, init } => {
                self.expr(target);
                self.init(init);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => {
                self.expr(e);
            }
            StmtKind::Return { value, cond } => {
                if let Some(v) = value {
                    let mut t = self.expr(v);
                    // `return t.parse_integer();` from a 128-bit result
                    // (LN-1571).
                    if let Some(f) = self.frame.result.clone() {
                        self.parse_wide(&f, v);
                        t = self.table.ty(v).clone();
                    }
                    self.frame.returned = Some(match self.frame.returned.take() {
                        None => t,
                        // Arrays returned in sizes that differ: a size
                        // known only when it runs (LN-452).
                        // Text returned of different capacities: the
                        // largest (LN-195).
                        Some(Type::Text(a)) => match (a, t) {
                            (Dim::Fixed(x), Type::Text(Dim::Fixed(y))) => {
                                Type::Text(Dim::Fixed(x.max(y)))
                            }
                            (_, Type::Text(_)) => Type::Text(Dim::Dynamic),
                            (a, _) => Type::Text(a),
                        },
                        Some(Type::Array(e, d)) => match t {
                            Type::Array(te, td) if te == e && td.len() == d.len() => Type::Array(
                                e,
                                d.iter()
                                    .zip(&td)
                                    .map(|(a, b)| if a == b { *a } else { Dim::Dynamic })
                                    .collect(),
                            ),
                            _ => Type::Array(e, d),
                        },
                        Some(first) => first,
                    });
                }
                if let Some(c) = cond {
                    self.expr(c);
                }
            }
            StmtKind::Leave { target, cond } | StmtKind::Restart { target, cond } => {
                self.resolve_context(target);
                if let Some(c) = cond {
                    self.expr(c);
                }
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                end_name,
            } => {
                // The array is read before the context exists.
                let array = each.as_ref().map(|fe| self.expr(&fe.array));
                self.context(name, end_name);
                for a in arms {
                    self.expr(&a.cond);
                    self.block(&a.body);
                }
                self.frame.scopes.push(HashMap::new());
                if let (Some(fe), Some(array)) = (each, array) {
                    let item = match array.present() {
                        Type::Collection(c) => c.item.clone(),
                        t => t.indexed(1),
                    };
                    let id = self.add(&fe.item, SymKind::Item, item, false);
                    self.declare(&fe.item.norm, id);
                }
                if let Some(d) = default {
                    self.block(d);
                }
                self.frame.scopes.pop();
                self.frame.contexts.pop();
            }
            StmtKind::On {
                name,
                value,
                branches,
                end_name,
            } => {
                self.expr(value);
                self.context(name, end_name);
                for b in branches {
                    for l in &b.labels {
                        if let OnLabel::Member(m) = l {
                            self.resolve(m);
                        }
                    }
                    self.block(&b.body);
                }
                self.frame.contexts.pop();
            }
        }
    }

    // ----- expressions ------------------------------------------------------

    /// The type of `e`, recorded, after typing what is inside it.
    fn expr(&mut self, e: &'p Expr) -> Type {
        // A chain (`a + b + c`) is a tree as deep as it is long: it is typed
        // from its left end in a loop (LN-758).
        if let ExprKind::Binary { .. } = &e.kind {
            let (base, nodes) = e.chain();
            let mut ty = self.expr(base);
            for n in nodes {
                let t = self.binary(n, ty);
                ty = self.set_ty(n, t);
            }
            return ty;
        }
        let ty = self.expr_kind(e);
        self.set_ty(e, ty)
    }

    fn operand(&self, e: &Expr, t: &Type) -> types::Operand {
        let literal = match &e.kind {
            ExprKind::Bits(v) => Some(*v),
            _ => None,
        };
        t.operand(literal)
    }

    /// A binary operator whose left side has the type `l`.
    fn binary(&mut self, e: &'p Expr, l: Type) -> Type {
        let ExprKind::Binary { op, lhs, rhs } = &e.kind else {
            return Type::Unknown;
        };
        let mut r = self.expr(rhs);
        let mut l = l;
        // A one-character literal compared with text is a text of one
        // (LN-195, as it is where text is stored or passed).
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            let one = |e: &Expr| matches!(&e.kind, ExprKind::Str(s) if s.len() == 1);
            if l.is_text() && one(rhs) {
                r = self.set_ty(rhs, Type::Text(Dim::Fixed(1)));
            } else if r.is_text() && one(lhs) {
                l = self.set_ty(lhs, Type::Text(Dim::Fixed(1)));
            }
        }
        // On arrays, element by element, with a single value beside
        // every element (LN-590, LN-591).
        let (le, re) = (elements(&l), elements(&r));
        if crate::arrays::elementwise(*op) && (le.is_some() || re.is_some()) {
            let side = |e: &Expr, t: &Type, el: &Option<(Type, Vec<Dim>)>| match el {
                Some((elem, _)) => elem.operand(None),
                None => self.operand(e, t),
            };
            let (lo, ro) = (side(lhs, &l, &le), side(rhs, &r, &re));
            let dims = le.or(re).map(|(_, d)| d).unwrap_or_default();
            let rule = if matches!(op, BinOp::And | BinOp::Or) {
                types::logic(*op, lo, ro)
            } else {
                types::binary(*op, lo, ro)
            };
            return match rule {
                Ok(o) => o.ty().array(dims),
                Err(_) => Type::Unknown,
            };
        }
        let (lo, ro) = (self.operand(lhs, &l), self.operand(rhs, &r));
        let rule = if matches!(op, BinOp::And | BinOp::Or) {
            types::logic(*op, lo, ro)
        } else {
            types::binary(*op, lo, ro)
        };
        match rule {
            Ok(o) => o.ty(),
            Err(_) => Type::Unknown,
        }
    }

    fn expr_kind(&mut self, e: &'p Expr) -> Type {
        match &e.kind {
            // It never gives a value (`arrays::lower`).
            ExprKind::Stop { .. } => Type::Void,
            // Dimension k is the array's `order[k]` (LN-475).
            ExprKind::Transposed { base, order, .. } => match self.expr(base) {
                Type::Array(elem, dims) if dims.len() == order.len() => {
                    Type::Array(elem, order.iter().map(|&k| dims[k]).collect())
                }
                t => t,
            },
            // A literal beyond 64 bits is as wide as its value needs
            // (LN-1403, LN-1940); its digits may be `2^255`, which only its
            // negation reaches (typed with it, below).
            ExprKind::Int(n) if n.digits.replace('_', "").parse::<i64>().is_err() => {
                match crate::semantics::huge::literal(&n.digits) {
                    Some(v) => whole_type(v),
                    None => Type::Wide(Width::MAX),
                }
            }
            ExprKind::Int(_) | ExprKind::Restarts(_) | ExprKind::First => {
                if let ExprKind::Restarts(n) = &e.kind {
                    self.resolve_context(n);
                }
                Type::Whole
            }
            ExprKind::Bits(_) => Type::Bits(0),
            ExprKind::Bool(_) => Type::Flag,
            // No engine holds a decimal yet (L1012 when it runs).
            ExprKind::Decimal(_) => Type::Unknown,
            ExprKind::Float { single: true, .. } => Type::Float32,
            ExprKind::Float { .. } => Type::Float,
            ExprKind::Str(s) if s.len() == 1 => Type::Character,
            ExprKind::Str(s) => Type::Text(Dim::Fixed(s.len() as u64)),
            ExprKind::Holes { parts, cap } => {
                for h in HolePart::values(parts) {
                    self.expr(h);
                }
                Type::Text(cap.map_or(Dim::Dynamic, |n| Dim::Fixed(n as u64)))
            }
            ExprKind::Null => Type::Null,
            ExprKind::Name(n) => match self.resolve(n) {
                Some(id) => {
                    let s = &self.table.symbols[id as usize];
                    match s.kind {
                        SymKind::Function { .. } | SymKind::Builtin => Type::Unknown,
                        _ => s.ty.clone(),
                    }
                }
                None => Type::Unknown,
            },
            ExprKind::Index { base, indices } => {
                for i in indices {
                    self.expr(i);
                }
                let Some(id) = self.resolve(base) else {
                    return Type::Unknown;
                };
                match self.table.symbols[id as usize].ty.clone() {
                    // `m[key]`: the value, or null if the key is missing.
                    Type::Collection(c) if c.kind == CollKind::Map => {
                        Type::Nullable(Box::new(c.value.clone().unwrap_or(Type::Unknown)))
                    }
                    t => t.present().indexed(indices.len()),
                }
            }
            ExprKind::Call { callee, args } => {
                let arg_types: Vec<Type> = args.iter().map(|a| self.expr(a)).collect();
                let t = self.call(callee, args, &arg_types);
                if let Some(id) = self.table.symbol_of(callee) {
                    self.wide_arguments(id, args);
                }
                t
            }
            ExprKind::Length { base, .. } | ExprKind::DimLength { base, .. } => {
                self.expr(base);
                Type::Whole
            }
            ExprKind::Last { length } => {
                self.expr(length);
                Type::Whole
            }
            ExprKind::Unary { op, operand } => {
                let t = self.expr(operand);
                // `-9_223_372_036_854_775_808`: the smallest 64-bit number,
                // whose digits alone are a 128-bit one; so for the smallest
                // number of each width (LN-1940).
                if let (UnOp::Neg, ExprKind::Int(s)) = (op, &operand.kind) {
                    if let Some(v) = crate::semantics::huge::negative_literal(s) {
                        let t = whole_type(v);
                        self.set_ty(operand, t.clone());
                        return t;
                    }
                }
                // On an array, element by element (LN-590).
                if let Some((elem, dims)) = elements(&t) {
                    return match types::unary(*op, elem.operand(None)) {
                        Ok(o) => o.ty().array(dims),
                        Err(_) => Type::Unknown,
                    };
                }
                match types::unary(*op, self.operand(operand, &t)) {
                    Ok(o) => o.ty(),
                    Err(_) => Type::Unknown,
                }
            }
            // A chain is typed from its left end in a loop (`expr`).
            ExprKind::Binary { .. } => Type::Unknown,
            ExprKind::Field { base, field } => {
                let b = self.expr(base);
                let Type::Record(r) = b.present() else {
                    return Type::Unknown;
                };
                match self.table.field(r, &field.norm) {
                    Some(f) => {
                        self.bind(field, f);
                        self.table.symbols[f as usize].ty.clone()
                    }
                    None => Type::Unknown,
                }
            }
            ExprKind::Element { base, indices } => {
                let b = self.expr(base);
                for i in indices {
                    self.expr(i);
                }
                b.present().indexed(indices.len())
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                let r = self.expr(receiver);
                let mut arg_types = vec![r.clone()];
                for a in args {
                    arg_types.push(self.expr(a));
                }
                // A reduction or `.each` of an array (LN-592, LN-599).
                if let Some((elem, dims)) = elements(&r) {
                    if let Some(red) = crate::arrays::Reduction::find(&method.norm, args.len()) {
                        return reduction_type(red, elem, &dims);
                    }
                    if method.norm == crate::arrays::EACH {
                        let result = match args.first().map(|a| &a.kind) {
                            Some(ExprKind::Name(f)) => match self.resolve(f) {
                                Some(id) => self.callee_type(id),
                                None => Type::Unknown,
                            },
                            _ => Type::Unknown,
                        };
                        return match result {
                            Type::Unknown => Type::Unknown,
                            t => t.array(dims),
                        };
                    }
                }
                if let Some(m) = Method::find(&method.norm) {
                    // LN-476: a type of the language's recipe.
                    if let Some(t) = pattern_result(m) {
                        let ty = match self.table.type_names.get(t) {
                            Some(&r) => self.table.symbols[r as usize].ty.clone(),
                            None => Type::Unknown,
                        };
                        return if t == "pattern_match" {
                            Type::Nullable(Box::new(ty))
                        } else {
                            ty
                        };
                    }
                    return method_type(m, &r);
                }
                if Rounding::from_method(&method.norm).is_some() {
                    // A float rounded is a whole number (LN-202).
                    return match r.present() {
                        Type::Float | Type::Float32 => Type::Whole,
                        _ => r,
                    };
                }
                // `receiver.f(args)` is `f(receiver, args)` (R85).
                match self.resolve(method) {
                    Some(id) => {
                        let t = self.callee_type(id);
                        self.wide_arguments(id, std::iter::once(&**receiver).chain(args));
                        t
                    }
                    None => Type::Unknown,
                }
            }
            ExprKind::RecordLit { ty, fields, .. } => {
                let rec = self.table.type_names.get(&ty.norm).copied();
                if let Some(id) = rec {
                    self.bind(ty, id);
                }
                for f in fields {
                    if let Some(fid) = self.table.field(&ty.norm, &f.name.norm) {
                        self.bind(&f.name, fid);
                    }
                    self.init(&f.init);
                }
                match rec.map(|id| &self.table.symbols[id as usize].kind) {
                    Some(SymKind::Record) => Type::Record(Rc::from(ty.norm.as_str())),
                    _ => Type::Unknown,
                }
            }
            ExprKind::IsNull { value, .. } => {
                self.expr(value);
                Type::Flag
            }
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                let b = self.expr(base);
                self.expr(start);
                if let Some(l) = length {
                    self.expr(l);
                }
                for p in rest {
                    self.expr(&p.start);
                    if let Some(l) = p.count() {
                        self.expr(l);
                    }
                }
                self.view_type(b.present(), start, length.as_deref(), rest)
            }
            ExprKind::Named { .. } => Type::Unknown,
            // A float's change of width (LN-620).
            ExprKind::Convert {
                value,
                width: Some(w),
                ..
            } => {
                let t = self.expr(value);
                match (t.present(), w) {
                    (Type::Float | Type::Float32, crate::floats::Width::B32) => Type::Float32,
                    (Type::Float | Type::Float32, crate::floats::Width::B64) => Type::Float,
                    _ => t,
                }
            }
            // A wide number checked against a narrower range comes out
            // as wide as the range (LN-1403, LN-1940).
            ExprKind::RangeCheck {
                value, low, high, ..
            } => {
                let to = match Width::of_range(*low, *high) {
                    None => Type::Whole,
                    Some(w) => Type::Wide(w.unwrap_or(Width::MAX)),
                };
                let narrow = |t: Type| match (t, &to) {
                    (Type::Wide(v), Type::Wide(w)) if *w < v => to.clone(),
                    (Type::Wide(_), Type::Whole) => Type::Whole,
                    (t, _) => t,
                };
                match self.expr(value) {
                    Type::Nullable(b) => Type::Nullable(Box::new(narrow(*b))),
                    t => narrow(t),
                }
            }
            ExprKind::Convert { value, .. } => self.expr(value),
        }
    }

    /// A view (R84) of an array of type `base`: the first range keeps its
    /// dimension, each later bracket an index (dropped) or a range (kept).
    fn view_type(
        &self,
        base: &Type,
        start: &Expr,
        length: Option<&Expr>,
        rest: &[ViewPart],
    ) -> Type {
        // A view of text is text, as long as the view (LN-195): its end
        // `last` is the last character in use, known when it runs.
        if let Type::Text(_) = base {
            return Type::Text(match length {
                Some(l) => self.dim(l),
                None => Dim::Dynamic,
            });
        }
        let Type::Array(elem, dims) = base else {
            return Type::Unknown;
        };
        let cut = |dim: Dim, start: &Expr, length: Option<&Expr>| -> Dim {
            match length {
                Some(l) => self.dim(l),
                None => match (dim, self.position(start)) {
                    (Dim::Fixed(n), Some(s)) if s <= n => Dim::Fixed(n - s),
                    _ => Dim::Dynamic,
                },
            }
        };
        let mut out = Vec::new();
        let Some(&first) = dims.first() else {
            return Type::Unknown;
        };
        out.push(cut(first, start, length));
        for (k, p) in rest.iter().enumerate() {
            let Some(&d) = dims.get(k + 1) else {
                return Type::Unknown;
            };
            if p.is_range() {
                out.push(cut(d, &p.start, p.count()));
            }
        }
        out.extend(dims.iter().skip(rest.len() + 1));
        Type::Array(elem.clone(), out)
    }

    /// A position known when compiling: `first + k`.
    fn position(&self, e: &Expr) -> Option<u64> {
        match &e.kind {
            ExprKind::First => Some(0),
            ExprKind::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
            } if matches!(lhs.kind, ExprKind::First) => {
                self.fold(rhs).and_then(|v| u64::try_from(v).ok())
            }
            _ => None,
        }
    }

    /// The result of the function or procedure `id`.
    fn callee_type(&mut self, id: SymbolId) -> Type {
        match self.table.symbols[id as usize].kind {
            SymKind::Function { .. } => self.function(id),
            _ => Type::Unknown,
        }
    }

    fn call(&mut self, callee: &Name, args: &[Expr], arg_types: &[Type]) -> Type {
        let Some(id) = self.resolve(callee) else {
            return Type::Unknown;
        };
        if self.table.symbols[id as usize].kind != SymKind::Builtin {
            return self.callee_type(id);
        }
        let norm = callee.norm.as_str();
        if let Some(t) = builtins::typed_result(norm) {
            return match self.table.type_names.get(t) {
                Some(&r) => self.table.symbols[r as usize].ty.clone(),
                None => Type::Unknown,
            };
        }
        match norm {
            "read_file" => Type::Text(Dim::Dynamic),
            // An argument's bytes, exactly as long as it is.
            "argument" => Type::Byte.array(vec![Dim::Dynamic]),
            "file_length" | "argument_count" | "standard_input" => Type::Whole,
            "write_output" | "write_error" | "close_file" => Type::Void,
            // LN-502, LN-509: what a connection carries; nothing; a time.
            "latest" | "received" => match arg_types.first() {
                Some(Type::Connection(_, item)) if norm == "latest" => (**item).clone(),
                Some(Type::Connection(_, item)) => Type::Nullable(item.clone()),
                _ => Type::Unknown,
            },
            "publish" | "send" | "run_until" | "raise" | "overrun" | "watch" | "write_device" => {
                Type::Void
            }
            // A register's bytes, least significant first (LN-561).
            "read_device" => Type::Byte.array(vec![Dim::Dynamic]),
            "release_time" | "clock_time" => Type::Whole,
            "to_byte" => Type::Byte,
            // Two members of one ordered choice (LN-300): one of them.
            "minimum" | "maximum"
                if matches!(arg_types.first().map(Type::present), Some(Type::Choice(_))) =>
            {
                arg_types[0].present().clone()
            }
            "compare" => match self.table.type_names.get("compare_outcome") {
                Some(&r) => self.table.symbols[r as usize].ty.clone(),
                None => Type::Unknown,
            },
            _ => {
                let ops: Vec<types::Operand> = args
                    .iter()
                    .zip(arg_types)
                    .map(|(a, t)| self.operand(a, t))
                    .collect();
                match types::builtin(norm, &ops) {
                    Some(Ok(o)) => o.ty(),
                    _ => Type::Unknown,
                }
            }
        }
    }
}

/// An array that array operations work on (LN-590): its element and its
/// sizes. Text (an array of characters) is text, read and compared whole.
pub fn elements(t: &Type) -> Option<(Type, Vec<Dim>)> {
    match t {
        Type::Array(elem, dims) if !matches!(**elem, Type::Character) && !dims.is_empty() => {
            Some(((**elem).clone(), dims.clone()))
        }
        _ => None,
    }
}

/// Whether an array of these sizes has an element: every size known when
/// compiling, and none 0.
pub fn surely_filled(dims: &[Dim]) -> bool {
    dims.iter().all(|d| matches!(d, Dim::Fixed(n) if *n > 0))
}

/// The type a reduction of an array of `elem` gives (LN-592, LN-593).
pub fn reduction_type(r: crate::arrays::Reduction, elem: Type, dims: &[Dim]) -> Type {
    use crate::arrays::Reduction;
    match r {
        Reduction::Sum if matches!(elem, Type::Wide(_)) => elem,
        Reduction::Sum | Reduction::CountOf => Type::Whole,
        Reduction::AllOf | Reduction::AnyOf => Type::Flag,
        Reduction::Minimum | Reduction::Maximum if surely_filled(dims) => elem,
        Reduction::Minimum | Reduction::Maximum => Type::Nullable(Box::new(elem)),
    }
}

/// The type of a language-provided method's result (R85, R92).
fn method_type(m: Method, receiver: &Type) -> Type {
    let coll = match receiver.present() {
        Type::Collection(c) => Some(c.clone()),
        _ => None,
    };
    let nullable = |t: Type| Type::Nullable(Box::new(t));
    match m {
        Method::Add | Method::WithoutFirst | Method::WithoutLast => receiver.present().clone(),
        Method::First | Method::Last => match coll {
            Some(c) if c.kind == CollKind::Map => {
                nullable(c.value.clone().unwrap_or(Type::Unknown))
            }
            Some(c) => nullable(c.item.clone()),
            None => Type::Unknown,
        },
        Method::IndexOf | Method::Find | Method::FindLast | Method::ParseInteger => {
            nullable(Type::Whole)
        }
        Method::StartsWith
        | Method::Contains
        | Method::MatchesBasic
        | Method::MatchesExtended
        | Method::MatchesCompiled => Type::Flag,
        Method::Dropped => Type::Whole,
        // Typed by their caller, from the language's recipe.
        Method::FindBasic
        | Method::FindExtended
        | Method::FindBacktrackingBasic
        | Method::FindBacktrackingExtended
        | Method::FindCompiled
        | Method::FindBacktrackingCompiled
        | Method::FindCompiledFrom
        | Method::FindBacktrackingCompiledFrom
        | Method::FindCompiledWithin
        | Method::FindBacktrackingCompiledWithin => Type::Unknown,
    }
}

/// The type of the language's recipe a pattern method gives (LN-476).
pub fn pattern_result(m: Method) -> Option<&'static str> {
    match m {
        Method::FindBasic
        | Method::FindExtended
        | Method::FindCompiled
        | Method::FindCompiledFrom
        | Method::FindCompiledWithin => Some("pattern_match"),
        Method::FindBacktrackingBasic
        | Method::FindBacktrackingExtended
        | Method::FindBacktrackingCompiled
        | Method::FindBacktrackingCompiledFrom
        | Method::FindBacktrackingCompiledWithin => Some("backtracked_match"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    /// Every Lane program of the repository (the Advent of Code days, the
    /// coreutils, the showcase examples, and their modules) checks with
    /// every expression typed.
    #[test]
    fn every_project_program_is_fully_typed() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../projects");
        let mut files = Vec::new();
        for dir in [
            "advent-of-code/2015",
            "advent-of-code/2016",
            "advent-of-code/common",
            "coreutils",
            "coreutils/common",
            "examples/ring-buffer-crc",
            "examples/state-machine",
            "examples/project-euler",
            "examples/rosetta-code",
            "examples/benchmarks-game",
            "examples/idle-speed",
        ] {
            // A project published apart (absent here) is skipped.
            let top = dir.split('/').next().unwrap_or(dir);
            if crate::test_projects::project_dir(top).is_none() {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(root.join(dir)) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "lane") {
                    files.push(p);
                }
            }
        }
        files.sort();
        if crate::test_projects::all_present(&crate::test_projects::PROJECTS) {
            assert!(files.len() > 50, "{} programs", files.len());
        }
        for path in files {
            let source = std::fs::read_to_string(&path).unwrap();
            let loaded = crate::project::load(&path, &source).unwrap();
            let errors = loaded
                .diags
                .iter()
                .any(|d| d.severity == crate::diag::Severity::Error);
            assert!(!errors, "{} doesn't check", path.display());
            let p = &loaded.program;
            if let Some(at) = p.typed.first_unknown(p) {
                panic!("{}: no type at {at:?}", path.display());
            }
        }
    }
}
