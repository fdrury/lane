//! A local the shape of an array parameter (LN-058, R42, R75):
//!
//! ```text
//! function shifted__count_i(xs__count_i[] range 0 .. 9__count_i) range 0 .. 9__count_i
//! -- requires xs__count_i.capacity() <= 64__count_i;
//! {
//!     variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := xs__count_i;
//!     ...
//! }
//! ```
//!
//! `copy__count_i` has `xs__count_i`'s lengths, known only when the
//! program runs, and starts as a copy of it. Its storage is fixed when
//! compiling (R5): the most the routine's `-- requires` lets the parameter
//! hold (LN-034), or the parameter's own size when it states one
//! (`xs__count_i[16__count_i]`). A parameter whose most isn't stated is
//! L0869; `same as` anything but an array parameter of the routine, a
//! value other than the parameter itself, or no value, is L0868.
//!
//! **Lowering.** Right after parsing, each such declaration becomes what
//! a constant holding a view already is (LN-1103): its sizes placeholders
//! (`Expr::view_length`), its dimensions' names the parameter's, and
//! `holds_view` set, so the checker, the ranges, and every engine read its
//! lengths as the parameter's; `copy_room` makes the copy always taken,
//! into storage of that many elements (`Op::DeclareView`), never read in
//! place, since the local is written and the parameter isn't.
//!
//! Compared: C99's variable-length array (`int copy[n];`) sizes the
//! stack when it runs, which certified C forbids (MISRA C rule 18.8); Ada
//! declares `Copy : Vector := Xs;` with `Xs`'s bounds on a secondary stack
//! sized when it runs; SPARK keeps Ada's form and proves the stack's bound
//! separately. Lane takes Ada's spelling of the intent and C's fixed
//! storage: the shape comes from the parameter, the storage from its
//! stated most, so the stack stays known when compiling (R5).

use std::collections::HashMap;

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::names;
use crate::span::Span;

/// The callee name of the marker the parser leaves for `[same as xs]`.
const MARKER: &str = "#same_as";

/// The size the parser writes for `[same as of]`, until `lower` reads it.
pub fn marker(of: Name, span: Span) -> Expr {
    Expr {
        id: NodeId::NONE,
        kind: ExprKind::Call {
            callee: Name {
                text: MARKER.into(),
                norm: MARKER.into(),
                span,
                id: NodeId::NONE,
            },
            args: vec![Expr {
                id: NodeId::NONE,
                span: of.span,
                kind: ExprKind::Name(of),
            }],
        },
        span,
    }
}

/// The parameter a declaration's `[same as xs]` names, if it is one.
fn marked(d: &Decl) -> Option<(&Name, Span)> {
    match d.dims.as_slice() {
        [Expr {
            kind: ExprKind::Call { callee, args },
            span,
            ..
        }] if callee.norm == MARKER => match args.as_slice() {
            [Expr {
                kind: ExprKind::Name(n),
                ..
            }] => Some((n, *span)),
            _ => None,
        },
        _ => None,
    }
}

/// Size every `[same as xs]` local, or report why it can't be.
pub fn lower(program: &mut Program) -> Vec<Diagnostic> {
    let consts = crate::ranges::constants(program);
    let mut diags = Vec::new();
    for item in &mut program.items {
        match item {
            Item::Function(f) => {
                let params = f.params.clone();
                let requires = f.requires.clone();
                let mut walk = Walk {
                    params: &params,
                    requires: &requires,
                    consts: &consts,
                    diags: &mut diags,
                };
                walk.block(&mut f.body);
            }
            Item::Decl(d) => {
                if let Some((of, span)) = marked(d) {
                    diags.push(shape_error(
                        span,
                        format!("`{}` is declared outside a routine, so it has no parameter to take the shape of", d.name.text),
                        &of.text,
                    ));
                    plain_sized(d, 1, span);
                }
            }
            _ => {}
        }
    }
    diags
}

/// After an error, `d` with sizes of 1 in place of the marker, so the
/// checker reads it without repeating the error.
fn plain_sized(d: &mut Decl, rank: usize, span: Span) {
    d.dims = (0..rank.max(1))
        .map(|_| Expr {
            id: NodeId::NONE,
            kind: ExprKind::Int(crate::lexer::Num::named("1", "count_i")),
            span,
        })
        .collect();
}

fn shape_error(span: Span, message: String, of: &str) -> Diagnostic {
    Diagnostic::error("L0868", span, message).with_help(format!(
        "`[same as {of}]` declares, in a routine, a copy of its array parameter `{of}`: `variable copy__count_i[same as {of}] := {of};` (LN-058); otherwise write the size, a constant"
    ))
}

