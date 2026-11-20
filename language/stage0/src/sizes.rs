//! R109: a constant takes its size from its value.
//! `constant HASH__TEXT := md5_hex__text(input__text);` needs no `[32]`
//! when the value's size is known when compiling: a text literal, a list,
//! another array with declared sizes, a row of one, a record field, a view
//! of constant length, or a call to a function whose result has a size
//! known when compiling (its every `return` gives an array of one size).
//! The size is written into the declaration before checking, so the
//! checker, the engines, and native code see `constant HASH__TEXT[32]`.
//! A constant whose value is an array of a size known only when the
//! program runs (a parameter `x[]`, `read_file`, a view to the end) is
//! L0852, which says where the size is lost.
//!
//! Each function's result size is recorded on it (`result_dims`), so a
//! module's functions carry theirs to the programs that import them.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::check::fold_constant;
use crate::diag::Diagnostic;
use crate::names;
use crate::span::Span;

/// One dimension of a size known when compiling.
#[derive(Debug, Clone)]
enum Dim {
    N(i128),
    /// An array indexed by a choice (R102) keeps the choice.
    Choice(Name),
}

/// What is known of a value's size.
#[derive(Debug, Clone)]
enum Shape {
    /// A single value (or one whose shape this pass can't see; the checker
    /// reports anything wrong with it).
    Scalar,
    Sized(Vec<Dim>),
    /// An array whose size is known only when the program runs: why, and
    /// how many dimensions it has.
    Unsized(String, usize),
}

#[derive(Debug, Clone)]
struct Val {
    shape: Shape,
    int: Option<i128>,
}

/// Write the size of every constant declared without one whose value has
/// a size known when compiling; L0852 where the value is an array of a
/// size known only when the program runs.
pub fn infer(program: &mut Program) -> Vec<Diagnostic> {
    let mut p = Pass::default();
    for item in &program.items {
        match item {
            Item::Choice(c) => {
                p.choices.insert(c.name.norm.clone());
            }
            Item::TextType(t) => {
                p.text_types.insert(t.name.norm.clone());
            }
            _ => {}
        }
    }
    for item in &program.items {
        if let Item::Record(r) = item {
            for f in &r.fields {
                let shape = p.declared(&f.dims);
                let entry = p.fields.entry(f.name.norm.clone()).or_insert(shape.clone());
                if !same(entry, &shape) {
                    // Two records disagree: leave it to the checker.
                    *entry = Shape::Scalar;
                }
            }
        }
    }
    for imp in &program.imported {
        match &imp.item {
            Item::Function(f) => {
                let shape = match &f.result_dims {
                    Some(dims) => p.declared(dims),
                    None => Shape::Scalar,
                };
                p.results.insert(f.name.norm.clone(), shape);
            }
            Item::Decl(d) => {
                let v = p.decl_val(d);
                p.globals.insert(d.name.norm.clone(), v);
            }
            _ => {}
        }
    }
    p.functions = program
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Function(f) => Some((f.name.norm.clone(), f.clone())),
            _ => None,
        })
        .collect();
    // Module-level constants, in order, then every function's result,
    // then each function's local constants.
    for item in &mut program.items {
        if let Item::Decl(d) = item {
            p.size_decl(d);
            let v = p.decl_val(d);
            p.globals.insert(d.name.norm.clone(), v);
        }
    }
    let mut names: Vec<String> = p.functions.keys().cloned().collect();
    names.sort();
    for n in names {
        p.result_of(&n);
    }
    for item in &mut program.items {
        if let Item::Function(f) = item {
            f.result_dims = match p.results.get(&f.name.norm) {
                Some(Shape::Sized(dims)) => Some(dims_exprs(dims, f.name.span)),
                _ => None,
            };
            p.scopes = vec![p.params_scope(f)];
            p.sizing = true;
            let mut ignored = Vec::new();
            p.returns(&mut f.body, false, &mut ignored);
            p.sizing = false;
            p.scopes.clear();
        }
    }
    p.diags
}

