//! Checked narrowing (LN-017, LN-018, LN-547; prover proposal 4.8):
//!
//! ```text
//! start context_raw on narrow(raw__millimetres_i to travel__millimetres_i) {
//!     FITS__NARROWED { ... }
//!     TOO_LOW__NARROWED, TOO_HIGH__NARROWED { ... }
//! } end context_raw;
//! ```
//!
//! A value from outside enters with its raw range (R100) and is validated
//! into a destination with a tighter one, as live code with an outcome, so
//! every case is handled. The target is the destination's declaration: its
//! range is written once, where the value lives (K9 chose `to`, freed by
//! `..` ranges).
//!
//! **Lowering.** Right after the literal-naming check (R108), each
//! narrowing becomes the context it stands for, which every later pass, the
//! VM, and native code already run:
//!
//! ```text
//! start context_raw if raw < LOW { TOO_LOW } else if raw > HIGH { TOO_HIGH }
//! else { travel := raw; FITS } end context_raw;
//! ```
//!
//! (`(raw < LOW) or (raw > HIGH)` when the two share a branch.) The bounds
//! are the destination's, copied. The store in `FITS` is proved in range
//! by the arms before it (design notes 5.2a), so it carries no check: the
//! compares are the validation, and nothing is left for `--proven` to
//! refuse. Ada writes the same as a membership test (`if Raw in
//! Travel_Range then Travel := Raw;`) and SPARK proves the store from it;
//! Rust's `u8::try_from(x)` returns a `Result` whose `Err` the caller must
//! handle, as the outcome's branches are here.
//!
//! **Rules** (each an error):
//! - L0950: the destination is a local variable declared with a range
//!   (not `range ?`, not a constant or a parameter);
//! - L0951: a destination with a predicate (`-- invariant` after it)
//!   needs `INVALID__NARROWED`, which isn't built yet (LN-800);
//! - L0952: the value narrowed is a name or a field, read once per test,
//!   and not nullable;
//! - L0953: the value and the destination are whole numbers of the same
//!   unit (a narrowing that converts isn't built, LN-801);
//! - L0954: the branches are `FITS__NARROWED`, `TOO_LOW__NARROWED`, and
//!   `TOO_HIGH__NARROWED`, each once, `FITS__NARROWED` in a branch of its
//!   own.

use std::collections::HashMap;

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::span::Span;

/// The callee name the parser gives `narrow(raw to dest)`.
pub const CALLEE: &str = "narrow";

const FITS: &str = "fits__narrowed";
const TOO_LOW: &str = "too_low__narrowed";
const TOO_HIGH: &str = "too_high__narrowed";

/// What lowering needs of a declaration in scope.
#[derive(Clone)]
struct Target {
    bounds: Option<(Expr, Expr)>,
    constant: bool,
    predicate: bool,
}

pub fn lower(program: &mut Program) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for item in &mut program.items {
        if let Item::Function(f) = item {
            let mut scopes: Vec<HashMap<String, Target>> = Vec::new();
            lower_block(&mut f.body, &mut scopes, &mut diags);
        }
    }
    diags
}

fn lower_block(
    b: &mut Block,
    scopes: &mut Vec<HashMap<String, Target>>,
    diags: &mut Vec<Diagnostic>,
) {
    scopes.push(HashMap::new());
    let proofs = &b.proofs;
    for s in b.stmts.iter_mut() {
        if let StmtKind::On { value, .. } = &s.kind {
            if is_narrow(value) {
                if let Some(lowered) = lower_one(s, scopes, diags) {
                    *s = lowered;
                }
            }
        }
        match &mut s.kind {
            StmtKind::Decl(d) => {
                let predicate = proofs
                    .iter()
                    .any(|p| p.of.as_ref().is_some_and(|n| n.norm == d.name.norm));
                let bounds = match &d.range {
                    Some(RangeSpec::Bounds { low, high, .. }) => Some((low.clone(), high.clone())),
                    _ => None,
                };
                if let Some(top) = scopes.last_mut() {
                    top.insert(
                        d.name.norm.clone(),
                        Target {
                            bounds,
                            constant: d.is_const,
                            predicate,
                        },
                    );
                }
            }
            StmtKind::Context { arms, default, .. } => {
                for a in arms {
                    lower_block(&mut a.body, scopes, diags);
                }
                if let Some(d) = default {
                    lower_block(d, scopes, diags);
                }
            }
            StmtKind::On { branches, .. } => {
                for br in branches {
                    lower_block(&mut br.body, scopes, diags);
                }
            }
            _ => {}
        }
    }
    scopes.pop();
}

/// `narrow(raw to dest)`, as the parser gives it.
fn is_narrow(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { callee, args } if callee.norm == CALLEE && args.len() == 2 && callee.text == CALLEE)
}

/// The type and unit a name ends with: `__millimetres_i`.
fn suffix(n: &Name) -> &str {
    n.norm.rfind("__").map_or("", |k| &n.norm[k..])
}

