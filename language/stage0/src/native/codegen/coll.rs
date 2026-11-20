//! Named text types (R95), views (R84), the text helpers (10.6), and
//! collections (R88, R92), compiled with the same templates as the rest of
//! `codegen.rs`. The semantics are those of `crate::collections`, which the
//! VM and the tree-walker share.
//!
//! **Collection layout.** A collection is one block of memory:
//! `[count][head][capacity]` (8 bytes each), then `capacity` item slots,
//! then (a map) `capacity` value slots, starting at the next multiple of 8.
//! A queue is a ring buffer: its oldest item is at `head`. A set keeps its
//! items, and a map its keys (and the values beside them), sorted (R88) in
//! the slots from `head` on, never wrapping, and finds them by binary
//! search. Taking the first moves `head` up one place, so it is O(1) like
//! taking the last; inserting moves the items on the nearer side: those
//! before the position down one place (and `head` with them) when there is
//! room below, otherwise those after it up one place (`std; rep movsb`).
//! An emptied set or map starts at slot 0 again. The capacity is in the block because a
//! parameter takes a collection of any capacity.
//!
//! **Order** (R88) is a generated routine per key type: numbers signed,
//! characters, flags, bit patterns, and choices unsigned, text by its bytes,
//! records field by field in declaration order, a null field first. A set
//! with its own order (R103) gets routines of its own (`emit_ordered_cmp`).

use super::*;

/// Offsets of the header words of a collection.
pub(super) const COUNT: i32 = 0;
pub(super) const HEAD: i32 = 8;
pub(super) const CAPACITY: i32 = 16;
pub(super) const ITEMS: i32 = 24;

/// Text, evaluated: an array (with its length), or a single value (a
/// character is a text of one).
pub(super) enum Source {
    Arr(ArrRef),
    Scalar(Val, Loc),
}

/// The bytes a collection of `cap` items takes.
fn coll_bytes(ct: &CollTy, cap: u64) -> u64 {
    let items = (cap * ct.item.size() as u64).div_ceil(8) * 8;
    let values = match ct.kind {
        CollKind::Map => cap * ct.value.size() as u64,
        _ => 0,
    };
    ITEMS as u64 + items + values
}

