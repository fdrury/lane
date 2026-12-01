//! Lengths known when compiling (LN-590): the arrays of an operation, and
//! an operation and its target, have the same length in each dimension.
//! A length known only when the program runs is compared before the pass
//! (`lower.rs`, L1011).

use super::{elementwise, EACH};
use crate::ast::*;
use crate::diag::Diagnostic;
use crate::typed::{elements, Table};
use crate::types::{Dim, Type};

/// L0922 for each operation whose lengths differ when compiling.
pub fn check(program: &Program) -> Vec<Diagnostic> {
    let t = &program.typed;
    let mut diags = Vec::new();
    crate::typed::each_expr(program, &mut |e| {
        if let ExprKind::Binary { op, lhs, rhs } = &e.kind {
            // `==` and `!=` compare whole arrays of one shape: of lengths
            // known to differ, they stop every time (L1011), so it is
            // reported now (R100, LN-1487).
            if elementwise(*op) || matches!(op, BinOp::Eq | BinOp::Ne) {
                if let (Some((_, a)), Some((_, b))) = (elements(t.ty(lhs)), elements(t.ty(rhs))) {
                    let what = format!("the arrays of `{}` have", op.symbol());
                    if let Some(d) = differ(&a, &b, e, &what) {
                        diags.push(d);
                    }
                }
            }
        }
    });
    for item in &program.items {
        if let Item::Function(f) = item {
            block(t, &f.body, &mut diags);
        }
    }
    diags
}

fn is_op(t: &Table, e: &Expr) -> bool {
    let shape = match &e.kind {
        ExprKind::Binary { op, .. } => elementwise(*op),
        ExprKind::Unary { .. } => true,
        ExprKind::MethodCall { method, .. } => method.norm == EACH,
        _ => false,
    };
    shape && elements(t.ty(e)).is_some()
}

fn block(t: &Table, b: &Block, diags: &mut Vec<Diagnostic>) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Decl(d) => {
                if let (Some(Init::Expr(v)), Some(sym)) = (&d.init, t.sym(&d.name)) {
                    if is_op(t, v) {
                        let what = format!("`{}` and this array operation have", d.name.text);
                        stored(t, &sym.ty.clone(), v, &what, diags);
                    }
                }
            }
            StmtKind::Assign { target, value } if is_op(t, value) => {
                let what = format!(
                    "`{}` and this array operation have",
                    crate::units::show(target)
                );
                stored(t, t.ty(target), value, &what, diags);
            }
            StmtKind::Context { arms, default, .. } => {
                for arm in arms {
                    block(t, &arm.body, diags);
                }
                if let Some(d) = default {
                    block(t, d, diags);
                }
            }
            StmtKind::On { branches, .. } => {
                for b in branches {
                    block(t, &b.body, diags);
                }
            }
            _ => {}
        }
    }
}

/// The operation `value` stored where an array of type `want` is held.
fn stored(t: &Table, want: &Type, value: &Expr, what: &str, diags: &mut Vec<Diagnostic>) {
    if let (Some((_, a)), Some((_, b))) = (elements(want), elements(t.ty(value))) {
        if let Some(d) = differ(&a, &b, value, what) {
            diags.push(d);
        }
    }
}

/// L0922 when two shapes have different lengths known when compiling.
fn differ(a: &[Dim], b: &[Dim], at: &Expr, what: &str) -> Option<Diagnostic> {
    if a.len() != b.len() {
        return None;
    }
    let k =
        (0..a.len()).find(|&k| matches!((a[k], b[k]), (Dim::Fixed(x), Dim::Fixed(y)) if x != y))?;
    let (Dim::Fixed(x), Dim::Fixed(y)) = (a[k], b[k]) else {
        return None;
    };
    let dim = if a.len() > 1 {
        format!(" in dimension {}", k + 1)
    } else {
        String::new()
    };
    Some(
        Diagnostic::error(
            "L0922",
            at.span,
            format!("{what} different lengths{dim}: {x} and {y}"),
        )
        .with_help("an array operation works on arrays of one shape, element by element; a view picks the part of an array of the length wanted"),
    )
}