fn lower_one(
    s: &Stmt,
    scopes: &[HashMap<String, Target>],
    diags: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    let StmtKind::On {
        name,
        value,
        branches,
        end_name,
    } = &s.kind
    else {
        return None;
    };
    let ExprKind::Call { args, .. } = &value.kind else {
        return None;
    };
    let (raw, dest) = (&args[0], &args[1]);
    let ExprKind::Name(dest_name) = &dest.kind else {
        return None;
    };
    let target = scopes.iter().rev().find_map(|m| m.get(&dest_name.norm));
    let bounds = match target {
        Some(Target {
            bounds: Some(b),
            constant: false,
            predicate,
        }) => {
            if *predicate {
                diags.push(
                    Diagnostic::error(
                        "L0951",
                        dest.span,
                        format!(
                            "`{}` has a predicate, so narrowing into it needs `INVALID__NARROWED`, which isn't built yet",
                            dest_name.text
                        ),
                    )
                    .with_help("narrow into a variable without an `-- invariant` line, then check the predicate with a guard (LN-800)"),
                );
                return None;
            }
            b.clone()
        }
        _ => {
            diags.push(
                Diagnostic::error(
                    "L0950",
                    dest.span,
                    format!(
                        "`{}` isn't a local variable declared with a range, so there is nothing to narrow into",
                        dest_name.text
                    ),
                )
                .with_help("declare the destination before the narrowing, with the range it takes: `variable travel__millimetres_i range 0 .. 120__millimetres_i;`"),
            );
            return None;
        }
    };
    let raw_name = match &raw.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Field { field, .. } => Some(field),
        _ => None,
    };
    let Some(raw_name) = raw_name.filter(|n| {
        crate::names::unit(&n.norm).is_none_or(|u| crate::names::nullable_base(u).is_none())
    }) else {
        diags.push(
            Diagnostic::error(
                "L0952",
                raw.span,
                "the value narrowed must be a name or a field that isn't nullable",
            )
            .with_help(
                "store the value in a constant first, and handle `null` before narrowing it",
            ),
        );
        return None;
    };
    if suffix(raw_name) != suffix(dest_name) || !suffix(dest_name).ends_with("_i") {
        diags.push(
            Diagnostic::error(
                "L0953",
                raw.span,
                format!(
                    "`{}` and `{}` aren't whole numbers of the same unit, and a narrowing that converts isn't built",
                    raw_name.text, dest_name.text
                ),
            )
            .with_help("narrow into a destination of the value's own unit, then convert it with a store (LN-801)"),
        );
        return None;
    }
    // The branches: each member once, `FITS` alone.
    let mut fits: Option<Block> = None;
    let mut low: Option<(usize, Block)> = None;
    let mut high: Option<(usize, Block)> = None;
    let mut bad: Option<Span> = None;
    for (k, br) in branches.iter().enumerate() {
        let members: Vec<&Name> = br
            .labels
            .iter()
            .filter_map(|l| match l {
                OnLabel::Member(m) => Some(m),
                _ => None,
            })
            .collect();
        if members.len() != br.labels.len() {
            bad = bad.or(Some(br.labels[0].span()));
            continue;
        }
        for m in &members {
            let slot = match m.norm.as_str() {
                FITS if members.len() == 1 && fits.is_none() => {
                    fits = Some(br.body.clone());
                    continue;
                }
                TOO_LOW if low.is_none() => &mut low,
                TOO_HIGH if high.is_none() => &mut high,
                _ => {
                    bad = bad.or(Some(m.span));
                    continue;
                }
            };
            *slot = Some((k, br.body.clone()));
        }
    }
    let (Some(fits), Some((kl, low_body)), Some((kh, high_body)), None) = (fits, low, high, bad)
    else {
        diags.push(
            Diagnostic::error(
                "L0954",
                bad.unwrap_or(s.span),
                "a narrowing's branches are `FITS__NARROWED`, `TOO_LOW__NARROWED`, and `TOO_HIGH__NARROWED`, each once, with `FITS__NARROWED` in a branch of its own",
            )
            .with_help("handle every outcome (R81): `FITS__NARROWED { ... } TOO_LOW__NARROWED, TOO_HIGH__NARROWED { ... }`"),
        );
        return None;
    };
    let span = value.span;
    let cmp = |op: BinOp, bound: &Expr| Expr {
        id: NodeId::NONE,
        kind: ExprKind::Binary {
            op,
            lhs: Box::new(raw.clone()),
            rhs: Box::new(bound.clone()),
        },
        span,
    };
    let below = cmp(BinOp::Lt, &bounds.0);
    let above = cmp(BinOp::Gt, &bounds.1);
    let arms = if kl == kh {
        vec![Branch {
            cond: Expr {
                id: NodeId::NONE,
                kind: ExprKind::Binary {
                    op: BinOp::Or,
                    lhs: Box::new(below),
                    rhs: Box::new(above),
                },
                span,
            },
            body: low_body,
        }]
    } else {
        vec![
            Branch {
                cond: below,
                body: low_body,
            },
            Branch {
                cond: above,
                body: high_body,
            },
        ]
    };
    let mut fits = fits;
    fits.stmts.insert(
        0,
        Stmt {
            kind: StmtKind::Assign {
                target: dest.clone(),
                value: raw.clone(),
            },
            span,
        },
    );
    Some(Stmt {
        kind: StmtKind::Context {
            name: name.clone(),
            each: None,
            arms,
            default: Some(fits),
            end_name: end_name.clone(),
        },
        span: s.span,
    })
}
