//! The checker's part of array operations (LN-590 to LN-599, `arrays.rs`):
//! where an operation on whole arrays may stand, the kinds of its
//! elements, the reductions and `.each`, and the overlap of a target with
//! its sources (LN-595).

use super::*;
use crate::arrays::{self, Reduction, EACH};

impl Checker {
    /// The number of dimensions of `e` when it is an array that array
    /// operations work on: an array, a row, a field, a view, or an array
    /// operation, of numbers, flags, bit patterns, bytes, or (for `.each`
    /// and the reductions that compare) records and choices. Text is read
    /// and compared whole.
    pub(super) fn array_rank_of(&self, e: &Expr) -> Option<usize> {
        let t = self.ty_of(e, true);
        match (t.dims, &t.kind) {
            (_, Kind::Scalar(Type::Character) | Kind::Collection(..) | Kind::Null) => None,
            (Some(d), _) if d > 0 && d != usize::MAX => Some(d),
            _ => None,
        }
    }

    /// The number of dimensions of the array operation `e` (an operator
    /// with an array operand, other than `==` and `!=`, or `.each`), or
    /// `None` for any other expression. Each side is asked once, so a
    /// chain is asked along its length.
    pub(super) fn array_op_rank(&self, e: &Expr) -> Option<usize> {
        match &e.kind {
            ExprKind::Binary { op, .. } if arrays::elementwise(*op) => {
                let key = (e as *const Expr as usize, e.span);
                if self.single_ops.borrow().contains(&key) {
                    return None;
                }
                // A chain leans left (`a + b + c` is `(a + b) + c`): walk
                // down it once, asking each right operand, so a chain of
                // 100,000 operators is read in one pass (LN-474).
                let mut spine = Vec::new();
                let mut at = e;
                let mut right = None;
                while let ExprKind::Binary { op, lhs, rhs } = &at.kind {
                    if !arrays::elementwise(*op) {
                        break;
                    }
                    spine.push((at as *const Expr as usize, at.span));
                    if let Some(r) = self.array_rank_of(rhs) {
                        right = Some(r);
                    }
                    at = lhs;
                }
                let rank = self.array_rank_of(at).or(right);
                if rank.is_none() {
                    // Nothing in the chain is an array: no part of it is
                    // an array operation either.
                    self.single_ops.borrow_mut().extend(spine);
                }
                rank
            }
            ExprKind::Unary { operand, .. } => self.array_rank_of(operand),
            ExprKind::MethodCall {
                receiver, method, ..
            } if method.norm == EACH => self.array_rank_of(receiver),
            _ => None,
        }
    }

    /// The type of the array operation `e`, of `rank` dimensions: each
    /// element's kind as far as the checker knows it (a comparison gives
    /// flags; `.each` its function's result).
    pub(super) fn array_op_ty(&self, e: &Expr, rank: usize) -> Ty {
        // Arithmetic's elements are numbers or bit patterns, which the
        // checker doesn't tell apart (`scalars.rs` does): asking the
        // operands would walk a chain once more for each of its parts.
        let kind = match &e.kind {
            ExprKind::Binary { op, .. } => match op {
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => Kind::Scalar(Type::Flag),
                _ => Kind::Scalar(Type::Unknown),
            },
            ExprKind::Unary { .. } => Kind::Scalar(Type::Unknown),
            ExprKind::MethodCall { args, .. } => match args.first().map(|a| &a.kind) {
                Some(ExprKind::Name(f)) => match self.lookup(&f.norm) {
                    Some(s) if s.kind == SymKind::Function => s.ty.clone(),
                    _ => Kind::Unknown,
                },
                _ => Kind::Unknown,
            },
            _ => Kind::Unknown,
        };
        let unit = match &e.kind {
            ExprKind::MethodCall { args, .. } => match args.first().map(|a| &a.kind) {
                Some(ExprKind::Name(f)) => self.lookup(&f.norm).and_then(|s| s.unit.clone()),
                _ => None,
            },
            _ => None,
        };
        Ty {
            kind,
            nullable: false,
            dims: Some(rank),
            unit,
        }
    }

