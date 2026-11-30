//! Places read from the IR: a path's steps from a variable or a value
//! (`a[i].b.c[j]`, an IR `LoadPath`, `PathTop` or `StorePath`), a view's
//! base and brackets, a method's receiver, and constants folded as the
//! checker folds them.

use super::*;

/// Where a path starts: a variable, or a value computed first.
#[derive(Clone, Copy)]
pub(super) enum Root {
    Slot(Slot),
    Val(X),
}

/// What a path's steps reach: a record or nullable value, an array, or
/// a single value, each where it is.
pub(super) enum Reached {
    Obj(ObjRef),
    Arr(ArrRef),
    Elem(ABase, Sc),
    /// A collection field: an outcome's payload (LN-1105).
    Coll(CollRef),
}

/// The static type of what a path reaches, without evaluating it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PathTy {
    One(Sc),
    Arr(Sc, Vec<Dim>),
    /// A collection field (LN-1105).
    Coll(CollTy),
    None,
}

/// The array a view is of.
#[derive(Clone, Copy)]
pub(super) enum ViewBase {
    Slot(Slot),
    Val(X),
    /// A path (from the view instruction's own operands).
    Path,
}

/// What `.capacity()` or `.used()` is of.
#[derive(Clone, Copy)]
pub(super) enum LenBase {
    Val(X),
    Slot(Slot),
    /// The rows of an array variable, after the `LengthOf`'s indices.
    Rows(X),
}

/// A language method's receiver: a variable read in place, or a value.
#[derive(Clone, Copy)]
pub(super) enum Recv {
    Slot(Slot),
    Val(X),
}

/// A bracket of a view: its start (or index), and `None` for an index,
/// `Some(None)` for a range to the end, `Some(Some(length))` otherwise.
pub(super) type Bracket = (X, Option<Option<X>>);

impl<'p> Cg<'p> {
    // ----- paths --------------------------------------------------------------

    /// The path an instruction follows: where it starts, its steps, and
    /// the instructions giving its indices, in order.
    fn path_of(&self, x: X) -> (Root, u32, Vec<X>) {
        let ir = self.ir;
        let args = self.argv(x);
        let count = |p: u32| -> usize {
            ir.paths[p as usize]
                .iter()
                .map(|s| match s {
                    PStep::Index(n) => *n,
                    PStep::Field(..) => 0,
                })
                .sum()
        };
        match *self.op(x) {
            Op::LoadPath(slot, p) => (Root::Slot(slot), p, args),
            Op::PathTop(p) => (Root::Val(args[0]), p, args[1..].to_vec()),
            Op::StorePath(slot, p) => (Root::Slot(slot), p, args[1..].to_vec()),
            Op::ViewPath(slot, v, _) => {
                let p = ir.views[v as usize].0;
                let n = count(p);
                (Root::Slot(slot), p, args[..n].to_vec())
            }
            Op::ViewPathTop(v, _) => {
                let p = ir.views[v as usize].0;
                let n = count(p);
                (Root::Val(args[0]), p, args[1..1 + n].to_vec())
            }
            Op::ViewStore(slot, p, _) => {
                let n = count(p);
                (Root::Slot(slot), p, args[1..1 + n].to_vec())
            }
            _ => unreachable!("an instruction with a path"),
        }
    }

