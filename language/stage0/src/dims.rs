//! Named dimensions (R56): an array of two or more dimensions names them,
//! and every index, view, length, and argument says which dimension it
//! means.
//!
//! - **Declarations** name every dimension, one bracket each (LN-1656),
//!   `variable grid__flag[x: 140__count_i][y: 140__count_i] := { all := false };`, as do record
//!   fields and outcome payloads; a parameter leaves the sizes out,
//!   `grid__flag[x:][y:]`. An array of one dimension names none
//!   (`line__text[80__count_i]`, `row__count_i[]`). The parser checks these forms
//!   (L0633, L0635, L0638), and the form before LN-1656, every dimension
//!   in one bracket with commas, is L0221.
//! - **Indices and views** name each dimension they write, one bracket
//!   each, in declaration order, up to the last one written; the rest are
//!   whole: `grid__flag[x: first + 3__count_i][y: first + 5__count_i]` (an element),
//!   `grid__flag[x: all][y: first + 2__count_i]` (a column),
//!   `grid__flag[x: first + 2__count_i .. first + 4__count_i]` (three whole rows). Only
//!   one order is accepted, so each element is written one way and the
//!   brackets read as the declaration does; a different order is L0636,
//!   whose fix-it gives the declared one, and a whole dimension written
//!   at the end is L0823.
//! - **Lengths** name the dimension: `grid__flag.x.capacity()`. A later
//!   dimension's length, and `last` in a later dimension, become a
//!   `DimLength`, read from the array's sizes without indexing a row
//!   (LN-430, LN-433).
//! - **Arguments** name the parameter's dimensions, in its order (L0637),
//!   and so does a whole array assigned to another, or returned. An
//!   argument may instead map its own to them in the call, in any order,
//!   `grid[x is row][y is column]`: a `Transposed`, which turns the array
//!   when the order differs (LN-475; L0639).
//!
//! This pass runs first, before every other check: it checks the names
//! and rewrites each named index into the positional form the rest of the
//! compiler knows (`grid[first + 3__count_i][first + 5__count_i]`, `grid[all][first + 2__count_i]`,
//! a row `grid[first + 2__count_i]` when the whole dimensions come last), so the
//! checker, the engines, and native code are unchanged. Every name it
//! checks is written in the program; the checker's messages show the
//! positions it rewrote with their names again (`show_named`).

use std::cell::RefCell;
use std::collections::HashMap;

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::names;
use crate::span::Span;
use crate::walk::{self, VisitMut};

/// What the pass knows of a value's dimensions.
#[derive(Debug, Clone)]
enum Shape {
    /// Not known here (an unknown name, a built-in's result).
    Unknown,
    /// No dimension or one, which has no name.
    Plain(usize),
    /// Two or more dimensions, with their names in declaration order.
    Named(Vec<Name>),
}

impl Shape {
    fn of_names(names: Vec<Name>) -> Shape {
        if names.len() >= 2 {
            Shape::Named(names)
        } else {
            Shape::Plain(names.len())
        }
    }

    /// The shape of a declaration with `dims` sizes and `names`.
    fn declared(dims: usize, names: &[Name]) -> Shape {
        if dims < 2 {
            Shape::Plain(dims)
        } else if names.len() == dims {
            Shape::Named(names.to_vec())
        } else {
            // Its names are missing or wrong, already reported.
            Shape::Unknown
        }
    }

    /// What is left after `k` dimensions are indexed.
    fn after(&self, k: usize) -> Shape {
        match self {
            Shape::Unknown => Shape::Unknown,
            Shape::Plain(d) => Shape::Plain(d.saturating_sub(k)),
            Shape::Named(n) => Shape::of_names(n.iter().skip(k).cloned().collect()),
        }
    }
}

/// The names as one text: `` `x` and `y` ``, `` `x`, `y`, and `z` ``.
fn listed(names: &[Name]) -> String {
    let words: Vec<String> = names.iter().map(|n| format!("`{}`", n.text)).collect();
    match words.len() {
        0 => String::new(),
        1 => words[0].clone(),
        2 => format!("{} and {}", words[0], words[1]),
        _ => {
            let (last, rest) = words.split_last().expect("three or more");
            format!("{}, and {last}", rest.join(", "))
        }
    }
}

fn same_names(a: &[Name], b: &[Name]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.norm == y.norm)
}

/// A function's parameters and result, as the pass knows them.
#[derive(Debug, Clone)]
struct Signature {
    params: Vec<(String, Shape)>,
    result: Shape,
}

thread_local! {
    /// The dimension each rewritten position belongs to, by the span of
    /// its expression: its name, every name of the array, and which
    /// dimension it is. Messages read it to show a position as written.
    static LABELS: RefCell<HashMap<Span, (usize, Vec<String>)>> = RefCell::new(HashMap::new());
}

/// The names of the dimensions of the array a rewritten named index
/// belongs to, when `first` is its first position (LN-1647).
pub fn names_of(first: &Expr) -> Option<Vec<String>> {
    let (k, all) = LABELS.with(|l| l.borrow().get(&first.span).cloned())?;
    (k == 0).then_some(all)
}

/// Parts written one bracket each (LN-1656), `[y: first + i][x: all]`
/// from `y: first + i` and `x: all`, with the whole dimensions at the end
/// left out, as they are when written (LN-254): `[y: first + i]`. When
/// every part is whole, all are kept (that is L0823's own case).
pub fn one_each(parts: &[String]) -> String {
    let whole = |p: &String| p.ends_with(": all");
    let mut keep = parts.len();
    if !parts.iter().all(whole) {
        while keep > 1 && whole(&parts[keep - 1]) {
            keep -= 1;
        }
    }
    parts[..keep].iter().map(|p| format!("[{p}]")).collect()
}

/// One part of a named index, as written: `x: first + 3__count_i`, `y: all`.
pub fn show_part(p: &NamedPart) -> String {
    let show = crate::units::show;
    match &p.kind {
        NamedKind::Index(e) => format!("{}: {}", p.name.text, show(e)),
        NamedKind::Range(s, l) => format!(
            "{}: {} .. {}",
            p.name.text,
            show(s),
            crate::view_ends::end_text(s, l.as_ref())
        ),
        NamedKind::All(_) => format!("{}: all", p.name.text),
        NamedKind::Rename(to) => format!("{} is {}", p.name.text, to.text),
    }
}

/// The brackets of an index or view this pass rewrote, shown as written
/// (`[x: first + 3__count_i][y: first]`), or `None` for any other: each bracket is
/// a position, or a view's start and length (`Some(None)` runs to the
/// end; `[all]` is a start of `first` with no length).
pub fn show_named(brackets: Vec<(&Expr, Option<Option<&Expr>>)>) -> Option<String> {
    let (first, _) = brackets.first()?;
    let (k, all) = LABELS.with(|l| l.borrow().get(&first.span).cloned())?;
    if k != 0 || brackets.len() > all.len() {
        return None;
    }
    let show = crate::units::show;
    let mut parts = Vec::new();
    for (n, name) in all.iter().enumerate() {
        let part = match brackets.get(n) {
            None => "all".to_string(),
            Some((e, None)) => show(e),
            Some((e, Some(None))) if matches!(e.kind, ExprKind::First) => "all".to_string(),
            Some((e, Some(l))) => format!("{} .. {}", show(e), crate::view_ends::end_text(e, *l)),
        };
        parts.push(format!("{name}: {part}"));
    }
    Some(one_each(&parts))
}