    /// The type of `receiver.method(args)` when it is a reduction of an
    /// array (LN-592), or `None`.
    pub(super) fn reduction_ty(&self, receiver: &Expr, method: &Name, args: &[Expr]) -> Option<Ty> {
        let r = Reduction::find(&method.norm, args.len())?;
        self.array_rank_of(receiver)?;
        let elem = self.ty_of(receiver, true);
        Some(match r {
            Reduction::Sum | Reduction::CountOf => Ty {
                kind: Kind::Scalar(Type::Whole),
                nullable: false,
                dims: Some(0),
                unit: match r {
                    Reduction::Sum => elem.unit,
                    _ => Some("count_i".to_string()),
                },
            },
            Reduction::AllOf | Reduction::AnyOf => Ty::scalar(Type::Flag, 0),
            // Null for an empty array, unless its lengths are known above
            // 0 (LN-593).
            Reduction::Minimum | Reduction::Maximum => Ty {
                kind: elem.kind,
                nullable: !self.surely_filled(receiver),
                dims: Some(0),
                unit: elem.unit,
            },
        })
    }

    /// Whether every length of the array `e` is known when compiling and
    /// above 0: of an array operation, its first array's.
    pub(super) fn surely_filled(&self, e: &Expr) -> bool {
        self.const_shape(e)
            .is_some_and(|s| !s.is_empty() && s.iter().all(|&n| n > 0))
    }

    /// The lengths of the array `e`, when all are known when compiling.
    pub(super) fn const_shape(&self, e: &Expr) -> Option<Vec<usize>> {
        // Down to the array it is the shape of, in a loop (LN-758).
        let mut e = e;
        loop {
            e = match &e.kind {
                ExprKind::Binary { lhs, rhs, .. } => {
                    if self.array_rank_of(lhs).is_some() {
                        lhs
                    } else {
                        rhs
                    }
                }
                ExprKind::Unary { operand, .. } => operand,
                ExprKind::MethodCall { receiver, .. } => receiver,
                ExprKind::Transposed { base, .. } => base,
                ExprKind::View { .. } => return self.view_sizes(e),
                _ => return self.target_sizes(e).map(|(s, _)| s),
            };
        }
    }

    /// Let `e` be an array operation where it stands: the right side of an
    /// assignment, a declaration's value, an operand, or a reduction's
    /// array.
    pub(super) fn allow_array(&mut self, e: &Expr) {
        self.array_at = Some(e as *const Expr as usize);
    }

    fn allowed(&mut self, e: &Expr) -> bool {
        let here = e as *const Expr as usize;
        if self.array_at == Some(here) {
            self.array_at = None;
            true
        } else {
            false
        }
    }

    /// An array operation (LN-590): an operator with an array operand, or
    /// `.each` (LN-599).
    pub(super) fn array_operation(&mut self, e: &Expr) {
        if !self.allowed(e) {
            self.err_help(
                "L0920",
                e.span,
                format!(
                    "`{}` works on whole arrays, and an array operation is never a value by itself",
                    crate::units::show(e)
                ),
                "it stands on the right of `:=` to an array or a view, as an operand of another array operation, or before a reduction (`(...).sum()`); store it first, `variable name__unit[...] := ...;`, then use the name",
            );
        }
        match &e.kind {
            // A chain of array operations is read from its left end, in a
            // loop (LN-758): the operators below are each an array
            // operation where they stand.
            ExprKind::Binary { op, .. } => {
                let mut nodes = vec![e];
                let mut cur = e;
                while let ExprKind::Binary { lhs, .. } = &cur.kind {
                    let same = matches!(&lhs.kind, ExprKind::Binary { op: o, .. } if o == op);
                    if !same || self.array_op_rank(lhs).is_none() {
                        break;
                    }
                    nodes.push(lhs);
                    cur = lhs;
                }
                let bottom = nodes.len() - 1;
                for (at, n) in nodes.into_iter().enumerate().rev() {
                    self.array_node(n, at != bottom);
                }
            }
            ExprKind::Unary { operand, .. } => self.array_operand(operand),
            ExprKind::MethodCall { receiver, args, .. } => self.each(e, receiver, args),
            _ => {}
        }
    }

    /// An array operator. `lhs_done`: its left side is the operation below
    /// it in a chain, already checked.
    fn array_node(&mut self, e: &Expr, lhs_done: bool) {
        let ExprKind::Binary { op, lhs, rhs } = &e.kind else {
            return;
        };
        if *op == BinOp::Div(Rounding::Exact) {
            self.division(e);
        }
        if !lhs_done {
            self.array_operand(lhs);
        }
        self.array_operand(rhs);
        if let (Some(a), Some(b)) = (self.array_rank_of(lhs), self.array_rank_of(rhs)) {
            if a != b {
                self.err_help(
                    "L0922",
                    e.span,
                    format!(
                        "the arrays of `{}` have different shapes: {a} and {b} dimension(s)",
                        op.symbol()
                    ),
                    "an operator works on arrays of one shape, element by element, or on an array and a single value; nothing else is spread (LN-591)",
                );
            }
        }
    }