fn same(a: &Shape, b: &Shape) -> bool {
    match (a, b) {
        (Shape::Scalar, Shape::Scalar) => true,
        (Shape::Sized(x), Shape::Sized(y)) => {
            x.len() == y.len()
                && x.iter().zip(y).all(|p| match p {
                    (Dim::N(a), Dim::N(b)) => a == b,
                    (Dim::Choice(a), Dim::Choice(b)) => a.norm == b.norm,
                    _ => false,
                })
        }
        _ => false,
    }
}

fn dims_exprs(dims: &[Dim], span: Span) -> Vec<Expr> {
    dims.iter()
        .map(|d| match d {
            Dim::N(n) => Expr {
                kind: ExprKind::Int(n.to_string()),
                span,
            },
            Dim::Choice(c) => Expr {
                kind: ExprKind::Name(c.clone()),
                span,
            },
        })
        .collect()
}

fn is_text(norm: &str) -> bool {
    matches!(names::unit(norm), Some("text" | "text_n"))
}

#[derive(Default)]
struct Pass {
    choices: HashSet<String>,
    text_types: HashSet<String>,
    fields: HashMap<String, Shape>,
    globals: HashMap<String, Val>,
    functions: HashMap<String, Function>,
    /// Each function's result, once worked out.
    results: HashMap<String, Shape>,
    in_progress: HashSet<String>,
    scopes: Vec<HashMap<String, Val>>,
    /// Writing sizes and reporting (the last walk), not only working out
    /// a function's result.
    sizing: bool,
    diags: Vec<Diagnostic>,
}

impl Pass {
    fn lookup(&self, norm: &str) -> Option<&Val> {
        self.scopes
            .iter()
            .rev()
            .find_map(|s| s.get(norm))
            .or_else(|| self.globals.get(norm))
    }

    fn int_of(&self, e: &Expr) -> Option<i128> {
        let value_of = |n: &str| self.lookup(n).and_then(|v| v.int);
        fold_constant(e, &value_of)?.ok()
    }

    /// The shape that written sizes declare.
    fn declared(&self, dims: &[Expr]) -> Shape {
        if dims.is_empty() {
            return Shape::Scalar;
        }
        let mut out = Vec::new();
        for d in dims {
            match &d.kind {
                ExprKind::Name(n) if self.choices.contains(&n.norm) => {
                    out.push(Dim::Choice(n.clone()))
                }
                _ => match self.int_of(d) {
                    Some(v) if v > 0 => out.push(Dim::N(v)),
                    // The checker reports a size that isn't constant.
                    _ => return Shape::Scalar,
                },
            }
        }
        Shape::Sized(out)
    }

    fn params_scope(&self, f: &Function) -> HashMap<String, Val> {
        let mut scope = HashMap::new();
        for prm in &f.params {
            let shape = if prm.dims.is_empty() {
                Shape::Scalar
            } else if prm.dims.iter().all(Option::is_some) {
                let dims: Vec<Expr> = prm.dims.iter().flatten().cloned().collect();
                self.declared(&dims)
            } else {
                Shape::Unsized(
                    format!(
                        "`{}` is a parameter written `[]`, so its length comes from the caller",
                        prm.name.text
                    ),
                    prm.dims.len(),
                )
            };
            scope.insert(prm.name.norm.clone(), Val { shape, int: None });
        }
        scope
    }

    /// A declaration's value as later code sees it.
    fn decl_val(&self, d: &Decl) -> Val {
        let int = match (&d.init, d.is_const) {
            (Some(Init::Expr(e)), true) if d.dims.is_empty() => self.int_of(e),
            _ => None,
        };
        Val {
            shape: self.declared(&d.dims),
            int,
        }
    }

    /// Does R109 apply: a constant written without a size, which is not a
    /// collection (a capacity is always written) or a named text type
    /// (its size comes from the type)?
    fn sizeless(&self, d: &Decl) -> bool {
        d.is_const
            && d.dims.is_empty()
            && names::collection_of(&d.name.norm).is_none()
            && !names::unit(&d.name.norm)
                .is_some_and(|u| self.text_types.contains(u.strip_suffix("_n").unwrap_or(u)))
    }

