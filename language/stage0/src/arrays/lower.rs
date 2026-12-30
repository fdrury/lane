//! Lowering: each array operation becomes the loop it stands for
//! (`arrays.rs`), before the engines see the program.

use super::{elementwise, Reduction, EACH};
use crate::ast::*;
use crate::span::Span;
use crate::typed::{elements, Table};
use crate::types::{Dim, Type};

/// Turn every array operation of a checked program into loops (see the
/// module comment of `arrays.rs`), using the types of the program as
/// checked. Runs after the ranges are applied, so a range check or a
/// conversion around an operation's value is applied to each element.
pub fn lower(program: &mut Program) {
    let table = std::mem::take(&mut program.typed);
    let mut l = Lowerer {
        table: &table,
        made: Vec::new(),
        count: 0,
    };
    for item in &mut program.items {
        match item {
            Item::Function(f) => {
                for e in f
                    .requires
                    .iter_mut()
                    .chain(f.ensures.iter_mut())
                    .chain(f.decreases.iter_mut())
                    .chain(f.recursion.iter_mut())
                {
                    l.expr(e);
                }
                l.block(&mut f.body);
            }
            Item::Decl(d) => l.decl_values(d),
            _ => {}
        }
    }
    program.items.extend(l.made.into_iter().map(Item::Function));
    program.typed = table;
}

struct Lowerer<'t> {
    table: &'t Table,
    /// The functions made for reductions, added to the program after.
    made: Vec<Function>,
    /// Numbers the names it makes, unique in the program.
    count: usize,
}

/// A name made by the lowering. `#` is in no name a program writes, so it
/// clashes with none; the part after `__` gives its type (R1).
fn made_name(text: String, span: Span) -> Name {
    Name {
        norm: text.to_ascii_lowercase(),
        text,
        span,
        id: NodeId::NONE,
    }
}

fn ex(kind: ExprKind, span: Span) -> Expr {
    Expr::new(kind, span)
}

fn name_ex(n: &Name) -> Expr {
    ex(ExprKind::Name(n.clone()), n.span)
}

fn int_ex(v: i64, span: Span) -> Expr {
    ex(ExprKind::Int(v.to_string().into()), span)
}

fn bool_ex(v: bool, span: Span) -> Expr {
    ex(ExprKind::Bool(v), span)
}

fn binary(op: BinOp, lhs: Expr, rhs: Expr, span: Span) -> Expr {
    ex(
        ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span,
    )
}

fn stmt(kind: StmtKind, span: Span) -> Stmt {
    Stmt { kind, span }
}

fn block(stmts: Vec<Stmt>, span: Span) -> Block {
    Block {
        stmts,
        open: span,
        close: span,
        proofs: Vec::new(),
    }
}

fn assign(target: Expr, value: Expr, span: Span) -> Stmt {
    stmt(StmtKind::Assign { target, value }, span)
}

fn restart(c: &Name, span: Span) -> Stmt {
    stmt(
        StmtKind::Restart {
            target: c.clone(),
            cond: None,
        },
        span,
    )
}

fn give(value: Expr, cond: Option<Expr>, span: Span) -> Stmt {
    stmt(
        StmtKind::Return {
            value: Some(value),
            cond,
        },
        span,
    )
}

/// `start c { body } end c;`.
fn plain_context(c: &Name, body: Vec<Stmt>, span: Span) -> Stmt {
    stmt(
        StmtKind::Context {
            name: c.clone(),
            each: None,
            arms: Vec::new(),
            default: Some(block(body, span)),
            end_name: c.clone(),
        },
        span,
    )
}

/// `start c if cond { body } end c;`.
fn if_context(c: &Name, cond: Expr, body: Vec<Stmt>, span: Span) -> Stmt {
    stmt(
        StmtKind::Context {
            name: c.clone(),
            each: None,
            arms: vec![Branch {
                cond,
                body: block(body, span),
            }],
            default: None,
            end_name: c.clone(),
        },
        span,
    )
}

/// A local declaration of a single value.
fn local(name: &Name, init: Expr, constant: bool, span: Span) -> Stmt {
    stmt(
        StmtKind::Decl(Decl {
            is_const: constant,
            name: name.clone(),
            dims: Vec::new(),
            names: Vec::new(),
            range: None,
            delta: None,
            order: None,
            init: Some(Init::Expr(init)),
            no_value: false,
            holds_view: false,
            copy_room: None,
            span,
        }),
        span,
    )
}