    /// One operand of an array operator: an array (or another operation)
    /// of numbers, flags, or bit patterns, or a single value.
    fn array_operand(&mut self, side: &Expr) {
        if self.array_op_rank(side).is_some() {
            self.allow_array(side);
            self.expr(side);
            return;
        }
        if self.array_rank_of(side).is_some() {
            self.read(side);
            let t = self.ty_of(side, true);
            self.plain_elements(side, &t);
            return;
        }
        self.value(side);
        let t = self.ty_of(side, true);
        if matches!(
            t.kind,
            Kind::Record(_) | Kind::Choice(_) | Kind::Outcome(_) | Kind::Collection(..)
        ) {
            let desc = self.describe(&t);
            self.err_help(
                "L0921",
                side.span,
                format!("an array operator works on numbers, flags, and bit patterns, and this is a {desc}"),
                "records and choices only compare whole, with `==` and `!=`",
            );
        }
    }

    /// The elements of an array an operator reads: present numbers, flags,
    /// or bit patterns.
    fn plain_elements(&mut self, e: &Expr, t: &Ty) {
        if t.nullable {
            self.err_help(
                "L0921",
                e.span,
                format!(
                    "{} may hold null, so it can't be worked on element by element",
                    self.show(e)
                ),
                "copy the present elements into an array that holds none, checking each with `on`",
            );
            return;
        }
        if matches!(
            t.kind,
            Kind::Record(_) | Kind::Choice(_) | Kind::Outcome(_) | Kind::Collection(..)
        ) {
            let desc = self.describe(&Ty {
                dims: Some(0),
                ..t.clone()
            });
            self.err_help(
                "L0921",
                e.span,
                format!("an array operator works on numbers, flags, and bit patterns, and {} holds a {desc}", self.show(e)),
                "records and choices only compare whole, with `==` and `!=`; `.count_of(v)`, `.all_of(v)`, and `.any_of(v)` compare each element",
            );
        }
    }

    /// The array a reduction or `.each` reads: an array operation, or an
    /// array, row, field, or view.
    fn array_source(&mut self, e: &Expr) {
        if self.array_op_rank(e).is_some() {
            self.allow_array(e);
            self.expr(e);
        } else {
            self.read(e);
        }
    }

    /// `receiver.method(args)` when `method` is a reduction's name or
    /// `each` and the receiver is an array: checked here, and `true`;
    /// otherwise `false`, and it is a call (R85).
    pub(super) fn array_method(&mut self, e: &Expr) -> bool {
        let ExprKind::MethodCall {
            receiver,
            method,
            args,
        } = &e.kind
        else {
            return false;
        };
        let reduction = Reduction::named(&method.norm);
        if !reduction && method.norm != EACH {
            return false;
        }
        if self.array_rank_of(receiver).is_none() {
            // `minimum` and `maximum` of two numbers (R85).
            if matches!(method.norm.as_str(), "minimum" | "maximum") && !args.is_empty() {
                return false;
            }
            self.read(receiver);
            let t = self.ty_of(receiver, true);
            if t.kind != Kind::Unknown {
                let desc = self.describe(&t);
                self.err_help(
                    "L0925",
                    method.span,
                    format!(
                        "`{}` works on an array, and `{}` is a {desc}",
                        method.text,
                        crate::units::show(receiver)
                    ),
                    "reduce an array or a view: `readings__count_i.sum()`, `grid__flag[x: first].count_of(true)`",
                );
            }
            for a in args {
                self.value(a);
            }
            return true;
        }
        if method.norm == EACH {
            self.array_operation(e);
            return true;
        }
        let Some(r) = Reduction::find(&method.norm, args.len()) else {
            let r = Reduction::find(&method.norm, 0)
                .or(Reduction::find(&method.norm, 1))
                .expect("a reduction's name");
            self.err(
                "L0618",
                e.span,
                format!(
                    "`{}` takes {} argument(s) but {} were given",
                    method.text,
                    r.arity(),
                    args.len()
                ),
            );
            self.array_source(receiver);
            return true;
        };
        self.array_source(receiver);
        let t = self.ty_of(receiver, true);
        if t.nullable {
            self.err_help(
                "L0921",
                receiver.span,
                format!(
                    "{} may hold null, so it can't be reduced",
                    self.show(receiver)
                ),
                "copy the present elements into an array that holds none, checking each with `on`",
            );
            return true;
        }
        if r.compares() {
            let a = &args[0];
            self.value(a);
            if matches!(t.kind, Kind::Collection(..) | Kind::Outcome(_)) {
                let desc = self.describe(&t);
                self.err_help(
                    "L0925",
                    method.span,
                    format!(
                        "`{}` compares each element, and these elements are a {desc}",
                        method.text
                    ),
                    "an outcome is never compared; a collection is looked up with its own methods",
                );
            } else {
                let want = Ty {
                    dims: Some(0),
                    ..t.clone()
                };
                self.check_store(
                    &want,
                    a,
                    &format!("an element of `{}`", crate::units::show(receiver)),
                    true,
                );
            }
        } else if !matches!(
            t.kind,
            Kind::Scalar(Type::Whole) | Kind::Scalar(Type::Unknown) | Kind::Unknown
        ) {
            let desc = self.describe(&Ty { dims: Some(0), ..t });
            self.err_help(
                "L0925",
                method.span,
                format!(
                    "`{}` works on whole numbers, and these elements are a {desc}",
                    method.text
                ),
                "`.count_of(v)`, `.all_of(v)`, and `.any_of(v)` count and test other elements",
            );
        }
        true
    }

