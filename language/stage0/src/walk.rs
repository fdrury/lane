//! A mutable walk over the syntax tree, for passes that rewrite it after
//! checking: lowering outcomes (`outcomes.rs`) and giving a module's items
//! their names in the merged program (`project.rs`). Each method visits the
//! children first; override one, call the `walk_` function, then change the
//! node.

use crate::ast::*;

pub trait VisitMut {
    fn expr(&mut self, e: &mut Expr) {
        walk_expr(self, e);
    }

    fn stmt(&mut self, s: &mut Stmt) {
        walk_stmt(self, s);
    }

    /// A declaration's name, at module level or in a block.
    fn decl_name(&mut self, _name: &mut Name, _module_level: bool) {}
}

pub fn walk_items<V: VisitMut + ?Sized>(v: &mut V, items: &mut [Item]) {
    for item in items {
        match item {
            Item::Decl(d) => walk_decl(v, d, true),
            Item::Function(f) => walk_function(v, f),
            _ => {}
        }
    }
}

pub fn walk_function<V: VisitMut + ?Sized>(v: &mut V, f: &mut Function) {
    for p in &mut f.params {
        walk_range(v, &mut p.range);
    }
    walk_range(v, &mut f.result_range);
    for e in f
        .requires
        .iter_mut()
        .chain(f.ensures.iter_mut())
        .chain(f.decreases.iter_mut())
        .chain(f.recursion.iter_mut())
    {
        v.expr(e);
    }
    walk_block(v, &mut f.body);
}

pub fn walk_decl<V: VisitMut + ?Sized>(v: &mut V, d: &mut Decl, module_level: bool) {
    v.decl_name(&mut d.name, module_level);
    for e in &mut d.dims {
        v.expr(e);
    }
    walk_range(v, &mut d.range);
    if let Some(init) = &mut d.init {
        walk_init(v, init);
    }
}

/// The bounds of a declared range (R22).
pub fn walk_range<V: VisitMut + ?Sized>(v: &mut V, range: &mut Option<RangeSpec>) {
    if let Some(RangeSpec::Bounds { low, high, .. }) = range {
        v.expr(low);
        v.expr(high);
    }
}

pub fn walk_init<V: VisitMut + ?Sized>(v: &mut V, init: &mut Init) {
    match init {
        Init::Expr(e) => v.expr(e),
        Init::List { items, .. } => {
            for i in items {
                walk_init(v, i);
            }
        }
        Init::Fill { value, .. } => v.expr(value),
    }
}

pub fn walk_block<V: VisitMut + ?Sized>(v: &mut V, b: &mut Block) {
    for p in &mut b.proofs {
        v.expr(&mut p.expr);
    }
    for s in &mut b.stmts {
        v.stmt(s);
    }
}

pub fn walk_stmt<V: VisitMut + ?Sized>(v: &mut V, s: &mut Stmt) {
    match &mut s.kind {
        StmtKind::Decl(d) => walk_decl(v, d, false),
        StmtKind::Assign { target, value } => {
            v.expr(target);
            v.expr(value);
        }
        StmtKind::AssignList { target, init } => {
            v.expr(target);
            walk_init(v, init);
        }
        StmtKind::Call(e) | StmtKind::Discard(e) => v.expr(e),
        StmtKind::Return { value, cond } => {
            if let Some(e) = value {
                v.expr(e);
            }
            if let Some(c) = cond {
                v.expr(c);
            }
        }
        StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
            if let Some(c) = cond {
                v.expr(c);
            }
        }
        StmtKind::Context {
            each,
            arms,
            default,
            ..
        } => {
            if let Some(fe) = each {
                v.expr(&mut fe.array);
            }
            for arm in arms {
                v.expr(&mut arm.cond);
                walk_block(v, &mut arm.body);
            }
            if let Some(d) = default {
                walk_block(v, d);
            }
        }
        StmtKind::On {
            value, branches, ..
        } => {
            v.expr(value);
            for b in branches {
                walk_block(v, &mut b.body);
            }
        }
    }
}