    /// Follow the path of `x`, from its root outward: each field at its
    /// offset, each index checked (as native code always did for `a[i].b`,
    /// `r.f[i]`, `f(x)[i]`).
    pub(super) fn walk(&mut self, x: X) -> CR<Reached> {
        let span = self.sp(x);
        let (root, p, idx) = self.path_of(x);
        let ir = self.ir;
        let (steps, spans) = (&ir.paths[p as usize], &ir.path_spans[p as usize]);
        let not_obj = || unsupported(span, "a record or nullable value is needed here");
        let mut cur = match root {
            Root::Slot(slot) => match self.var(slot)?.var {
                Var::Obj(o) => Reached::Obj(o),
                Var::Array(r) => Reached::Arr(r),
                _ => return Err(not_obj()),
            },
            Root::Val(v) => match steps.first() {
                Some(PStep::Field(..)) => Reached::Obj(self.obj(v)?),
                _ => Reached::Arr(self.arr(v)?),
            },
        };
        let mut k = 0;
        for (step, &at_span) in steps.iter().zip(spans) {
            // Text kept as one value is indexed as its characters in use
            // (LN-195).
            if let (PStep::Index(_), Reached::Obj(o)) = (step, &cur) {
                if let Some(n) = self
                    .text_len(o.sc)
                    .filter(|_| self.nullable_base(o.sc).is_none())
                {
                    cur = Reached::Arr(self.text_ref(o.base, n as u64));
                }
            }
            cur = match (step, cur) {
                (PStep::Index(n), Reached::Arr(r)) => {
                    let n = *n;
                    if n > r.dims.len() {
                        return Err(unsupported(at_span, "too many indices"));
                    }
                    let ix = self.indices(&idx[k..k + n], true)?;
                    self.index_addr_from(&r, &ix, x, k, at_span);
                    k += n;
                    let at = self.rax_base();
                    if n == r.dims.len() {
                        if r.elem.is_agg() {
                            Reached::Obj(ObjRef {
                                base: at,
                                sc: r.elem,
                            })
                        } else {
                            Reached::Elem(at, r.elem)
                        }
                    } else {
                        Reached::Arr(r.rows(n, at))
                    }
                }
                (PStep::Field(norm, _), Reached::Obj(o)) => {
                    let rec = self.record_part(o.sc).ok_or_else(|| {
                        unsupported(at_span, "a field of something that is not a record")
                    })?;
                    let f = self
                        .fields(rec)
                        .into_iter()
                        .find(|f| f.norm == *norm)
                        .ok_or_else(|| unsupported(at_span, format!("no field `{norm}`")))?;
                    let at = self.offset_base(o.base, f.offset);
                    if let Some((ty, cap)) = f.coll {
                        Reached::Coll(CollRef {
                            base: at,
                            ty,
                            cap: Some(cap),
                        })
                    } else if !f.dims.is_empty() {
                        Reached::Arr(ArrRef {
                            base: at,
                            elem: f.elem,
                            dims: f.dims.iter().map(|&d| DimV::K(d)).collect(),
                            steps: None,
                            text: None,
                        })
                    } else if f.elem.is_agg() {
                        Reached::Obj(ObjRef {
                            base: at,
                            sc: f.elem,
                        })
                    } else {
                        Reached::Elem(at, f.elem)
                    }
                }
                (PStep::Field(..), _) => return Err(not_obj()),
                (PStep::Index(_), _) => return Err(unsupported(span, "not an array")),
            };
        }
        Ok(cur)
    }

    /// Where a path's place is: a single value (or a record) at an
    /// address, or an array.
    pub(super) fn place(&mut self, x: X) -> CR<Place> {
        Ok(match self.walk(x)? {
            Reached::Obj(o) => Place::Elem(o.base, o.sc),
            Reached::Elem(at, sc) => Place::Elem(at, sc),
            Reached::Arr(r) => Place::Arr(r),
            // A payload is read-only (L0831): only read, by `coll`.
            Reached::Coll(_) => {
                return Err(unsupported(
                    self.sp(x),
                    "a collection payload is read, never a place",
                ))
            }
        })
    }

