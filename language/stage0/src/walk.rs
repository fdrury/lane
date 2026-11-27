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
        | ExprKind::Float(_)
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
        ExprKind::Binary { lhs, rhs, .. } => {
            v.expr(lhs);
            v.expr(rhs);
        }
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