/// Check every named dimension of `program` and rewrite each named index,
/// view, and length into its positional form (see the module comment).
pub fn resolve(program: &mut Program) -> Vec<Diagnostic> {
    LABELS.with(|l| l.borrow_mut().clear());
    let mut r = Resolver::new(program);
    let mut items = std::mem::take(&mut program.items);
    for item in &mut items {
        match item {
            Item::Decl(d) => r.decl(d, true),
            Item::Function(f) => r.function(f),
            _ => {}
        }
    }
    program.items = items;
    r.diags
}

struct Resolver {
    globals: HashMap<String, Shape>,
    scopes: Vec<HashMap<String, Shape>>,
    /// Each record's (and outcome's) fields (payloads), by name.
    records: HashMap<String, HashMap<String, Shape>>,
    functions: HashMap<String, Signature>,
    /// The result of the function being resolved, if it gives an array.
    result: Shape,
    /// The expression being resolved is an argument of a call itself, not
    /// part of one: where `x is row` may stand (LN-475).
    as_argument: bool,
    diags: Vec<Diagnostic>,
}

impl Resolver {
    fn new(program: &Program) -> Resolver {
        let mut r = Resolver {
            globals: HashMap::new(),
            scopes: Vec::new(),
            records: HashMap::new(),
            functions: HashMap::new(),
            result: Shape::Unknown,
            as_argument: false,
            diags: Vec::new(),
        };
        let imported = program.imported.iter().map(|i| &i.item);
        let items: Vec<&Item> = imported.chain(program.items.iter()).collect();
        for item in &items {
            match item {
                Item::Record(rec) => {
                    for f in &rec.fields {
                        r.text_sizes(&f.name, f.dims.len());
                    }
                    let fields = rec
                        .fields
                        .iter()
                        .map(|f| (f.name.norm.clone(), Shape::declared(f.dims.len(), &f.names)))
                        .collect();
                    r.records.insert(rec.name.norm.clone(), fields);
                }
                Item::Outcome(o) => {
                    let payloads = o
                        .members
                        .iter()
                        .flat_map(|m| &m.payloads)
                        .map(|p| (p.name.norm.clone(), Shape::declared(p.dims.len(), &p.names)))
                        .collect();
                    r.records.insert(o.name.norm.clone(), payloads);
                }
                _ => {}
            }
        }
        for item in &items {
            match item {
                Item::Decl(d) => {
                    let shape = r.decl_shape(d);
                    r.globals.insert(d.name.norm.clone(), shape);
                }
                Item::Function(f) => {
                    let sig = Signature {
                        params: f
                            .params
                            .iter()
                            .map(|p| (p.name.text.clone(), Shape::declared(p.dims.len(), &p.names)))
                            .collect(),
                        result: if f.result_names.is_empty() {
                            Shape::Unknown
                        } else {
                            Shape::Named(f.result_names.clone())
                        },
                    };
                    r.functions.insert(f.name.norm.clone(), sig);
                }
                _ => {}
            }
        }
        // A function's result names come from its `return`s; find them
        // before any call reads them.
        for item in &program.items {
            if let Item::Function(f) = item {
                if let Some(names) = r.returned_names(f) {
                    if let Some(sig) = r.functions.get_mut(&f.name.norm) {
                        sig.result = Shape::Named(names);
                    }
                }
            }
        }
        r
    }

    /// The shape a declaration gives its name; a constant written without
    /// sizes takes its value's (R109).
    fn decl_shape(&self, d: &Decl) -> Shape {
        if d.dims.is_empty() {
            if let Some(Init::Expr(e)) = &d.init {
                return match self.shape_of(e) {
                    Shape::Named(n) => Shape::Named(n),
                    Shape::Plain(k) => Shape::Plain(k),
                    Shape::Unknown => Shape::Unknown,
                };
            }
        }
        Shape::declared(d.dims.len(), &d.names)
    }