    /// The static type of what the path of `x` reaches: for a path read
    /// as a value, from the IR's type of the instruction (LN-443), as
    /// `shape` and `array_ty` read it; a path stored into gives no value,
    /// so its place is worked out from the root and the steps. In a test
    /// build the two must agree.
    pub(super) fn path_ty(&mut self, x: X) -> CR<PathTy> {
        let held = self.derived_path_ty(x)?;
        if !matches!(self.op(x), Op::LoadPath(..) | Op::PathTop(_)) {
            return Ok(held);
        }
        let span = self.sp(x);
        let ty = self.ir.ty(x).clone();
        let read = match (&ty, &held) {
            (Type::Array(elem, dims), PathTy::Arr(_, held_dims))
                if dims.len() == held_dims.len() =>
            {
                match self.sc_of(elem, span)? {
                    Some(e) => PathTy::Arr(
                        e,
                        dims.iter()
                            .zip(held_dims)
                            .map(|(d, h)| match d {
                                types::Dim::Fixed(n) => Dim::Fixed(*n),
                                types::Dim::Dynamic => *h,
                            })
                            .collect(),
                    ),
                    None => held.clone(),
                }
            }
            (Type::Array(..), PathTy::Arr(..)) => held.clone(),
            (Type::Array(..), _) => PathTy::None,
            (Type::Nullable(_) | Type::Collection(_) | Type::Void | Type::Unknown, _) => {
                held.clone()
            }
            (t, _) => match self.sc_of(t, span)? {
                Some(sc) => PathTy::One(sc),
                None => held.clone(),
            },
        };
        if cfg!(test) {
            assert!(
                read == held,
                "LN-443: the IR's type {ty:?} of a path (line {}) gives another place than native code worked out",
                span.line
            );
        }
        Ok(read)
    }

    /// `path_ty` as worked out before native code read the IR's types
    /// (LN-443), and for a path stored into: from the root's slot and each
    /// step.
    pub(super) fn derived_path_ty(&mut self, x: X) -> CR<PathTy> {
        let (root, p, _) = self.path_of(x);
        let steps: &'p [PStep] = &self.ir.paths[p as usize];
        let mut cur = match root {
            Root::Slot(slot) => match self.var_of(slot).map(|v| v.var.clone()) {
                Some(Var::Array(r)) => match r.ty() {
                    Ty::A(e, d) => PathTy::Arr(e, d),
                    _ => PathTy::None,
                },
                Some(Var::Obj(o)) => PathTy::One(o.sc),
                Some(Var::Scalar(sc, _)) => PathTy::One(sc),
                _ => PathTy::None,
            },
            Root::Val(v) => match steps.first() {
                Some(PStep::Field(..)) => match self.shape(v)? {
                    Shape::Obj(s) => PathTy::One(s),
                    _ => PathTy::None,
                },
                _ => match self.array_ty(v) {
                    Ok(Ty::A(e, d)) => PathTy::Arr(e, d),
                    _ => PathTy::None,
                },
            },
        };
        for step in steps {
            cur = match (step, cur) {
                (PStep::Index(n), PathTy::Arr(e, d)) if *n < d.len() => {
                    PathTy::Arr(e, d[*n..].to_vec())
                }
                (PStep::Index(n), PathTy::Arr(e, d)) if *n == d.len() => PathTy::One(e),
                (PStep::Field(norm, _), PathTy::One(sc)) => {
                    let Some(rec) = self.record_part(sc) else {
                        return Ok(PathTy::None);
                    };
                    match self.fields(rec).into_iter().find(|f| f.norm == *norm) {
                        Some(FieldInfo {
                            coll: Some((ct, _)),
                            ..
                        }) => PathTy::Coll(ct),
                        Some(f) if f.dims.is_empty() => PathTy::One(f.elem),
                        Some(f) => {
                            PathTy::Arr(f.elem, f.dims.iter().map(|&d| Dim::Fixed(d)).collect())
                        }
                        None => PathTy::None,
                    }
                }
                _ => PathTy::None,
            };
        }
        Ok(cur)
    }

    /// What a stored path's place is, without evaluating it.
    pub(super) fn place_shape(&mut self, x: X) -> CR<Shape> {
        Ok(match self.path_ty(x)? {
            PathTy::Arr(..) => Shape::Array,
            // Text kept as one value is read as its characters (LN-195).
            PathTy::One(sc) if matches!(self.agg_kind(sc), Some(AggKind::Text(_))) => Shape::Array,
            PathTy::Coll(ct) => Shape::Coll(ct),
            PathTy::One(sc) if sc.is_agg() => Shape::Obj(sc),
            PathTy::One(_) | PathTy::None => Shape::Scalar,
        })
    }

    // ----- views --------------------------------------------------------------