    /// Write the size of a sizeless constant, or report why it can't be.
    fn size_decl(&mut self, d: &mut Decl) {
        if !self.sizeless(d) {
            return;
        }
        let Some(init) = &d.init else {
            return;
        };
        match self.init_shape(init, is_text(&d.name.norm)) {
            Shape::Sized(dims) => d.dims = dims_exprs(&dims, d.name.span),
            Shape::Unsized(why, _) if self.sizing || self.scopes.is_empty() => {
                self.diags.push(
                    Diagnostic::error(
                        "L0852",
                        d.name.span,
                        format!(
                            "the size of `{}` isn't known when compiling: {why}",
                            d.name.text
                        ),
                    )
                    .with_help(format!(
                        "a constant takes its size from a value whose size is known when compiling (R109); otherwise write the size: `constant {}[N] := ...;`",
                        d.name.text
                    )),
                );
            }
            _ => {}
        }
    }

    fn init_shape(&mut self, init: &Init, text: bool) -> Shape {
        match init {
            Init::Expr(e) => self.shape(e, text),
            Init::List { items, keys, .. } => {
                if !keys.is_empty() {
                    return Shape::Unsized(
                        "its items name choice members, so write the choice as its size, as in `[Heading]` (R102)".into(),
                        1,
                    );
                }
                let mut inner: Option<Shape> = None;
                for item in items {
                    let s = self.init_shape(item, text);
                    let next = match (inner.take(), s) {
                        (None, s) => s,
                        (Some(u @ Shape::Unsized(..)), _) | (Some(_), u @ Shape::Unsized(..)) => u,
                        // Text items: the longest one.
                        (Some(Shape::Sized(a)), Shape::Sized(b))
                            if text && a.len() == 1 && b.len() == 1 =>
                        {
                            match (&a[0], &b[0]) {
                                (Dim::N(x), Dim::N(y)) => Shape::Sized(vec![Dim::N(*x.max(y))]),
                                _ => Shape::Sized(a),
                            }
                        }
                        (Some(a), b) if same(&a, &b) => a,
                        (Some(_), _) => {
                            return Shape::Unsized("its items have different sizes".into(), 1)
                        }
                    };
                    inner = Some(next);
                }
                let mut dims = vec![Dim::N(items.len() as i128)];
                match inner {
                    Some(Shape::Sized(inner)) => dims.extend(inner),
                    Some(Shape::Unsized(w, n)) => return Shape::Unsized(w, n + 1),
                    _ => {}
                }
                Shape::Sized(dims)
            }
            Init::Fill { .. } => {
                Shape::Unsized("a fill `{ all ... }` has no length of its own".into(), 1)
            }
        }
    }

    /// The shape of an expression's value.
    fn shape(&mut self, e: &Expr, text: bool) -> Shape {
        let drop = |s: Shape, n: usize| match s {
            Shape::Sized(d) if d.len() > n => Shape::Sized(d[n..].to_vec()),
            Shape::Unsized(w, k) if k > n => Shape::Unsized(w, k - n),
            _ => Shape::Scalar,
        };
        match &e.kind {
            ExprKind::Str(s) if text => Shape::Sized(vec![Dim::N(s.len().max(1) as i128)]),
            ExprKind::Name(n) => self
                .lookup(&n.norm)
                .map_or(Shape::Scalar, |v| v.shape.clone()),
            ExprKind::Index { base, indices } => {
                let s = self
                    .lookup(&base.norm)
                    .map_or(Shape::Scalar, |v| v.shape.clone());
                drop(s, indices.len())
            }
            ExprKind::Element { base, indices } => {
                let s = self.shape(base, false);
                drop(s, indices.len())
            }
            ExprKind::Field { field, .. } => self
                .fields
                .get(&field.norm)
                .cloned()
                .unwrap_or(Shape::Scalar),
            ExprKind::Call { callee, .. } => self.call_shape(callee, text),
            ExprKind::MethodCall { method, .. }
                if self.functions.contains_key(&method.norm)
                    || self.results.contains_key(&method.norm) =>
            {
                self.call_shape(method, text)
            }
            ExprKind::MethodCall { method, .. } if text => Shape::Unsized(
                format!(
                    "`.{}()` gives text whose length is known only when the program runs",
                    method.text
                ),
                1,
            ),
            ExprKind::View { length, .. } => match length {
                Some(l) => match self.int_of(l) {
                    Some(n) if n > 0 => Shape::Sized(vec![Dim::N(n)]),
                    _ => Shape::Unsized(
                        "the view's length is known only when the program runs".into(),
                        1,
                    ),
                },
                None => Shape::Unsized(
                    "a view `for all` runs to the end of its array, which is known only when the program runs".into(),
                    1,
                ),
            },
            _ => Shape::Scalar,
        }
    }

