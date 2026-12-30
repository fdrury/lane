//! What the lowering asks of the checked tree before it decides how to
//! lay a construct out (`lower.rs`): which names a statement mentions or
//! assigns, whether a context's `.restarts()` is read, whether a body
//! calls a procedure. Each answer becomes a decision recorded in the IR,
//! so no engine asks again.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::walk::{self, VisitMut};

/// Does any statement in `stmts` mention `norm`?
pub(super) fn stmts_mention(stmts: &[Stmt], norm: &str) -> bool {
    let init = |i: &Init| match i {
        Init::Expr(e) | Init::Fill { value: e, .. } => mentions(e, norm),
        Init::List { .. } => true,
    };
    let opt = |e: &Option<Expr>| e.as_ref().is_some_and(|e| mentions(e, norm));
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Decl(d) => init(d.value()) || d.dims.iter().any(|e| mentions(e, norm)),
        StmtKind::Assign { target, value } => mentions(target, norm) || mentions(value, norm),
        StmtKind::AssignList { target, init: i } => mentions(target, norm) || init(i),
        StmtKind::Call(e) | StmtKind::Discard(e) => mentions(e, norm),
        StmtKind::Return { value, cond } => opt(value) || opt(cond),
        StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => opt(cond),
        StmtKind::Context {
            each,
            arms,
            default,
            ..
        } => {
            each.as_ref().is_some_and(|fe| mentions(&fe.array, norm))
                || arms
                    .iter()
                    .any(|a| mentions(&a.cond, norm) || stmts_mention(&a.body.stmts, norm))
                || default
                    .as_ref()
                    .is_some_and(|d| stmts_mention(&d.stmts, norm))
        }
        StmtKind::On {
            value, branches, ..
        } => mentions(value, norm) || branches.iter().any(|b| stmts_mention(&b.body.stmts, norm)),
    })
}

/// The variable a place starts from: `x`, `x[i]`, `x.f[i].g`.
pub(super) fn root(e: &Expr) -> Option<&Name> {
    match &e.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Index { base, .. } => Some(base),
        ExprKind::Field { base, .. }
        | ExprKind::Element { base, .. }
        | ExprKind::View { base, .. } => root(base),
        _ => None,
    }
}

/// Does `e` mention the name `norm` anywhere?
pub(super) fn mentions(e: &Expr, norm: &str) -> bool {
    let init = |i: &Init| match i {
        Init::Expr(e) | Init::Fill { value: e, .. } => mentions(e, norm),
        Init::List { .. } => true,
    };
    match &e.kind {
        ExprKind::Name(n) => n.norm == norm,
        ExprKind::Holes { parts, .. } => HolePart::values(parts).any(|h| mentions(h, norm)),
        ExprKind::Index { base, indices } => {
            base.norm == norm || indices.iter().any(|i| mentions(i, norm))
        }
        ExprKind::Call { args, .. } => args.iter().any(|a| mentions(a, norm)),
        ExprKind::MethodCall { receiver, args, .. } => {
            mentions(receiver, norm) || args.iter().any(|a| mentions(a, norm))
        }
        ExprKind::Element { base, indices } => {
            mentions(base, norm) || indices.iter().any(|i| mentions(i, norm))
        }
        ExprKind::Field { base, .. }
        | ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. }
        | ExprKind::Transposed { base, .. }
        | ExprKind::Last { length: base } => mentions(base, norm),
        ExprKind::Unary { operand, .. } => mentions(operand, norm),
        ExprKind::IsNull { value, .. }
        | ExprKind::Convert { value, .. }
        | ExprKind::RangeCheck { value, .. } => mentions(value, norm),
        ExprKind::Binary { .. } => e.operands().into_iter().any(|o| mentions(o, norm)),
        ExprKind::RecordLit { fields, .. } => fields.iter().any(|f| init(&f.init)),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            mentions(base, norm)
                || mentions(start, norm)
                || length.as_ref().is_some_and(|l| mentions(l, norm))
                || rest.iter().any(|p| {
                    mentions(&p.start, norm) || p.count().is_some_and(|l| mentions(l, norm))
                })
        }
        _ => false,
    }
}