    /// A view's base, and its brackets in order.
    pub(super) fn view_parts(&self, x: X) -> CR<(ViewBase, Vec<Bracket>)> {
        let args = self.argv(x);
        let (base, shape) = match *self.op(x) {
            Op::ViewAt(slot, s) => (ViewBase::Slot(slot), s),
            Op::ViewTop(s) => (ViewBase::Val(args[0]), s),
            Op::ViewPath(_, _, s) | Op::ViewPathTop(_, s) | Op::ViewStore(_, _, s) => {
                (ViewBase::Path, s)
            }
            _ => unreachable!("a view"),
        };
        let kinds = &self.ir.shapes[shape as usize];
        let count: usize = kinds
            .iter()
            .map(|k| if *k == ir::CutKind::Count { 2 } else { 1 })
            .sum();
        let mut ops = args[args.len() - count..].iter().copied();
        let mut brackets = Vec::new();
        for kind in kinds {
            let start = ops.next().expect("a bracket");
            brackets.push(match kind {
                ir::CutKind::Index => (start, None),
                ir::CutKind::All => (start, Some(None)),
                ir::CutKind::Count => (start, Some(Some(ops.next().expect("a length")))),
            });
        }
        Ok((base, brackets))
    }

    /// Evaluate a view (an IR view instruction, or the place a
    /// `ViewStore` writes) to a reference: its base first, then its
    /// brackets.
    pub(super) fn view_place(&mut self, x: X) -> CR<ArrRef> {
        let (base, brackets) = self.view_parts(x)?;
        let b = match base {
            ViewBase::Slot(slot) => match self.var(slot)?.var {
                Var::Array(r) => r,
                _ => return Err(unsupported(self.sp(x), "not an array")),
            },
            ViewBase::Val(v) => self.arr(v)?,
            ViewBase::Path => match self.walk(x)? {
                Reached::Arr(r) => r,
                // A text field or element (LN-195).
                Reached::Obj(o) if self.text_len(o.sc).is_some() => {
                    let n = self.text_len(o.sc).expect("text");
                    self.text_ref(o.base, n as u64)
                }
                _ => return Err(unsupported(self.sp(x), "not an array")),
            },
        };
        self.view(b, &brackets, x)
    }

    // ----- receivers ------------------------------------------------------------

    /// A language method call's receiver, method, and arguments.
    pub(super) fn method_parts(&self, x: X) -> (Recv, Method, Vec<X>) {
        let args = self.argv(x);
        match *self.op(x) {
            Op::MethodAt(slot, m, _) => (Recv::Slot(slot), m, args),
            Op::MethodTop(m, _) => (Recv::Val(args[0]), m, args[1..].to_vec()),
            _ => unreachable!("a method call"),
        }
    }

    pub(super) fn recv_shape(&mut self, r: Recv) -> CR<Shape> {
        match r {
            Recv::Val(x) => self.shape(x),
            Recv::Slot(slot) => Ok(match self.var_of(slot).map(|v| &v.var) {
                Some(Var::Array(_)) => Shape::Array,
                Some(Var::Obj(o)) => Shape::Obj(o.sc),
                Some(Var::Coll(c)) => Shape::Coll(c.ty),
                _ => Shape::Scalar,
            }),
        }
    }

    pub(super) fn recv_coll(&mut self, r: Recv, span: Span) -> CR<CollRef> {
        match r {
            Recv::Val(x) => self.coll(x),
            Recv::Slot(slot) => match self.var(slot)?.var {
                Var::Coll(c) => Ok(c),
                _ => Err(unsupported(span, "a collection is needed here")),
            },
        }
    }