/// The part after `__` of a name holding a value of type `t`, which gives
/// the name that type back (`typed.rs`); `None` for a type no name made
/// here can hold.
fn suffix_of(t: &Type) -> Option<String> {
    Some(match t {
        Type::Whole => "count_i".into(),
        Type::Flag => "flag".into(),
        Type::Character => "character".into(),
        Type::Bits(w) if *w > 0 => format!("bits{w}"),
        Type::Byte => "byte".into(),
        Type::Choice(c) => c.to_string(),
        Type::Record(r) => r.to_string(),
        Type::Nullable(inner) => match &**inner {
            Type::Whole => "count_i_n".into(),
            other => format!("{}_n", suffix_of(other)?),
        },
        _ => return None,
    })
}

/// The wrappers the checks put around a stored value (a range check, a
/// conversion), outermost first, and the value inside them.
fn unwrap(e: Expr) -> (Vec<Expr>, Expr) {
    let mut wraps = Vec::new();
    let mut e = e;
    loop {
        let inner = match &mut e.kind {
            ExprKind::RangeCheck { value, .. } | ExprKind::Convert { value, .. } => {
                std::mem::replace(&mut **value, ex(ExprKind::Null, Span::default()))
            }
            _ => return (wraps, e),
        };
        wraps.push(e);
        e = inner;
    }
}

/// `value` inside copies of the wrappers, outermost first.
fn rewrap(wraps: &[Expr], value: Expr) -> Expr {
    let mut v = value;
    for w in wraps.iter().rev() {
        let mut w = w.clone();
        if let ExprKind::RangeCheck { value, .. } | ExprKind::Convert { value, .. } = &mut w.kind {
            **value = v;
        }
        v = w;
    }
    v
}

/// A stored value with its wrappers looked through.
fn unwrap_ref(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::RangeCheck { value, .. } | ExprKind::Convert { value, .. } => unwrap_ref(value),
        _ => e,
    }
}

/// The length of dimension `k` of the array `e`.
fn length_of(e: &Expr, k: usize) -> Expr {
    if k == 0 {
        ex(
            ExprKind::Length {
                base: Box::new(e.clone()),
                used: false,
            },
            e.span,
        )
    } else {
        ex(
            ExprKind::DimLength {
                base: Box::new(e.clone()),
                dim: k,
                name: format!("dimension {}", k + 1),
            },
            e.span,
        )
    }
}

/// The element of the array `e` (an array, a row, a field, a view, or a
/// call's result) at the positions `at`, one per dimension it has.
fn element(e: &Expr, at: &[Expr]) -> Expr {
    let span = e.span;
    match &e.kind {
        ExprKind::Name(n) => ex(
            ExprKind::Index {
                base: n.clone(),
                indices: at.to_vec(),
            },
            span,
        ),
        ExprKind::Index { base, indices } => {
            let mut all = indices.clone();
            all.extend(at.iter().cloned());
            ex(
                ExprKind::Index {
                    base: base.clone(),
                    indices: all,
                },
                span,
            )
        }
        ExprKind::Element { base, indices } => {
            let mut all = indices.clone();
            all.extend(at.iter().cloned());
            ex(
                ExprKind::Element {
                    base: base.clone(),
                    indices: all,
                },
                span,
            )
        }
        ExprKind::Transposed { base, .. } => element(base, at),
        ExprKind::View {
            base, start, rest, ..
        } => {
            // The view's first range starts at `start`; each later bracket
            // is a position (dropped) or a range (kept); dimensions after
            // the last bracket are whole.
            let mut it = at.iter().cloned();
            let shift = |s: &Expr, i: Option<Expr>| match i {
                Some(i) => binary(BinOp::Add, s.clone(), i, s.span),
                None => s.clone(),
            };
            let mut positions = vec![shift(start, it.next())];
            for p in rest {
                if p.is_range() {
                    positions.push(shift(&p.start, it.next()));
                } else {
                    positions.push(p.start.clone());
                }
            }
            positions.extend(it);
            element(base, &positions)
        }
        _ => ex(
            ExprKind::Element {
                base: Box::new(e.clone()),
                indices: at.to_vec(),
            },
            span,
        ),
    }
}

