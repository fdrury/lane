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
use crate::walk::{self, VisitMut};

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
    /// For a whole number: the length of its longest decimal form, from
    /// its value (a constant) or its declared range (LN-253).
    digits: Option<usize>,
    /// For a whole number: the largest size it can have, from its value or
    /// declared range (for a format's conversion, LN-484).
    bound: Option<i128>,
    /// For a constant text written as a literal: how many characters it
    /// holds, its `.used()` (LN-1532).
    used: Option<i128>,
}

/// The longest decimal form of a whole number with no range known: a
/// 64-bit one, `-9223372036854775808` (whole numbers are 64-bit natively).
const WIDEST_DIGITS: usize = 20;

/// The length of `n` in decimal, with its sign.
fn decimal_len(n: i128) -> usize {
    n.to_string().len()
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
                p.text_sizes.insert(t.name.norm.clone(), t.size.clone());
            }
            _ => {}
        }
    }
    for item in &program.items {
        if let Item::Record(r) = item {
            for f in &r.fields {
                p.field_ranges
                    .entry(f.name.norm.clone())
                    .or_default()
                    .push(f.range.clone());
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
            p.fill_holes_init(d);
            p.fold_lengths(d);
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
            for prm in &mut f.params {
                p.fold_range_lengths(&mut prm.range);
            }
            p.fold_range_lengths(&mut f.result_range);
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

/// Writes each `x.capacity()` and `x.used()` it visits that is known when
/// compiling as the number it gives (LN-1532).
struct Lengths<'a>(&'a Pass);

impl VisitMut for Lengths<'_> {
    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        let ExprKind::Length { base, used } = &e.kind else {
            return;
        };
        let ExprKind::Name(n) = &base.kind else {
            return;
        };
        if let Some(v) = self.0.length_of(&n.norm, *used) {
            e.kind = ExprKind::Int(crate::lexer::Num::named(v.to_string(), "count_i"));
        }
    }
}

/// Sets `cap` on each literal with holes it visits.
struct Filler<'a>(&'a Pass);