pub fn walk_expr<V: VisitMut + ?Sized>(v: &mut V, e: &mut Expr) {
    match &mut e.kind {
        ExprKind::Int(_)
        | ExprKind::Bits(_)
        | ExprKind::Bool(_)
        | ExprKind::Decimal(_)
        | ExprKind::Float { .. }
        | ExprKind::Str(_)
        | ExprKind::Name(_)
        | ExprKind::Restarts(_)
        | ExprKind::Stop { .. }
        | ExprKind::Null
        | ExprKind::First => {}
        ExprKind::Holes { parts, .. } => {
            for h in HolePart::values_mut(parts) {
                v.expr(h);
            }
        }
        ExprKind::Index { indices, .. } => {
            for i in indices {
                v.expr(i);
            }
        }
        ExprKind::Call { args, .. } => {
            for a in args {
                v.expr(a);
            }
        }
        ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. }
        | ExprKind::Transposed { base, .. } => v.expr(base),
        ExprKind::Unary { operand, .. } => v.expr(operand),
        ExprKind::Binary { .. } => walk_binary(v, e),
        ExprKind::Field { base, .. } => v.expr(base),
        ExprKind::Element { base, indices } => {
            v.expr(base);
            for i in indices {
                v.expr(i);
            }
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            v.expr(receiver);
            for a in args {
                v.expr(a);
            }
        }
        ExprKind::RecordLit { fields, .. } => {
            for f in fields {
                walk_init(v, &mut f.init);
            }
        }
        ExprKind::IsNull { value, .. } => v.expr(value),
        ExprKind::Last { length } => v.expr(length),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            v.expr(base);
            v.expr(start);
            if let Some(l) = length {
                v.expr(l);
            }
            for part in rest {
                v.expr(&mut part.start);
                if let Some(Some(l)) = &mut part.length {
                    v.expr(l);
                }
            }
        }
        ExprKind::Named { base, parts } => {
            v.expr(base);
            for part in parts {
                for e in part.exprs_mut() {
                    v.expr(e);
                }
            }
        }
        ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => v.expr(value),
    }
}

thread_local! {
    /// The node `walk_binary` has already visited the left side of: the
    /// `walk_expr` that is called on it next visits its right side only.
    static LEFT_DONE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A binary node. A chain (`a + b + c + ...`) is a tree leaning left, as
/// deep as it is long (LN-758), so its left side is visited in a loop: the
/// chain is taken apart, its left-hand operand visited, and then each
/// node, from the bottom up, put back and visited with its left side
/// done. Every node is visited, in the order the recursion visited them,
/// and keeps its own allocation (a pass may key on a node's address).
fn walk_binary<V: VisitMut + ?Sized>(v: &mut V, e: &mut Expr) {
    let already = LEFT_DONE.with(|c| c.replace(0)) == e as *const Expr as usize;
    let ExprKind::Binary { lhs, rhs, .. } = &mut e.kind else {
        return;
    };
    if already {
        v.expr(rhs);
        return;
    }
    // The nodes below this one, top down, each emptied of its left side.
    let mut spine: Vec<Box<Expr>> = Vec::new();
    let mut next = std::mem::replace(lhs, Box::new(hole(rhs.span)));
    while matches!(next.kind, ExprKind::Binary { .. }) {
        let ExprKind::Binary {
            lhs: inner, rhs: r, ..
        } = &mut next.kind
        else {
            unreachable!();
        };
        let below = std::mem::replace(inner, Box::new(hole(r.span)));
        spine.push(next);
        next = below;
    }
    v.expr(&mut next);
    let mut done = next;
    while let Some(mut node) = spine.pop() {
        if let ExprKind::Binary { lhs: slot, .. } = &mut node.kind {
            *slot = done;
        }
        LEFT_DONE.with(|c| c.set(&*node as *const Expr as usize));
        v.expr(&mut node);
        LEFT_DONE.with(|c| c.set(0));
        done = node;
    }
    let ExprKind::Binary { lhs, rhs, .. } = &mut e.kind else {
        return;
    };
    *lhs = done;
    v.expr(rhs);
}

/// A placeholder for the left side of a node taken apart.
fn hole(span: crate::span::Span) -> Expr {
    Expr::new(ExprKind::Null, span)
}