/// The passes of a loop over `lens` (first dimension slowest) around
/// `inner`, which reads the positions as `.restarts()` of `passes`.
fn nest(passes: &[Name], lens: &[Name], inner: Vec<Stmt>, span: Span) -> Vec<Stmt> {
    let mut inner = inner;
    for (p, len) in passes.iter().zip(lens).rev() {
        inner.push(restart(p, span));
        let cond = binary(
            BinOp::Lt,
            ex(ExprKind::Restarts(p.clone()), span),
            name_ex(len),
            span,
        );
        inner = vec![if_context(p, cond, inner, span)];
    }
    inner
}

impl Lowerer<'_> {
    fn fresh(&mut self, what: &str, suffix: &str, span: Span) -> Name {
        self.count += 1;
        let text = if suffix.is_empty() {
            format!("#{what}_{}", self.count)
        } else {
            format!("#{what}_{}__{suffix}", self.count)
        };
        made_name(text, span)
    }

    fn ty(&self, e: &Expr) -> &Type {
        self.table.ty(e)
    }

    /// Whether `e` is an array operation: an operator on arrays, or
    /// `.each`, whose value is an array.
    fn is_op(&self, e: &Expr) -> bool {
        let shape = match &e.kind {
            ExprKind::Binary { op, .. } => elementwise(*op),
            ExprKind::Unary { .. } => true,
            ExprKind::MethodCall { method, .. } => method.norm == EACH,
            _ => false,
        };
        shape && elements(self.ty(e)).is_some()
    }

    /// Whether `e` is an array (not an operation) an operation reads.
    fn is_array(&self, e: &Expr) -> bool {
        !self.is_op(e) && elements(self.ty(e)).is_some()
    }

    /// The reduction `e` is.
    fn reduction(&self, e: &Expr) -> Option<Reduction> {
        let ExprKind::MethodCall {
            receiver,
            method,
            args,
        } = &e.kind
        else {
            return None;
        };
        let r = Reduction::find(&method.norm, args.len())?;
        elements(self.ty(receiver))?;
        Some(r)
    }

    fn decl_values(&mut self, d: &mut Decl) {
        if let Some(init) = &mut d.init {
            self.init(init);
        }
    }

    fn init(&mut self, init: &mut Init) {
        match init {
            Init::Expr(e) | Init::Fill { value: e, .. } => self.expr(e),
            Init::List { items, .. } => {
                for i in items {
                    self.init(i);
                }
            }
        }
    }

    fn block(&mut self, b: &mut Block) {
        // Proof lines (LN-206) are expressions too.
        for p in &mut b.proofs {
            self.expr(&mut p.expr);
        }
        let stmts = std::mem::take(&mut b.stmts);
        for s in stmts {
            self.stmt(s, &mut b.stmts);
        }
    }

    /// Lower one statement into `out`.
    fn stmt(&mut self, mut s: Stmt, out: &mut Vec<Stmt>) {
        match &mut s.kind {
            StmtKind::Decl(d) => {
                self.decl_values(d);
                let op = matches!(&d.init, Some(Init::Expr(e)) if self.is_op(unwrap_ref(e)));
                if op {
                    // `variable c[n] := a + b;`: declared with no value,
                    // then assigned (`definite::lower` gives it one first).
                    let Some(Init::Expr(value)) = d.init.take() else {
                        unreachable!("matched above")
                    };
                    let target = name_ex(&d.name);
                    let span = s.span;
                    out.push(s);
                    out.push(self.array_assignment(target, value, span));
                    return;
                }
            }
            StmtKind::Assign { target, value } => {
                self.expr(target);
                self.expr(value);
                if self.is_op(unwrap_ref(value)) {
                    let StmtKind::Assign { target, value } = s.kind else {
                        unreachable!("matched above")
                    };
                    out.push(self.array_assignment(target, value, s.span));
                    return;
                }
            }
            StmtKind::AssignList { target, init } => {
                self.expr(target);
                self.init(init);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => self.expr(e),
            StmtKind::Return { value, cond } => {
                if let Some(v) = value {
                    self.expr(v);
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
                    self.expr(&mut fe.array);
                }
                for arm in arms {
                    self.expr(&mut arm.cond);
                    self.block(&mut arm.body);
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
        out.push(s);
    }

    /// Replace each reduction inside `e` (innermost first) by a call of a
    /// function made for it.
    fn expr(&mut self, e: &mut Expr) {
        // A chain (`a + b + c`) from its left end, in a loop (LN-758); no
        // operator of it is a reduction.
        if let ExprKind::Binary { .. } = &e.kind {
            e.chain_mut(|n, is_base| {
                if is_base {
                    return self.expr(n);
                }
                if let ExprKind::Binary { rhs, .. } = &mut n.kind {
                    self.expr(rhs);
                }
            });
            return;
        }
        walk_children(e, &mut |c| self.expr(c));
        // A view that only renames its dimensions (LN-596) is the view: the
        // names were for the checks.
        if let ExprKind::Transposed { base, order, .. } = &mut e.kind {
            if order.iter().enumerate().all(|(k, &o)| k == o) {
                let view = std::mem::replace(&mut **base, ex(ExprKind::Null, e.span));
                *e = view;
                return;
            }
        }
        if let Some(r) = self.reduction(e) {
            let ExprKind::MethodCall { receiver, args, .. } = &e.kind else {
                unreachable!("a reduction")
            };
            let (receiver, args) = ((**receiver).clone(), args.clone());
            if let Some(call) = self.reduce(r, &receiver, &args, e.span) {
                *e = call;
            }
        }
    }

    /// `target := value;` for the array operation `value`: one pass over
    /// the target's elements, first dimension slowest, each element
    /// computed and stored in place (LN-590).
    fn array_assignment(&mut self, target: Expr, value: Expr, span: Span) -> Stmt {
        let (wraps, value) = unwrap(value);
        let rank = elements(self.ty(&value)).map_or(0, |(_, d)| d.len());
        let target_dims = elements(self.ty(&target)).map(|(_, d)| d);
        let outer = self.fresh("array", "", span);
        let mut body = Vec::new();
        // The target's lengths, read once (its view's brackets checked).
        let lens: Vec<Name> = (0..rank)
            .map(|k| {
                let n = self.fresh("length", "count_i", span);
                body.push(local(&n, length_of(&target, k), true, span));
                n
            })
            .collect();
        // Each array read has the target's lengths (L1011).
        let mut leaves = Vec::new();
        self.leaves(&value, &mut leaves);
        for leaf in &leaves {
            let leaf_dims = elements(self.ty(leaf)).map(|(_, d)| d);
            for (k, len) in lens.iter().enumerate() {
                let known = matches!(
                    (
                        target_dims.as_ref().and_then(|d| d.get(k)),
                        leaf_dims.as_ref().and_then(|d| d.get(k)),
                    ),
                    (Some(Dim::Fixed(a)), Some(Dim::Fixed(b))) if a == b
                );
                if !known {
                    let check = self.shape_check(len, length_of(leaf, k), leaf, &target, span);
                    body.push(check);
                }
            }
        }
        // The single values, read once, before any element is written.
        let mut singles = Vec::new();
        let value = self.hoist(value, &mut singles, span);
        body.extend(singles);
        let passes: Vec<Name> = (0..rank).map(|_| self.fresh("pass", "", span)).collect();
        let at: Vec<Expr> = passes
            .iter()
            .map(|p| ex(ExprKind::Restarts(p.clone()), span))
            .collect();
        let element_value = rewrap(&wraps, self.element_of(&value, &at));
        let store = vec![assign(element(&target, &at), element_value, span)];
        body.extend(nest(&passes, &lens, store, span));
        plain_context(&outer, body, span)
    }

    /// `start c if len != got { stop } end c;` (L1011).
    fn shape_check(
        &mut self,
        len: &Name,
        got: Expr,
        leaf: &Expr,
        whole: &Expr,
        span: Span,
    ) -> Stmt {
        let c = self.fresh("shape", "", span);
        let cond = binary(BinOp::Ne, name_ex(len), got, span);
        let message = format!(
            "`{}` and `{}` have different lengths, and an array operation works on arrays of one shape",
            crate::units::show(leaf),
            crate::units::show(whole)
        );
        let stop = ex(
            ExprKind::Stop {
                code: "L1011",
                message,
            },
            leaf.span,
        );
        if_context(&c, cond, vec![stmt(StmtKind::Discard(stop), span)], span)
    }

    /// The arrays an operation reads, in order.
    fn leaves(&self, e: &Expr, out: &mut Vec<Expr>) {
        if self.is_op(e) {
            match &e.kind {
                ExprKind::Binary { .. } => {
                    // Down the left side while it is an operation, then
                    // the operands in order (LN-758).
                    let mut rights = Vec::new();
                    let mut cur = e;
                    while let ExprKind::Binary { lhs, rhs, .. } = &cur.kind {
                        rights.push(&**rhs);
                        if matches!(lhs.kind, ExprKind::Binary { .. }) && self.is_op(lhs) {
                            cur = lhs;
                        } else {
                            self.leaves(lhs, out);
                            break;
                        }
                    }
                    for r in rights.into_iter().rev() {
                        self.leaves(r, out);
                    }
                }
                ExprKind::Unary { operand, .. } => self.leaves(operand, out),
                ExprKind::MethodCall { receiver, .. } => self.leaves(receiver, out),
                _ => {}
            }
        } else if self.is_array(e) {
            out.push(e.clone());
        }
    }

    /// Each single value an operation reads that is worth reading once
    /// (anything but a literal or a name) becomes a constant declared in
    /// `out`, read by name in the pass.
    fn hoist(&mut self, e: Expr, out: &mut Vec<Stmt>, span: Span) -> Expr {
        let mut e = e;
        if self.is_op(&e) {
            let null = || ex(ExprKind::Null, span);
            match &mut e.kind {
                // A chain is taken apart down its left side while that is
                // an operation, and put back from its left end, in loops
                // (LN-758).
                ExprKind::Binary { .. } => {
                    let mut spine: Vec<Expr> = Vec::new();
                    let mut cur = e;
                    let base = loop {
                        let ExprKind::Binary { lhs, .. } = &mut cur.kind else {
                            unreachable!("a binary operation");
                        };
                        let l = std::mem::replace(&mut **lhs, null());
                        spine.push(cur);
                        if matches!(l.kind, ExprKind::Binary { .. }) && self.is_op(&l) {
                            cur = l;
                        } else {
                            break l;
                        }
                    };
                    let mut done = self.hoist(base, out, span);
                    while let Some(mut node) = spine.pop() {
                        if let ExprKind::Binary { lhs, rhs, .. } = &mut node.kind {
                            **lhs = done;
                            let r = std::mem::replace(&mut **rhs, null());
                            **rhs = self.hoist(r, out, span);
                        }
                        done = node;
                    }
                    return done;
                }
                ExprKind::Unary { operand, .. } => {
                    let o = std::mem::replace(&mut **operand, null());
                    **operand = self.hoist(o, out, span);
                }
                ExprKind::MethodCall { receiver, args, .. } => {
                    let r = std::mem::replace(&mut **receiver, null());
                    **receiver = self.hoist(r, out, span);
                    for a in args.iter_mut().skip(1) {
                        let x = std::mem::replace(a, null());
                        *a = self.hoist(x, out, span);
                    }
                }
                _ => {}
            }
            return e;
        }
        if self.is_array(&e) {
            return e;
        }
        let simple = matches!(
            e.kind,
            ExprKind::Int(_)
                | ExprKind::Bits(_)
                | ExprKind::Bool(_)
                | ExprKind::Str(_)
                | ExprKind::Name(_)
                | ExprKind::Null
        );
        if simple {
            return e;
        }
        let Some(suffix) = suffix_of(self.ty(&e)) else {
            return e;
        };
        let n = self.fresh("value", &suffix, e.span);
        out.push(local(&n, e, true, span));
        name_ex(&n)
    }

    /// The element of the operation `e` at the positions `at`: its
    /// operators on its operands' elements, `.each`'s function called with
    /// its array's element and the extra arguments, a single value as it
    /// is. Each operator keeps its place in the source, so a check on it
    /// is reported there.
    fn element_of(&self, e: &Expr, at: &[Expr]) -> Expr {
        if self.is_op(e) {
            return match &e.kind {
                // A chain from its left end, in a loop (LN-758).
                ExprKind::Binary { .. } => {
                    let mut nodes = vec![e];
                    let mut cur = e;
                    while let ExprKind::Binary { lhs, .. } = &cur.kind {
                        if !(matches!(lhs.kind, ExprKind::Binary { .. }) && self.is_op(lhs)) {
                            break;
                        }
                        nodes.push(lhs);
                        cur = lhs;
                    }
                    let ExprKind::Binary { lhs: base, .. } = &cur.kind else {
                        unreachable!("a binary operation");
                    };
                    let mut done = self.element_of(base, at);
                    for n in nodes.into_iter().rev() {
                        if let ExprKind::Binary { op, rhs, .. } = &n.kind {
                            done = binary(*op, done, self.element_of(rhs, at), n.span);
                        }
                    }
                    done
                }
                ExprKind::Unary { op, operand } => ex(
                    ExprKind::Unary {
                        op: *op,
                        operand: Box::new(self.element_of(operand, at)),
                    },
                    e.span,
                ),
                ExprKind::MethodCall { receiver, args, .. } => {
                    let Some(ExprKind::Name(callee)) = args.first().map(|a| &a.kind) else {
                        return e.clone();
                    };
                    let mut all = vec![self.element_of(receiver, at)];
                    all.extend(args.iter().skip(1).cloned());
                    ex(
                        ExprKind::Call {
                            callee: callee.clone(),
                            args: all,
                        },
                        e.span,
                    )
                }
                _ => e.clone(),
            };
        }
        if self.is_array(e) {
            return element(e, at);
        }
        e.clone()
    }

    /// The receiver of a reduction as its function reads it: each array it
    /// reads, and each single value, becomes a parameter (pushed to
    /// `params`, with what the call passes for it to `args`). `None` if a
    /// type has no name.
    fn parameters(
        &mut self,
        e: &Expr,
        params: &mut Vec<Param>,
        args: &mut Vec<Expr>,
    ) -> Option<Expr> {
        if self.is_op(e) {
            let mut out = e.clone();
            match &mut out.kind {
                // A chain from its left end, in a loop (LN-758).
                ExprKind::Binary { .. } => {
                    let mut nodes = vec![e];
                    let mut cur = e;
                    while let ExprKind::Binary { lhs, .. } = &cur.kind {
                        if !(matches!(lhs.kind, ExprKind::Binary { .. }) && self.is_op(lhs)) {
                            break;
                        }
                        nodes.push(lhs);
                        cur = lhs;
                    }
                    let ExprKind::Binary { lhs: base, .. } = &cur.kind else {
                        unreachable!("a binary operation");
                    };
                    let mut done = self.parameters(base, params, args)?;
                    for n in nodes.into_iter().rev() {
                        if let ExprKind::Binary { op, rhs, .. } = &n.kind {
                            let right = self.parameters(rhs, params, args)?;
                            done = Expr {
                                kind: ExprKind::Binary {
                                    op: *op,
                                    lhs: Box::new(done),
                                    rhs: Box::new(right),
                                },
                                span: n.span,
                                id: n.id,
                            };
                        }
                    }
                    return Some(done);
                }
                ExprKind::Unary { operand, .. } => {
                    **operand = self.parameters(operand, params, args)?;
                }
                ExprKind::MethodCall {
                    receiver,
                    args: extra,
                    ..
                } => {
                    **receiver = self.parameters(receiver, params, args)?;
                    for a in extra.iter_mut().skip(1) {
                        *a = self.parameters(a, params, args)?;
                    }
                }
                _ => {}
            }
            return Some(out);
        }
        if matches!(
            e.kind,
            ExprKind::Int(_)
                | ExprKind::Bits(_)
                | ExprKind::Bool(_)
                | ExprKind::Str(_)
                | ExprKind::Null
        ) {
            return Some(e.clone());
        }
        let t = self.ty(e).clone();
        let (suffix, rank) = match elements(&t) {
            Some((elem, dims)) => (suffix_of(&elem)?, dims.len()),
            None => (suffix_of(&t)?, 0),
        };
        let p = self.fresh(if rank > 0 { "array" } else { "value" }, &suffix, e.span);
        // An array parameter takes any length, and names its dimensions
        // when it has two or more (R56).
        let names = if rank >= 2 {
            (0..rank)
                .map(|k| made_name(format!("d{k}"), e.span))
                .collect()
        } else {
            Vec::new()
        };
        params.push(Param {
            name: p.clone(),
            dims: vec![None; rank],
            names,
            range: None,
            delta: None,
            order: None,
        });
        args.push(e.clone());
        // Inside the function the parameter has the array's type.
        let mut inside = name_ex(&p);
        inside.id = e.id;
        Some(inside)
    }

    /// A function for the reduction `r` of `receiver` (LN-592), and the
    /// call of it that replaces the reduction: its parameters are the
    /// arrays and single values the receiver reads, then the reduction's
    /// argument. `None` (the reduction is left as it is) if a type has no
    /// name.
    fn reduce(&mut self, r: Reduction, receiver: &Expr, args: &[Expr], span: Span) -> Option<Expr> {
        let elem_ty = elements(self.ty(receiver))?.0;
        let elem_suffix = suffix_of(&elem_ty)?;
        let plain = match self.ty(receiver) {
            Type::Array(_, d) => crate::typed::surely_filled(d),
            _ => false,
        };
        let mut params = Vec::new();
        let mut call_args = Vec::new();
        let inside = self.parameters(receiver, &mut params, &mut call_args)?;
        let wanted = match args.first() {
            Some(v) => {
                let p = self.fresh("wanted", &elem_suffix, span);
                params.push(Param {
                    name: p.clone(),
                    dims: Vec::new(),
                    names: Vec::new(),
                    range: None,
                    delta: None,
                    order: None,
                });
                call_args.push(v.clone());
                Some(p)
            }
            None => None,
        };
        let arrays: Vec<Name> = params
            .iter()
            .filter(|p| !p.dims.is_empty())
            .map(|p| p.name.clone())
            .collect();
        let first = name_ex(arrays.first()?);
        let rank = params.iter().find(|p| !p.dims.is_empty())?.dims.len();
        let result_suffix = match r {
            Reduction::Sum | Reduction::CountOf => "count_i".to_string(),
            Reduction::AllOf | Reduction::AnyOf => "flag".to_string(),
            Reduction::Minimum | Reduction::Maximum if plain => elem_suffix.clone(),
            Reduction::Minimum | Reduction::Maximum => {
                suffix_of(&Type::Nullable(Box::new(elem_ty.clone())))?
            }
        };
        let fname = self.fresh(r.name(), &result_suffix, span);
        let mut body = Vec::new();
        // The arrays read have the first's lengths (L1011).
        let lens: Vec<Name> = (0..rank)
            .map(|k| {
                let n = self.fresh("length", "count_i", span);
                body.push(local(&n, length_of(&first, k), true, span));
                n
            })
            .collect();
        for a in arrays.iter().skip(1) {
            for (k, len) in lens.iter().enumerate() {
                let check =
                    self.shape_check(len, length_of(&name_ex(a), k), &name_ex(a), &first, span);
                body.push(check);
            }
        }
        let passes: Vec<Name> = (0..rank).map(|_| self.fresh("pass", "", span)).collect();
        let at: Vec<Expr> = passes
            .iter()
            .map(|p| ex(ExprKind::Restarts(p.clone()), span))
            .collect();
        let item = self.element_of(&inside, &at);
        let acc_suffix = match r {
            Reduction::Sum | Reduction::CountOf => "count_i".to_string(),
            Reduction::AllOf | Reduction::AnyOf => "flag".to_string(),
            Reduction::Minimum | Reduction::Maximum => elem_suffix.clone(),
        };
        let acc = self.fresh("total", &acc_suffix, span);
        let total = name_ex(&acc);
        let start = match r {
            Reduction::AllOf => bool_ex(true, span),
            Reduction::AnyOf => bool_ex(false, span),
            _ => int_ex(0, span),
        };
        body.push(local(&acc, start, false, span));
        let test = self.fresh("test", "", span);
        let step = match r {
            Reduction::Sum => vec![assign(
                total.clone(),
                binary(BinOp::Add, total.clone(), item, span),
                span,
            )],
            Reduction::CountOf | Reduction::AllOf | Reduction::AnyOf => {
                let v = name_ex(wanted.as_ref()?);
                let (cmp, then) = match r {
                    Reduction::CountOf => (
                        BinOp::Eq,
                        binary(BinOp::Add, total.clone(), int_ex(1, span), span),
                    ),
                    Reduction::AllOf => (BinOp::Ne, bool_ex(false, span)),
                    _ => (BinOp::Eq, bool_ex(true, span)),
                };
                vec![if_context(
                    &test,
                    binary(cmp, item, v, span),
                    vec![assign(total.clone(), then, span)],
                    span,
                )]
            }
            Reduction::Minimum | Reduction::Maximum => {
                // The best so far, and whether there is one yet.
                let seen = self.fresh("seen", "flag", span);
                let current = self.fresh("element", &elem_suffix, span);
                body.push(local(&seen, bool_ex(false, span), false, span));
                body.push(local(&current, int_ex(0, span), false, span));
                let order = if r == Reduction::Minimum {
                    BinOp::Lt
                } else {
                    BinOp::Gt
                };
                let cur = name_ex(&current);
                let first_time = ex(
                    ExprKind::Unary {
                        op: UnOp::Not,
                        operand: Box::new(name_ex(&seen)),
                    },
                    span,
                );
                let better = binary(order, cur.clone(), total.clone(), span);
                let mut step = vec![
                    assign(cur.clone(), item, span),
                    if_context(
                        &test,
                        binary(BinOp::Or, first_time, better, span),
                        vec![
                            assign(total.clone(), cur, span),
                            assign(name_ex(&seen), bool_ex(true, span), span),
                        ],
                        span,
                    ),
                ];
                if !plain {
                    // Given after the passes: null when there was none.
                    body.extend(nest(&passes, &lens, std::mem::take(&mut step), span));
                    body.push(give(total.clone(), Some(name_ex(&seen)), span));
                    body.push(give(ex(ExprKind::Null, span), None, span));
                }
                step
            }
        };
        if !step.is_empty() {
            body.extend(nest(&passes, &lens, step, span));
            body.push(give(total, None, span));
        }
        self.made.push(Function {
            is_procedure: false,
            result: Some(fname.clone()),
            name: fname.clone(),
            params,
            result_range: None,
            result_delta: None,
            result_order: None,
            requires: Vec::new(),
            ensures: Vec::new(),
            decreases: Vec::new(),
            recursion: None,
            derives: Vec::new(),
            body: block(body, span),
            span,
            result_dims: None,
            result_names: Vec::new(),
            generated: None,
            contract_fns: Vec::new(),
        });
        Some(ex(
            ExprKind::Call {
                callee: fname,
                args: call_args,
            },
            span,
        ))
    }
}

/// Visit each child expression of `e`.
fn walk_children(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    match &mut e.kind {
        ExprKind::Holes { parts, .. } => {
            for h in HolePart::values_mut(parts) {
                f(h);
            }
        }
        ExprKind::Index { indices, .. } => indices.iter_mut().for_each(f),
        ExprKind::Call { args, .. } => args.iter_mut().for_each(f),
        ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. }
        | ExprKind::Transposed { base, .. }
        | ExprKind::Field { base, .. } => f(base),
        ExprKind::Unary { operand, .. } => f(operand),
        ExprKind::Binary { lhs, rhs, .. } => {
            f(lhs);
            f(rhs);
        }
        ExprKind::Element { base, indices } => {
            f(base);
            indices.iter_mut().for_each(f);
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            f(receiver);
            args.iter_mut().for_each(f);
        }
        ExprKind::RecordLit { fields, .. } => {
            for fi in fields {
                walk_init_exprs(&mut fi.init, f);
            }
        }
        ExprKind::IsNull { value, .. }
        | ExprKind::Convert { value, .. }
        | ExprKind::RangeCheck { value, .. } => f(value),
        ExprKind::Last { length } => f(length),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            f(base);
            f(start);
            if let Some(l) = length {
                f(l);
            }
            for p in rest {
                f(&mut p.start);
                if let Some(Some(l)) = &mut p.length {
                    f(l);
                }
            }
        }
        ExprKind::Named { base, parts } => {
            f(base);
            for p in parts {
                for x in p.exprs_mut() {
                    f(x);
                }
            }
        }
        ExprKind::Int(_)
        | ExprKind::Bits(_)
        | ExprKind::Bool(_)
        | ExprKind::Decimal(_)
        | ExprKind::Float { .. }
        | ExprKind::Str(_)
        | ExprKind::Name(_)
        | ExprKind::Restarts(_)
        | ExprKind::Null
        | ExprKind::First
        | ExprKind::Stop { .. } => {}
    }
}

fn walk_init_exprs(init: &mut Init, f: &mut dyn FnMut(&mut Expr)) {
    match init {
        Init::Expr(e) | Init::Fill { value: e, .. } => f(e),
        Init::List { items, .. } => {
            for i in items {
                walk_init_exprs(i, f);
            }
        }
    }
}