    /// A receiver as text: (address slot, length slot), as
    /// `text_arg_with` gives it.
    pub(super) fn recv_text(&mut self, r: Recv, trim: bool, span: Span) -> CR<(Loc, Loc)> {
        let Recv::Slot(slot) = r else {
            let Recv::Val(x) = r else { unreachable!() };
            return self.text_arg_with(x, trim);
        };
        let (p, n) = (self.temp(), self.temp());
        let text = match self.var(slot)?.var {
            Var::Array(r) => Ok(r),
            Var::Obj(o) if self.text_len(o.sc).is_some() => {
                let len = self.text_len(o.sc).expect("a named text");
                Ok(self.text_ref(o.base, len as u64))
            }
            Var::Scalar(sc, loc) => {
                self.load_loc(Rax, loc);
                Err(Val::of(sc))
            }
            Var::Obj(o) => {
                self.addr_of(Rax, o.base);
                Err(self.load_value(o.sc, span)?)
            }
            Var::Coll(_) => return Err(unsupported(span, "a collection can't be used here")),
        };
        self.text_into(text, p, n, span, trim)?;
        Ok((p, n))
    }

    /// The text of an array or a single character into the slots `p`
    /// (address) and `n` (length).
    pub(super) fn text_into(
        &mut self,
        text: Result<ArrRef, Val>,
        p: Loc,
        n: Loc,
        span: Span,
        trim: bool,
    ) -> CR<()> {
        match text {
            Ok(r) => {
                if r.elem != Sc::Char || r.dims.len() != 1 {
                    return Err(unsupported(span, "text is needed here"));
                }
                self.needs_rows(&r, span, "a text helper")?;
                self.addr_of(Rcx, r.base);
                self.a.store(W64, p.mem(0), Rcx);
                // Every character in use, trailing spaces too (LN-195).
                let _ = trim;
                self.dim(Rdx, r.dims[0]);
                self.a.store(W64, n.mem(0), Rdx);
            }
            Err(v) => {
                if v.sc != Sc::Char {
                    return Err(unsupported(span, "text is needed here"));
                }
                let byte = self.temp();
                self.a.store(W64, byte.mem(0), Rax);
                self.a.lea(Rax, byte.mem(0));
                self.a.store(W64, p.mem(0), Rax);
                self.a.store_imm(W64, n.mem(0), 1);
            }
        }
        Ok(())
    }

    // ----- constants -------------------------------------------------------------

    /// The value of constant arithmetic, folded as the checker folds it
    /// (`check::fold_constant`): literals, constants, `to_count`, `-`, and
    /// `+ - * / rem mod` that stay inside 64 bits.
    pub(super) fn fold(&self, x: X) -> Option<i128> {
        let fits = |v: i128| i64::try_from(v).is_ok();
        match *self.op(x) {
            Op::Const(k) => match &self.ir.consts[k as usize] {
                Value::Int(v) => Some(*v as i128),
                _ => None,
            },
            Op::Load(slot) => self.var_of(slot).and_then(|v| v.konst),
            Op::CallBuiltin(ir::Builtin::ToCount, 1) => self.fold(self.arg(x, 0)),
            Op::Negate => {
                let v = -self.fold(self.arg(x, 0))?;
                fits(v).then_some(v)
            }
            // A chain from its left end, in a loop (LN-758).
            Op::Binary(op) => {
                use BinOp::*;
                if !matches!(op, Add | Sub | Mul | Div(_) | Rem | Mod) {
                    return None;
                }
                let mut nodes = vec![x];
                let mut base = self.arg(x, 0);
                while matches!(self.op(base), Op::Binary(o) if *o == op) {
                    nodes.push(base);
                    base = self.arg(base, 0);
                }
                let mut l = self.fold(base)?;
                for n in nodes.into_iter().rev() {
                    let r = self.fold(self.arg(n, 1))?;
                    if !fits(l) || !fits(r) {
                        return None;
                    }
                    if matches!(op, Div(_) | Rem | Mod) && r == 0 {
                        return None;
                    }
                    l = match crate::semantics::binary(op, l as i64, r as i64)? {
                        Ok(v) => i128::from(v),
                        Err(_) => return None,
                    };
                }
                Some(l)
            }
            _ => None,
        }
    }

    /// Field `k` of record type `r`, named as declared (for messages).
    pub(super) fn field_name(&self, r: u32, k: usize) -> Name {
        let info = &self.ir.records[r as usize];
        Name {
            text: info.texts[k].clone(),
            norm: info.fields[k].clone(),
            span: Span::default(),
            id: crate::ast::NodeId::NONE,
        }
    }
}
