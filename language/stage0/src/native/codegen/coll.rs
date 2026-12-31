//! Named text types (R95), the text helpers (10.6), and collections
//! (R88, R92), compiled with the same templates as the rest of
//! `codegen.rs` (views, R84, are in `views.rs`). The semantics are those
//! of `crate::collections`, which the VM uses.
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

/// The bytes text of capacity `n` takes: its length (8 bytes) and its
/// characters, rounded up to 8.
pub(super) fn text_bytes(n: u64) -> u64 {
    (8 + n).div_ceil(8) * 8
}

/// The 8-byte words a collection of `cap` items takes: a collection
/// field's size (LN-1105).
pub(super) fn coll_words(ct: &CollTy, cap: u64) -> u64 {
    coll_bytes(ct, cap).div_ceil(8)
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

impl<'p> Cg<'p> {
    // ----- text (LN-195) and named text types (R95) ----------------------------

    /// The type of text of capacity `n` kept as one value: its length (8
    /// bytes), then `n` characters, rounded up to 8 bytes. A text
    /// variable, a record field, an element of an array of texts, a
    /// collection's item, and what a nullable text holds all have it.
    pub(super) fn text_agg(&mut self, n: u32) -> Sc {
        if let Some(&s) = self.text_aggs.get(&n) {
            return s;
        }
        let id = self.aggs.len() as u16;
        self.aggs.push(AggInfo {
            kind: AggKind::Text(n),
            align: 8,
        });
        let s = Sc::Agg(id, text_bytes(n as u64) as u32);
        self.text_aggs.insert(n, s);
        s
    }

    /// The capacity of text kept as one value, or of what a nullable one
    /// holds.
    pub(super) fn text_len(&self, sc: Sc) -> Option<u32> {
        let s = self.nullable_base(sc).unwrap_or(sc);
        match self.agg_kind(s)? {
            AggKind::Text(n) => Some(*n),
            _ => None,
        }
    }

    /// The text stored at `base` (its length, then its characters), of
    /// capacity `cap`, read as the array of its characters in use. Where
    /// the address is known only when the program runs, the address of
    /// the characters and the length are read into slots first: the
    /// array is read in the statement that makes it, as a view is.
    pub(super) fn text_ref(&mut self, base: ABase, cap: u64) -> ArrRef {
        match base {
            ABase::At(loc) => ArrRef {
                base: ABase::At(loc.plus(8)),
                elem: Sc::Char,
                dims: vec![DimV::At(loc)],
                steps: None,
                text: Some(DimV::K(cap)),
            },
            ABase::Via(slot) => {
                let (p, n) = (self.temp(), self.temp());
                self.a.load(W64, Rax, slot.mem(0));
                self.a.load(W64, Rcx, Mem::Base(Rax, 0));
                self.a.store(W64, n.mem(0), Rcx);
                self.a.alu_ri(Alu::Add, W64, Rax, 8);
                self.a.store(W64, p.mem(0), Rax);
                ArrRef {
                    base: ABase::Via(p),
                    elem: Sc::Char,
                    dims: vec![DimV::At(n)],
                    steps: None,
                    text: Some(DimV::K(cap)),
                }
            }
        }
    }

    /// Evaluate text (or another single value) for storing.
    pub(super) fn text_source(&mut self, e: X) -> CR<Source> {
        if self.is_array(e)? {
            return Ok(Source::Arr(self.arr(e)?));
        }
        if !self.is_single(e)? {
            return Err(unsupported(self.sp(e), "text is needed here"));
        }
        let v = self.expr(e)?;
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        Ok(Source::Scalar(v, t))
    }

    /// Store into the array `dst` as `x := value;` does (VM: `store_into`):
    /// text keeps its capacity (`store_text`), and any other array takes
    /// an array of its length.
    pub(super) fn store_source(&mut self, src: Source, dst: &ArrRef, span: Span) -> CR<()> {
        if let Some(DimV::K(cap)) = dst.text {
            // A text's place: its length is the 8 bytes before its
            // characters.
            let header = match dst.base {
                ABase::At(loc) => ABase::At(loc.plus(-8)),
                ABase::Via(slot) => {
                    self.a.load(W64, Rax, slot.mem(0));
                    self.a.alu_ri(Alu::Sub, W64, Rax, 8);
                    self.rax_base()
                }
            };
            return self.store_text(header, cap, src, span);
        }
        match src {
            Source::Arr(r) => self.copy_array(&r, dst, span, StoreMode::Assign),
            Source::Scalar(v, _) => Err(trap(
                "L1010",
                span,
                format!("cannot store a {} where a array is held", v.sc.kind()),
            )),
        }
    }

    /// Store text into the text of capacity `cap` at `dst` (its length,
    /// then its characters; VM: `value::fit_into_text`): a character is a
    /// text of one, a character array is not text (L1010, a hole makes
    /// it text, LN-234), and text with more than `cap` characters stops
    /// (L1011), never cut (LN-232). The characters the old text had past
    /// the new length become 0 again, so two equal texts have equal bytes.
    pub(super) fn store_text(&mut self, dst: ABase, cap: u64, src: Source, span: Span) -> CR<()> {
        let help = "text longer than where it is stored is never cut (LN-232)";
        let msg = |m: &str| format!("text of {m} characters doesn't fit in a text of {cap}");
        match src {
            Source::Scalar(v, t) if v.sc == Sc::Char => {
                if cap == 0 {
                    return Err(type_error(
                        Diagnostic::error("L1011", span, msg("1")).with_help(help),
                    ));
                }
                self.addr_of(Rdi, dst);
                self.a.load(W64, R8, Mem::Base(Rdi, 0));
                self.imm(Rdx, 1);
                self.a.store(W64, Mem::Base(Rdi, 0), Rdx);
                self.a.load(W64, Rax, t.mem(0));
                self.a.store8(Mem::Base(Rdi, 8), Rax);
                self.a.alu_ri(Alu::Add, W64, Rdi, 9);
            }
            Source::Scalar(v, _) => {
                return Err(trap(
                    "L1010",
                    span,
                    format!("cannot store a {} where a text is held", v.sc.kind()),
                ))
            }
            Source::Arr(r) => {
                if r.elem != Sc::Char || r.dims.len() != 1 {
                    return Err(trap(
                        "L1010",
                        span,
                        format!("cannot store a {} where a text is held", r.ty().describe()),
                    ));
                }
                if r.text.is_none() {
                    return Err(type_error(types::text_from_characters().at(span)));
                }
                self.needs_rows(&r, span, "text")?;
                match r.dims[0] {
                    DimV::K(m) if m > cap => {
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
                        self.cmp_cap(Rdx, cap);
                        self.a.jcc(Cond::A, stub);
                    }
                }
                self.addr_of(Rsi, r.base);
                self.dim(Rdx, r.dims[0]);
                self.addr_of(Rdi, dst);
                self.a.load(W64, R8, Mem::Base(Rdi, 0));
                self.a.store(W64, Mem::Base(Rdi, 0), Rdx);
                self.a.alu_ri(Alu::Add, W64, Rdi, 8);
                self.a.mov_rr(W64, Rcx, Rdx);
                self.a.rep_movsb();
            }
        }
        // rdi is just past the new characters, rdx the new length and r8
        // the old one: clear what the old text had beyond the new.
        let done = self.a.new_label();
        self.a.mov_rr(W64, Rcx, R8);
        self.a.alu_rr(Alu::Sub, W64, Rcx, Rdx);
        self.a.jcc(Cond::Le, done);
        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        self.a.rep_stos(1);
        self.a.bind(done);
        Ok(())
    }

    /// Compare `r` with the capacity `cap`, which may not fit an
    /// immediate (r9 is used then).
    pub(super) fn cmp_cap(&mut self, r: Reg, cap: u64) {
        if cap <= i32::MAX as u64 {
            self.a.cmp_ri(W64, r, cap as i32);
        } else {
            self.imm(R9, cap as i64);
            self.a.cmp_rr(W64, r, R9);
        }
    }

    /// Fit the value of `e` into the text of capacity `n` at `dst` (VM:
    /// `fit_text`).
    pub(super) fn fit_text(&mut self, dst: ABase, n: u32, e: X, span: Span) -> CR<()> {
        let src = self.text_source(e)?;
        self.store_text(dst, n as u64, src, span)
    }

    /// `variable name__text[n] := ...;`, `variable name__wire_name :=
    /// ...;` (R95), or an array of named texts (`dims`): each text its
    /// length and its characters, zeroed first, so its bytes are
    /// canonical.
    pub(super) fn decl_text(&mut self, d: &stmts::DeclView<'p>, n: u32, dims: &[u64]) -> CR<()> {
        let agg = self.text_agg(n);
        let global = self.f.is_init;
        let count: u64 = dims.iter().product();
        let bytes = agg.size() as u64 * count;
        let loc = self.alloc(bytes, 8, d.span)?;
        if !global {
            self.zero(ABase::At(loc), bytes);
        }
        let var = if dims.is_empty() {
            Var::Array(self.text_ref(ABase::At(loc), n as u64))
        } else {
            Var::Array(ArrRef {
                base: ABase::At(loc),
                elem: agg,
                dims: dims.iter().map(|&d| DimV::K(d)).collect(),
                steps: None,
                text: None,
            })
        };
        // Declared with no value (R112): assigned before it is read, so
        // its storage holds an empty text until then.
        if !d.info.no_value {
            self.init_texts(ABase::At(loc), dims, n, &d.init, d.span)?;
        }
        self.declare(
            d.slot,
            VarInfo {
                var,
                global,
                konst: None,
            },
        );
        Ok(())
    }

    /// Initialize texts of capacity `n` at `base` (an array of them with
    /// sizes `dims`, or one), as a declaration or a record field does:
    /// each text is fitted (VM: `Fit` with `fit_text_at`). The storage is
    /// zeroed already.
    pub(super) fn init_texts(
        &mut self,
        base: ABase,
        dims: &[u64],
        n: u32,
        init: &IInit,
        span: Span,
    ) -> CR<()> {
        let agg = self.text_agg(n);
        match init {
            IInit::Expr(e) if dims.is_empty() => {
                if let Op::CallBuiltin(ir::Builtin::ReadFile, _) = self.op(*e) {
                    // Straight into the text (LN-195).
                    let path = self.arg(*e, 0);
                    let dst = self.text_ref(base, n as u64);
                    return self.read_file_into(&dst, path, self.sp(*e), span, StoreMode::Declare);
                }
                self.fit_text(base, n, *e, span)
            }
            IInit::Expr(e) => {
                let e = *e;
                // An array of texts of the same type.
                if !self.is_array(e)? {
                    return Err(unsupported(self.sp(e), "an array is needed here"));
                }
                let src = self.arr(e)?;
                if src.elem != agg {
                    return Err(unsupported(
                        self.sp(e),
                        "an array of named text starts from texts of the same type",
                    ));
                }
                let dst = ArrRef {
                    base,
                    elem: agg,
                    dims: dims.iter().map(|&d| DimV::K(d)).collect(),
                    steps: None,
                    text: None,
                };
                self.copy_array(&src, &dst, span, StoreMode::Declare)
            }
            IInit::Fill { value, .. } => {
                // Every element is the value, fitted (VM: `MakeFill`).
                let count: u64 = dims.iter().product();
                let one = ABase::At(self.temp_obj(agg, span)?);
                self.zero(one, agg.size() as u64);
                self.fit_text(one, n, *value, span)?;
                let top = self.a.new_label();
                self.addr_of(Rdi, base);
                self.imm(R8, count as i64);
                self.a.bind(top);
                self.addr_of(Rsi, one);
                self.imm(Rcx, agg.size() as i64);
                self.a.rep_movsb();
                self.a.alu_ri(Alu::Sub, W64, R8, 1);
                self.a.jcc(Cond::Ne, top);
                Ok(())
            }
            IInit::List { .. } => {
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
        init: &IInit,
        span: Span,
        index: &mut u64,
    ) -> CR<()> {
        match init {
            IInit::List { items, open } => {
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
            IInit::Expr(e) if dims.is_empty() => {
                let size = text_bytes(n as u64);
                let at = self.offset_base(base, (*index * size) as u32);
                self.fit_text(at, n, *e, span)?;
                *index += 1;
                Ok(())
            }
            other => Err(unsupported(
                self.init_span(other),
                "the initializer does not match the array's shape",
            )),
        }
    }

    // ----- views (R84) --------------------------------------------------------

    /// A whole number operand (a view's start or length) into a slot.
    pub(super) fn int_operand(&mut self, e: X) -> CR<Loc> {
        if self.is_array(e)? {
            self.arr(e)?;
            return Err(trap(
                "L1010",
                self.sp(e),
                "expected a number, found a array",
            ));
        }
        let v = self.expr(e)?;
        if v.sc != Sc::Int {
            return Err(trap(
                "L1010",
                self.sp(e),
                format!("expected a number, found a {}", v.sc.kind()),
            ));
        }
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        Ok(t)
    }

    // ----- language methods (R85, R92, 10.6) -------------------------------------

    /// What a language method gives: a flag, or a nullable value.
    pub(super) fn lang_shape(&mut self, m: Method, receiver: Recv) -> CR<Shape> {
        Ok(match m {
            Method::StartsWith
            | Method::Contains
            | Method::Dropped
            | Method::MatchesBasic
            | Method::MatchesExtended
            | Method::MatchesCompiled => Shape::Scalar,
            Method::Find | Method::FindLast | Method::ParseInteger | Method::IndexOf => {
                Shape::Obj(self.nullable(Sc::Int))
            }
            Method::Add | Method::WithoutFirst | Method::WithoutLast => {
                match self.recv_shape(receiver)? {
                    Shape::Coll(c) => Shape::Coll(c),
                    _ => Shape::Scalar,
                }
            }
            Method::First | Method::Last => match self.recv_shape(receiver)? {
                Shape::Coll(c) => Shape::Obj(self.nullable(match c.kind {
                    CollKind::Map => c.value,
                    _ => c.item,
                })),
                _ => Shape::Scalar,
            },
            Method::FindBasic
            | Method::FindExtended
            | Method::FindBacktrackingBasic
            | Method::FindBacktrackingExtended
            | Method::FindCompiled
            | Method::FindBacktrackingCompiled
            | Method::FindCompiledFrom
            | Method::FindBacktrackingCompiledFrom
            | Method::FindCompiledWithin
            | Method::FindBacktrackingCompiledWithin => Shape::Obj(self.pattern_shape(m)?),
        })
    }

    /// A language method's nullable result, written to `dest` (or to a new
    /// temporary).
    pub(super) fn lang_obj(&mut self, e: X, dest: Option<ABase>) -> CR<ObjRef> {
        let span = self.sp(e);
        let (receiver, m, args) = self.method_parts(e);
        // `parse_integer()` stored straight into a 128-bit or 256-bit
        // whole number parses that many bits (LN-1403, LN-1571, LN-1940).
        let parsed = match self.ir.ty(e) {
            Type::Nullable(t) => match **t {
                Type::Wide(w) => Some(w),
                _ => None,
            },
            _ => None,
        };
        if let (Method::ParseInteger, Some(width)) = (m, parsed) {
            let w = self.wide_sc_of(width);
            let want = self.nullable(w);
            let dest = match dest {
                Some(d) => d,
                None => ABase::At(self.temp_obj(want, span)?),
            };
            let (tp, tn) = self.recv_text(receiver, false, span)?;
            self.wide_parse(tp, tn, dest, width);
            return Ok(ObjRef {
                base: dest,
                sc: want,
            });
        }
        let Shape::Obj(want) = self.lang_shape(m, receiver)? else {
            return Err(unsupported(
                span,
                format!("`{}` gives no nullable value here", m.name()),
            ));
        };
        let dest = match dest {
            Some(d) => d,
            None => ABase::At(self.temp_obj(want, span)?),
        };
        match m {
            Method::Find | Method::FindLast | Method::ParseInteger => {
                self.text_method(m, receiver, &args, dest, span)?
            }
            Method::IndexOf => {
                let c = self.recv_coll(receiver, span)?;
                self.index_of(&c, args[0], dest, span)?;
            }
            Method::First | Method::Last => {
                let c = self.recv_coll(receiver, span)?;
                self.coll_end(&c, m == Method::Last, dest);
            }
            Method::FindBasic
            | Method::FindExtended
            | Method::FindBacktrackingBasic
            | Method::FindBacktrackingExtended
            | Method::FindCompiled
            | Method::FindBacktrackingCompiled
            | Method::FindCompiledFrom
            | Method::FindBacktrackingCompiledFrom
            | Method::FindCompiledWithin
            | Method::FindBacktrackingCompiledWithin => {
                self.pattern_find(m, receiver, &args, dest, span)?;
            }
            Method::StartsWith
            | Method::MatchesBasic
            | Method::MatchesExtended
            | Method::MatchesCompiled
            | Method::Contains
            | Method::Add
            | Method::WithoutFirst
            | Method::WithoutLast
            | Method::Dropped => {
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
    pub(super) fn lang_value(&mut self, e: X) -> CR<Val> {
        let span = self.sp(e);
        let (receiver, m, args) = self.method_parts(e);
        match m {
            Method::Dropped => self.oven_dropped(receiver, span),
            Method::StartsWith => {
                let (tp, tn) = self.recv_text(receiver, false, span)?;
                let (pp, pn) = self.text_arg(args[0])?;
                self.a.load(W64, Rcx, tp.mem(0));
                self.a.load(W64, Rdx, tn.mem(0));
                self.a.load(W64, R8, pp.mem(0));
                self.a.load(W64, R9, pn.mem(0));
                self.a.call(self.rt.text_starts);
                Ok(Val::of(Sc::Bool))
            }
            Method::Contains => {
                let c = self.recv_coll(receiver, span)?;
                self.contains(&c, args[0], span)?;
                Ok(Val::of(Sc::Bool))
            }
            Method::MatchesBasic | Method::MatchesExtended | Method::MatchesCompiled => {
                self.pattern_matches(m, receiver, &args, span)?;
                Ok(Val::of(Sc::Bool))
            }
            Method::Add | Method::WithoutFirst | Method::WithoutLast => Err(unsupported(
                span,
                format!("`{}` gives a collection", m.name()),
            )),
            _ => {
                let o = self.lang_obj(e, None)?;
                self.addr_of(Rax, o.base);
                self.load_value(o.sc, span)
            }
        }
    }

    /// `t.find(other)`, `t.find_last(other)`, and `t.parse_integer()`
    /// into the nullable whole
    /// number at `dest`.
    fn text_method(
        &mut self,
        m: Method,
        receiver: Recv,
        args: &[X],
        dest: ABase,
        span: Span,
    ) -> CR<()> {
        // `find_last` searches back from the last character that is data;
        // the others read the text from its start only as far as they need.
        let (tp, tn) = self.recv_text(receiver, m == Method::FindLast, span)?;
        let (value, status) = (self.temp(), self.temp());

        if m != Method::ParseInteger {
            let (pp, pn) = self.text_arg(args[0])?;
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
            .map(|r| r.fields.iter().map(|(f, _)| f.norm.clone()).collect());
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
        match plain_unit(unit, &self.widths) {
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

    /// A collection: a variable, or a call's result (in a temporary).
    pub(super) fn coll(&mut self, e: X) -> CR<CollRef> {
        if self.cover.is_none() {
            return self.coll_node(e);
        }
        self.cover_enter(e);
        let r = self.coll_node(e);
        self.cover_exit(e, None);
        r
    }

    fn coll_node(&mut self, e: X) -> CR<CollRef> {
        let span = self.sp(e);
        let not = || unsupported(span, "a collection is needed here");
        if let Op::MethodAt(..) | Op::MethodTop(..) = self.op(e) {
            let (receiver, m, args) = self.method_parts(e);
            if m.gives_collection() {
                // `q.add(x)` elsewhere than `q := q.add(x);`: a changed copy.
                let src = self.recv_coll(receiver, span)?;
                if src.cap.is_none() {
                    return Err(unsupported(
                        span,
                        "natively, a collection parameter is changed through a copy: \
                         `variable c[8] := q;`, then `c := c.add(item);`",
                    ));
                }
                let copy = self.coll_snapshot(&src, span)?;
                self.coll_change(&copy, m, &args, span)?;
                return Ok(copy);
            }
        }
        match *self.op(e) {
            Op::Load(slot) => match self.var(slot)?.var {
                Var::Coll(c) => Ok(c),
                _ => Err(not()),
            },
            // An outcome's collection payload, read in place (LN-1105).
            Op::LoadPath(..) | Op::PathTop(_) => match self.walk(e)? {
                places::Reached::Coll(c) => Ok(c),
                _ => Err(not()),
            },
            Op::Call(..) | Op::MethodAt(..) | Op::MethodTop(..) => {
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
    pub(super) fn decl_coll(&mut self, d: &stmts::DeclView<'p>, ct: CollTy) -> CR<()> {
        if d.info.dims.len() != 1 {
            return Err(unsupported(d.span, "a collection takes one capacity"));
        }
        let cap = self.const_dims(d.info)?[0];
        let loc = self.alloc(coll_bytes(&ct, cap), 8, d.span)?;
        let c = CollRef {
            base: ABase::At(loc),
            ty: ct,
            cap: Some(cap),
        };
        let IInit::Expr(value) = d.init else {
            unreachable!("a collection's starting value")
        };
        match *self.op(value) {
            Op::MakeCollection(..) => {
                self.coll_clear(&c, cap);
                // Its capacity, then its items.
                for item in self.argv(value).into_iter().skip(1) {
                    self.coll_add(&c, item, d.span)?;
                }
            }
            Op::CopyCollection(_) => {
                let e = self.arg(value, 1);
                let direct = match *self.op(e) {
                    Op::Call(f, ..) => {
                        let idx = f as usize;
                        self.ensure_fn(idx)?;
                        self.funcs[idx].result == Some(Ty::C(ct, Some(cap)))
                    }
                    _ => false,
                };
                if direct {
                    // The callee writes its result straight in.
                    self.user_call(e, Some(c.base))?;
                } else {
                    if self.shape(e)? != Shape::Coll(ct) {
                        return Err(unsupported(
                            self.sp(e),
                            "a collection starts from a collection of the same items",
                        ));
                    }
                    let src = self.coll(e)?;
                    self.coll_assign(&src, &c, d.span)?;
                }
            }
            _ => {
                return Err(unsupported(
                    self.sp(value),
                    "a collection starts empty (`{}`) or with a list of items",
                ))
            }
        }
        let global = self.f.is_init;
        self.declare(
            d.slot,
            VarInfo {
                var: Var::Coll(c),
                global,
                konst: None,
            },
        );
        Ok(())
    }

    /// `q := {};` empties a collection (R121): its count and head go back
    /// to 0, as where it was declared, and its capacity stays.
    pub(super) fn empty_coll(&mut self, c: &CollRef, span: Span) -> CR<()> {
        let cap = Self::fixed_cap(c, span)?;
        self.coll_clear(c, cap);
        Ok(())
    }

    /// `a := b;` between collections: the items are copied; `a` keeps its
    /// capacity (L1018 if they don't fit).
    pub(super) fn assign_coll(&mut self, c: &CollRef, slot: Slot, value: X, span: Span) -> CR<()> {
        if matches!(self.op(value), Op::Load(s) if *s == slot) {
            return Ok(());
        }
        if let Op::MethodAt(receiver, m, _) = *self.op(value) {
            if m.gives_collection() && receiver == slot {
                // `q := q.add(x);`: changed in place, without a copy (R92).
                let args = self.argv(value);
                return self.coll_change(c, m, &args, self.sp(value));
            }
        }
        if self.shape(value)? != Shape::Coll(c.ty) {
            return Err(unsupported(
                self.sp(value),
                "a collection is assigned a collection of the same items",
            ));
        }
        let src = self.coll(value)?;
        self.coll_assign(&src, c, span)
    }

    /// `return c;`: the items go to the caller's result slot, a collection
    /// with `c`'s capacity.
    pub(super) fn ret_coll(&mut self, e: X, span: Span) -> CR<()> {
        let hidden = self
            .f
            .hidden
            .ok_or_else(|| unsupported(span, "a procedure returns with a bare `return;`"))?;
        let Shape::Coll(ct) = self.shape(e)? else {
            unreachable!("a collection")
        };
        if let Op::Call(f, ..) = *self.op(e) {
            let idx = f as usize;
            self.ensure_fn(idx)?;
            if let Some(Ty::C(_, Some(cap))) = self.funcs[idx].result {
                // The callee writes straight into our own result.
                self.set_result(Ty::C(ct, Some(cap)), span)?;
                self.user_call(e, Some(ABase::Via(hidden)))?;
                return self.coll_returned(hidden, ct, cap);
            }
        }
        let src = self.coll(e)?;
        let cap = src.cap.ok_or_else(|| {
            unsupported(
                self.sp(e),
                "a collection result needs a capacity known when compiling (return a local \
                 collection)",
            )
        })?;
        self.set_result(Ty::C(ct, Some(cap)), span)?;
        self.coll_copy(&src, ABase::Via(hidden), &ct, cap);
        self.coll_returned(hidden, ct, cap)
    }

    /// After a collection result is written: under its name for the
    /// `ensures` next, or returned.
    fn coll_returned(&mut self, hidden: Loc, ty: CollTy, cap: u64) -> CR<()> {
        if self.f.has_ensures {
            self.name_result(Var::Coll(CollRef {
                base: ABase::Via(hidden),
                ty,
                cap: Some(cap),
            }));
            return Ok(());
        }
        self.epilogue();
        Ok(())
    }

    /// `dst := src;` (VM: `Collection::assign`): L1018 if the items don't
    /// fit in `dst`'s capacity, then a copy.
    pub(super) fn coll_assign(&mut self, src: &CollRef, dst: &CollRef, span: Span) -> CR<()> {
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
    pub(super) fn coll_slot(&mut self, c: &CollRef) -> Loc {
        let p = self.temp();
        self.addr_of(Rax, c.base);
        self.a.store(W64, p.mem(0), Rax);
        p
    }

    /// rax = the address of the item at position `at` (a slot), counted in
    /// the collection's own order (a queue's from its head), or of a map's
    /// value there. Uses rcx, rdx, r8.
    pub(super) fn slot_addr(&mut self, c: &CollRef, p: Loc, at: Loc, value: bool) {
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
    pub(super) fn coll_add(&mut self, c: &CollRef, e: X, span: Span) -> CR<()> {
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
    pub(super) fn coll_change(&mut self, c: &CollRef, m: Method, args: &[X], span: Span) -> CR<()> {
        match m {
            Method::Add => self.coll_add(c, args[0], span),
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
    fn index_of(&mut self, c: &CollRef, e: X, dest: ABase, span: Span) -> CR<()> {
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
    fn contains(&mut self, c: &CollRef, e: X, span: Span) -> CR<()> {
        let t = ABase::At(self.temp_obj(c.ty.item, span)?);
        self.store_value(t, c.ty.item, e, true, span)?;
        let p = self.coll_slot(c);
        self.coll_search(&c.ty, p, t);
        self.a.mov_rr(W64, Rax, Rdx);
        Ok(())
    }

    /// `m[key]` into the nullable value at `dest`: the value, or null if
    /// the key is missing.
    pub(super) fn map_load(&mut self, c: &CollRef, key: X, dest: ABase, span: Span) -> CR<()> {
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
    pub(super) fn map_store(&mut self, c: &CollRef, key: X, value: X, span: Span) -> CR<()> {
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
            Some(AggKind::Wide(w)) => format!("{w}-bit whole number"),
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
    /// bounds in r14 (low) and r15 (high), the middle in rbx; r12 to r15
    /// hold the caller's scalars (13.1a), so they are saved first and put
    /// back before returning (four pushes keep the stack's alignment).
    fn emit_search(&mut self, sc: Sc, order: u16) {
        let cmp = self.routine(false, sc, order);

        let (top, less, found, not_found) = (
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
        );
        for r in [R12, R13, R14, R15] {
            self.a.push(r);
        }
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
        for r in [R15, R14, R13, R12] {
            self.a.pop(r);
        }
        self.a.ret();
        self.a.bind(not_found);
        self.a.mov_rr(W64, Rax, R14);
        self.a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        for r in [R15, R14, R13, R12] {
            self.a.pop(r);
        }
        self.a.ret();
    }

    /// rax = -1, 0, or 1 as the value of type `sc` at rsi orders before,
    /// with, or after the one at rdi (VM: `collections::order`). Keeps rsi,
    /// rdi, rbx, and r12-r15; uses rax, rcx, rdx, r8-r11 and the stack.
    fn emit_cmp(&mut self, sc: Sc) {
        match sc {
            Sc::Int => self.cmp_loaded(sc, true),
            // Set items and map keys are exact (L0821).
            Sc::Float | Sc::Float32 => unreachable!("a float is never ordered"),
            Sc::Char | Sc::Bool | Sc::Bits(_) | Sc::Choice(_) => self.cmp_loaded(sc, false),
            Sc::Agg(..) => match self.agg_kind(sc).cloned().expect("a type kept in memory") {
                AggKind::Text(n) => self.cmp_text(n as u64),
                // A whole number beyond 64 bits (LN-1403, LN-1940): its
                // top words signed, then each word below unsigned.
                AggKind::Wide(w) => {
                    let done = self.a.new_label();
                    let top = 8 * (w.words() as i32 - 1);
                    for at in (0..=top).rev().step_by(8) {
                        self.a.load(W64, Rax, Mem::Base(Rsi, at));
                        self.a.load(W64, Rcx, Mem::Base(Rdi, at));
                        self.a.cmp_rr(W64, Rax, Rcx);
                        self.sign_of_flags(at == top);
                        if at > 0 {
                            self.a.test_rr(W64, Rax, Rax);
                            self.a.jcc(Cond::Ne, done);
                        }
                    }
                    self.a.bind(done);
                }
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
    /// Text of capacity `n` (its length, then its characters, the rest 0):
    /// by its characters, then by its length, so a text that is the start
    /// of another comes first (R88, LN-195), a 0 character in use too.
    fn cmp_text(&mut self, n: u64) {
        let done = self.a.new_label();
        self.a.push(Rsi);
        self.a.push(Rdi);
        self.a.alu_ri(Alu::Add, W64, Rsi, 8);
        self.a.alu_ri(Alu::Add, W64, Rdi, 8);
        self.imm(Rcx, n as i64);
        self.a.cmp_rr(W32, Rax, Rax);
        self.a.repe_cmpsb();
        self.sign_of_flags(false);
        self.a.pop(Rdi);
        self.a.pop(Rsi);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::Ne, done);
        self.a.load(W64, Rcx, Mem::Base(Rsi, 0));
        self.a.load(W64, Rdx, Mem::Base(Rdi, 0));
        self.a.cmp_rr(W64, Rcx, Rdx);
        self.sign_of_flags(false);
        self.a.bind(done);
    }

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