    /// `x.each(f, extra...)` (LN-599): `f` is a function of this program,
    /// pure (R37), whose first parameter takes one element and whose other
    /// parameters take the extra arguments, passed unchanged to every call.
    fn each(&mut self, e: &Expr, receiver: &Expr, args: &[Expr]) {
        self.array_source(receiver);
        let Some(first) = args.first() else {
            self.err_help(
                "L0926",
                e.span,
                "`each` takes the name of the function to apply to every element",
                "write `readings__volts_i.each(clamped__volts_i)`, or with more arguments, passed unchanged to every call, `readings__volts_i.each(clamped__volts_i, LIMIT__VOLTS_I)`",
            );
            return;
        };
        let rest = &args[1..];
        let ExprKind::Name(f) = &first.kind else {
            self.err_help(
                "L0926",
                first.span,
                "`each` takes a function's name, not a value or a call",
                "write the name alone, `x.each(clamped__volts_i)`: `each` calls it with every element",
            );
            for a in rest {
                self.value(a);
            }
            return;
        };
        for a in rest {
            self.value(a);
        }
        let Some(sym) = self.lookup(&f.norm).cloned() else {
            self.err("L0605", f.span, format!("`{}` is not declared", f.text));
            return;
        };
        let problem = if sym.kind != SymKind::Function {
            Some(format!("`{}` is a value, not a function", f.text))
        } else if builtins::find(&f.norm).is_some() {
            Some(format!(
                "`{}` is a built-in; `each` applies a function of this program",
                f.text
            ))
        } else if sym.is_procedure {
            Some(format!(
                "`{}` is a procedure; `each` applies a function, which changes nothing (R37)",
                f.text
            ))
        } else {
            None
        };
        if let Some(msg) = problem {
            self.err_help(
                "L0926",
                f.span,
                msg,
                "declare a function of one element, with any more parameters after it: `function clamped__volts_i(v__volts_i range ..., limit__volts_i range ...) range ... { ... } end clamped__volts_i;`",
            );
            return;
        }
        self.calls
            .entry(self.current.clone())
            .or_default()
            .push((f.norm.clone(), f.span));
        if sym.arity != args.len() {
            self.err_help(
                "L0926",
                e.span,
                format!(
                    "`{}` takes {} argument(s), so `each` passes it each element and {} more, but {} were given",
                    f.text,
                    sym.arity,
                    sym.arity.saturating_sub(1),
                    rest.len()
                ),
                "write the extra arguments after the function's name; each is passed unchanged to every call",
            );
            return;
        }
        let Some((pname, pty)) = sym.params.first().cloned() else {
            return;
        };
        if pty.dims.is_some_and(|d| d > 0) {
            self.err_help(
                "L0926",
                f.span,
                format!(
                    "the first parameter of `{}`, `{pname}`, is an array; `each` passes it one element",
                    f.text
                ),
                "apply a function whose first parameter takes one element",
            );
            return;
        }
        let elem = self.ty_of(receiver, true);
        let special = |k: &Kind| matches!(k, Kind::Record(_) | Kind::Choice(_));
        if (special(&pty.kind) || special(&elem.kind))
            && pty.kind != elem.kind
            && pty.kind != Kind::Unknown
            && elem.kind != Kind::Unknown
        {
            let (w, g) = (
                self.describe(&Ty {
                    dims: Some(0),
                    nullable: false,
                    ..pty.clone()
                }),
                self.describe(&Ty {
                    dims: Some(0),
                    nullable: false,
                    ..elem.clone()
                }),
            );
            self.err_help(
                "L0818",
                receiver.span,
                format!("`{pname}` of `{}` holds a {w}, but these elements are a {g}", f.text),
                "records and choices have no conversions: the name's unit says which type a value holds",
            );
        }
        if (elem.nullable) && !pty.nullable {
            self.err_help(
                "L0815",
                receiver.span,
                format!(
                    "{} may hold null, but `{pname}` of `{}` holds no null",
                    self.show(receiver),
                    f.text
                ),
                "apply a function whose first parameter is nullable, or copy the present elements first",
            );
        }
        for (a, (pname, pty)) in rest.iter().zip(sym.params.iter().skip(1)) {
            let what = format!("{pname}` of `{}", f.text);
            self.check_store(pty, a, &what, true);
        }
    }