/// Does `e` read `ctx.restarts()` (`ctx` lowercased)?
pub(super) fn expr_uses_restarts(e: &Expr, ctx: &str) -> bool {
    let any = |es: &[Expr]| es.iter().any(|e| expr_uses_restarts(e, ctx));
    let init = |i: &Init| init_uses_restarts(i, ctx);
    match &e.kind {
        ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
        ExprKind::Restarts(n) => n.norm == ctx,
        ExprKind::Int(_)
        | ExprKind::Bits(_)
        | ExprKind::Bool(_)
        | ExprKind::Decimal(_)
        | ExprKind::Float { .. }
        | ExprKind::Str(_)
        | ExprKind::Name(_)
        | ExprKind::Stop { .. }
        | ExprKind::Null
        | ExprKind::First => false,
        ExprKind::Holes { parts, .. } => {
            HolePart::values(parts).any(|h| expr_uses_restarts(h, ctx))
        }
        ExprKind::Index { indices, .. } => any(indices),
        ExprKind::Call { args, .. } => any(args),
        ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. }
        | ExprKind::Transposed { base, .. }
        | ExprKind::Field { base, .. }
        | ExprKind::Last { length: base } => expr_uses_restarts(base, ctx),
        ExprKind::Unary { operand, .. } => expr_uses_restarts(operand, ctx),
        ExprKind::Binary { .. } => e.operands().into_iter().any(|o| expr_uses_restarts(o, ctx)),
        ExprKind::Element { base, indices } => expr_uses_restarts(base, ctx) || any(indices),
        ExprKind::MethodCall { receiver, args, .. } => {
            expr_uses_restarts(receiver, ctx) || any(args)
        }
        ExprKind::RecordLit { fields, .. } => fields.iter().any(|f| init(&f.init)),
        ExprKind::IsNull { value, .. }
        | ExprKind::Convert { value, .. }
        | ExprKind::RangeCheck { value, .. } => expr_uses_restarts(value, ctx),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            expr_uses_restarts(base, ctx)
                || expr_uses_restarts(start, ctx)
                || length.as_ref().is_some_and(|l| expr_uses_restarts(l, ctx))
                || rest.iter().any(|p| {
                    expr_uses_restarts(&p.start, ctx)
                        || p.count().is_some_and(|l| expr_uses_restarts(l, ctx))
                })
        }
    }
}

pub(super) fn init_uses_restarts(i: &Init, ctx: &str) -> bool {
    match i {
        Init::Expr(e) | Init::Fill { value: e, .. } => expr_uses_restarts(e, ctx),
        Init::List { items, .. } => items.iter().any(|i| init_uses_restarts(i, ctx)),
    }
}

/// Does the block read `ctx.restarts()`, in a statement or a proof line
/// (a loop's `-- decreases` or `-- invariant`, or a predicate), at any
/// depth (LN-1102)?
pub(super) fn block_uses_restarts(b: &Block, ctx: &str) -> bool {
    b.proofs.iter().any(|p| expr_uses_restarts(&p.expr, ctx)) || stmts_use_restarts(&b.stmts, ctx)
}

/// Does any statement (at any depth) read `ctx.restarts()`?
fn stmts_use_restarts(stmts: &[Stmt], ctx: &str) -> bool {
    let e = |e: &Expr| expr_uses_restarts(e, ctx);
    let opt = |c: &Option<Expr>| c.as_ref().is_some_and(|c| expr_uses_restarts(c, ctx));
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Decl(d) => {
            d.dims.iter().any(e) || d.init.as_ref().is_some_and(|i| init_uses_restarts(i, ctx))
        }
        StmtKind::Assign { target, value } => e(target) || e(value),
        StmtKind::AssignList { target, init } => e(target) || init_uses_restarts(init, ctx),
        StmtKind::Call(x) | StmtKind::Discard(x) => e(x),
        StmtKind::Return { value, cond } => opt(value) || opt(cond),
        StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => opt(cond),
        StmtKind::Context {
            each,
            arms,
            default,
            ..
        } => {
            each.as_ref().is_some_and(|fe| e(&fe.array))
                || arms
                    .iter()
                    .any(|a| e(&a.cond) || block_uses_restarts(&a.body, ctx))
                || default
                    .as_ref()
                    .is_some_and(|d| block_uses_restarts(d, ctx))
        }
        StmtKind::On {
            value, branches, ..
        } => e(value) || branches.iter().any(|b| block_uses_restarts(&b.body, ctx)),
    })
}

/// Does any statement assign to `norm` (or an element or field of it)?
pub(super) fn assigns(stmts: &[Stmt], norm: &str) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Assign { target, .. } | StmtKind::AssignList { target, .. } => {
            root(target).is_some_and(|n| n.norm == norm)
        }
        StmtKind::Context { arms, default, .. } => {
            arms.iter().any(|a| assigns(&a.body.stmts, norm))
                || default.as_ref().is_some_and(|d| assigns(&d.stmts, norm))
        }
        StmtKind::On { branches, .. } => branches.iter().any(|b| assigns(&b.body.stmts, norm)),
        _ => false,
    })
}