    fn call_shape(&mut self, callee: &Name, text: bool) -> Shape {
        if self.functions.contains_key(&callee.norm) || self.results.contains_key(&callee.norm) {
            return match self.result_of(&callee.norm) {
                Shape::Unsized(why, n) => Shape::Unsized(
                    format!(
                        "`{}` returns an array whose size isn't known when compiling ({why})",
                        callee.text
                    ),
                    n,
                ),
                s => s,
            };
        }
        if text {
            return Shape::Unsized(
                format!(
                    "`{}` gives text whose length is known only when the program runs",
                    callee.text
                ),
                1,
            );
        }
        Shape::Scalar
    }

    /// A function's result: the shape every `return` gives, if they agree.
    fn result_of(&mut self, norm: &str) -> Shape {
        if let Some(s) = self.results.get(norm) {
            return s.clone();
        }
        let Some(f) = self.functions.get(norm).cloned() else {
            return Shape::Scalar;
        };
        if f.result.is_none() || !self.in_progress.insert(norm.to_string()) {
            return Shape::Scalar;
        }
        let saved = std::mem::take(&mut self.scopes);
        let sizing = std::mem::replace(&mut self.sizing, false);
        self.scopes = vec![self.params_scope(&f)];
        let mut body = f.body.clone();
        let mut found: Vec<Shape> = Vec::new();
        self.returns(&mut body, is_text(norm), &mut found);
        self.scopes = saved;
        self.sizing = sizing;
        self.in_progress.remove(norm);
        let shape = match found.split_first() {
            None => Shape::Scalar,
            Some((first, rest)) => {
                if let Some(u) = found.iter().find(|s| matches!(s, Shape::Unsized(..))) {
                    u.clone()
                } else if rest.iter().all(|s| same(first, s)) {
                    first.clone()
                } else if let Shape::Sized(d) = first {
                    Shape::Unsized(
                        "its `return`s give arrays of different sizes".into(),
                        d.len(),
                    )
                } else {
                    Shape::Scalar
                }
            }
        };
        self.results.insert(norm.to_string(), shape.clone());
        shape
    }

    /// Walk a block in order: size and declare its constants, and collect
    /// the shapes its `return`s give.
    fn returns(&mut self, b: &mut Block, text: bool, found: &mut Vec<Shape>) {
        self.scopes.push(HashMap::new());
        for s in &mut b.stmts {
            match &mut s.kind {
                StmtKind::Decl(d) => {
                    self.size_decl(d);
                    let v = self.decl_val(d);
                    self.scopes
                        .last_mut()
                        .expect("scope")
                        .insert(d.name.norm.clone(), v);
                }
                StmtKind::Return { value: Some(v), .. } => {
                    if !matches!(v.kind, ExprKind::Null) {
                        let shape = self.shape(v, text);
                        found.push(shape);
                    }
                }
                StmtKind::Context {
                    arms,
                    default,
                    each,
                    ..
                } => {
                    for arm in arms {
                        self.returns(&mut arm.body, text, found);
                    }
                    if let Some(d) = default {
                        // A for-each's item is an element of its array.
                        self.scopes.push(HashMap::new());
                        if let Some(fe) = each.as_ref() {
                            let item = match self.shape(&fe.array, false) {
                                Shape::Sized(d) if d.len() > 1 => Shape::Sized(d[1..].to_vec()),
                                Shape::Unsized(w, n) if n > 1 => Shape::Unsized(w, n - 1),
                                _ => Shape::Scalar,
                            };
                            self.scopes.last_mut().expect("scope").insert(
                                fe.item.norm.clone(),
                                Val {
                                    shape: item,
                                    int: None,
                                },
                            );
                        }
                        self.returns(d, text, found);
                        self.scopes.pop();
                    }
                }
                StmtKind::On { branches, .. } => {
                    for br in branches {
                        self.returns(&mut br.body, text, found);
                    }
                }
                _ => {}
            }
        }
        self.scopes.pop();
    }
}