    /// The names of a function's multi-dimensional result: those of the
    /// first local array or parameter it returns that has them.
    fn returned_names(&self, f: &Function) -> Option<Vec<Name>> {
        let mut locals: HashMap<String, Shape> = HashMap::new();
        for p in &f.params {
            locals.insert(p.name.norm.clone(), Shape::declared(p.dims.len(), &p.names));
        }
        fn collect(b: &Block, locals: &mut HashMap<String, Shape>, returns: &mut Vec<String>) {
            for s in &b.stmts {
                match &s.kind {
                    StmtKind::Decl(d) => {
                        locals.insert(d.name.norm.clone(), Shape::declared(d.dims.len(), &d.names));
                    }
                    StmtKind::Return {
                        value:
                            Some(Expr {
                                kind: ExprKind::Name(n),
                                ..
                            }),
                        ..
                    } => returns.push(n.norm.clone()),
                    StmtKind::Context { arms, default, .. } => {
                        for a in arms {
                            collect(&a.body, locals, returns);
                        }
                        if let Some(d) = default {
                            collect(d, locals, returns);
                        }
                    }
                    StmtKind::On { branches, .. } => {
                        for br in branches {
                            collect(&br.body, locals, returns);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut returns = Vec::new();
        collect(&f.body, &mut locals, &mut returns);
        returns
            .iter()
            .find_map(|n| match locals.get(n).or(self.globals.get(n)) {
                Some(Shape::Named(names)) => Some(names.clone()),
                _ => None,
            })
    }

    fn lookup(&self, norm: &str) -> Shape {
        for scope in self.scopes.iter().rev() {
            if let Some(s) = scope.get(norm) {
                return s.clone();
            }
        }
        self.globals.get(norm).cloned().unwrap_or(Shape::Unknown)
    }

    fn declare(&mut self, norm: &str, shape: Shape) {
        match self.scopes.last_mut() {
            Some(scope) => {
                scope.insert(norm.to_string(), shape);
            }
            None => {
                self.globals.insert(norm.to_string(), shape);
            }
        }
    }

    /// The unit an expression's value has, from the names it is made of
    /// (R1): a record's or outcome's name, for its fields.
    fn unit_of(&self, e: &Expr) -> Option<String> {
        let unit = |n: &str| names::unit(n).map(str::to_string);
        match &e.kind {
            ExprKind::Name(n) => unit(&n.norm),
            ExprKind::Field { field, .. } => unit(&field.norm),
            ExprKind::Index { base, .. } => unit(&base.norm),
            ExprKind::Element { base, .. } | ExprKind::View { base, .. } => self.unit_of(base),
            ExprKind::Named { base, .. } => self.unit_of(base),
            ExprKind::Call { callee, .. } => unit(&callee.norm),
            ExprKind::MethodCall {
                receiver, method, ..
            } => {
                if self.functions.contains_key(&method.norm) {
                    return unit(&method.norm);
                }
                // A collection's first or last item (R92).
                let coll = self.unit_of(receiver)?;
                let (kind, inner) = names::collection(&coll)?;
                match (method.norm.as_str(), kind) {
                    ("first" | "last", names::CollKind::Map) => {
                        names::map_parts(inner).map(|(_, v)| v.to_string())
                    }
                    ("first" | "last", _) => Some(inner.to_string()),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The fields of the record (or outcome) `e` holds.
    fn fields_of(&self, e: &Expr) -> Option<&HashMap<String, Shape>> {
        let unit = self.unit_of(e)?;
        if let Some(f) = self.records.get(&unit) {
            return Some(f);
        }
        let base = names::nullable_base(&unit)?;
        self.records.get(&base)
    }

    /// The dimensions of the value of `e`.
    fn shape_of(&self, e: &Expr) -> Shape {
        match &e.kind {
            ExprKind::Name(n) => self.lookup(&n.norm),
            ExprKind::Field { base, field } => match self.fields_of(base) {
                Some(fields) => fields.get(&field.norm).cloned().unwrap_or(Shape::Unknown),
                None => Shape::Unknown,
            },
            ExprKind::Index { base, indices } => self.lookup(&base.norm).after(indices.len()),
            ExprKind::Element { base, indices } => self.shape_of(base).after(indices.len()),
            ExprKind::Call { callee, .. } => self.result_of(&callee.norm),
            // An array operation has its arrays' shape (LN-590); `.each`
            // its array's (LN-599).
            ExprKind::Binary { op, .. } if crate::arrays::elementwise(*op) => {
                let (base, nodes) = e.chain();
                let mut shape = self.shape_of(base);
                for n in nodes {
                    if let (Shape::Plain(0), ExprKind::Binary { rhs, .. }) = (&shape, &n.kind) {
                        shape = self.shape_of(rhs);
                    }
                }
                shape
            }
            ExprKind::Unary { operand, .. } => self.shape_of(operand),
            ExprKind::MethodCall {
                receiver, method, ..
            } if method.norm == crate::arrays::EACH => self.shape_of(receiver),
            ExprKind::MethodCall { method, .. } => self.result_of(&method.norm),
            ExprKind::Transposed { names, .. } => Shape::of_names(names.clone()),
            ExprKind::View {
                base,
                length: _,
                rest,
                ..
            } => {
                // The array viewed, and the rows indexed before the range.
                let (array, rows) = match &base.kind {
                    ExprKind::Index { base, indices } => (self.lookup(&base.norm), indices.len()),
                    ExprKind::Element { base, indices } => (self.shape_of(base), indices.len()),
                    _ => (self.shape_of(base), 0),
                };
                let total = match &array {
                    Shape::Unknown => return Shape::Unknown,
                    Shape::Plain(d) => *d,
                    Shape::Named(n) => n.len(),
                };
                let mut kept = vec![rows];
                for (m, part) in rest.iter().enumerate() {
                    if part.is_range() {
                        kept.push(rows + 1 + m);
                    }
                }
                kept.extend(rows + 1 + rest.len()..total);
                match array {
                    Shape::Named(n) => {
                        Shape::of_names(kept.iter().filter_map(|&k| n.get(k).cloned()).collect())
                    }
                    _ => Shape::Plain(kept.len()),
                }
            }
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.shape_of(value)
            }
            ExprKind::Named { .. } => Shape::Unknown,
            _ => Shape::Plain(0),
        }
    }

    fn result_of(&self, norm: &str) -> Shape {
        match self.functions.get(norm) {
            Some(sig) => sig.result.clone(),
            None => Shape::Unknown,
        }
    }

    // ------------------------------------------------------------ items

    fn decl(&mut self, d: &mut Decl, module_level: bool) {
        self.text_sizes(&d.name, d.dims.len());
        // A list of texts (`constant WORDS__TEXT := { "ab", "c", };`) is
        // an array of texts, which takes a named text type (LN-231).
        let unit = crate::names::unit(&d.name.norm).unwrap_or("");
        if let (true, Some(Init::List { open, items, .. })) =
            (matches!(unit, "text" | "text_n"), &d.init)
        {
            let base = d.name.text.rsplit_once("__").map_or("name", |(b, _)| b);
            // The text type holds the longest item; a constant takes its
            // size from its list, a variable states it (LN-1453).
            let longest = items
                .iter()
                .filter_map(|i| match i {
                    Init::Expr(Expr {
                        kind: ExprKind::Str(t),
                        ..
                    }) => Some(t.len()),
                    _ => None,
                })
                .max()
                .unwrap_or(8)
                .max(1);
            let array = format!(
                "{base}__{}[{}__count_i]",
                if d.is_const { "WORD" } else { "word" },
                items.len()
            );
            self.diags.push(
                Diagnostic::error(
                    "L0243",
                    *open,
                    format!("`{}` is text, and a list makes an array of texts", d.name.text),
                )
                .with_help(format!(
                    "an array of texts names a text type in a recipe (`type word is text[{longest}__count_i];`, then `{array}`); a grid of characters is a character array (`{base}__character[row: 2__count_i][column: 3__count_i]`) (LN-231)"
                )),
            );
        }
        for e in &mut d.dims {
            self.expr(e);
        }
        if let Some(init) = &mut d.init {
            self.init(init);
        }
        let shape = self.decl_shape(d);
        if d.dims.is_empty() {
            if let Shape::Named(names) = &shape {
                // A constant takes its value's sizes later (R109), and
                // its names now.
                d.names = names.clone();
            }
        } else if let (Shape::Named(want), Some(Init::Expr(value))) = (&shape, &d.init) {
            let have = self.shape_of(value);
            self.matching(want, &have, value.span, &format!("`{}`", d.name.text));
        }
        if module_level {
            self.globals.insert(d.name.norm.clone(), shape);
        } else {
            self.declare(&d.name.norm, shape);
        }
    }

    fn function(&mut self, f: &mut Function) {
        self.scopes.push(HashMap::new());
        for p in &f.params {
            self.text_sizes(&p.name, p.dims.len());
            let shape = Shape::declared(p.dims.len(), &p.names);
            self.declare(&p.name.norm, shape);
        }
        self.result = self.result_of(&f.name.norm);
        if let Shape::Named(names) = &self.result {
            f.result_names = names.clone();
        }
        for e in f
            .requires
            .iter_mut()
            .chain(f.ensures.iter_mut())
            .chain(f.decreases.iter_mut())
            .chain(f.recursion.iter_mut())
        {
            self.expr(e);
        }
        self.block(&mut f.body);
        self.scopes.pop();
        self.result = Shape::Unknown;
    }

    /// L0243: text has one size, its capacity (LN-231). An array of texts
    /// takes a named text type, and a grid of characters is an array of
    /// characters.
    fn text_sizes(&mut self, name: &Name, sizes: usize) {
        let unit = crate::names::unit(&name.norm).unwrap_or("");
        if sizes > 1 && matches!(unit, "text" | "text_n") {
            let base = name.text.rsplit_once("__").map_or("name", |(b, _)| b);
            self.diags.push(
                Diagnostic::error(
                    "L0243",
                    name.span,
                    format!(
                        "`{}` has {sizes} sizes, and text has one, its capacity",
                        name.text
                    ),
                    )
                .with_help(format!(
                    "an array of texts names a text type in a recipe (`type line is text[80__count_i];`, then `{base}__line[100__count_i]`); a grid of characters is a character array (`{base}__character[row: 5__count_i][column: 5__count_i]`) (LN-231)"
                )),
            );
        }
    }

    fn block(&mut self, b: &mut Block) {
        self.scopes.push(HashMap::new());
        let mut proofs = std::mem::take(&mut b.proofs);
        for p in proofs.iter_mut().filter(|p| p.of.is_none()) {
            self.expr(&mut p.expr);
        }
        for s in &mut b.stmts {
            self.stmt(s);
            if let StmtKind::Decl(d) = &s.kind {
                let name = d.name.norm.clone();
                for p in proofs
                    .iter_mut()
                    .filter(|p| p.of.as_ref().is_some_and(|n| n.norm == name))
                {
                    self.expr(&mut p.expr);
                }
            }
        }
        b.proofs = proofs;
        self.scopes.pop();
    }

    fn init(&mut self, init: &mut Init) {
        match init {
            Init::Expr(e) => self.expr(e),
            Init::List { items, .. } => {
                for i in items {
                    self.init(i);
                }
            }
            Init::Fill { value, .. } => self.expr(value),
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Decl(d) => self.decl(d, false),
            StmtKind::Assign { target, value } => {
                self.expr(target);
                self.expr(value);
                if let Shape::Named(want) = self.shape_of(target) {
                    let have = self.shape_of(value);
                    let place = format!("`{}`", crate::units::show(target));
                    self.matching(&want, &have, value.span, &place);
                }
            }
            StmtKind::AssignList { target, init } => {
                self.expr(target);
                self.init(init);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => self.expr(e),
            StmtKind::Return { value, cond } => {
                if let Some(c) = cond {
                    self.expr(c);
                }
                if let Some(v) = value {
                    self.expr(v);
                    if let Shape::Named(want) = self.result.clone() {
                        let have = self.shape_of(v);
                        self.matching(&want, &have, v.span, "the function's result");
                    }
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
                self.scopes.push(HashMap::new());
                if let Some(fe) = each {
                    self.expr(&mut fe.array);
                    // A for-each visits the first dimension: each item
                    // has the rest.
                    let item = self.shape_of(&fe.array).after(1);
                    self.declare(&fe.item.norm, item);
                }
                for arm in arms {
                    self.expr(&mut arm.cond);
                    self.block(&mut arm.body);
                }
                if let Some(d) = default {
                    self.block(d);
                }
                self.scopes.pop();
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

    /// L0637: a whole array stored where other dimensions are named.
    fn matching(&mut self, want: &[Name], have: &Shape, at: Span, place: &str) {
        let Shape::Named(have) = have else { return };
        if same_names(want, have) {
            return;
        }
        let msg = if have.len() == want.len()
            && want.iter().all(|w| have.iter().any(|h| h.norm == w.norm))
        {
            format!(
                "{place} names its dimensions {} in that order, and this array names them {}",
                listed(want),
                listed(have)
            )
        } else {
            format!(
                "{place} names its dimensions {}, and this array names its {}",
                listed(want),
                listed(have)
            )
        };
        self.diags.push(
            Diagnostic::error("L0637", at, format!("{msg} (R56)")).with_help(
                "the names say which dimension is which, so they must match: for an argument, map them in the call (`f(grid[x is row][y is column])`, LN-475), in any order, which turns the array when the order differs; elsewhere, rename the dimensions of one of them",
            ),
        );
    }

    // ------------------------------------------------------ expressions

    fn exprs(&mut self, es: &mut [Expr]) {
        for e in es {
            self.expr(e);
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        let as_argument = std::mem::replace(&mut self.as_argument, false);
        match &mut e.kind {
            ExprKind::Stop { .. } => {}
            ExprKind::Named { .. } => {
                let mut mapped = false;
                if let ExprKind::Named { base, parts } = &mut e.kind {
                    self.expr(base);
                    for p in parts.iter_mut() {
                        for x in p.exprs_mut() {
                            self.expr(x);
                        }
                    }
                    mapped = parts.iter().any(|p| matches!(p.kind, NamedKind::Rename(_)));
                }
                if mapped {
                    self.mapping(e, as_argument);
                } else {
                    self.lower(e);
                }
            }
            ExprKind::Transposed { base, .. } => self.expr(base),
            ExprKind::DimLength { base, .. } => self.expr(base),
            ExprKind::Length { base, used } => {
                // `grid.x.capacity()`: the length of a named dimension.
                let mut visited = false;
                if !*used {
                    if let ExprKind::Field { base: array, field } = &mut base.kind {
                        if !field.norm.contains("__") {
                            self.expr(array);
                            visited = true;
                            if let Shape::Named(names) = self.shape_of(array) {
                                let field = field.clone();
                                let array = (**array).clone();
                                self.dimension_length(e, array, &field, &names);
                                return;
                            }
                        }
                    }
                }
                if !visited {
                    self.expr(base);
                }
                if !*used {
                    if let Shape::Named(names) = self.shape_of(base) {
                        let shown = crate::units::show(base);
                        let choices: Vec<String> = names
                            .iter()
                            .map(|n| format!("`{shown}.{}.capacity()`", n.text))
                            .collect();
                        self.diags.push(
                            Diagnostic::error(
                                "L0633",
                                e.span,
                                format!(
                                    "`{shown}` has {} dimensions: say whose length this is (R56)",
                                    names.len()
                                ),
                            )
                            .with_help(format!("write {}", choices.join(" or "))),
                        );
                    }
                }
            }
            ExprKind::Field { base, field } => {
                self.expr(base);
                if !field.norm.contains("__") {
                    if let Shape::Named(names) = self.shape_of(base) {
                        if names.iter().any(|n| n.norm == field.norm) {
                            let shown = crate::units::show(base);
                            self.diags.push(
                                Diagnostic::error(
                                    "L0634",
                                    field.span,
                                    format!(
                                        "`{shown}.{}` is a dimension, and a dimension has only a length (R56)",
                                        field.text
                                    ),
                                )
                                .with_help(format!("write `{shown}.{}.capacity()`", field.text)),
                            );
                            // Read as its length, so nothing cascades.
                            let base = (**base).clone();
                            e.kind = ExprKind::Length {
                                base: Box::new(base),
                                used: false,
                            };
                        }
                    }
                }
            }
            ExprKind::Index { base, indices } => {
                self.exprs(indices);
                let array = self.lookup(&base.norm);
                let of = Expr {
                    id: crate::ast::NodeId::NONE,
                    span: base.span,
                    kind: ExprKind::Name(base.clone()),
                };
                let brackets: Vec<(&Expr, Option<Option<&Expr>>)> =
                    indices.iter().map(|i| (i, None)).collect();
                self.positional(&array, &of, brackets, e.span);
            }
            ExprKind::Element { base, indices } => {
                self.expr(base);
                self.exprs(indices);
                let array = self.shape_of(base);
                let brackets: Vec<(&Expr, Option<Option<&Expr>>)> =
                    indices.iter().map(|i| (i, None)).collect();
                self.positional(&array, base, brackets, e.span);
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
                for p in rest.iter_mut() {
                    self.expr(&mut p.start);
                    if let Some(Some(l)) = &mut p.length {
                        self.expr(l);
                    }
                }
                // A view of rows `grid[i][first .. first + 2__count_i]` was reported at
                // its rows.
                if !matches!(base.kind, ExprKind::Index { .. } | ExprKind::Element { .. }) {
                    let array = self.shape_of(base);
                    let mut brackets: Vec<(&Expr, Option<Option<&Expr>>)> =
                        vec![(start, Some(length.as_deref()))];
                    for p in rest.iter() {
                        brackets.push((&p.start, p.length.as_ref().map(|l| l.as_ref())));
                    }
                    self.positional(&array, base, brackets, e.span);
                }
            }
            ExprKind::Call { callee, args } => {
                for a in args.iter_mut() {
                    self.as_argument = true;
                    self.expr(a);
                }
                self.align(callee, args, 0);
                let callee = callee.clone();
                self.arguments(&callee, args.iter().collect());
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                self.expr(receiver);
                for a in args.iter_mut() {
                    self.as_argument = true;
                    self.expr(a);
                }
                self.align(method, args, 1);
                let method = method.clone();
                let mut all: Vec<&Expr> = vec![receiver];
                all.extend(args.iter());
                self.arguments(&method, all);
            }
            ExprKind::RecordLit { ty, fields, .. } => {
                for f in fields.iter_mut() {
                    self.init(&mut f.init);
                }
                let shapes = self.records.get(&ty.norm).cloned();
                if let Some(shapes) = shapes {
                    for f in fields.iter() {
                        if let (Some(Shape::Named(want)), Init::Expr(v)) =
                            (shapes.get(&f.name.norm), &f.init)
                        {
                            let have = self.shape_of(v);
                            let place = format!("the field `{}`", f.name.text);
                            self.matching(want, &have, v.span, &place);
                        }
                    }
                }
            }
            ExprKind::Holes { parts, .. } => {
                for h in HolePart::values_mut(parts) {
                    self.expr(h);
                }
            }
            ExprKind::Unary { operand, .. } => self.expr(operand),
            ExprKind::Binary { .. } => e.chain_mut(|n, is_base| {
                if is_base {
                    return self.expr(n);
                }
                let ExprKind::Binary { op, lhs, rhs } = &mut n.kind else {
                    return;
                };
                self.expr(rhs);
                // The arrays of an operator name the same dimensions, in
                // the same order (LN-590).
                // The right side first: in a chain it is one operand, so a
                // chain of single values is never walked again (LN-474).
                if crate::arrays::elementwise(*op) {
                    let have = self.shape_of(rhs);
                    if matches!(have, Shape::Named(_)) {
                        if let Shape::Named(want) = self.shape_of(lhs) {
                            let place = format!("the other array of `{}`", op.symbol());
                            self.matching(&want, &have, rhs.span, &place);
                        }
                    }
                }
            }),
            ExprKind::IsNull { value, .. } => self.expr(value),
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.expr(value)
            }
            // The length a `last` reads is a copy of what is indexed, which
            // may hold a named index of its own (`f(g[row: first, col:
            // first])[last]`): it is lowered too (LN-653).
            ExprKind::Last { length } => self.expr(length),
            ExprKind::Int(_)
            | ExprKind::Bits(_)
            | ExprKind::Bool(_)
            | ExprKind::Decimal(_)
            | ExprKind::Float { .. }
            | ExprKind::Str(_)
            | ExprKind::Name(_)
            | ExprKind::Restarts(_)
            | ExprKind::Null
            | ExprKind::First => {}
        }
    }

    /// Each mapped argument in its parameter's order (LN-475): the mappings
    /// say which dimension is which, so they may be written in any order.
    /// `skip` parameters come before `args` (a method's receiver).
    fn align(&mut self, callee: &Name, args: &mut [Expr], skip: usize) {
        let Some(sig) = self.functions.get(&callee.norm) else {
            return;
        };
        let params: Vec<Shape> = sig
            .params
            .iter()
            .skip(skip)
            .map(|(_, s)| s.clone())
            .collect();
        for (arg, shape) in args.iter_mut().zip(params) {
            let (
                ExprKind::Transposed {
                    order, names, from, ..
                },
                Shape::Named(want),
            ) = (&mut arg.kind, shape)
            else {
                continue;
            };
            let perm: Vec<usize> = want
                .iter()
                .filter_map(|w| names.iter().position(|n| n.norm == w.norm))
                .collect();
            if perm.len() != want.len() || names.len() != want.len() {
                continue;
            }
            *order = perm.iter().map(|&k| order[k]).collect();
            *names = perm.iter().map(|&k| names[k].clone()).collect();
            *from = perm.iter().map(|&k| from[k].clone()).collect();
        }
    }

    /// L0637: each argument names its parameter's dimensions, in order.
    fn arguments(&mut self, callee: &Name, args: Vec<&Expr>) {
        let Some(sig) = self.functions.get(&callee.norm).cloned() else {
            return;
        };
        for (arg, (param, shape)) in args.iter().zip(&sig.params) {
            if let Shape::Named(want) = shape {
                let have = self.shape_of(arg);
                let place = format!("the parameter `{param}` of `{}`", callee.text);
                self.matching(want, &have, arg.span, &place);
            }
        }
    }

    /// L0633: positions written one bracket each (`grid[i][j]`, a row
    /// `grid[i]`, a view `grid[all][first + 2__count_i]`) into an array whose
    /// dimensions are named, with the named form to write.
    fn positional(
        &mut self,
        array: &Shape,
        of: &Expr,
        brackets: Vec<(&Expr, Option<Option<&Expr>>)>,
        at: Span,
    ) {
        let Shape::Named(names) = array else { return };
        let show = crate::units::show;
        // `grid[y][x]` is a row, then a column, as C writes it: named `x`
        // and `y`, the last bracket is `x` (LN-1464).
        let xyz = names.len() > 1
            && names.iter().zip(["x", "y", "z"]).all(|(n, w)| n.norm == w)
            && names.len() <= 3
            && brackets.len() == names.len();
        let parts: Vec<String> = names
            .iter()
            .enumerate()
            .map(|(k, n)| {
                let at = if xyz { names.len() - 1 - k } else { k };
                let part = match brackets.get(at) {
                    None => "all".to_string(),
                    // Each position from an anchor (LN-1456).
                    Some((e, None)) => crate::check::anchored_position(e),
                    Some((e, Some(None))) if matches!(e.kind, ExprKind::First) => "all".into(),
                    Some((e, Some(l))) => {
                        format!("{} .. {}", show(e), crate::view_ends::end_text(e, *l))
                    }
                };
                format!("{}: {part}", n.text)
            })
            .collect();
        self.diags.push(
            Diagnostic::error(
                "L0633",
                at,
                format!(
                    "`{}` names its dimensions, {}, so every position says which it is (R56)",
                    show(of),
                    listed(names)
                ),
            )
            .with_help(format!(
                "write `{}{}`, one bracket per dimension, each named, in declaration order; `all` is a whole dimension, left out at the end",
                show(of),
                one_each(&parts)
            )),
        );
    }

    /// `array.name.capacity()`: the length of the dimension `name`.
    fn dimension_length(&mut self, e: &mut Expr, array: Expr, dim: &Name, names: &[Name]) {
        let Some(k) = names.iter().position(|n| n.norm == dim.norm) else {
            self.diags.push(unknown_dimension(&array, dim, names));
            // Read as the first dimension's, so nothing cascades.
            e.kind = ExprKind::Length {
                base: Box::new(array),
                used: false,
            };
            return;
        };
        e.kind = dim_length(array, k, dim.text.clone());
    }

    /// `grid__count_i[x is column][y is row]` (LN-475): an argument whose
    /// dimensions take the parameter's names, every one, in any order;
    /// written as `Transposed`, whose order says which dimension of the
    /// array each of the value's is (a transpose when not `0, 1, ...`).
    /// Anywhere but an argument, or beside a position or a range, it is
    /// L0639.
    fn mapping(&mut self, e: &mut Expr, as_argument: bool) {
        let ExprKind::Named { base, parts } = std::mem::replace(&mut e.kind, ExprKind::Null) else {
            unreachable!("called on a named index")
        };
        let base = *base;
        let show = crate::units::show;
        // After an error, the array with no names known, so no argument
        // or store reports its names again.
        let restore = |e: &mut Expr, base: Expr, _: Vec<NamedPart>| {
            e.kind = ExprKind::Transposed {
                base: Box::new(base),
                order: Vec::new(),
                names: Vec::new(),
                from: Vec::new(),
            }
        };
        // Beside a position or a range, or anywhere but an argument, a
        // mapping renames the dimensions of a view, in their order
        // (LN-596).
        let all_mapped = parts.iter().all(|p| matches!(p.kind, NamedKind::Rename(_)));
        if !all_mapped || !as_argument {
            return self.renamed_view(e, base, parts, as_argument);
        }
        let Shape::Named(names) = self.shape_of(&base) else {
            self.diags.push(
                Diagnostic::error(
                    "L0639",
                    e.span,
                    format!("`{}` has no named dimensions to map (R56)", show(&base)),
                )
                .with_help("only an array of two or more named dimensions maps them"),
            );
            return restore(e, base, parts);
        };
        let mut order = Vec::new();
        let mut to: Vec<Name> = Vec::new();
        let mut ok = true;
        for p in &parts {
            let NamedKind::Rename(target) = &p.kind else {
                unreachable!("only mappings")
            };
            match names.iter().position(|n| n.norm == p.name.norm) {
                Some(k) if order.contains(&k) => {
                    self.diags.push(Diagnostic::error(
                        "L0635",
                        p.name.span,
                        format!("the dimension `{}` is mapped twice (R56)", p.name.text),
                    ));
                    ok = false;
                }
                Some(k) => order.push(k),
                None => {
                    self.diags.push(unknown_dimension(&base, &p.name, &names));
                    ok = false;
                }
            }
            if to.iter().any(|t| t.norm == target.norm) {
                self.diags.push(Diagnostic::error(
                    "L0635",
                    target.span,
                    format!("two dimensions are mapped to `{}` (R56)", target.text),
                ));
                ok = false;
            }
            to.push(target.clone());
        }
        if ok && order.len() < names.len() {
            let missing: Vec<&Name> = names
                .iter()
                .enumerate()
                .filter(|(k, _)| !order.contains(k))
                .map(|(_, n)| n)
                .collect();
            self.diags.push(
                Diagnostic::error(
                    "L0633",
                    e.span,
                    format!(
                        "`{}` maps some of its dimensions, so it maps every one: {} is missing (R56)",
                        show(&base),
                        listed(&missing.into_iter().cloned().collect::<Vec<_>>())
                    ),
                )
                .with_help("map each dimension to the parameter's name for it, `x is row`"),
            );
            ok = false;
        }
        if !ok {
            return restore(e, base, parts);
        }
        e.kind = ExprKind::Transposed {
            base: Box::new(base),
            order,
            names: to,
            from: parts.into_iter().map(|p| p.name).collect(),
        };
    }

    /// `other__count_i[row is x][col is y]`, or `[row: first + 1 .. first + 2]
    /// [col is y]` (LN-596): a view whose kept dimensions are called by new
    /// names, in the array's own order. Renaming moves no data: it is the
    /// view, as a `Transposed` that keeps the order, so its shape has the
    /// new names. Turning the array (another order) is an argument's alone
    /// (LN-475, L0639).
    fn renamed_view(&mut self, e: &mut Expr, base: Expr, parts: Vec<NamedPart>, as_argument: bool) {
        let show = crate::units::show;
        let span = e.span;
        let Shape::Named(names) = self.shape_of(&base) else {
            self.diags.push(
                Diagnostic::error(
                    "L0639",
                    span,
                    format!("`{}` has no named dimensions to rename (R56)", show(&base)),
                )
                .with_help("only an array of two or more named dimensions renames them"),
            );
            e.kind = ExprKind::Transposed {
                base: Box::new(base),
                order: Vec::new(),
                names: Vec::new(),
                from: Vec::new(),
            };
            return;
        };
        let written: Vec<usize> = parts
            .iter()
            .filter_map(|p| names.iter().position(|n| n.norm == p.name.norm))
            .collect();
        if written.windows(2).any(|w| w[0] > w[1]) && written.len() == parts.len() {
            let what = if as_argument {
                "beside a position or a range"
            } else {
                "outside an argument"
            };
            self.diags.push(
                Diagnostic::error(
                    "L0639",
                    span,
                    format!(
                        "`{}{}` would turn the array, which only an argument does, with every dimension mapped; {what} a view renames its dimensions in their order (R56)",
                        show(&base),
                        parts.iter().map(|p| format!("[{}]", show_part(p))).collect::<String>()
                    ),
                )
                .with_help(format!(
                    "write the dimensions in the order {} declares them, {}",
                    show(&base),
                    listed(&names)
                )),
            );
            // The array with no names known, so nothing reports them again.
            e.kind = ExprKind::Transposed {
                base: Box::new(base),
                order: Vec::new(),
                names: Vec::new(),
                from: Vec::new(),
            };
            return;
        }
        let (parts, ok) = match self.order(&base, &names, parts, span) {
            Ok((mut parts, _)) => {
                // The dimensions after the last one written are whole,
                // and keep their names (LN-1656).
                for n in &names[parts.len()..] {
                    parts.push(NamedPart {
                        name: n.clone(),
                        kind: NamedKind::All(span),
                        span,
                    });
                }
                (parts, true)
            }
            Err(parts) => (parts, false),
        };
        // The kept dimensions, each by its new name or its own.
        let mut kept: Vec<Name> = Vec::new();
        let mut from: Vec<Name> = Vec::new();
        let mut ok = ok;
        for p in &parts {
            let called = match &p.kind {
                NamedKind::Rename(to) => to.clone(),
                NamedKind::All(_) | NamedKind::Range(..) => p.name.clone(),
                NamedKind::Index(_) => continue,
            };
            if ok && kept.iter().any(|k| k.norm == called.norm) {
                self.diags.push(Diagnostic::error(
                    "L0635",
                    called.span,
                    format!("two dimensions are called `{}` (R56)", called.text),
                ));
                ok = false;
            }
            kept.push(called);
            from.push(p.name.clone());
        }
        let whole = parts
            .iter()
            .all(|p| matches!(p.kind, NamedKind::Rename(_) | NamedKind::All(_)));
        let parts: Vec<NamedPart> = parts
            .into_iter()
            .map(|p| match p.kind {
                NamedKind::Rename(_) => NamedPart {
                    kind: NamedKind::All(p.name.span),
                    ..p
                },
                _ => p,
            })
            .collect();
        let view = if whole || !ok {
            base
        } else {
            build(base, parts, Some(names), span)
        };
        if !ok {
            e.kind = ExprKind::Transposed {
                base: Box::new(view),
                order: Vec::new(),
                names: Vec::new(),
                from: Vec::new(),
            };
            return;
        }
        if kept.len() < 2 {
            *e = view;
            e.span = span;
            return;
        }
        e.kind = ExprKind::Transposed {
            base: Box::new(view),
            order: (0..kept.len()).collect(),
            names: kept,
            from,
        };
    }

    /// A named index or view, checked against the array's names and
    /// rewritten into positional form.
    fn lower(&mut self, e: &mut Expr) {
        let ExprKind::Named { base, parts } = std::mem::replace(&mut e.kind, ExprKind::Null) else {
            unreachable!("called on a named index")
        };
        let base = *base;
        let shape = self.shape_of(&base);
        let show = crate::units::show;
        let ordered = match &shape {
            Shape::Named(names) => self.order(&base, names, parts, e.span),
            Shape::Plain(1) => {
                let shown = show(&base);
                let positions: Vec<String> = parts
                    .iter()
                    .map(|p| {
                        let text = show_part(p);
                        text.split_once(": ")
                            .map_or(text.clone(), |(_, v)| v.to_string())
                    })
                    .collect();
                self.diags.push(
                    Diagnostic::error(
                        "L0638",
                        parts[0].name.span,
                        format!("`{shown}` has one dimension, which has no name (R56)"),
                    )
                    .with_help(format!(
                        "write `{shown}[{}]`; only arrays of two or more dimensions name them",
                        positions.join("][")
                    )),
                );
                Err(parts)
            }
            Shape::Plain(_) => Err(parts),
            Shape::Unknown => {
                if !matches!(base.kind, ExprKind::Name(_)) {
                    self.diags.push(
                        Diagnostic::error(
                            "L0634",
                            e.span,
                            format!(
                                "the names of `{}`'s dimensions aren't known here (R56)",
                                show(&base)
                            ),
                        )
                        .with_help(
                            "copy it into a variable declared with its dimensions' names, then index that",
                        ),
                    );
                }
                Err(parts)
            }
        };
        let (parts, names) = match ordered {
            Ok((parts, names)) => (parts, Some(names)),
            Err(parts) => (parts, None),
        };
        *e = build(base, parts, names, e.span);
    }

    /// The parts in the array's declaration order, or `Err` with them as
    /// written after reporting what is missing, unknown, or repeated.
    ///
    /// The dimensions after the last one written are whole and left out
    /// (LN-1656, as LN-254 left out a last `[all]`): `grid[y: first + i]`
    /// is a row, and a whole dimension written at the end,
    /// `grid[y: first + i][x: all]`, is L0823, read as if left out.
    #[allow(clippy::type_complexity)]
    fn order(
        &mut self,
        base: &Expr,
        names: &[Name],
        parts: Vec<NamedPart>,
        at: Span,
    ) -> Result<(Vec<NamedPart>, Vec<Name>), Vec<NamedPart>> {
        let show = crate::units::show;
        let mut ok = true;
        let mut seen: Vec<&NamedPart> = Vec::new();
        for p in &parts {
            if let Some(first) = seen.iter().find(|s| s.name.norm == p.name.norm) {
                self.diags.push(
                    Diagnostic::error(
                        "L0635",
                        p.name.span,
                        format!("the dimension `{}` is named twice (R56)", p.name.text),
                    )
                    .with_help(format!(
                        "each dimension is written once; `{}` was first written as `{}`",
                        first.name.text,
                        show_part(first)
                    )),
                );
                ok = false;
                continue;
            }
            if !names.iter().any(|n| n.norm == p.name.norm) {
                self.diags.push(unknown_dimension(base, &p.name, names));
                ok = false;
            }
            seen.push(p);
        }
        // The dimensions after the last one written, left out whole.
        let written_up_to = names
            .iter()
            .rposition(|n| parts.iter().any(|p| p.name.norm == n.norm))
            .map_or(0, |k| k + 1);
        let missing: Vec<Name> = names
            .iter()
            .enumerate()
            .filter(|(k, n)| !parts.iter().any(|p| p.name.norm == n.norm) && *k < written_up_to)
            .map(|(_, n)| n.clone())
            .collect();
        // Only names missing: read as the fix-it writes it, each `all`.
        let only_missing = ok && !missing.is_empty();
        if !missing.is_empty() && ok {
            let full: Vec<String> = names
                .iter()
                .map(|n| match parts.iter().find(|p| p.name.norm == n.norm) {
                    Some(p) => show_part(p),
                    None => format!("{}: all", n.text),
                })
                .collect();
            self.diags.push(
                Diagnostic::error(
                    "L0633",
                    at,
                    format!(
                        "`{}` has the dimensions {}, and this doesn't name {} (R56)",
                        show(base),
                        listed(names),
                        listed(&missing)
                    ),
                )
                .with_help(format!(
                    "every dimension up to the last one written is named: `{}{}` (`all` is the whole dimension)",
                    show(base),
                    one_each(&full)
                )),
            );
            ok = false;
        }
        if !ok {
            // Read as one position per declared dimension, so nothing
            // cascades: the parts it names (the first of each), and for
            // each it doesn't, `all` when names are only missing (as the
            // fix-it writes them) or else `first`.
            let filled = names
                .iter()
                .take(written_up_to.max(1))
                .map(|n| match parts.iter().find(|p| p.name.norm == n.norm) {
                    Some(p) => p.clone(),
                    None if only_missing => NamedPart {
                        name: n.clone(),
                        kind: NamedKind::All(at),
                        span: at,
                    },
                    None => NamedPart {
                        name: n.clone(),
                        kind: NamedKind::Index(Expr {
                            id: crate::ast::NodeId::NONE,
                            kind: ExprKind::First,
                            span: at,
                        }),
                        span: at,
                    },
                })
                .collect();
            return Err(filled);
        }
        let in_order = parts.iter().zip(names).all(|(p, n)| p.name.norm == n.norm);
        let mut parts = parts;
        if !in_order {
            parts.sort_by_key(|p| names.iter().position(|n| n.norm == p.name.norm));
            let written: Vec<String> = parts.iter().map(show_part).collect();
            self.diags.push(
                Diagnostic::error(
                    "L0636",
                    at,
                    format!(
                        "`{}`'s dimensions are written in the order they are declared, {} (R56)",
                        show(base),
                        listed(names)
                    ),
                )
                .with_help(format!(
                    "write `{}{}`: one order, so each element is written one way",
                    show(base),
                    one_each(&written)
                )),
            );
        }
        if parts.iter().all(|p| matches!(p.kind, NamedKind::All(_))) {
            self.diags.push(
                Diagnostic::error(
                    "L0823",
                    at,
                    "every dimension is whole: this is the array itself",
                )
                .with_help(format!("write `{}`", show(base))),
            );
            // Read as the array itself.
            return Err(Vec::new());
        }
        let mut parts = parts;
        if matches!(parts.last().map(|p| &p.kind), Some(NamedKind::All(_))) {
            // One way to write each view: a whole dimension at the end is
            // left out (LN-254, LN-1656).
            let mut kept = parts.clone();
            while matches!(kept.last().map(|p| &p.kind), Some(NamedKind::All(_))) {
                kept.pop();
            }
            let shown: Vec<String> = kept.iter().map(show_part).collect();
            let whole: Vec<String> = parts[kept.len()..]
                .iter()
                .map(|p| format!("`[{}]`", show_part(p)))
                .collect();
            self.diags.push(
                Diagnostic::error(
                    "L0823",
                    parts[kept.len()].span,
                    format!(
                        "a whole dimension at the end is left out: {} says nothing (R84)",
                        whole.join(" and ")
                    ),
                )
                .with_help(format!(
                    "write `{}{}`: the dimensions after the last one written are whole",
                    show(base),
                    one_each(&shown)
                )),
            );
            parts = kept;
        }
        Ok((parts, names.to_vec()))
    }
}

/// L0634: a dimension the array doesn't have.
fn unknown_dimension(array: &Expr, dim: &Name, names: &[Name]) -> Diagnostic {
    Diagnostic::error(
        "L0634",
        dim.span,
        format!(
            "`{}` has no dimension `{}` (R56)",
            crate::units::show(array),
            dim.text
        ),
    )
    .with_help(format!("its dimensions are {}", listed(names)))
}

/// The length of dimension `k` of `array`. Every row of a dimension has
/// the same length, so no row is indexed: the length is known before any
/// index is, and when an earlier dimension is empty (LN-430, LN-433).
/// `name` is the dimension's, as written, for messages.
fn dim_length(array: Expr, k: usize, name: String) -> ExprKind {
    if k == 0 {
        ExprKind::Length {
            base: Box::new(array),
            used: false,
        }
    } else {
        ExprKind::DimLength {
            base: Box::new(array),
            dim: k,
            name,
        }
    }
}

/// `array` indexed by `indices`: `Index` on a name, `Element` otherwise,
/// as the parser writes them.
fn indexed(array: &Expr, indices: Vec<Expr>, span: Span) -> Expr {
    Expr {
        id: crate::ast::NodeId::NONE,
        span,
        kind: match &array.kind {
            ExprKind::Name(n) => ExprKind::Index {
                base: n.clone(),
                indices,
            },
            _ => ExprKind::Element {
                base: Box::new(array.clone()),
                indices,
            },
        },
    }
}

/// Gives each `last` of a named part (`Last` of the placeholder) the
/// length of its dimension.
struct FillLast<'a> {
    array: &'a Expr,
    dim: usize,
    name: String,
}

impl VisitMut for FillLast<'_> {
    fn expr(&mut self, e: &mut Expr) {
        if let ExprKind::Last { length } = &mut e.kind {
            if matches!(&length.kind, ExprKind::Name(n) if n.norm == DIMENSION_PLACEHOLDER) {
                **length = Expr {
                    id: crate::ast::NodeId::NONE,
                    span: length.span,
                    kind: dim_length(self.array.clone(), self.dim, self.name.clone()),
                };
                return;
            }
        }
        walk::walk_expr(self, e);
    }
}

/// Give each `last` in `e`, a position in dimension `dim` of `array`, the
/// length of that dimension: never a row picked by the earlier positions,
/// which may be outside their own dimensions (LN-430).
fn fill_last(e: &mut Expr, array: &Expr, dim: usize, name: String) {
    FillLast { array, dim, name }.expr(e);
}

/// The positional form of a named index or view whose parts are in
/// declaration order (`names`, when they were checked): a bracket per
/// dimension, with the whole dimensions at the end left out, as the
/// parser builds `grid[i][j]`, `grid[i]`, and `grid[all][first + 2__count_i]`.
fn build(base: Expr, parts: Vec<NamedPart>, names: Option<Vec<Name>>, span: Span) -> Expr {
    let all_names: Vec<String> = match &names {
        Some(n) => n.iter().map(|n| n.text.clone()).collect(),
        None => Vec::new(),
    };
    let mut parts = parts;
    while parts.len() > 1 && matches!(parts.last().map(|p| &p.kind), Some(NamedKind::All(_))) {
        parts.pop();
    }
    let name_of = |k: usize| all_names.get(k).cloned().unwrap_or_default();
    let label = |k: usize, e: &Expr| {
        if !all_names.is_empty() {
            LABELS.with(|l| l.borrow_mut().insert(e.span, (k, all_names.clone())));
        }
    };
    // The positions before the first range.
    let mut indices: Vec<Expr> = Vec::new();
    let mut k = 0;
    let mut iter = parts.into_iter().peekable();
    while let Some(p) = iter.peek() {
        let NamedKind::Index(_) = p.kind else { break };
        let p = iter.next().expect("peeked");
        let NamedKind::Index(mut i) = p.kind else {
            unreachable!("an index")
        };
        fill_last(&mut i, &base, k, name_of(k));
        label(k, &i);
        indices.push(i);
        k += 1;
    }
    let array = if indices.is_empty() {
        base.clone()
    } else {
        indexed(&base, indices.clone(), span)
    };
    let Some(range) = iter.next() else {
        return array;
    };
    let (start, length) = match range.kind {
        NamedKind::Range(mut s, l) => {
            fill_last(&mut s, &base, k, name_of(k));
            (s, l)
        }
        NamedKind::All(at) => (
            Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::First,
                span: at,
            },
            None,
        ),
        NamedKind::Index(_) => unreachable!("indices were taken above"),
        NamedKind::Rename(_) => unreachable!("a mapping is no view (`mapping`)"),
    };
    label(k, &start);
    let mut rest = Vec::new();
    for (m, p) in iter.enumerate() {
        let dim = k + 1 + m;
        let part = match p.kind {
            NamedKind::Index(mut i) => {
                fill_last(&mut i, &base, dim, name_of(dim));
                ViewPart {
                    start: i,
                    length: None,
                }
            }
            NamedKind::Rename(_) => unreachable!("a mapping is no view (`mapping`)"),
            NamedKind::Range(mut s, l) => {
                fill_last(&mut s, &base, dim, name_of(dim));
                ViewPart {
                    start: s,
                    length: Some(l),
                }
            }
            NamedKind::All(at) => ViewPart {
                start: Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::First,
                    span: at,
                },
                length: Some(None),
            },
        };
        label(k + 1 + m, &part.start);
        rest.push(part);
    }
    Expr {
        id: crate::ast::NodeId::NONE,
        span,
        kind: ExprKind::View {
            base: Box::new(array),
            start: Box::new(start),
            length: length.map(Box::new),
            rest,
        },
    }
}