/// Does any statement in `stmts` mention `norm`?
fn stmts_mention(stmts: &[Stmt], norm: &str) -> bool {
    let init = |i: &Init| match i {
        Init::Expr(e) | Init::Fill { value: e, .. } => mentions(e, norm),
        Init::List { .. } => true,
    };
    let opt = |e: &Option<Expr>| e.as_ref().is_some_and(|e| mentions(e, norm));
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Decl(d) => init(&d.init) || d.dims.iter().any(|e| mentions(e, norm)),
        StmtKind::Assign { target, value } => mentions(target, norm) || mentions(value, norm),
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

impl<'p> Cg<'p> {
    // ----- named text types (R95) -------------------------------------------

    /// The type of a named text of `n` characters kept as one value.
    pub(super) fn text_agg(&mut self, n: u32) -> Sc {
        if let Some(&s) = self.text_aggs.get(&n) {
            return s;
        }
        let id = self.aggs.len() as u16;
        self.aggs.push(AggInfo {
            kind: AggKind::Text(n),
            align: 1,
        });
        let s = Sc::Agg(id, n);
        self.text_aggs.insert(n, s);
        s
    }

    /// The characters in a named text kept as one value, or in what a
    /// nullable one holds.
    pub(super) fn text_len(&self, sc: Sc) -> Option<u32> {
        let s = self.nullable_base(sc).unwrap_or(sc);
        match self.agg_kind(s)? {
            AggKind::Text(n) => Some(*n),
            _ => None,
        }
    }

    /// Evaluate text (or another single value) for storing.
    pub(super) fn text_source(&mut self, e: &'p Expr) -> CR<Source> {
        if self.is_array(e)? {
            return Ok(Source::Arr(self.arr(e)?));
        }
        if self.shape(e)? != Shape::Scalar {
            return Err(unsupported(e.span, "text is needed here"));
        }
        let v = self.expr(e)?;
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        Ok(Source::Scalar(v, t))
    }

    /// Store into the array `dst` as `x := value;` does (VM: `store_into`):
    /// shorter text is padded, and a single character is a text of one.
    pub(super) fn store_source(&mut self, src: Source, dst: &ArrRef, span: Span) -> CR<()> {
        match src {
            Source::Arr(r) => self.copy_array(&r, dst, span, StoreMode::Assign),
            Source::Scalar(v, t)
                if v.sc == Sc::Char && dst.elem == Sc::Char && dst.dims.len() == 1 =>
            {
                self.char_text(dst.base, dst.dims[0], t);
                Ok(())
            }
            Source::Scalar(v, _) => Err(trap(
                "L1010",
                span,
                format!("cannot store a {} where a array is held", v.sc.kind()),
            )),
        }
    }

    /// The character in slot `t`, then spaces: `len` bytes at `base`.
    fn char_text(&mut self, base: ABase, len: DimV, t: Loc) {
        self.addr_of(Rdi, base);
        self.a.load(W64, Rax, t.mem(0));
        self.a.store8(Mem::Base(Rdi, 0), Rax);
        self.a.alu_ri(Alu::Add, W64, Rdi, 1);
        self.dim(Rcx, len);
        self.a.alu_ri(Alu::Sub, W64, Rcx, 1);
        self.a.mov_ri(W32, Rax, b' ' as i32);
        self.a.rep_stos(1);
    }

    /// Fit the value of `e` into `n` characters at `dst` (VM: `fit_text`):
    /// shorter text is padded with spaces, a single character is a text of
    /// one, and longer text stops (L1011), never truncated.
    pub(super) fn fit_text(&mut self, dst: ABase, n: u32, e: &'p Expr, span: Span) -> CR<()> {
        let src = self.text_source(e)?;
        self.fit_source(dst, n, src, span)
    }

    /// `fit_text` of a value already evaluated.
    pub(super) fn fit_source(&mut self, dst: ABase, n: u32, src: Source, span: Span) -> CR<()> {
        let r = match src {
            Source::Scalar(v, t) if v.sc == Sc::Char => {
                self.char_text(dst, DimV::K(n as u64), t);
                return Ok(());
            }
            Source::Scalar(v, _) => {
                return Err(trap(
                    "L1010",
                    span,
                    format!("expected text, found a {}", v.sc.kind()),
                ))
            }
            Source::Arr(r) => r,
        };
        if r.elem != Sc::Char || r.dims.len() != 1 {
            return Err(trap("L1010", span, "expected text, found a array"));
        }
        let help = "text longer than its type is never truncated silently";
        let msg = |m: &str| format!("text of {m} characters doesn't fit in a text of {n}");
        match r.dims[0] {
            DimV::K(m) if m > n as u64 => {
                return Err(type_error(
                    Diagnostic::error("L1011", span, msg(&m.to_string())).with_help(help),
                ))
            }
            DimV::K(_) => {}
            DimV::At(loc) => {
                let d = Diagnostic::error("L1011", span, msg(&ph('d', 0))).with_help(help);
                let fail = self.rt.fail;
                let stub = self.stub(&d, fail, vec![]);
                self.a.load(W64, Rdx, loc.mem(0));
                self.a.cmp_ri(W64, Rdx, n as i32);
                self.a.jcc(Cond::A, stub);
            }
        }
        self.addr_of(Rsi, r.base);
        self.addr_of(Rdi, dst);
        self.dim(Rcx, r.dims[0]);
        self.a.mov_rr(W64, R8, Rcx);
        self.a.rep_movsb();
        self.imm(Rcx, n as i64);
        self.a.alu_rr(Alu::Sub, W64, Rcx, R8);
        self.a.mov_ri(W32, Rax, b' ' as i32);
        self.a.rep_stos(1);
        Ok(())
    }

    /// `variable name__wire_name := ...;` (or an array of them): an array
    /// of characters whose last size is the type's.
    pub(super) fn decl_named_text(&mut self, d: &'p Decl, n: u32) -> CR<()> {
        let mut dims = Vec::new();
        for dim in &d.dims {
            dims.push(self.const_dim(dim)?);
        }
        let mut full = dims.clone();
        full.push(n as u64);
        let r = self.alloc_array(Sc::Char, &full, d.span)?;
        self.init_named_text(r.base, &dims, n, &d.init, d.span)?;
        let global = self.f.is_init;
        self.declare(
            &d.name,
            VarInfo {
                var: Var::Array(r),
                global,
                read_only: false,
                konst: None,
            },
        );
        Ok(())
    }

    /// Initialize named texts of `n` characters at `base` (an array of
    /// them with sizes `dims`), as a declaration or a record field does:
    /// each text is fitted (VM: `Fit` with `fit_text_at`).
    pub(super) fn init_named_text(
        &mut self,
        base: ABase,
        dims: &[u64],
        n: u32,
        init: &'p Init,
        span: Span,
    ) -> CR<()> {
        match init {
            Init::Expr(e) if dims.is_empty() => self.fit_text(base, n, e, span),
            Init::Expr(e) => {
                // An array of texts of the same sizes.
                if !self.is_array(e)? {
                    return Err(unsupported(e.span, "an array is needed here"));
                }
                let src = self.arr(e)?;
                if !matches!(src.dims.last(), Some(DimV::K(m)) if *m == n as u64) {
                    return Err(unsupported(
                        e.span,
                        "an array of named text starts from texts of the same type",
                    ));
                }
                let mut full: Vec<DimV> = dims.iter().map(|&d| DimV::K(d)).collect();
                full.push(DimV::K(n as u64));
                let dst = ArrRef {
                    base,
                    elem: Sc::Char,
                    dims: full,
                };
                self.copy_array(&src, &dst, span, StoreMode::Declare)
            }
            Init::Fill { value, .. } => {
                // Every element is the value, fitted (VM: `MakeFill`).
                let count: u64 = dims.iter().product();
                let one = self.temp_array(Sc::Char, &[n as u64], span)?;
                self.fit_text(one.base, n, value, span)?;
                let top = self.a.new_label();
                self.addr_of(Rdi, base);
                self.imm(R8, count as i64);
                self.a.bind(top);
                self.addr_of(Rsi, one.base);
                self.imm(Rcx, n as i64);
                self.a.rep_movsb();
                self.a.alu_ri(Alu::Sub, W64, R8, 1);
                self.a.jcc(Cond::Ne, top);
                Ok(())
            }
            Init::List { .. } => {
                let mut index = 0u64;
                self.text_list(base, dims, n, init, span, &mut index)
            }
        }
    }

    fn text_list(
        &mut self,
        base: ABase,
        dims: &[u64],
        n: u32,
        init: &'p Init,
        span: Span,
        index: &mut u64,
    ) -> CR<()> {
        match init {
            Init::List { items, open, .. } => {
                if dims.is_empty() || items.len() as u64 != dims[0] {
                    return Err(unsupported(
                        *open,
                        "the initializer does not match the array's size",
                    ));
                }
                for item in items {
                    self.text_list(base, &dims[1..], n, item, span, index)?;
                }
                Ok(())
            }
            Init::Expr(e) if dims.is_empty() => {
                let at = self.offset_base(base, (*index * n as u64) as u32);
                self.fit_text(at, n, e, span)?;
                *index += 1;
                Ok(())
            }
            other => Err(unsupported(
                other.span(),
                "the initializer does not match the array's shape",
            )),
        }
    }

    // ----- views (R84) --------------------------------------------------------

    /// A whole number operand (a view's start or length) into a slot.
    fn int_operand(&mut self, e: &'p Expr) -> CR<Loc> {
        if self.is_array(e)? {
            self.arr(e)?;
            return Err(trap("L1010", e.span, "expected a number, found a array"));
        }
        let v = self.expr(e)?;
        if v.sc != Sc::Int {
            return Err(trap(
                "L1010",
                e.span,
                format!("expected a number, found a {}", v.sc.kind()),
            ));
        }
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        Ok(t)
    }

    /// `base[start for length]` or `base[start for all]`: a pointer into
    /// the array and a length, checked when the view is made (L1001).
    pub(super) fn view(
        &mut self,
        base: &'p Expr,
        start: &'p Expr,
        length: Option<&'p Expr>,
        span: Span,
    ) -> CR<ArrRef> {
        let b = self.arr(base)?;
        // Known when compiling: the start and length, and the array's.
        let size = match b.dims[0] {
            DimV::K(n) => Some(n as i128),
            DimV::At(_) => None,
        };
        let first = self.const_position(start)?;
        let count = match length {
            Some(l) => self.const_position(l)?,
            None => None,
        };
        let s = self.int_operand(start)?;
        let l = match length {
            Some(l) => Some(self.int_operand(l)?),
            None => None,
        };
        let (p, n, len, ptr) = (self.temp(), self.temp(), self.temp(), self.temp());
        self.addr_of(Rax, b.base);
        self.a.store(W64, p.mem(0), Rax);
        self.dim(Rax, b.dims[0]);
        self.a.store(W64, n.mem(0), Rax);
        let fail = self.rt.fail;
        self.a.load(W64, Rdx, s.mem(0));
        self.a.load(W64, R8, n.mem(0));
        match (first, size) {
            (Some(k), Some(n)) if (0..=n).contains(&k) => self.omit(
                "L1001 view start",
                start.span,
                format!("a constant start {k}, inside 0..{n} of a declared array"),
            ),
            _ => {
                let outside = format!("a view starts at {}, outside 0..{}", ph('d', 0), ph('d', 1));
                let d = Diagnostic::error("L1001", span, outside);
                let stub = self.stub(&d, fail, vec![]);
                let old = self.tag_item(Ins::Check("L1001"));
                // Unsigned: a negative start is above any length.
                self.a.cmp_rr(W64, Rdx, R8);
                self.a.jcc(Cond::A, stub);
                self.untag(old);
            }
        }
        match l {
            Some(l) => {
                self.a.load(W64, R8, l.mem(0));
                match (first, count, size) {
                    (Some(k), Some(c), Some(n))
                        if (0..=n).contains(&k) && (0..=n - k).contains(&c) =>
                    {
                        self.omit(
                            "L1001 view length",
                            span,
                            format!("a constant view [{k} for {c}] inside a declared array of {n}"),
                        );
                    }
                    _ => {
                        let past = format!(
                            "the view [{} for {}] goes past the end of an array of {}",
                            ph('d', 0),
                            ph('d', 1),
                            ph('d', 2)
                        );
                        let d = Diagnostic::error("L1001", span, past);
                        let stub = self.stub(&d, fail, vec![]);
                        let old = self.tag_item(Ins::Check("L1001"));
                        self.a.load(W64, R9, n.mem(0));
                        self.a.test_rr(W64, R8, R8);
                        self.a.jcc(Cond::S, stub);
                        self.a.mov_rr(W64, Rax, R9);
                        self.a.alu_rr(Alu::Sub, W64, Rax, Rdx);
                        self.a.cmp_rr(W64, R8, Rax);
                        self.a.jcc(Cond::G, stub);
                        self.untag(old);
                    }
                }
                self.a.store(W64, len.mem(0), R8);
            }
            None => {
                self.a.alu_rr(Alu::Sub, W64, R8, Rdx);
                self.a.store(W64, len.mem(0), R8);
            }
        }
        let rest = b.dims[1..].to_vec();
        self.stride(Rcx, &rest, b.elem);
        self.a.load(W64, Rax, s.mem(0));
        self.a.imul_rr(W64, Rax, Rcx);
        self.a.alu_rm(Alu::Add, W64, Rax, p.mem(0));
        self.a.store(W64, ptr.mem(0), Rax);
        let mut dims = vec![DimV::At(len)];
        dims.extend(rest);
        Ok(ArrRef {
            base: ABase::Via(ptr),
            elem: b.elem,
            dims,
        })
    }

    // ----- language methods (R85, R92, 10.6) -------------------------------------

    /// The language-provided method a method call names, if any.
    pub(super) fn lang_method(&self, e: &Expr) -> Option<Method> {
        match &e.kind {
            ExprKind::MethodCall { method, .. } => self.lang_method_name(method),
            _ => None,
        }
    }

    pub(super) fn lang_method_name(&self, method: &Name) -> Option<Method> {
        if self.fn_index.contains_key(&method.norm) {
            return None;
        }
        Method::find(&method.norm)
    }

    /// What a language method gives: a flag, or a nullable value.
    pub(super) fn lang_shape(&mut self, m: Method, receiver: &Expr) -> CR<Shape> {
        Ok(match m {
            Method::StartsWith | Method::Contains => Shape::Scalar,
            Method::Find | Method::FindLast | Method::ParseInteger | Method::IndexOf => {
                Shape::Obj(self.nullable(Sc::Int))
            }
            Method::Add | Method::WithoutFirst | Method::WithoutLast => {
                match self.shape(receiver)? {
                    Shape::Coll(c) => Shape::Coll(c),
                    _ => Shape::Scalar,
                }
            }
            Method::First | Method::Last => match self.shape(receiver)? {
                Shape::Coll(c) => Shape::Obj(self.nullable(match c.kind {
                    CollKind::Map => c.value,
                    _ => c.item,
                })),
                _ => Shape::Scalar,
            },
        })
    }

    fn method_parts(e: &'p Expr) -> (&'p Expr, &'p Name, &'p [Expr]) {
        match &e.kind {
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => (receiver, method, args),
            _ => unreachable!("a method call"),
        }
    }

    /// A language method's nullable result, written to `dest` (or to a new
    /// temporary).
    pub(super) fn lang_obj(&mut self, e: &'p Expr, dest: Option<ABase>) -> CR<ObjRef> {
        let (receiver, method, args) = Self::method_parts(e);
        let m = self.lang_method_name(method).expect("a language method");
        let Shape::Obj(want) = self.lang_shape(m, receiver)? else {
            return Err(unsupported(
                e.span,
                format!("`{}` gives no nullable value here", method.text),
            ));
        };
        let dest = match dest {
            Some(d) => d,
            None => ABase::At(self.temp_obj(want, e.span)?),
        };
        match m {
            Method::Find | Method::FindLast | Method::ParseInteger => {
                self.text_method(m, receiver, args, dest, e.span)?
            }
            Method::IndexOf => {
                let c = self.coll(receiver)?;
                self.index_of(&c, &args[0], dest, e.span)?;
            }
            Method::First | Method::Last => {
                let c = self.coll(receiver)?;
                self.coll_end(&c, m == Method::Last, dest);
            }
            Method::StartsWith
            | Method::Contains
            | Method::Add
            | Method::WithoutFirst
            | Method::WithoutLast => {
                unreachable!("no nullable value")
            }
        }
        Ok(ObjRef {
            base: dest,
            sc: want,
        })
    }

    /// A language method's value in rax: `starts_with`, or a nullable
    /// result known to be present (R82).
    pub(super) fn lang_value(&mut self, e: &'p Expr) -> CR<Val> {
        let (receiver, method, args) = Self::method_parts(e);
        match self.lang_method_name(method).expect("a language method") {
            Method::StartsWith => {
                let (tp, tn) = self.text_arg_with(receiver, false)?;
                let (pp, pn) = self.text_arg(&args[0])?;
                self.a.load(W64, Rcx, tp.mem(0));
                self.a.load(W64, Rdx, tn.mem(0));
                self.a.load(W64, R8, pp.mem(0));
                self.a.load(W64, R9, pn.mem(0));
                self.a.call(self.rt.text_starts);
                Ok(Val::of(Sc::Bool))
            }
            Method::Contains => {
                let c = self.coll(receiver)?;
                self.contains(&c, &args[0], e.span)?;
                Ok(Val::of(Sc::Bool))
            }
            Method::Add | Method::WithoutFirst | Method::WithoutLast => Err(unsupported(
                e.span,
                format!("`{}` gives a collection", method.text),
            )),
            _ => {
                let o = self.lang_obj(e, None)?;
                self.addr_of(Rax, o.base);
                self.load_value(o.sc, e.span)
            }
        }
    }

    /// `t.find(other)`, `t.find_last(other)`, and `t.parse_integer()`
    /// into the nullable whole
    /// number at `dest`.
    fn text_method(
        &mut self,
        m: Method,
        receiver: &'p Expr,
        args: &'p [Expr],
        dest: ABase,
        span: Span,
    ) -> CR<()> {
        // `find_last` searches back from the last character that is data;
        // the others read the text from its start only as far as they need.
        let (tp, tn) = self.text_arg_with(receiver, m == Method::FindLast)?;
        let (value, status) = (self.temp(), self.temp());

        if m != Method::ParseInteger {
            let (pp, pn) = self.text_arg(&args[0])?;
            self.a.load(W64, Rcx, tp.mem(0));
            self.a.load(W64, Rdx, tn.mem(0));
            self.a.load(W64, R8, pp.mem(0));
            self.a.load(W64, R9, pn.mem(0));
            let routine = if m == Method::FindLast {
                self.rt.text_find_last
            } else {
                self.rt.text_find
            };
            self.a.call(routine);
            // -1: not found.
            self.a.store(W64, value.mem(0), Rax);
            self.a.alu_ri(Alu::Add, W64, Rax, 1);
            self.a.store(W64, status.mem(0), Rax);
        } else {
            self.a.load(W64, Rcx, tp.mem(0));
            self.a.load(W64, Rdx, tn.mem(0));
            self.a.call(self.rt.parse_integer);
            let stub = self.fail_stub(
                "L1009",
                span,
                "number too large for 64-bit native code",
                vec![],
            );
            self.a.cmp_ri(W64, Rdx, 2);
            self.a.jcc(Cond::E, stub);
            self.a.store(W64, value.mem(0), Rax);
            self.a.store(W64, status.mem(0), Rdx);
        }
        self.present_int(dest, value, status);
        Ok(())
    }

    /// The nullable whole number at `dest`: the value in slot `value` if
    /// slot `present` is not 0, otherwise null.
    fn present_int(&mut self, dest: ABase, value: Loc, present: Loc) {
        let done = self.a.new_label();
        self.zero(dest, 16);
        self.a.load(W64, Rax, present.mem(0));
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, done);
        self.addr_of(Rcx, dest);
        self.a.load(W64, Rax, value.mem(0));
        self.a.store(W64, Mem::Base(Rcx, 0), Rax);
        self.a.mov_ri(W32, Rax, 1);
        self.a.store8(Mem::Base(Rcx, 8), Rax);
        self.a.bind(done);
    }

    // ----- collections (R83, R88, R92) --------------------------------------

    /// What the collection unit `inner` of `kind` holds.
    pub(super) fn coll_ty(&mut self, kind: CollKind, inner: &str, name: &Name) -> CR<CollTy> {
        let (item, value) = match kind {
            CollKind::Map => {
                let (key, value) = names::map_parts(inner).ok_or_else(|| {
                    unsupported(name.span, "a map's name gives its key and value types")
                })?;
                (self.item_sc(key, name)?, self.item_sc(value, name)?)
            }
            _ => (self.item_sc(inner, name)?, Sc::Int),
        };
        Ok(CollTy {
            kind,
            item,
            value,
            order: 0,
        })
    }

    /// `ct` with the order a set's declaration or parameter gives it
    /// (R103), numbered in `orders` (the same order, the same number).
    pub(super) fn with_order(
        &mut self,
        ct: CollTy,
        name: &Name,
        order: &Option<OrderSpec>,
    ) -> CollTy {
        let fields: Option<Vec<String>> = names::unit(&name.norm)
            .and_then(names::collection)
            .and_then(|(_, inner)| self.record_decls.get(inner))
            .map(|r| r.fields.iter().map(|f| f.name.norm.clone()).collect());
        let Some(keys) = crate::collections::sort_keys(order, fields.as_deref()) else {
            return ct;
        };
        let at = match self.orders.iter().position(|k| *k == keys) {
            Some(at) => at,
            None => {
                self.orders.push(keys);
                self.orders.len() - 1
            }
        };
        CollTy {
            order: at as u16 + 1,
            ..ct
        }
    }

    fn item_sc(&mut self, unit: &str, name: &Name) -> CR<Sc> {
        if let Some(&n) = self.text_types.get(unit) {
            return Ok(self.text_agg(n));
        }
        if let Some(sc) = self.named_type(unit, name.span)? {
            return Ok(sc);
        }
        match plain_unit(unit, name)? {
            Some(Implied::Sc(s)) => Ok(s),
            _ => Err(unsupported(
                name.span,
                format!(
                    "`{}`: collections of `{unit}` are not supported natively",
                    name.text
                ),
            )),
        }
    }

    pub(super) fn is_coll_name(&self, norm: &str) -> bool {
        self.coll_ty_of(norm).is_some()
    }

    pub(super) fn coll_ty_of(&self, norm: &str) -> Option<CollTy> {
        match self.lookup(norm).map(|v| &v.var) {
            Some(Var::Coll(c)) => Some(c.ty),
            _ => None,
        }
    }

    /// A collection: a variable, or a call's result (in a temporary).
    pub(super) fn coll(&mut self, e: &'p Expr) -> CR<CollRef> {
        let not = || unsupported(e.span, "a collection is needed here");
        if let Some(m) = self.lang_method(e).filter(|m| m.gives_collection()) {
            // `q.add(x)` elsewhere than `q := q.add(x);`: a changed copy.
            let (receiver, _, args) = Self::method_parts(e);
            let src = self.coll(receiver)?;
            if src.cap.is_none() {
                return Err(unsupported(
                    e.span,
                    "natively, a collection parameter is changed through a copy: \
                     `variable c[8] := q;`, then `c := c.add(item);`",
                ));
            }
            let copy = self.coll_snapshot(&src, e.span)?;
            self.coll_change(&copy, m, args, e.span)?;
            return Ok(copy);
        }
        match &e.kind {
            ExprKind::Name(n) => match self.var(n)?.var {
                Var::Coll(c) => Ok(c),
                _ => Err(not()),
            },
            ExprKind::Call { .. } | ExprKind::MethodCall { .. } => {
                match self.user_call(e, None)? {
                    Some(Called::Coll(c)) => Ok(c),
                    _ => Err(not()),
                }
            }
            _ => Err(not()),
        }
    }

    /// Fresh frame storage for a collection of `cap` items.
    pub(super) fn temp_coll(&mut self, ct: &CollTy, cap: u64, span: Span) -> CR<ABase> {
        let was = self.f.is_init;
        self.f.is_init = false;
        let r = self.alloc(coll_bytes(ct, cap), 8, span);
        self.f.is_init = was;
        Ok(ABase::At(r?))
    }

    /// A copy of a collection (for a for-each whose body may change it,
    /// or a module-level one passed to a procedure).
    pub(super) fn coll_snapshot(&mut self, c: &CollRef, span: Span) -> CR<CollRef> {
        let cap = c
            .cap
            .ok_or_else(|| unsupported(span, "this collection can't be copied here"))?;
        let base = self.temp_coll(&c.ty, cap, span)?;
        let old = self.tag_item(Ins::Snapshot);
        self.coll_copy(c, base, &c.ty, cap);
        self.untag(old);
        Ok(CollRef {
            base,
            ty: c.ty,
            cap: Some(cap),
        })
    }

    /// The failure for adding to a full collection (L1018).
    fn full_stub(&mut self, kind: CollKind, cap: u64, span: Span) -> Label {
        let d = Diagnostic::error(
            "L1018",
            span,
            format!("the {} is full: it holds at most {cap} items", kind.word()),
        )
        .with_help(
            "the prover will rule this out at compile time; until then, declare a larger capacity",
        );
        let fail = self.rt.fail;
        self.stub(&d, fail, vec![])
    }

    /// The capacity a collection that can change has (only variables,
    /// whose capacities are known, can change).
    fn fixed_cap(c: &CollRef, span: Span) -> CR<u64> {
        c.cap
            .ok_or_else(|| unsupported(span, "a collection parameter can't change"))
    }

    /// An empty collection of `cap` items.
    fn coll_clear(&mut self, c: &CollRef, cap: u64) {
        self.addr_of(Rax, c.base);
        self.a.store_imm(W64, Mem::Base(Rax, COUNT), 0);
        self.a.store_imm(W64, Mem::Base(Rax, HEAD), 0);
        self.a.store_imm(W64, Mem::Base(Rax, CAPACITY), cap as i32);
    }

    /// `variable q__point_queue[256] := {};`, with listed items, or from
    /// another collection.
    pub(super) fn decl_coll(&mut self, d: &'p Decl, ct: CollTy) -> CR<()> {
        if d.dims.len() != 1 {
            return Err(unsupported(d.span, "a collection takes one capacity"));
        }
        let cap = self.const_dim(&d.dims[0])?;
        let loc = self.alloc(coll_bytes(&ct, cap), 8, d.span)?;
        let c = CollRef {
            base: ABase::At(loc),
            ty: ct,
            cap: Some(cap),
        };
        match &d.init {
            Init::List { items, .. } => {
                self.coll_clear(&c, cap);
                for item in items {
                    let Init::Expr(e) = item else {
                        return Err(unsupported(item.span(), "items are single values"));
                    };
                    self.coll_add(&c, e, d.span)?;
                }
            }
            Init::Expr(e) => {
                let direct = match &e.kind {
                    ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
                        match self.fn_index.get(&callee.norm) {
                            Some(&idx) => {
                                self.ensure_fn(idx, true)?;
                                self.funcs[idx].result == Some(Ty::C(ct, Some(cap)))
                            }
                            None => false,
                        }
                    }
                    _ => false,
                };
                if direct {
                    // The callee writes its result straight in.
                    self.user_call(e, Some(c.base))?;
                } else {
                    if self.shape(e)? != Shape::Coll(ct) {
                        return Err(unsupported(
                            e.span,
                            "a collection starts from a collection of the same items",
                        ));
                    }
                    let src = self.coll(e)?;
                    self.coll_assign(&src, &c, d.span)?;
                }
            }
            Init::Fill { span, .. } => {
                return Err(unsupported(
                    *span,
                    "a collection starts empty (`{}`) or with a list of items",
                ))
            }
        }
        let global = self.f.is_init;
        self.declare(
            &d.name,
            VarInfo {
                var: Var::Coll(c),
                global,
                read_only: false,
                konst: None,
            },
        );
        Ok(())
    }

    /// `a := b;` between collections: the items are copied; `a` keeps its
    /// capacity (L1018 if they don't fit).
    pub(super) fn assign_coll(
        &mut self,
        c: &CollRef,
        name: &Name,
        value: &'p Expr,
        span: Span,
    ) -> CR<()> {
        if matches!(&value.kind, ExprKind::Name(n) if n.norm == name.norm) {
            return Ok(());
        }
        if let Some(m) = self.lang_method(value).filter(|m| m.gives_collection()) {
            let (receiver, _, args) = Self::method_parts(value);
            if matches!(&receiver.kind, ExprKind::Name(r) if r.norm == name.norm) {
                // `q := q.add(x);`: changed in place, without a copy (R92).
                return self.coll_change(c, m, args, value.span);
            }
        }
        if self.shape(value)? != Shape::Coll(c.ty) {
            return Err(unsupported(
                value.span,
                "a collection is assigned a collection of the same items",
            ));
        }
        let src = self.coll(value)?;
        self.coll_assign(&src, c, span)
    }

    /// `return c;`: the items go to the caller's result slot, a collection
    /// with `c`'s capacity.
    pub(super) fn ret_coll(&mut self, e: &'p Expr, span: Span) -> CR<()> {
        let hidden = self
            .f
            .hidden
            .ok_or_else(|| unsupported(span, "a procedure returns with a bare `return;`"))?;
        if !self.f.ensures.is_empty() {
            return Err(unsupported(
                span,
                "`ensures` on a function with a collection result is not supported natively yet",
            ));
        }
        let Shape::Coll(ct) = self.shape(e)? else {
            unreachable!("a collection")
        };
        if let ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } = &e.kind
        {
            if let Some(&idx) = self.fn_index.get(&callee.norm) {
                self.ensure_fn(idx, true)?;
                if let Some(Ty::C(_, Some(cap))) = self.funcs[idx].result {
                    // The callee writes straight into our own result.
                    self.set_result(Ty::C(ct, Some(cap)), span)?;
                    self.user_call(e, Some(ABase::Via(hidden)))?;
                    self.epilogue();
                    return Ok(());
                }
            }
        }
        let src = self.coll(e)?;
        let cap = src.cap.ok_or_else(|| {
            unsupported(
                e.span,
                "a collection result needs a capacity known when compiling (return a local \
                 collection)",
            )
        })?;
        self.set_result(Ty::C(ct, Some(cap)), span)?;
        self.coll_copy(&src, ABase::Via(hidden), &ct, cap);
        self.epilogue();
        Ok(())
    }

    /// `dst := src;` (VM: `Collection::assign`): L1018 if the items don't
    /// fit in `dst`'s capacity, then a copy.
    fn coll_assign(&mut self, src: &CollRef, dst: &CollRef, span: Span) -> CR<()> {
        let cap = Self::fixed_cap(dst, span)?;
        let full = self.full_stub(dst.ty.kind, cap, span);
        self.addr_of(Rax, src.base);
        self.a.load(W64, Rax, Mem::Base(Rax, COUNT));
        self.imm(Rcx, cap as i64);
        self.a.cmp_rr(W64, Rax, Rcx);
        self.a.jcc(Cond::A, full);
        self.coll_copy(src, dst.base, &dst.ty, cap);
        Ok(())
    }

    /// r = the offset of a map's values from the start of the collection
    /// whose address is in `base` (not r).
    fn values_offset(&mut self, r: Reg, base: Reg, ty: &CollTy, cap: Option<u64>) {
        match cap {
            Some(cap) => self.imm(
                r,
                coll_bytes(ty, cap) as i64 - (cap * ty.value.size() as u64) as i64,
            ),
            None => {
                self.a.load(W64, r, Mem::Base(base, CAPACITY));
                self.a.imul_rri(W64, r, r, ty.item.size() as i32);
                self.a.alu_ri(Alu::Add, W64, r, ITEMS + 7);
                self.a.alu_ri(Alu::And, W64, r, -8);
            }
        }
    }

    /// Copy `src`'s items into the collection at `dst` (capacity `cap`,
    /// which holds them all): the header, the items (a queue's from its
    /// oldest, so its head becomes 0), then a map's values.
    fn coll_copy(&mut self, src: &CollRef, dst: ABase, ty: &CollTy, cap: u64) {
        let (ps, pd) = (self.temp(), self.temp());
        self.addr_of(Rax, src.base);
        self.a.store(W64, ps.mem(0), Rax);
        self.addr_of(Rax, dst);
        self.a.store(W64, pd.mem(0), Rax);
        self.a.load(W64, Rcx, ps.mem(0));
        self.a.load(W64, Rdx, pd.mem(0));
        // The source's head, read before the header is written.
        let hs = self.temp();
        self.a.load(W64, Rax, Mem::Base(Rcx, HEAD));
        self.a.store(W64, hs.mem(0), Rax);
        self.a.load(W64, Rax, Mem::Base(Rcx, COUNT));
        self.a.store(W64, Mem::Base(Rdx, COUNT), Rax);
        self.a.store_imm(W64, Mem::Base(Rdx, HEAD), 0);
        self.a.store_imm(W64, Mem::Base(Rdx, CAPACITY), cap as i32);
        let isize = ty.item.size() as i32;
        if ty.kind == CollKind::Queue {
            // From the head to the end of the ring, then from its start.
            let first_fits = self.a.new_label();
            self.a.load(W64, R9, hs.mem(0));
            self.a.load(W64, R10, Mem::Base(Rcx, COUNT));
            self.a.load(W64, R11, Mem::Base(Rcx, CAPACITY));
            self.a.alu_rr(Alu::Sub, W64, R11, R9);
            self.a.cmp_rr(W64, R11, R10);
            self.a.jcc(Cond::Be, first_fits);
            self.a.mov_rr(W64, R11, R10);
            self.a.bind(first_fits);
            self.a.alu_rr(Alu::Sub, W64, R10, R11);
            self.a.imul_rri(W64, Rsi, R9, isize);
            self.a.alu_rr(Alu::Add, W64, Rsi, Rcx);
            self.a.alu_ri(Alu::Add, W64, Rsi, ITEMS);
            self.a.lea(Rdi, Mem::Base(Rdx, ITEMS));
            self.a.imul_rri(W64, Rcx, R11, isize);
            self.a.rep_movsb();
            self.a.load(W64, Rsi, ps.mem(0));
            self.a.alu_ri(Alu::Add, W64, Rsi, ITEMS);
            self.a.imul_rri(W64, Rcx, R10, isize);
            self.a.rep_movsb();
            return;
        }
        // A set's or map's items start at the source's `head`.
        self.a.load(W64, Rsi, hs.mem(0));
        self.a.imul_rri(W64, Rsi, Rsi, isize);
        self.a.alu_rr(Alu::Add, W64, Rsi, Rcx);
        self.a.alu_ri(Alu::Add, W64, Rsi, ITEMS);
        self.a.lea(Rdi, Mem::Base(Rdx, ITEMS));
        self.a.imul_rri(W64, Rcx, Rax, isize);
        self.a.rep_movsb();
        if ty.kind == CollKind::Map {
            let vsize = ty.value.size() as i32;
            self.a.load(W64, Rcx, ps.mem(0));
            self.values_offset(Rsi, Rcx, ty, src.cap);
            self.a.alu_rr(Alu::Add, W64, Rsi, Rcx);
            self.a.load(W64, R9, hs.mem(0));
            self.a.imul_rri(W64, R9, R9, vsize);
            self.a.alu_rr(Alu::Add, W64, Rsi, R9);
            self.a.load(W64, Rdx, pd.mem(0));
            self.values_offset(Rdi, Rdx, ty, Some(cap));
            self.a.alu_rr(Alu::Add, W64, Rdi, Rdx);
            self.a.load(W64, Rcx, Mem::Base(Rcx, COUNT));
            self.a.imul_rri(W64, Rcx, Rcx, vsize);
            self.a.rep_movsb();
        }
    }

    /// The address of a collection's address slot `p`, in a new slot.
    fn coll_slot(&mut self, c: &CollRef) -> Loc {
        let p = self.temp();
        self.addr_of(Rax, c.base);
        self.a.store(W64, p.mem(0), Rax);
        p
    }

    /// rax = the address of the item at position `at` (a slot), counted in
    /// the collection's own order (a queue's from its head), or of a map's
    /// value there. Uses rcx, rdx, r8.
    fn slot_addr(&mut self, c: &CollRef, p: Loc, at: Loc, value: bool) {
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rax, at.mem(0));
        // A set's or map's sorted items start at `head` and never wrap.
        self.a.alu_rm(Alu::Add, W64, Rax, Mem::Base(Rcx, HEAD));
        if c.ty.kind == CollKind::Queue {
            let inside = self.a.new_label();
            self.a.load(W64, Rdx, Mem::Base(Rcx, CAPACITY));
            self.a.cmp_rr(W64, Rax, Rdx);
            self.a.jcc(Cond::B, inside);
            self.a.alu_rr(Alu::Sub, W64, Rax, Rdx);
            self.a.bind(inside);
        }
        if value {
            self.a.imul_rri(W64, Rax, Rax, c.ty.value.size() as i32);
            self.values_offset(R8, Rcx, &c.ty, c.cap);
            self.a.alu_rr(Alu::Add, W64, Rax, R8);
        } else {
            self.a.imul_rri(W64, Rax, Rax, c.ty.item.size() as i32);
            self.a.alu_ri(Alu::Add, W64, Rax, ITEMS);
        }
        self.a.alu_rr(Alu::Add, W64, Rax, Rcx);
    }

    /// Copy `size` bytes from `src` to the address in rax.
    fn copy_to_rax(&mut self, src: ABase, size: u32) {
        self.a.mov_rr(W64, Rdi, Rax);
        self.addr_of(Rsi, src);
        self.imm(Rcx, size as i64);
        self.a.rep_movsb();
    }

    /// rax = position, rdx = 1 if found: a binary search for the key at
    /// `key` among the sorted items of the collection in slot `p` (R88).
    fn coll_search(&mut self, ty: &CollTy, p: Loc, key: ABase) {
        let search = self.routine(true, ty.item, ty.order);
        self.addr_of(R8, key);
        self.a.load(W64, Rcx, p.mem(0));
        // The sorted items start at `head` (positions are counted from it).
        self.a.load(W64, Rax, Mem::Base(Rcx, HEAD));
        self.a.imul_rri(W64, Rax, Rax, ty.item.size() as i32);
        self.a.load(W64, Rdx, Mem::Base(Rcx, COUNT));
        self.a.alu_rr(Alu::Add, W64, Rcx, Rax);
        self.a.alu_ri(Alu::Add, W64, Rcx, ITEMS);
        self.a.call(search);
    }

    /// Open a gap at position `at` (counted from `head`) of a set or map,
    /// moving the items (and a map's values) on the nearer side (VM:
    /// `VecDeque::insert`): those before `at` down one place, with `head`
    /// one lower, when there is room below and they are fewer or there is
    /// no room at the end; otherwise those from `at` on up one place, the
    /// last first.
    fn open_gap(&mut self, c: &CollRef, p: Loc, at: Loc) {
        let mut parts = vec![(c.ty.item.size() as i32, false)];
        if c.ty.kind == CollKind::Map {
            parts.push((c.ty.value.size() as i32, true));
        }
        let (down, up, done) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rax, Mem::Base(Rcx, HEAD));
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, up);
        self.a.load(W64, Rdx, Mem::Base(Rcx, COUNT));
        self.a.alu_rr(Alu::Add, W64, Rdx, Rax);
        self.a.alu_rm(Alu::Cmp, W64, Rdx, Mem::Base(Rcx, CAPACITY));
        self.a.jcc(Cond::Ae, down);
        self.a.load(W64, Rdx, Mem::Base(Rcx, COUNT));
        self.a.alu_rm(Alu::Sub, W64, Rdx, at.mem(0));
        self.a.load(W64, Rax, at.mem(0));
        self.a.cmp_rr(W64, Rax, Rdx);
        self.a.jcc(Cond::B, down);
        self.a.jmp(up);
        // Down: the `at` items from `head` move one place lower.
        self.a.bind(down);
        for &(size, values) in &parts {
            self.a.load(W64, Rcx, p.mem(0));
            if values {
                self.values_offset(R8, Rcx, &c.ty, c.cap);
            } else {
                self.imm(R8, ITEMS as i64);
            }
            self.a.alu_rr(Alu::Add, W64, R8, Rcx);
            self.a.load(W64, Rsi, Mem::Base(Rcx, HEAD));
            self.a.imul_rri(W64, Rsi, Rsi, size);
            self.a.alu_rr(Alu::Add, W64, Rsi, R8);
            self.a.mov_rr(W64, Rdi, Rsi);
            self.a.alu_ri(Alu::Sub, W64, Rdi, size);
            self.a.load(W64, Rcx, at.mem(0));
            self.a.imul_rri(W64, Rcx, Rcx, size);
            self.a.rep_movsb();
        }
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rax, Mem::Base(Rcx, HEAD));
        self.a.alu_ri(Alu::Sub, W64, Rax, 1);
        self.a.store(W64, Mem::Base(Rcx, HEAD), Rax);
        self.a.jmp(done);
        // Up: the items from `at` on move one place higher, the last first.
        self.a.bind(up);
        for &(size, values) in &parts {
            self.a.load(W64, Rcx, p.mem(0));
            if values {
                self.values_offset(R8, Rcx, &c.ty, c.cap);
            } else {
                self.imm(R8, ITEMS as i64);
            }
            self.a.alu_rr(Alu::Add, W64, R8, Rcx);
            self.a.load(W64, Rax, Mem::Base(Rcx, COUNT));
            self.a.alu_rm(Alu::Sub, W64, Rax, at.mem(0));
            self.a.imul_rri(W64, Rax, Rax, size);
            self.a.load(W64, Rdx, at.mem(0));
            self.a.alu_rm(Alu::Add, W64, Rdx, Mem::Base(Rcx, HEAD));
            self.a.imul_rri(W64, Rdx, Rdx, size);
            self.a.alu_rr(Alu::Add, W64, Rdx, R8);
            // Whole 8-byte words when the size allows (a backward copy is
            // not a fast string copy, so fewer steps matter).
            let word = if size % 8 == 0 { 8 } else { 1 };
            self.a.mov_rr(W64, Rsi, Rdx);
            self.a.alu_rr(Alu::Add, W64, Rsi, Rax);
            self.a.alu_ri(Alu::Sub, W64, Rsi, word);
            self.a.mov_rr(W64, Rdi, Rsi);
            self.a.alu_ri(Alu::Add, W64, Rdi, size);
            self.a.mov_rr(W64, Rcx, Rax);
            self.a.std();
            if word == 8 {
                self.a.shift_ri(Shift::Shr, W64, Rcx, 3);
                self.a.rep_movsq();
            } else {
                self.a.rep_movsb();
            }
            self.a.cld();
        }
        self.a.bind(done);
    }

    /// count := count + 1 for the collection in slot `p`.
    fn count_up(&mut self, p: Loc) {
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rax, Mem::Base(Rcx, COUNT));
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.store(W64, Mem::Base(Rcx, COUNT), Rax);
    }

    /// `c.add(item)` (VM: `Collection::add`): fit the item; a queue puts
    /// it at the end, a set in its place (once). L1018 when full.
    pub(super) fn coll_add(&mut self, c: &CollRef, e: &'p Expr, span: Span) -> CR<()> {
        let cap = Self::fixed_cap(c, span)?;
        let item = c.ty.item;
        let t = ABase::At(self.temp_obj(item, span)?);
        self.store_value(t, item, e, true, span)?;
        let p = self.coll_slot(c);
        match c.ty.kind {
            CollKind::Queue => {
                let full = self.full_stub(c.ty.kind, cap, span);
                let at = self.temp();
                self.a.load(W64, Rcx, p.mem(0));
                self.a.load(W64, Rax, Mem::Base(Rcx, COUNT));
                self.imm(Rdx, cap as i64);
                self.a.cmp_rr(W64, Rax, Rdx);
                self.a.jcc(Cond::Ae, full);
                // The position after the newest, counted from the head.
                self.a.store(W64, at.mem(0), Rax);
                self.slot_addr(c, p, at, false);
                self.copy_to_rax(t, item.size());
                self.count_up(p);
            }
            CollKind::Set => {
                let done = self.a.new_label();
                self.coll_search(&c.ty, p, t);
                self.a.test_rr(W64, Rdx, Rdx);
                self.a.jcc(Cond::Ne, done);
                let at = self.temp();
                self.a.store(W64, at.mem(0), Rax);
                let full = self.full_stub(c.ty.kind, cap, span);
                self.a.load(W64, Rcx, p.mem(0));
                self.a.load(W64, Rax, Mem::Base(Rcx, COUNT));
                self.imm(Rdx, cap as i64);
                self.a.cmp_rr(W64, Rax, Rdx);
                self.a.jcc(Cond::Ae, full);
                self.open_gap(c, p, at);
                self.slot_addr(c, p, at, false);
                self.copy_to_rax(t, item.size());
                self.count_up(p);
                self.a.bind(done);
            }
            CollKind::Map => {
                return Err(trap("L1010", span, "a map adds with `m[key] := value;`"));
            }
        }
        Ok(())
    }

    /// `add(item)`, `without_first()`, or `without_last()` applied to the
    /// collection `c` in place.
    fn coll_change(&mut self, c: &CollRef, m: Method, args: &'p [Expr], span: Span) -> CR<()> {
        match m {
            Method::Add => self.coll_add(c, &args[0], span),
            _ => {
                self.coll_drop(c, m == Method::WithoutLast);
                Ok(())
            }
        }
    }

    /// `first()` / `last()` into the nullable value at `dest`: the oldest or
    /// newest item of a queue, the smallest or largest of a set, a map's
    /// value for its smallest or largest key; null if empty.
    fn coll_end(&mut self, c: &CollRef, last: bool, dest: ABase) {
        let (sc, is_map) = match c.ty.kind {
            CollKind::Map => (c.ty.value, true),
            _ => (c.ty.item, false),
        };
        let size = sc.size();
        let p = self.coll_slot(c);
        let at = self.temp();
        let done = self.a.new_label();
        let want = self.nullable(sc);
        self.zero(dest, want.size() as u64);
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rax, Mem::Base(Rcx, COUNT));
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, done);
        // The position, counted in the collection's own order.
        if last {
            self.a.alu_ri(Alu::Sub, W64, Rax, 1);
        } else {
            self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        }
        self.a.store(W64, at.mem(0), Rax);
        self.slot_addr(c, p, at, is_map);
        self.a.mov_rr(W64, Rsi, Rax);
        self.addr_of(Rdi, dest);
        self.imm(Rcx, size as i64);
        self.a.rep_movsb();
        self.addr_of(Rcx, dest);
        self.a.mov_ri(W32, Rax, 1);
        self.a.store8(Mem::Base(Rcx, size as i32), Rax);
        self.a.bind(done);
    }

    /// `without_first()` / `without_last()` in place: drop the first or
    /// last item, O(1); an empty collection stays empty.
    fn coll_drop(&mut self, c: &CollRef, last: bool) {
        let done = self.a.new_label();
        self.addr_of(Rcx, c.base);
        self.a.load(W64, Rax, Mem::Base(Rcx, COUNT));
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, done);
        self.a.alu_ri(Alu::Sub, W64, Rax, 1);
        self.a.store(W64, Mem::Base(Rcx, COUNT), Rax);
        if !last {
            if c.ty.kind == CollKind::Queue {
                // The next oldest is the new head.
                let inside = self.a.new_label();
                self.a.load(W64, Rax, Mem::Base(Rcx, HEAD));
                self.a.alu_ri(Alu::Add, W64, Rax, 1);
                self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Base(Rcx, CAPACITY));
                self.a.jcc(Cond::B, inside);
                self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
                self.a.bind(inside);
                self.a.store(W64, Mem::Base(Rcx, HEAD), Rax);
            } else {
                // The sorted items now start one place later (O(1)).
                self.a.load(W64, Rax, Mem::Base(Rcx, HEAD));
                self.a.alu_ri(Alu::Add, W64, Rax, 1);
                self.a.store(W64, Mem::Base(Rcx, HEAD), Rax);
            }
        }
        if c.ty.kind != CollKind::Queue {
            // Empty again: the items start at the bottom, so later inserts
            // have room above them.
            self.a.load(W64, Rax, Mem::Base(Rcx, COUNT));
            self.a.test_rr(W64, Rax, Rax);
            self.a.jcc(Cond::Ne, done);
            self.a.store_imm(W64, Mem::Base(Rcx, HEAD), 0);
        }
        self.a.bind(done);
    }

    /// `s.index_of(item)`: the item's position in sorted order, or null.
    fn index_of(&mut self, c: &CollRef, e: &'p Expr, dest: ABase, span: Span) -> CR<()> {
        let t = ABase::At(self.temp_obj(c.ty.item, span)?);
        self.store_value(t, c.ty.item, e, true, span)?;
        let p = self.coll_slot(c);
        self.coll_search(&c.ty, p, t);
        let (value, found) = (self.temp(), self.temp());
        self.a.store(W64, value.mem(0), Rax);
        self.a.store(W64, found.mem(0), Rdx);
        self.present_int(dest, value, found);
        Ok(())
    }

    /// `s.contains(item)` or `m.contains(key)`: rax = 1 if it is there.
    fn contains(&mut self, c: &CollRef, e: &'p Expr, span: Span) -> CR<()> {
        let t = ABase::At(self.temp_obj(c.ty.item, span)?);
        self.store_value(t, c.ty.item, e, true, span)?;
        let p = self.coll_slot(c);
        self.coll_search(&c.ty, p, t);
        self.a.mov_rr(W64, Rax, Rdx);
        Ok(())
    }

    /// `m[key]` into the nullable value at `dest`: the value, or null if
    /// the key is missing.
    pub(super) fn map_load(
        &mut self,
        c: &CollRef,
        key: &'p Expr,
        dest: ABase,
        span: Span,
    ) -> CR<()> {
        if c.ty.kind != CollKind::Map {
            return Err(unsupported(span, "only a map is indexed with a key"));
        }
        let t = ABase::At(self.temp_obj(c.ty.item, span)?);
        self.store_value(t, c.ty.item, key, true, span)?;
        let p = self.coll_slot(c);
        self.coll_search(&c.ty, p, t);
        let (at, found) = (self.temp(), self.temp());
        self.a.store(W64, at.mem(0), Rax);
        self.a.store(W64, found.mem(0), Rdx);
        let want = self.nullable(c.ty.value);
        let done = self.a.new_label();
        self.zero(dest, want.size() as u64);
        self.a.load(W64, Rax, found.mem(0));
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, done);
        self.slot_addr(c, p, at, true);
        let size = c.ty.value.size();
        self.a.mov_rr(W64, Rsi, Rax);
        self.addr_of(Rdi, dest);
        self.imm(Rcx, size as i64);
        self.a.rep_movsb();
        self.addr_of(Rcx, dest);
        self.a.mov_ri(W32, Rax, 1);
        self.a.store8(Mem::Base(Rcx, size as i32), Rax);
        self.a.bind(done);
        Ok(())
    }

    /// `m[key] := value;` (VM: `Collection::set`): the value, then the
    /// key, each fitted; a key already there gets the new value, a new key
    /// is inserted in order (L1018 when full).
    pub(super) fn map_store(
        &mut self,
        c: &CollRef,
        key: &'p Expr,
        value: &'p Expr,
        span: Span,
    ) -> CR<()> {
        if c.ty.kind != CollKind::Map {
            return Err(unsupported(span, "only a map is indexed with a key"));
        }
        let cap = Self::fixed_cap(c, span)?;
        let vt = ABase::At(self.temp_obj(c.ty.value, span)?);
        self.store_value(vt, c.ty.value, value, true, span)?;
        let kt = ABase::At(self.temp_obj(c.ty.item, span)?);
        self.store_value(kt, c.ty.item, key, true, span)?;
        let p = self.coll_slot(c);
        self.coll_search(&c.ty, p, kt);
        let at = self.temp();
        self.a.store(W64, at.mem(0), Rax);
        let insert = self.a.new_label();
        self.a.test_rr(W64, Rdx, Rdx);
        self.a.jcc(Cond::E, insert);
        self.slot_addr(c, p, at, true);
        self.copy_to_rax(vt, c.ty.value.size());
        let done = self.a.new_label();
        self.a.jmp(done);
        self.a.bind(insert);
        let full = self.full_stub(c.ty.kind, cap, span);
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rax, Mem::Base(Rcx, COUNT));
        self.imm(Rdx, cap as i64);
        self.a.cmp_rr(W64, Rax, Rdx);
        self.a.jcc(Cond::Ae, full);
        self.open_gap(c, p, at);
        self.slot_addr(c, p, at, false);
        self.copy_to_rax(kt, c.ty.item.size());
        self.slot_addr(c, p, at, true);
        self.copy_to_rax(vt, c.ty.value.size());
        self.count_up(p);
        self.a.bind(done);
        Ok(())
    }

    /// Print a collection as the VM does: `{a, b}`, a map `{k := v}`.
    pub(super) fn display_coll(&mut self, c: &CollRef, span: Span) -> CR<()> {
        let p = self.coll_slot(c);
        let k = self.temp();
        self.a.store_imm(W64, k.mem(0), 0);
        self.out_static(b"{");
        let (top, first, done) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.bind(top);
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rax, k.mem(0));
        self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Base(Rcx, COUNT));
        self.a.jcc(Cond::Ge, done);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, first);
        self.out_static(b", ");
        self.a.bind(first);
        self.slot_addr(c, p, k, false);
        self.display_item(c.ty.item, span)?;
        if c.ty.kind == CollKind::Map {
            self.out_static(b" := ");
            self.slot_addr(c, p, k, true);
            self.display_item(c.ty.value, span)?;
        }
        self.a.load(W64, Rax, k.mem(0));
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.store(W64, k.mem(0), Rax);
        self.a.jmp(top);
        self.a.bind(done);
        self.out_static(b"}");
        Ok(())
    }

    /// Print the value of type `sc` at the address in rax.
    fn display_item(&mut self, sc: Sc, span: Span) -> CR<()> {
        if sc.is_agg() {
            let q = self.rax_base();
            return self.display_obj(q, sc, span);
        }
        self.load_elem(Rax, sc, Mem::Base(Rax, 0));
        self.display_scalar(sc);
        Ok(())
    }

    /// The collection a for-each walks: the VM walks a copy of its items,
    /// so a copy is made when the body could change it.
    pub(super) fn foreach_coll_items(&mut self, e: &'p Expr, body: &'p Block) -> CR<CollRef> {
        let c = self.coll(e)?;
        let Some(base) = root(e) else {
            // A call's result is a copy already.
            return Ok(c);
        };
        let info = self.var(base)?;
        let changes = !info.read_only
            && (stmts_mention(&body.stmts, &base.norm)
                || (info.global && calls_procedure(&body.stmts, &self.fn_index, &self.funcs)));
        if !changes {
            return Ok(c);
        }
        self.coll_snapshot(&c, e.span)
    }

    /// A for-each over a collection (R92): a queue's items oldest first, a
    /// set's in order, a map's keys in order.
    pub(super) fn foreach_coll(
        &mut self,
        counter: Loc,
        fe: &'p ForEach,
        c: CollRef,
        body: &'p Block,
        end: Label,
    ) -> CR<()> {
        let p = self.coll_slot(&c);
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rax, counter.mem(0));
        self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Base(Rcx, COUNT));
        self.a.jcc(Cond::Ge, end);
        self.slot_addr(&c, p, counter, false);
        let slot = self.temp();
        let item = c.ty.item;
        let var = if let Some(n) = self.text_len(item) {
            self.a.store(W64, slot.mem(0), Rax);
            Var::Array(ArrRef {
                base: ABase::Via(slot),
                elem: Sc::Char,
                dims: vec![DimV::K(n as u64)],
            })
        } else if item.is_agg() {
            self.a.store(W64, slot.mem(0), Rax);
            Var::Obj(ObjRef {
                base: ABase::Via(slot),
                sc: item,
            })
        } else {
            self.load_elem(Rax, item, Mem::Base(Rax, 0));
            self.a.store(W64, slot.mem(0), Rax);
            Var::Scalar(item, slot)
        };
        let mut scope = HashMap::new();
        scope.insert(
            fe.item.norm.clone(),
            VarInfo {
                var,
                global: false,
                read_only: true,
                konst: None,
            },
        );
        self.f.scopes.push(scope);
        let r = self.block(body);
        self.f.scopes.pop();
        r?;
        // Falling off the body leaves the for-each: `end` is next.
        Ok(())
    }

    // ----- order (R88) ------------------------------------------------------

    /// The comparison (`search` false) or binary search routine for keys
    /// of type `sc` in a set's `order` (0: the default), emitted after the
    /// program.
    pub(super) fn routine(&mut self, search: bool, sc: Sc, order: u16) -> Label {
        if let Some(&l) = self.routines.get(&(search, sc, order)) {
            return l;
        }
        let l = self.a.new_label();
        self.routines.insert((search, sc, order), l);
        self.pending_routines.push((l, search, sc, order));
        l
    }

    pub(super) fn emit_routines(&mut self) {
        while let Some((l, search, sc, order)) = self.pending_routines.pop() {
            self.a.bind(l);
            let (item, what) = if search {
                (Ins::SearchRoutine, "search")
            } else {
                (Ins::CompareRoutine, "compare")
            };
            self.tag(What::Inserted(item), Span::default());
            let name = format!(
                "{what} {}{}",
                self.describe_key(sc),
                match order {
                    0 => String::new(),
                    k => format!(" (order {k})"),
                }
            );
            self.a.name_label(l, &name);
            if search {
                self.emit_search(sc, order);
            } else {
                self.emit_ordered_cmp(sc, order);
                self.a.ret();
            }
        }
    }

    /// A key type, as the listing names its routines.
    fn describe_key(&self, sc: Sc) -> String {
        match self.agg_kind(sc) {
            Some(AggKind::Record { text, .. }) => text.clone(),
            Some(AggKind::Text(n)) => format!("text[{n}]"),
            Some(AggKind::Nullable(b)) => format!("nullable {}", self.describe_key(*b)),
            None => sc.describe(),
        }
    }

    /// `emit_cmp` in a set's own order (R103; VM: `Collection::compare`):
    /// each key compares a record field, or the whole item, and a
    /// descending key negates the result; the first that differs decides.
    fn emit_ordered_cmp(&mut self, sc: Sc, order: u16) {
        if order == 0 {
            return self.emit_cmp(sc);
        }
        let keys = self.orders[order as usize - 1].clone();
        let fields = match self.agg_kind(sc).cloned() {
            Some(AggKind::Record { fields, .. }) => fields,
            _ => Vec::new(),
        };
        let done = self.a.new_label();
        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        for k in keys.iter() {
            match k.field.and_then(|f| fields.get(f)) {
                Some(f) => {
                    let off = f.offset as i32;
                    if off != 0 {
                        self.a.push(Rsi);
                        self.a.push(Rdi);
                        self.a.alu_ri(Alu::Add, W64, Rsi, off);
                        self.a.alu_ri(Alu::Add, W64, Rdi, off);
                    }
                    self.cmp_field(f.elem, f.dims.iter().product());
                    if off != 0 {
                        self.a.pop(Rdi);
                        self.a.pop(Rsi);
                    }
                }
                None => self.emit_cmp(sc),
            }
            if k.descending {
                self.a.neg(W64, Rax);
            }
            self.a.test_rr(W64, Rax, Rax);
            self.a.jcc(Cond::Ne, done);
        }
        self.a.bind(done);
    }

    /// search(rcx = items, rdx = count, r8 = key) -> rax = the key's
    /// position, rdx = 1; or rax = where it would go, rdx = 0. Keeps the
    /// bounds in r14 (low) and r15 (high), the middle in rbx.
    fn emit_search(&mut self, sc: Sc, order: u16) {
        let cmp = self.routine(false, sc, order);

        let (top, less, found, not_found) = (
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
        );
        self.a.mov_rr(W64, R12, Rcx);
        self.a.mov_rr(W64, R13, R8);
        self.a.alu_rr(Alu::Xor, W32, R14, R14);
        self.a.mov_rr(W64, R15, Rdx);
        self.a.bind(top);
        self.a.cmp_rr(W64, R14, R15);
        self.a.jcc(Cond::Ae, not_found);
        self.a.mov_rr(W64, Rbx, R15);
        self.a.alu_rr(Alu::Sub, W64, Rbx, R14);
        self.a.shift_ri(Shift::Shr, W64, Rbx, 1);
        self.a.alu_rr(Alu::Add, W64, Rbx, R14);
        self.a.imul_rri(W64, Rsi, Rbx, sc.size() as i32);
        self.a.alu_rr(Alu::Add, W64, Rsi, R12);
        self.a.mov_rr(W64, Rdi, R13);
        self.a.call(cmp);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, found);
        self.a.jcc(Cond::S, less);
        self.a.mov_rr(W64, R15, Rbx);
        self.a.jmp(top);
        self.a.bind(less);
        self.a.mov_rr(W64, R14, Rbx);
        self.a.alu_ri(Alu::Add, W64, R14, 1);
        self.a.jmp(top);
        self.a.bind(found);
        self.a.mov_rr(W64, Rax, Rbx);
        self.a.mov_ri(W32, Rdx, 1);
        self.a.ret();
        self.a.bind(not_found);
        self.a.mov_rr(W64, Rax, R14);
        self.a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        self.a.ret();
    }

    /// rax = -1, 0, or 1 as the value of type `sc` at rsi orders before,
    /// with, or after the one at rdi (VM: `collections::order`). Keeps rsi,
    /// rdi, rbx, and r12-r15; uses rax, rcx, rdx, r8-r11 and the stack.
    fn emit_cmp(&mut self, sc: Sc) {
        match sc {
            Sc::Int => self.cmp_loaded(sc, true),
            Sc::Char | Sc::Bool | Sc::Bits(_) | Sc::Choice(_) => self.cmp_loaded(sc, false),
            Sc::Agg(..) => match self.agg_kind(sc).cloned().expect("a type kept in memory") {
                AggKind::Text(n) => self.cmp_bytes(n as u64),
                AggKind::Nullable(b) => {
                    // A null value comes first.
                    let (differ, done) = (self.a.new_label(), self.a.new_label());
                    let at = b.size() as i32;
                    self.a.load_u8(Rax, Mem::Base(Rsi, at));
                    self.a.load_u8(Rcx, Mem::Base(Rdi, at));
                    self.a.cmp_rr(W64, Rax, Rcx);
                    self.a.jcc(Cond::Ne, differ);
                    self.a.test_rr(W64, Rax, Rax);
                    self.a.jcc(Cond::E, done);
                    self.emit_cmp(b);
                    self.a.jmp(done);
                    self.a.bind(differ);
                    self.a.alu_rr(Alu::Sub, W64, Rax, Rcx);
                    self.a.bind(done);
                }
                AggKind::Record { fields, .. } => {
                    // Field by field, in declaration order.
                    let done = self.a.new_label();
                    self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
                    for f in fields {
                        let off = f.offset as i32;
                        if off != 0 {
                            self.a.push(Rsi);
                            self.a.push(Rdi);
                            self.a.alu_ri(Alu::Add, W64, Rsi, off);
                            self.a.alu_ri(Alu::Add, W64, Rdi, off);
                        }
                        self.cmp_field(f.elem, f.dims.iter().product());
                        if off != 0 {
                            self.a.pop(Rdi);
                            self.a.pop(Rsi);
                        }
                        self.a.test_rr(W64, Rax, Rax);
                        self.a.jcc(Cond::Ne, done);
                    }
                    self.a.bind(done);
                }
            },
        }
    }

    /// rax = -1, 0, or 1 from comparing the loaded values (rax, rcx).
    fn cmp_loaded(&mut self, sc: Sc, signed: bool) {
        self.load_elem(Rax, sc, Mem::Base(Rsi, 0));
        self.load_elem(Rcx, sc, Mem::Base(Rdi, 0));
        self.a.cmp_rr(W64, Rax, Rcx);
        self.sign_of_flags(signed);
    }

    /// rax = 1, -1, or 0 from the flags of a comparison: above (greater),
    /// below (less), or neither.
    fn sign_of_flags(&mut self, signed: bool) {
        let (gt, lt) = if signed {
            (Cond::G, Cond::L)
        } else {
            (Cond::A, Cond::B)
        };
        self.a.setcc(gt, R8);
        self.a.setcc(lt, R9);
        self.a.movzx_r8(W32, R8, R8);
        self.a.movzx_r8(W32, R9, R9);
        self.a.mov_rr(W64, Rax, R8);
        self.a.alu_rr(Alu::Sub, W64, Rax, R9);
    }

    /// Compare `n` bytes as unsigned numbers, the first that differs
    /// deciding (text, R88).
    fn cmp_bytes(&mut self, n: u64) {
        self.a.push(Rsi);
        self.a.push(Rdi);
        self.imm(Rcx, n as i64);
        self.a.cmp_rr(W32, Rax, Rax);
        self.a.repe_cmpsb();
        self.sign_of_flags(false);
        self.a.pop(Rdi);
        self.a.pop(Rsi);
    }

    /// Compare a field of `count` values of type `elem` (an array field is
    /// compared item by item, the first that differs deciding).
    fn cmp_field(&mut self, elem: Sc, count: u64) {
        if count == 1 {
            return self.emit_cmp(elem);
        }
        if matches!(elem, Sc::Char | Sc::Bool | Sc::Bits(8)) {
            return self.cmp_bytes(count);
        }
        let (top, out) = (self.a.new_label(), self.a.new_label());
        let size = elem.size() as i32;
        self.a.push(Rsi);
        self.a.push(Rdi);
        self.imm(R10, count as i64);
        self.a.bind(top);
        self.a.push(R10);
        self.emit_cmp(elem);
        self.a.pop(R10);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::Ne, out);
        self.a.alu_ri(Alu::Add, W64, Rsi, size);
        self.a.alu_ri(Alu::Add, W64, Rdi, size);
        self.a.alu_ri(Alu::Sub, W64, R10, 1);
        self.a.jcc(Cond::Ne, top);
        self.a.bind(out);
        self.a.pop(Rdi);
        self.a.pop(Rsi);
    }
}