    /// `target := value;` where the value is an array operation of `rank`
    /// dimensions: the target is an array or a view of as many, holding
    /// what the operation gives, and no source overlaps it at another
    /// offset (LN-595).
    pub(super) fn array_assignment(&mut self, target: &Expr, value: &Expr, rank: usize) {
        let want = self.target_ty(target);
        let what = target_text(target);
        match want.dims {
            Some(d) if d != rank && d != usize::MAX && want.kind != Kind::Unknown => {
                self.err_help(
                    "L0922",
                    value.span,
                    format!("`{what}` has {d} dimension(s), and this array operation gives {rank}"),
                    "an array operation is stored into an array or a view of its own shape",
                );
                return;
            }
            _ => {}
        }
        self.check_store(&want, value, &what, true);
        let got = self.ty_of(value, true);
        let flag = |k: &Kind| matches!(k, Kind::Scalar(Type::Flag));
        if let (Kind::Scalar(w), Kind::Scalar(g)) = (&want.kind, &got.kind) {
            if (flag(&want.kind) != flag(&got.kind)) && *w != Type::Unknown && *g != Type::Unknown {
                let desc = |t: &Type| match t {
                    Type::Flag => "flags",
                    Type::Whole => "whole numbers",
                    Type::Bits(_) | Type::Byte => "bit patterns",
                    _ => "values",
                };
                self.err_help(
                    "L0818",
                    value.span,
                    format!(
                        "`{what}` holds {}, but this array operation gives {}",
                        desc(w),
                        desc(g)
                    ),
                    "a comparison gives a flag for each element; arithmetic gives numbers",
                );
            }
        }
        self.overlap(target, value);
    }

    /// LN-595: a source viewing the target's array at another offset would
    /// make the result depend on the order the elements are visited, which
    /// a reader can't see. A source is the target itself (the same view,
    /// element by element), or apart from it in some dimension, which the
    /// constants show; any other is refused (L0923). A single value that
    /// reads the target's array is refused too (L0924): read element by
    /// element, it would see elements already written.
    fn overlap(&mut self, target: &Expr, value: &Expr) {
        let Some(root) = root_name(target).cloned() else {
            return;
        };
        let mut sources = Vec::new();
        let mut singles = Vec::new();
        self.split_sources(value, &mut sources, &mut singles);
        // What the target's own brackets read is read before any element
        // is written, but `arrays::lower` reads it again for every element.
        target_parts(target, &mut singles);
        for s in singles {
            if reads_elements(s, &root.norm) {
                self.err_help(
                    "L0924",
                    s.span,
                    format!(
                        "`{}` reads `{}`, which this array operation writes",
                        crate::units::show(s),
                        root.text
                    ),
                    format!(
                        "an array operation reads each element as it writes it, so a single value read from `{0}` could see an element already written: name it first, `constant VALUE__UNIT := ...;`, then use the name",
                        root.text
                    ),
                );
            }
        }
        let want = place_parts(target);
        for s in sources {
            if root_name(s).is_none_or(|r| r.norm != root.norm) {
                continue;
            }
            let have = place_parts(s);
            let (Some(want), Some(have)) = (&want, &have) else {
                self.overlap_error(target, s);
                continue;
            };
            if same_view(want, have) || self.apart(want, have) {
                continue;
            }
            self.overlap_error(target, s);
        }
    }