impl VisitMut for Filler<'_> {
    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        if let ExprKind::Holes { parts, cap } = &mut e.kind {
            *cap = self.0.holes_cap(parts);
        }
    }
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
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Int(n.to_string().into()),
                span,
            },
            Dim::Choice(c) => Expr {
                id: crate::ast::NodeId::NONE,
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
    /// Each record field's declared ranges (one per record declaring it).
    field_ranges: HashMap<String, Vec<Option<RangeSpec>>>,
    /// Each named text type's size, as written (R95).
    text_sizes: HashMap<String, Expr>,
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
        let value_of = |n: &Name| self.lookup(&n.norm).and_then(|v| v.int);
        fold_constant(e, &value_of)?.ok()
    }

    /// The shape that written sizes declare.
    fn declared(&self, dims: &[Expr]) -> Shape {
        if dims.is_empty() {
            return Shape::Scalar;
        }
        if dims.iter().any(Expr::is_view_length) {
            return Shape::Unsized(
                "it holds a view whose length is known only when the program runs".into(),
                dims.len(),
            );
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

    /// The longest decimal form a fixed-point declaration allows (LN-108):
    /// its constant value's, or its range's (written as numbers), at its
    /// delta. `None` if neither is known here.
    fn fixed_digits(
        &self,
        range: &Option<RangeSpec>,
        delta: &Option<Delta>,
        value: Option<&Expr>,
    ) -> Option<usize> {
        let den = crate::fixed::den(delta.as_ref()?).ok()?;
        let len = |e: &Expr| -> Option<usize> {
            Some(crate::fixed::show(crate::fixed::stored(e, den).ok()?, den).len())
        };
        if let Some(v) = value {
            return len(v);
        }
        match range {
            Some(RangeSpec::Bounds { low, high, .. }) => Some(len(low)?.max(len(high)?)),
            _ => None,
        }
    }

    /// The longest decimal form a declared range allows (LN-253).
    fn range_digits(&self, range: &Option<RangeSpec>) -> Option<usize> {
        match range {
            Some(RangeSpec::Bounds { low, high, .. }) => {
                let (lo, hi) = (self.int_of(low)?, self.int_of(high)?);
                Some(decimal_len(lo).max(decimal_len(hi)))
            }
            _ => None,
        }
    }

    /// The largest size a whole number of this range can have.
    fn range_bound(&self, range: &Option<RangeSpec>) -> Option<i128> {
        match range {
            Some(RangeSpec::Bounds { low, high, .. }) => {
                let (lo, hi) = (self.int_of(low)?, self.int_of(high)?);
                Some(lo.checked_abs()?.max(hi.checked_abs()?))
            }
            _ => None,
        }
    }

    /// The longest text a literal with holes gives (LN-253): its
    /// characters, and each hole's longest form. `None` if a hole is text
    /// whose length is known only when the program runs.
    fn holes_cap(&self, parts: &[HolePart]) -> Option<usize> {
        let mut total = 0;
        for p in parts {
            total += match p {
                HolePart::Text(t) => t.len(),
                HolePart::Value(h) => self.hole_len(h)?,
                HolePart::Formatted(h, f) => self.formatted_len(h, f)?,
                HolePart::Fixed(..) => crate::fixed::SHOWN_MAX,
            };
        }
        Some(total)
    }

    /// The longest form of a hole shown with a bakery format (LN-484):
    /// `formats.rs` counts it from the plain form's length.
    fn formatted_len(&self, h: &Expr, hf: &HoleFormat) -> Option<usize> {
        let plain = self.hole_len(h)?;
        let bound = match &h.kind {
            ExprKind::Name(n) => self.lookup(&n.norm).and_then(|v| v.bound),
            _ => None,
        };
        let Some(f) = &hf.format else {
            // No such format: an error the resolver reported (L0340).
            return Some(plain);
        };
        let norm = match &h.kind {
            ExprKind::Name(n) => &n.norm,
            ExprKind::Field { field, .. } => &field.norm,
            _ => return Some(plain),
        };
        let unit = names::unit(norm).unwrap_or("");
        let letter = names::letter(unit);
        Some(if letter == Some('i') {
            crate::formats::whole_len(f, plain, bound, hf.convert)
        } else if letter == Some('f') {
            crate::formats::float_len(f)
        } else {
            crate::formats::text_len(f, plain)
        })
    }

    /// The longest form of one hole's value, at least `null` for a
    /// nullable one, which shows `null` when it is null (LN-1531).
    fn hole_len(&self, h: &Expr) -> Option<usize> {
        let len = self.present_hole_len(h)?;
        let norm = match &h.kind {
            ExprKind::Name(n) => &n.norm,
            ExprKind::Field { field, .. } => &field.norm,
            _ => return Some(len),
        };
        let nullable = names::unit(norm).is_some_and(|u| names::nullable_base(u).is_some());
        Some(if nullable { len.max("null".len()) } else { len })
    }

    /// The longest form of one hole's value when present: a whole
    /// number's from its value or range (else 20 characters, the widest
    /// 64-bit number), a character's 1, and text's its capacity.
    fn present_hole_len(&self, h: &Expr) -> Option<usize> {
        let (norm, val) = match &h.kind {
            ExprKind::Name(n) => (n.norm.clone(), self.lookup(&n.norm).cloned()),
            ExprKind::Field { field, .. } => {
                // A fixed-point field's range is at its delta: the widest
                // form stands (LN-108).
                let digits = self
                    .field_ranges
                    .get(&field.norm)
                    .filter(|_| !crate::fixed::is_fixed_name(&field.norm))
                    .and_then(|rs| {
                        rs.iter()
                            .map(|r| self.range_digits(r))
                            .collect::<Option<Vec<usize>>>()
                            .and_then(|ds| ds.into_iter().max())
                    });
                let bound = self.field_ranges.get(&field.norm).and_then(|rs| {
                    rs.iter()
                        .map(|r| self.range_bound(r))
                        .collect::<Option<Vec<i128>>>()
                        .and_then(|bs| bs.into_iter().max())
                });
                let shape = self
                    .fields
                    .get(&field.norm)
                    .cloned()
                    .unwrap_or(Shape::Scalar);
                (
                    field.norm.clone(),
                    Some(Val {
                        shape,
                        int: None,
                        digits,
                        bound,
                        used: None,
                    }),
                )
            }
            _ => return Some(1),
        };
        let unit = names::unit(&norm).unwrap_or("");
        let base = unit.strip_suffix("_n").unwrap_or(unit);
        if let Some(size) = self.text_sizes.get(base) {
            let dims_none = val
                .as_ref()
                .is_none_or(|v| matches!(v.shape, Shape::Scalar));
            if dims_none {
                return self.int_of(size).map(|n| n.max(1) as usize);
            }
        }
        if base == "text" || base == "character" {
            return match val.map(|v| v.shape) {
                Some(Shape::Sized(d)) => match d.first() {
                    Some(Dim::N(n)) => Some(*n as usize),
                    _ => None,
                },
                Some(Shape::Unsized(..)) => None,
                _ if base == "character" => Some(1),
                _ => None,
            };
        }
        let letter = names::letter(unit);
        if letter == Some('i') {
            return Some(val.and_then(|v| v.digits).unwrap_or(WIDEST_DIGITS));
        }
        // A fixed-point value's exact decimal (`fixed::show`), from its
        // declaration where it is known (`fixed_digits`).
        if letter == Some('q') {
            return Some(
                val.and_then(|v| v.digits)
                    .unwrap_or(crate::fixed::SHOWN_MAX),
            );
        }
        // A float's exact value (`floats::show`).
        if letter == Some('f') {
            return Some(crate::floats::SHOWN_MAX);
        }
        // Anything else is an error the checker reports (L0860).
        Some(1)
    }

    /// Work out the length of every literal with holes in a declaration's
    /// starting value.
    fn fill_holes_init(&self, d: &mut Decl) {
        if let Some(init) = &mut d.init {
            walk::walk_init(&mut Filler(self), init);
        }
    }

    /// Work out the length of every literal with holes that a statement
    /// holds itself (its nested blocks are walked with their own scopes).
    fn fill_holes(&self, s: &mut Stmt) {
        let mut f = Filler(self);
        match &mut s.kind {
            StmtKind::Decl(_) => {}
            StmtKind::Assign { target, value } => {
                f.expr(target);
                f.expr(value);
            }
            StmtKind::AssignList { target, init } => {
                f.expr(target);
                walk::walk_init(&mut f, init);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => f.expr(e),
            StmtKind::Return { value, cond } => {
                for e in value.iter_mut().chain(cond.iter_mut()) {
                    f.expr(e);
                }
            }
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                if let Some(c) = cond {
                    f.expr(c);
                }
            }
            StmtKind::Context { each, arms, .. } => {
                if let Some(fe) = each {
                    f.expr(&mut fe.array);
                }
                for arm in arms {
                    f.expr(&mut arm.cond);
                }
            }
            StmtKind::On { value, .. } => f.expr(value),
        }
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
            let digits = if crate::fixed::is_fixed_name(&prm.name.norm) {
                self.fixed_digits(&prm.range, &prm.delta, None)
            } else {
                self.range_digits(&prm.range)
            };
            let bound = self.range_bound(&prm.range);
            scope.insert(
                prm.name.norm.clone(),
                Val {
                    shape,
                    int: None,
                    digits,
                    bound,
                    used: None,
                },
            );
        }
        scope
    }

    /// A declaration's value as later code sees it.
    fn decl_val(&self, d: &Decl) -> Val {
        let value = match (&d.init, d.is_const) {
            (Some(Init::Expr(e)), true) if d.dims.is_empty() => Some(e),
            _ => None,
        };
        // A fixed-point value is a number of steps of its delta (LN-108).
        if crate::fixed::is_fixed_name(&d.name.norm) {
            let literal = value.filter(|e| crate::fixed::exact(e).is_some());
            return Val {
                shape: self.declared(&d.dims),
                int: None,
                digits: self.fixed_digits(&d.range, &d.delta, literal),
                bound: None,
                used: None,
            };
        }
        let int = value.and_then(|e| self.int_of(e));
        let used = match (&d.init, d.is_const) {
            (
                Some(Init::Expr(Expr {
                    kind: ExprKind::Str(text),
                    ..
                })),
                true,
            ) if is_text(&d.name.norm) => i128::try_from(text.len()).ok(),
            _ => None,
        };
        Val {
            shape: self.declared(&d.dims),
            int,
            digits: int.map(decimal_len).or_else(|| self.range_digits(&d.range)),
            bound: int
                .and_then(i128::checked_abs)
                .or_else(|| self.range_bound(&d.range)),
            used,
        }
    }

    /// What `x.capacity()` (`used` false) or `x.used()` gives, when it is
    /// known when compiling (LN-1532): the capacity of an array or text
    /// of one dimension whose size is, and the characters of a constant
    /// text written as a literal.
    fn length_of(&self, norm: &str, used: bool) -> Option<i128> {
        let v = self.lookup(norm)?;
        if used {
            return v.used;
        }
        match &v.shape {
            Shape::Sized(dims) => match dims.as_slice() {
                [Dim::N(n)] => Some(*n),
                _ => None,
            },
            _ => None,
        }
    }

    /// Write each `x.capacity()` and `x.used()` known when compiling as
    /// its number in a declaration's sizes and range and in a constant's
    /// value (LN-1532), so that every fold of a constant reads it:
    /// `range 0 .. WAYPOINT__TEXT.capacity()`, `row__character[LINE__TEXT.used()]`.
    fn fold_lengths(&self, d: &mut Decl) {
        let mut l = Lengths(self);
        // A size, or a collection's or text's capacity, too.
        for dim in &mut d.dims {
            l.expr(dim);
        }
        if let Some(RangeSpec::Bounds { low, high, .. }) = &mut d.range {
            l.expr(low);
            l.expr(high);
        }
        if d.is_const && d.dims.is_empty() {
            if let Some(Init::Expr(e)) = &mut d.init {
                l.expr(e);
            }
        }
    }

    /// The same in a range written for a parameter or a result.
    fn fold_range_lengths(&self, range: &mut Option<RangeSpec>) {
        if let Some(RangeSpec::Bounds { low, high, .. }) = range {
            let mut l = Lengths(self);
            l.expr(low);
            l.expr(high);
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
        // A local constant whose value is a view holds the view (LN-1103):
        // one size per dimension it keeps, those known only when the
        // program runs left as placeholders.
        if let (
            Init::Expr(
                e @ Expr {
                    kind: ExprKind::View { .. },
                    ..
                },
            ),
            false,
        ) = (init, self.scopes.is_empty())
        {
            if let Some(dims) = self.view_dims(e) {
                d.dims = dims;
                d.holds_view = true;
                return;
            }
        }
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
                    .with_help(if is_argument(init) {
                        // LN-1450: no size fits every argument, and bytes
                        // are never text.
                        "`argument(k)` is bytes, never text, and no size fits every argument: pass it straight where it is used, to a `name__byte[]` parameter or to `write_output(argument(k));`".to_string()
                    } else if let Some(file) = read_file_of(init) {
                        // LN-1662: a file is read into a variable with the
                        // most it holds, as LN-1483's help writes it.
                        format!(
                            "a file is read into text with a capacity, the most it holds: `variable {}[20_000__count_i] := read_file({file});`, which reads the file once, where it is declared",
                            d.name.text.to_ascii_lowercase()
                        )
                    } else {
                        format!(
                            "a constant takes its size from a value whose size is known when compiling (R109); otherwise write the size it holds at most: `constant {}[64__count_i] := ...;`",
                            d.name.text
                        )
                    }),
                );
            }
            _ => {}
        }
    }

    /// The sizes of a view a constant holds (LN-1103), one per dimension
    /// it keeps: a range's constant length, or a dimension it keeps whole
    /// of an array of known size; otherwise a placeholder, for a length
    /// known only when the program runs. `None` when what is viewed has
    /// no shape this pass can see (the checker reports what is wrong).
    fn view_dims(&mut self, e: &Expr) -> Option<Vec<Expr>> {
        let ExprKind::View {
            base,
            start,
            length,
            rest,
        } = &e.kind
        else {
            return None;
        };
        let base_dims: Vec<Option<i128>> = match self.shape(base, false) {
            Shape::Sized(d) => d
                .iter()
                .map(|d| match d {
                    Dim::N(n) => Some(*n),
                    Dim::Choice(_) => None,
                })
                .collect(),
            Shape::Unsized(_, n) => vec![None; n],
            Shape::Scalar => match &base.kind {
                // What is viewed is an array; its rank alone is unknown
                // here, as for a parameter's row.
                ExprKind::Name(_) | ExprKind::Index { .. } | ExprKind::Element { .. } => {
                    vec![None]
                }
                _ => return None,
            },
        };
        let span = e.span;
        let known = |n: Option<i128>| match n {
            Some(n) if n > 0 => Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Int(n.to_string().into()),
                span,
            },
            _ => Expr::view_length(span),
        };
        let whole = |k: usize, start: &Expr| match (&start.kind, base_dims.get(k)) {
            (ExprKind::First, Some(n)) => *n,
            _ => None,
        };
        let mut dims = Vec::new();
        dims.push(known(match length {
            Some(l) => self.int_of(l),
            None => whole(0, start),
        }));
        for (k, part) in rest.iter().enumerate() {
            match &part.length {
                None => {}
                Some(Some(l)) => dims.push(known(self.int_of(l))),
                Some(None) => dims.push(known(whole(k + 1, &part.start))),
            }
        }
        for n in base_dims.iter().skip(1 + rest.len()) {
            dims.push(known(*n));
        }
        Some(dims)
    }

    fn init_shape(&mut self, init: &Init, text: bool) -> Shape {
        match init {
            Init::Expr(e) => self.shape(e, text),
            Init::List { items, keys, .. } => {
                if !keys.is_empty() {
                    return Shape::Unsized(
                        "its items name choice members, so write the choice as its size, as in `[heading]` (R102)".into(),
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
                Shape::Unsized("a fill `{ all := ... }` has no length of its own".into(), 1)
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
            // An array operation has its arrays' shape (LN-590): the first
            // array's, as the operands have one shape.
            ExprKind::Binary { op, .. } if crate::arrays::elementwise(*op) => {
                let (base, nodes) = e.chain();
                let mut shape = self.shape(base, false);
                for n in nodes {
                    if let (Shape::Scalar, ExprKind::Binary { rhs, .. }) = (&shape, &n.kind) {
                        shape = self.shape(rhs, false);
                    }
                }
                shape
            }
            ExprKind::Unary { operand, .. } => self.shape(operand, false),
            ExprKind::MethodCall {
                receiver, method, ..
            } if method.norm == crate::arrays::EACH => self.shape(receiver, false),
            ExprKind::Str(s) if text => Shape::Sized(vec![Dim::N(s.len().max(1) as i128)]),
            ExprKind::Holes { parts, .. } => match self.holes_cap(parts) {
                Some(n) => Shape::Sized(vec![Dim::N(n.max(1) as i128)]),
                None => Shape::Unsized(
                    "a hole holds text whose length is known only when the program runs".into(),
                    1,
                ),
            },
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
                        "the view's length is known only when the program runs; a constant inside a function or procedure may hold it (LN-1103)".into(),
                        1,
                    ),
                },
                None => Shape::Unsized(
                    "a view `.. last` runs to the end of its array, which is known only when the program runs; a constant inside a function or procedure may hold it (LN-1103)".into(),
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
        if callee.norm == "argument" {
            return Shape::Unsized(
                "`argument` gives bytes, as many as the argument has, known only when the program runs".into(),
                1,
            );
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
            self.fill_holes(s);
            match &mut s.kind {
                StmtKind::Decl(d) => {
                    self.fill_holes_init(d);
                    self.fold_lengths(d);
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
                            let (digits, bound) = match &fe.array.kind {
                                ExprKind::Name(n) => self
                                    .lookup(&n.norm)
                                    .map_or((None, None), |v| (v.digits, v.bound)),
                                _ => (None, None),
                            };
                            self.scopes.last_mut().expect("scope").insert(
                                fe.item.norm.clone(),
                                Val {
                                    shape: item,
                                    int: None,
                                    digits,
                                    bound,
                                    used: None,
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

/// Whether an initializer is a call to `argument`, or a view of one.
/// The file a `read_file(...)` initializer reads, as written (LN-1662).
pub fn read_file_of(init: &Init) -> Option<String> {
    match init {
        Init::Expr(Expr {
            kind: ExprKind::Call { callee, args },
            ..
        }) if callee.norm == "read_file" => Some(
            args.first()
                .map_or_else(|| "\"input.txt\"".to_string(), crate::units::show),
        ),
        _ => None,
    }
}

fn is_argument(init: &Init) -> bool {
    let Init::Expr(e) = init else {
        return false;
    };
    match &e.kind {
        ExprKind::Call { callee, .. } => callee.norm == "argument",
        ExprKind::View { base, .. } => {
            matches!(&base.kind, ExprKind::Call { callee, .. } if callee.norm == "argument")
        }
        _ => false,
    }
}