/// Does any statement call a user procedure (which may change module-level
/// values)? A procedure that gives a result is the whole value of a
/// declaration, an assignment, a `return`, or `null :=` (R37).
pub(super) fn calls_procedure(stmts: &[Stmt], is_procedure: &dyn Fn(&str) -> bool) -> bool {
    let procedure = |e: &Expr| match &e.kind {
        ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
            is_procedure(&callee.norm)
        }
        _ => false,
    };
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Call(e) | StmtKind::Discard(e) => procedure(e),
        StmtKind::Assign { value: e, .. }
        | StmtKind::Return { value: Some(e), .. }
        | StmtKind::Decl(Decl {
            init: Some(Init::Expr(e)),
            ..
        }) => procedure(e),
        StmtKind::Context { arms, default, .. } => {
            arms.iter()
                .any(|a| calls_procedure(&a.body.stmts, is_procedure))
                || default
                    .as_ref()
                    .is_some_and(|d| calls_procedure(&d.stmts, is_procedure))
        }
        StmtKind::On { branches, .. } => branches
            .iter()
            .any(|b| calls_procedure(&b.body.stmts, is_procedure)),
        _ => false,
    })
}

/// For each function, which parameters may be passed a view with steps of
/// its own: a view with a bracket after its first range, or a parameter,
/// for-each item, constant holding a view, or row of one that may be such
/// a view. Calls are
/// followed until nothing changes.
pub(super) fn strided_params(program: &Program) -> HashMap<String, Vec<bool>> {
    let funcs: Vec<&Function> = program
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Function(f) => Some(f),
            _ => None,
        })
        .collect();
    let mut flags: HashMap<String, Vec<bool>> = funcs
        .iter()
        .map(|f| (f.name.norm.clone(), vec![false; f.params.len()]))
        .collect();
    loop {
        let mut changed = false;
        for f in &funcs {
            let mut vars: HashSet<String> = f
                .params
                .iter()
                .zip(&flags[&f.name.norm])
                .filter(|(_, s)| **s)
                .map(|(p, _)| p.name.norm.clone())
                .collect();
            let mut calls = Vec::new();
            let mut copy = (*f).clone();
            let mut c = Collect {
                vars: &mut vars,
                calls: &mut calls,
            };
            walk::walk_function(&mut c, &mut copy);
            for (callee, k) in calls {
                if let Some(v) = flags.get_mut(&callee) {
                    if k < v.len() && !v[k] {
                        v[k] = true;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            return flags;
        }
    }
}

/// The calls of one function that pass what may be a view with steps.
struct Collect<'a> {
    vars: &'a mut HashSet<String>,
    calls: &'a mut Vec<(String, usize)>,
}

impl VisitMut for Collect<'_> {
    fn stmt(&mut self, s: &mut Stmt) {
        if let StmtKind::Context { each: Some(fe), .. } = &s.kind {
            if maybe_strided(&fe.array, self.vars) {
                self.vars.insert(fe.item.norm.clone());
            }
        }
        // A constant holding a view (LN-1103) that may have steps of its
        // own: its rows and the constant itself may be passed on (LN-1580).
        if let StmtKind::Decl(d) = &s.kind {
            if let Some(Init::Expr(e)) = &d.init {
                if maybe_strided(e, self.vars) {
                    self.vars.insert(d.name.norm.clone());
                }
            }
        }
        walk::walk_stmt(self, s);
    }

    fn expr(&mut self, e: &mut Expr) {
        match &e.kind {
            ExprKind::Call { callee, args } => {
                for (k, a) in args.iter().enumerate() {
                    if maybe_strided(a, self.vars) {
                        self.calls.push((callee.norm.clone(), k));
                    }
                }
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                // `x.f(args)` is `f(x, args)` (R85).
                for (k, a) in std::iter::once(&**receiver).chain(args).enumerate() {
                    if maybe_strided(a, self.vars) {
                        self.calls.push((method.norm.clone(), k));
                    }
                }
            }
            _ => {}
        }
        walk::walk_expr(self, e);
    }
}

/// May `e` be an array with steps of its own?
fn maybe_strided(e: &Expr, vars: &HashSet<String>) -> bool {
    match &e.kind {
        ExprKind::View { base, rest, .. } => !rest.is_empty() || maybe_strided(base, vars),
        // A transpose swaps the steps (LN-475).
        ExprKind::Transposed { base, order, .. } => {
            order.iter().enumerate().any(|(k, &d)| k != d) || maybe_strided(base, vars)
        }
        ExprKind::Name(n) => vars.contains(&n.norm),
        ExprKind::Index { base, .. } => vars.contains(&base.norm),
        ExprKind::Element { base, .. } => maybe_strided(base, vars),
        _ => false,
    }
}