    fn overlap_error(&mut self, target: &Expr, source: &Expr) {
        let show = crate::units::show;
        self.err_help(
            "L0923",
            source.span,
            format!(
                "`{}` reads the array `{}` writes, at another place, so the result would depend on the order of the elements",
                show(source),
                show(target)
            ),
            "a source may be the target itself, element by element, or a view apart from it; to shift elements, write the loop, which shows the order (LN-595)",
        );
    }

    /// The arrays an array operation reads (`sources`), and the single
    /// values and brackets it reads (`singles`).
    fn split_sources<'e>(
        &self,
        e: &'e Expr,
        sources: &mut Vec<&'e Expr>,
        singles: &mut Vec<&'e Expr>,
    ) {
        match &e.kind {
            // Down a chain's left side while it is an array operation, then
            // the operands in order, in loops (LN-758).
            ExprKind::Binary { .. } if self.array_op_rank(e).is_some() => {
                let mut rights = Vec::new();
                let mut cur = e;
                while let ExprKind::Binary { lhs, rhs, .. } = &cur.kind {
                    rights.push(&**rhs);
                    if matches!(lhs.kind, ExprKind::Binary { .. })
                        && self.array_op_rank(lhs).is_some()
                    {
                        cur = lhs;
                    } else {
                        self.split_sources(lhs, sources, singles);
                        break;
                    }
                }
                for r in rights.into_iter().rev() {
                    self.split_sources(r, sources, singles);
                }
            }
            ExprKind::Unary { operand, .. } if self.array_op_rank(e).is_some() => {
                self.split_sources(operand, sources, singles)
            }
            ExprKind::MethodCall { receiver, args, .. } if self.array_op_rank(e).is_some() => {
                self.split_sources(receiver, sources, singles);
                singles.extend(args.iter().skip(1));
            }
            _ if self.array_rank_of(e).is_some() => {
                sources.push(e);
                target_parts(e, singles);
            }
            _ => singles.push(e),
        }
    }

    /// Whether some dimension keeps the two views apart, by constants: two
    /// positions that differ, or a position or range outside the other's
    /// range.
    fn apart(&self, a: &[Part], b: &[Part]) -> bool {
        let value_of = |n: &Name| {
            self.lookup(&n.norm)
                .and_then(|s| s.int_value)
                .and_then(|v| v.to_i128())
        };
        let konst = |e: &Expr| -> Option<i128> {
            match &e.kind {
                ExprKind::First => Some(0),
                ExprKind::Binary {
                    op: BinOp::Add,
                    lhs,
                    rhs,
                } if matches!(lhs.kind, ExprKind::First) => {
                    fold_constant(rhs, &value_of).and_then(Result::ok)
                }
                _ => fold_constant(e, &value_of).and_then(Result::ok),
            }
        };
        let span = |p: &Part| -> Option<(i128, i128)> {
            match p {
                Part::At(e) => konst(e).map(|s| (s, s + 1)),
                Part::Range(s, Some(n)) => Some((konst(s)?, konst(s)? + konst(n)?)),
                Part::Range(..) | Part::All => None,
            }
        };
        a.iter().zip(b).any(|(p, q)| match (span(p), span(q)) {
            (Some((a0, a1)), Some((b0, b1))) => a1 <= b0 || b1 <= a0,
            _ => false,
        })
    }
}

/// One dimension of a place, as a view sees it (R84): a position, a range
/// (start and length; `None` to the end), or the whole dimension.
#[derive(Debug)]
enum Part<'e> {
    At(&'e Expr),
    Range(&'e Expr, Option<&'e Expr>),
    All,
}