struct Walk<'a> {
    params: &'a [Param],
    requires: &'a [Expr],
    consts: &'a HashMap<String, crate::semantics::Huge>,
    diags: &'a mut Vec<Diagnostic>,
}

impl Walk<'_> {
    fn block(&mut self, b: &mut Block) {
        for s in &mut b.stmts {
            match &mut s.kind {
                StmtKind::Decl(d) => self.decl(d),
                StmtKind::Context { arms, default, .. } => {
                    for a in arms {
                        self.block(&mut a.body);
                    }
                    if let Some(d) = default {
                        self.block(d);
                    }
                }
                StmtKind::On { branches, .. } => {
                    for br in branches {
                        self.block(&mut br.body);
                    }
                }
                _ => {}
            }
        }
    }

    fn decl(&mut self, d: &mut Decl) {
        let Some((of, span)) = marked(d) else {
            self.fixed_copy(d);
            return;
        };
        let of = of.clone();
        if let Err(rank) = self.shape(d, &of, span) {
            plain_sized(d, rank, span);
        }
    }

    /// LN-1652: `variable copy__count_i[CAP] := xs__count_i;`, for an
    /// array parameter `xs` whose length is known only when the program
    /// runs, stops unless the lengths are equal (L1011). It is refused
    /// when compiling (L0877) unless the routine states the length,
    /// `-- requires xs.capacity() == CAP;`; text is copied by what it
    /// holds, so it is left alone. Compared: Ada checks the lengths when
    /// it runs (Constraint_Error), SPARK must prove them equal from the
    /// subprogram's own precondition, and Rust makes the conversion
    /// fallible (`<[T; N]>::try_from(xs)`). Lane takes SPARK's reading,
    /// as for every other check it settles when compiling: the
    /// routine's own lines show it, not its callers' arrays. Filling the
    /// rest was weighed and left out: a length-3 parameter stored into
    /// 8 elements needs a value for the other 5 that nobody wrote.
    fn fixed_copy(&mut self, d: &Decl) {
        if d.dims.is_empty() || names::is_text_unit(&d.name.norm) {
            return;
        }
        let Some(Init::Expr(Expr {
            kind: ExprKind::Name(n),
            span,
            ..
        })) = &d.init
        else {
            return;
        };
        let Some(p) = self.params.iter().find(|p| p.name.norm == n.norm) else {
            return;
        };
        if p.dims.len() != d.dims.len() {
            return;
        }
        for (k, (want, has)) in d.dims.iter().zip(&p.dims).enumerate() {
            if has.is_some() {
                continue;
            }
            let Some(size) = self.fold(want) else { return };
            if self.stated_as(p, k, true) == Some(size) {
                continue;
            }
            let what = match p.names.get(k) {
                Some(dim) => format!("{}.{}.capacity()", p.name.text, dim.text),
                None => format!("{}.capacity()", p.name.text),
            };
            self.diags.push(
                Diagnostic::error(
                    "L0877",
                    *span,
                    format!(
                        "`{}` holds {size} element(s){}, and `{}`'s length is known only when the program runs, so this copy would stop unless they are equal (L1011)",
                        d.name.text,
                        p.names.get(k).map(|dim| format!(" along `{}`", dim.text)).unwrap_or_default(),
                        p.name.text
                    ),
                )
                .with_help(format!(
                    "take the parameter's shape, `variable {}[same as {}] := {};` (LN-058), or state its length before the routine's body, `-- requires {what} == {};`",
                    d.name.text,
                    p.name.text,
                    p.name.text,
                    crate::units::show(want)
                )),
            );
            return;
        }
    }

    /// Lower `d`, `[same as of]`; `Err(rank)` after reporting why it
    /// can't be.
    fn shape(&mut self, d: &mut Decl, of: &Name, span: Span) -> Result<(), usize> {
        let Some(p) = self.params.iter().find(|p| p.name.norm == of.norm) else {
            self.diags.push(shape_error(
                span,
                format!(
                    "`{}` isn't a parameter of this routine, so `{}` can't take its shape",
                    of.text, d.name.text
                ),
                &of.text,
            ));
            return Err(1);
        };
        if p.dims.is_empty() {
            self.diags.push(
                Diagnostic::error(
                    "L0868",
                    span,
                    format!(
                        "`{}` is a single value, not an array, so it has no shape to take",
                        of.text
                    ),
                )
                .with_help(format!(
                    "a single value is copied with no size: `variable {} := {};`",
                    d.name.text, of.text
                )),
            );
            return Err(1);
        }
        let copies = matches!(&d.init, Some(Init::Expr(Expr { kind: ExprKind::Name(n), .. })) if n.norm == of.norm);
        if !copies {
            self.diags.push(shape_error(
                span,
                format!(
                    "`{}` takes the shape of `{}`, so it starts as a copy of it: its value is `{}`",
                    d.name.text, of.text, of.text
                ),
                &of.text,
            ));
            d.names = p.names.clone();
            return Err(p.dims.len());
        }
        // The most each dimension holds: its own size, or the routine's
        // `-- requires`.
        let mut room: u64 = 1;
        for (k, dim) in p.dims.iter().enumerate() {
            let most = match dim {
                Some(size) => self.fold(size),
                None => self.stated_as(p, k, false),
            };
            let Some(most) = most.filter(|&m| m >= 0) else {
                let what = match p.names.get(k) {
                    Some(n) => format!("{}.{}.capacity()", of.text, n.text),
                    None => format!("{}.capacity()", of.text),
                };
                self.diags.push(
                    Diagnostic::error(
                        "L0869",
                        span,
                        format!(
                            "`{}` takes the shape of `{}`, whose most isn't stated, so its storage isn't known when compiling (R5)",
                            d.name.text, of.text
                        ),
                    )
                    .with_help(format!(
                        "state the most `{}` holds, a constant, before the routine's body: `-- requires {what} <= MAX__COUNT_I;` (LN-034); every call then shows it",
                        of.text
                    )),
                );
                d.names = p.names.clone();
                return Err(p.dims.len());
            };
            room = room.saturating_mul(most.max(0) as u64);
        }
        d.dims = (0..p.dims.len()).map(|_| Expr::view_length(span)).collect();
        d.names = p.names.clone();
        d.holds_view = true;
        d.copy_room = Some(room);
        Ok(())
    }

    fn fold(&self, e: &Expr) -> Option<i128> {
        match crate::check::fold_constant(e, &|n: &Name| {
            self.consts.get(&n.norm).and_then(|v| v.to_i128())
        }) {
            Some(Ok(v)) => Some(v),
            _ => None,
        }
    }

    /// The most dimension `k` of `p` holds by a `-- requires` line:
    /// `xs.capacity() <= N`, `< N`, or `== N` (either way round, in an
    /// `and` too), with `N` constant; with `exact`, `== N` only.
    fn stated_as(&self, p: &Param, k: usize, exact: bool) -> Option<i128> {
        let mut best: Option<i128> = None;
        for r in self.requires {
            self.stated_in(r, p, k, exact, &mut best);
        }
        best
    }

    fn stated_in(&self, e: &Expr, p: &Param, k: usize, exact: bool, best: &mut Option<i128>) {
        let ExprKind::Binary { op, lhs, rhs } = &e.kind else {
            return;
        };
        if *op == BinOp::And {
            for o in e.operands() {
                self.stated_in(o, p, k, exact, best);
            }
            return;
        }
        let (op, bound) = if self.is_length(lhs, p, k) {
            (*op, rhs)
        } else if self.is_length(rhs, p, k) {
            let flipped = match op {
                BinOp::Ge => BinOp::Le,
                BinOp::Gt => BinOp::Lt,
                BinOp::Le => BinOp::Ge,
                BinOp::Lt => BinOp::Gt,
                o => *o,
            };
            (flipped, lhs)
        } else {
            return;
        };
        let Some(n) = self.fold(bound) else { return };
        let most = match op {
            BinOp::Eq => n,
            BinOp::Le if !exact => n,
            BinOp::Lt if !exact => n - 1,
            _ => return,
        };
        *best = Some(best.map_or(most, |b| b.min(most)));
    }

    /// Is `e` the length of dimension `k` of `p`: `xs.capacity()`, or
    /// `grid.x.capacity()` for a named dimension?
    fn is_length(&self, e: &Expr, p: &Param, k: usize) -> bool {
        let ExprKind::Length { base, used: false } = &e.kind else {
            return false;
        };
        match &base.kind {
            ExprKind::Name(n) => p.names.is_empty() && k == 0 && n.norm == p.name.norm,
            ExprKind::Field { base, field } => {
                matches!(&base.kind, ExprKind::Name(n) if n.norm == p.name.norm)
                    && p.names.get(k).is_some_and(|d| d.norm == field.norm)
            }
            _ => false,
        }
    }
}