/// Each dimension a place writes or reads, in order, as far as the
/// brackets say; dimensions after the last bracket are whole. `None` for
/// what isn't a place of a variable.
fn place_parts(e: &Expr) -> Option<Vec<Part<'_>>> {
    match &e.kind {
        ExprKind::Name(_) => Some(Vec::new()),
        ExprKind::Index { indices, .. } => Some(indices.iter().map(Part::At).collect()),
        ExprKind::Field { base, .. } => {
            // A field of one record of an array is apart from another's.
            place_parts(base).map(|p| if p.is_empty() { p } else { p })
        }
        ExprKind::Element { base, indices } => {
            let mut p = place_parts(base)?;
            p.extend(indices.iter().map(Part::At));
            Some(p)
        }
        ExprKind::Transposed { base, .. } => place_parts(base),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            let mut p = place_parts(base)?;
            p.push(view_part(
                start,
                length.as_deref().map(Some).unwrap_or(None),
                length.is_none(),
            ));
            for r in rest {
                match &r.length {
                    None => p.push(Part::At(&r.start)),
                    Some(l) => p.push(view_part(&r.start, l.as_ref(), l.is_none())),
                }
            }
            Some(p)
        }
        _ => None,
    }
}

/// A range of a view: `[all]` (a start of `first`, to the end) is the
/// whole dimension.
fn view_part<'e>(start: &'e Expr, length: Option<&'e Expr>, to_end: bool) -> Part<'e> {
    if to_end && matches!(start.kind, ExprKind::First) {
        Part::All
    } else {
        Part::Range(start, length)
    }
}

/// Two places that are the same view: every dimension written alike.
fn same_view(a: &[Part], b: &[Part]) -> bool {
    let n = a.len().max(b.len());
    (0..n).all(|k| match (a.get(k), b.get(k)) {
        (None | Some(Part::All), None | Some(Part::All)) => true,
        (Some(Part::At(x)), Some(Part::At(y))) => same_place(x, y),
        (Some(Part::Range(s, l)), Some(Part::Range(t, m))) => {
            same_place(s, t)
                && match (l, m) {
                    (None, None) => true,
                    (Some(l), Some(m)) => same_place(l, m),
                    _ => false,
                }
        }
        _ => false,
    })
}

/// The expressions inside a place's brackets and paths, which an array
/// operation reads as single values.
fn target_parts<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
    match &e.kind {
        ExprKind::Index { indices, .. } => out.extend(indices.iter()),
        ExprKind::Field { base, .. } | ExprKind::Transposed { base, .. } => target_parts(base, out),
        ExprKind::Element { base, indices } => {
            target_parts(base, out);
            out.extend(indices.iter());
        }
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            target_parts(base, out);
            out.push(start);
            if let Some(l) = length {
                out.push(l);
            }
            for r in rest {
                out.push(&r.start);
                if let Some(Some(l)) = &r.length {
                    out.push(l);
                }
            }
        }
        _ => {}
    }
}

/// Whether `e` reads an element of the variable `root`: its lengths
/// (`.capacity()`, `last`) never change, so they don't count.
fn reads_elements(e: &Expr, root: &str) -> bool {
    let r = |x: &Expr| reads_elements(x, root);
    match &e.kind {
        ExprKind::Length { .. } | ExprKind::DimLength { .. } | ExprKind::Last { .. } => false,
        ExprKind::Name(n) => n.norm == root,
        ExprKind::Index { base, indices } => base.norm == root || indices.iter().any(r),
        ExprKind::Convert { value, .. }
        | ExprKind::RangeCheck { value, .. }
        | ExprKind::IsNull { value, .. } => r(value),
        ExprKind::Transposed { base, .. } | ExprKind::Field { base, .. } => r(base),
        ExprKind::Unary { operand, .. } => r(operand),
        ExprKind::Binary { .. } => e.operands().into_iter().any(r),
        ExprKind::Element { base, indices } => r(base) || indices.iter().any(r),
        ExprKind::Call { args, .. } => args.iter().any(r),
        ExprKind::MethodCall { receiver, args, .. } => r(receiver) || args.iter().any(r),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            r(base)
                || r(start)
                || length.as_deref().is_some_and(r)
                || rest.iter().any(|p| r(&p.start) || p.count().is_some_and(r))
        }
        ExprKind::Holes { parts, .. } => HolePart::values(parts).any(r),
        ExprKind::RecordLit { fields, .. } => fields.iter().any(|f| match &f.init {
            Init::Expr(x) | Init::Fill { value: x, .. } => r(x),
            Init::List { .. } => true,
        }),
        _ => false,
    }
}
