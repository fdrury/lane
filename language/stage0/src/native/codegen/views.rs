//! Views of every array (R84): a window of any dimensions, read and
//! written in place as a pointer, a length per dimension and a step per
//! dimension, so a block (`grid[first + 2 .. first + 4][first + 4 .. first + 8]`) or a
//! column (`grid[all][first + 2]`) is never copied to be read.
//!
//! A view whose only range is its first bracket, of an array laid out row
//! after row, is laid out row after row too, and keeps the natural layout
//! (`ArrRef::steps` is `None`), so the fast paths for whole arrays apply.
//! Any other view has steps of its own, and so has a parameter that may be
//! passed one: such a parameter takes a step per dimension after its
//! lengths. Which parameters may be is decided before any function is
//! compiled, by the lowering for all calls (`ir::FuncInfo::strided`),
//! since each function is compiled once for all its callers (R75); every
//! other parameter keeps the natural layout and its calls pass no steps.
//!
//! The bounds of every bracket are checked when the view is made (L1001),
//! except where a constant or the ranges prove them (R100, `lane ranges`).

use super::*;

/// A view range's length when it is known when compiling: a constant
/// length, or for `for all` (`counted` false), a constant start in a
/// dimension of known size.
fn known_length(
    first: Option<i128>,
    count: Option<i128>,
    size: Option<i128>,
    counted: bool,
) -> Option<u64> {
    if counted {
        return count.and_then(|c| u64::try_from(c).ok());
    }
    match (first, size) {
        (Some(s), Some(n)) if (0..=n).contains(&s) => u64::try_from(n - s).ok(),
        _ => None,
    }
}

impl<'p> Cg<'p> {
    /// Does parameter `k` (of type `ty`) take steps: may it be passed a
    /// view with steps of its own? A named text parameter is fitted by
    /// its caller into text of its own, so it never does.
    pub(super) fn takes_steps(&self, strided: &[bool], k: usize, ty: &Ty) -> bool {
        strided.get(k).copied().unwrap_or(false)
            && matches!(ty, Ty::A(_, d) if d.iter().all(|d| *d == Dim::Dynamic))
    }

    /// The step of each dimension of `r` in bytes: its own, or, laid out
    /// row after row, the product of the dimensions after it times the
    /// element's size (computed into slots when not known).
    pub(super) fn steps_of(&mut self, r: &ArrRef) -> Vec<DimV> {
        if let Some(s) = &r.steps {
            return s.clone();
        }
        let mut out = Vec::new();
        for k in 0..r.dims.len() {
            let rest = r.dims[k + 1..].to_vec();
            let fixed = rest
                .iter()
                .try_fold(r.elem.size() as u64, |acc, d| match d {
                    DimV::K(n) => acc.checked_mul(*n),
                    DimV::At(_) => None,
                });
            out.push(match fixed {
                Some(n) => DimV::K(n),
                None => {
                    self.stride(Rax, &rest, r.elem);
                    let t = self.temp();
                    self.a.store(W64, t.mem(0), Rax);
                    DimV::At(t)
                }
            });
        }
        out
    }

    /// `reg` = the step of dimension `k` of `r`, in bytes. Uses r11; `reg`
    /// must not be r11.
    pub(super) fn step(&mut self, reg: Reg, r: &ArrRef, k: usize) {
        match &r.steps {
            Some(s) => {
                let s = s[k];
                self.dim(reg, s);
            }
            None => {
                let rest = r.dims[k + 1..].to_vec();
                self.stride(reg, &rest, r.elem);
            }
        }
    }

    /// `rax` = `rax` times the step `s` (uses rcx).
    fn times_step(&mut self, s: DimV) {
        match s {
            DimV::K(1) => {}
            DimV::K(n) => match i32::try_from(n) {
                Ok(n) => self.a.imul_rri(W64, Rax, Rax, n),
                Err(_) => {
                    self.imm(Rcx, n as i64);
                    self.a.imul_rr(W64, Rax, Rcx);
                }
            },
            DimV::At(loc) => {
                self.a.load(W64, Rcx, loc.mem(0));
                self.a.imul_rr(W64, Rax, Rcx);
            }
        }
    }

    /// Why the ranges prove bracket `k` of the view at `span` inside its
    /// dimension, if they do (R100): (its start or index, its length), as
    /// the IR records it.
    fn range_proofs(&self, span: Span, k: usize) -> (Option<String>, Option<String>) {
        self.ir
            .view_proofs
            .get(&(span, k))
            .cloned()
            .unwrap_or((None, None))
    }

    /// A view of the array `b` (`x`, its view instruction): a pointer into
    /// the array, and a length and a step for each dimension the view
    /// keeps, each bracket checked when the view is made (L1001). The base
    /// was evaluated first; the brackets are evaluated next, in order, then
    /// checked in order, as in the VM.
    pub(super) fn view(&mut self, b: ArrRef, brackets: &[places::Bracket], x: X) -> CR<ArrRef> {
        let span = self.sp(x);
        if brackets.len() > b.dims.len() {
            return Err(unsupported(
                span,
                "this view has more brackets than its array has dimensions",
            ));
        }
        // Known when compiling: the starts and lengths, and the array's.
        let mut known = Vec::new();
        for (s, l) in brackets {
            let first = self.const_position(*s)?;
            let count = match l {
                Some(Some(l)) => self.const_position(*l)?,
                _ => None,
            };
            known.push((first, count));
        }
        let mut slots = Vec::new();
        for (s, l) in brackets {
            let st = self.int_operand(*s)?;
            let ln = match l {
                Some(Some(l)) => Some(self.int_operand(*l)?),
                _ => None,
            };
            slots.push((st, ln));
        }
        let steps = self.steps_of(&b);
        let ptr = self.temp();
        self.addr_of(Rax, b.base);
        self.a.store(W64, ptr.mem(0), Rax);
        let fail = self.rt.fail;
        let mut dims = Vec::new();
        let mut kept = Vec::new();
        for (k, (&(s_expr, l), &(st, ln))) in brackets.iter().zip(&slots).enumerate() {
            let s_span = self.sp(s_expr);
            let (first, count) = known[k];
            let size = match b.dims[k] {
                DimV::K(n) => Some(n as i128),
                DimV::At(_) => None,
            };
            let (start_proof, length_proof) = self.range_proofs(span, k);
            self.a.load(W64, Rdx, st.mem(0));
            self.dim(R8, b.dims[k]);
            match l {
                None => {
                    // An index: a position of its dimension.
                    let proof = match (first, size) {
                        (Some(i), Some(n)) if (0..n).contains(&i) => Some(format!(
                            "a constant position {i}, inside 0..{} of a declared array",
                            n - 1
                        )),
                        _ => start_proof,
                    };
                    match proof {
                        Some(reason) => self.omit("L1001 view index", s_span, reason),
                        None => {
                            let msg = format!("index {} is outside 0..{}", ph('d', 0), ph('d', 1));
                            let d = Diagnostic::error("L1001", span, msg);
                            let msg = format!("index {} is outside an empty array", ph('d', 0));
                            let empty = self.record(&Diagnostic::error("L1001", span, msg));
                            let routine = self.rt.fail_bounds;
                            let stub = self.stub(&d, routine, vec![Pre::Record(R9, empty)]);
                            let old = self.tag_item(Ins::Check("L1001"));
                            self.a.cmp_rr(W64, Rdx, R8);
                            self.a.jcc(Cond::Ae, stub);
                            self.untag(old);
                        }
                    }
                }
                Some(l) => {
                    let proof = match (first, size) {
                        (Some(s0), Some(n)) if (0..=n).contains(&s0) => Some(format!(
                            "a constant start {s0}, inside 0..{n} of a declared array"
                        )),
                        _ => start_proof,
                    };
                    match proof {
                        Some(reason) => self.omit("L1001 view start", s_span, reason),
                        None => {
                            let outside = format!(
                                "a view starts at {}, outside 0..{}",
                                ph('d', 0),
                                ph('d', 1)
                            );
                            let d = Diagnostic::error("L1001", span, outside);
                            let stub = self.stub(&d, fail, vec![]);
                            let old = self.tag_item(Ins::Check("L1001"));
                            // Unsigned: a negative start is above any length.
                            self.a.cmp_rr(W64, Rdx, R8);
                            self.a.jcc(Cond::A, stub);
                            self.untag(old);
                        }
                    }
                    let len = self.temp();
                    match (l, ln) {
                        (Some(_), Some(ln)) => {
                            self.a.load(W64, R8, ln.mem(0));
                            let proof = match (first, count, size) {
                                (Some(s0), Some(c), Some(n))
                                    if (0..=n).contains(&s0) && (0..=n - s0).contains(&c) =>
                                {
                                    Some(format!(
                                        "a constant view from position {s0}, {c} long, inside a declared array of {n}"
                                    ))
                                }
                                _ => length_proof,
                            };
                            match proof {
                                Some(reason) => self.omit("L1001 view length", span, reason),
                                None => {
                                    let past = format!(
                                        "the view from position {}, {} long, goes past the end of an array of {}",
                                        ph('d', 0),
                                        ph('d', 1),
                                        ph('d', 2)
                                    );
                                    let d = Diagnostic::error("L1001", span, past);
                                    let stub = self.stub(&d, fail, vec![]);
                                    let old = self.tag_item(Ins::Check("L1001"));
                                    self.dim(R9, b.dims[k]);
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
                        _ => {
                            self.a.alu_rr(Alu::Sub, W64, R8, Rdx);
                            self.a.store(W64, len.mem(0), R8);
                        }
                    }
                    dims.push(match known_length(first, count, size, l.is_some()) {
                        Some(n) => DimV::K(n),
                        None => DimV::At(len),
                    });
                    kept.push(steps[k]);
                }
            }
            // Move the pointer to the bracket's start.
            if !matches!(steps[k], DimV::K(0)) {
                self.a.load(W64, Rax, st.mem(0));
                self.times_step(steps[k]);
                self.a.alu_rm(Alu::Add, W64, Rax, ptr.mem(0));
                self.a.store(W64, ptr.mem(0), Rax);
            }
        }
        for k in brackets.len()..b.dims.len() {
            dims.push(b.dims[k]);
            kept.push(steps[k]);
        }
        let natural = brackets.len() == 1 && b.steps.is_none();
        // A view of text is text, as long as the view (LN-195).
        let text = b.text.map(|_| dims[0]);
        Ok(ArrRef {
            base: ABase::Via(ptr),
            elem: b.elem,
            dims,
            steps: if natural { None } else { Some(kept) },
            text,
        })
    }

    /// The type of a view's range length: known when it is a constant, or
    /// for `for all`, when the start and the dimension are.
    pub(super) fn view_length_ty(&mut self, start: X, length: Option<X>, dim: Dim) -> CR<Dim> {
        let first = self.const_position(start)?;
        let count = match length {
            Some(l) => self.const_position(l)?,
            None => None,
        };
        let size = match dim {
            Dim::Fixed(n) => Some(n as i128),
            Dim::Dynamic => None,
        };
        Ok(match known_length(first, count, size, length.is_some()) {
            Some(n) => Dim::Fixed(n),
            None => Dim::Dynamic,
        })
    }

    /// Visit every element of `arrs` (of the same dimensions `dims`, each
    /// with its own steps) in order, row after row: `body` gets a slot per
    /// array holding the element's address.
    fn each_element(
        &mut self,
        arrs: &[&ArrRef],
        dims: &[DimV],
        body: &mut dyn FnMut(&mut Self, &[Loc]) -> CR<()>,
    ) -> CR<()> {
        let mut ptrs = Vec::new();
        let mut steps = Vec::new();
        for r in arrs {
            let p = self.temp();
            self.addr_of(Rax, r.base);
            self.a.store(W64, p.mem(0), Rax);
            ptrs.push(p);
            steps.push(self.steps_of(r));
        }
        self.each_level(&ptrs, &steps, dims, 0, body)
    }

    fn each_level(
        &mut self,
        ptrs: &[Loc],
        steps: &[Vec<DimV>],
        dims: &[DimV],
        k: usize,
        body: &mut dyn FnMut(&mut Self, &[Loc]) -> CR<()>,
    ) -> CR<()> {
        if k == dims.len() {
            return body(self, ptrs);
        }
        // Row pointers of their own, so the level above keeps its own.
        let rows: Vec<Loc> = ptrs.iter().map(|_| self.temp()).collect();
        for (p, r) in ptrs.iter().zip(&rows) {
            self.a.load(W64, Rax, p.mem(0));
            self.a.store(W64, r.mem(0), Rax);
        }
        let i = self.temp();
        self.a.store_imm(W64, i.mem(0), 0);
        let (top, done) = (self.a.new_label(), self.a.new_label());
        self.a.bind(top);
        self.a.load(W64, Rax, i.mem(0));
        self.dim(Rcx, dims[k]);
        self.a.cmp_rr(W64, Rax, Rcx);
        self.a.jcc(Cond::Ge, done);
        self.each_level(&rows, steps, dims, k + 1, body)?;
        for (j, r) in rows.iter().enumerate() {
            match steps[j][k] {
                DimV::K(n) => match i32::try_from(n) {
                    Ok(n) => {
                        self.a.load(W64, Rax, r.mem(0));
                        self.a.alu_ri(Alu::Add, W64, Rax, n);
                        self.a.store(W64, r.mem(0), Rax);
                    }
                    Err(_) => {
                        self.imm(Rax, n as i64);
                        self.a.alu_rm(Alu::Add, W64, Rax, r.mem(0));
                        self.a.store(W64, r.mem(0), Rax);
                    }
                },
                DimV::At(loc) => {
                    self.a.load(W64, Rax, loc.mem(0));
                    self.a.alu_rm(Alu::Add, W64, Rax, r.mem(0));
                    self.a.store(W64, r.mem(0), Rax);
                }
            }
        }
        self.a.load(W64, Rax, i.mem(0));
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.store(W64, i.mem(0), Rax);
        self.a.jmp(top);
        self.a.bind(done);
        Ok(())
    }

    /// Copy `src` into `dst` element by element, one of them with steps of
    /// its own (R84); their lengths were checked. Text shorter than `dst`
    /// (`pad`) is padded with spaces (R21).
    pub(super) fn copy_strided(&mut self, src: &ArrRef, dst: &ArrRef, pad: bool) -> CR<()> {
        let size = src.elem.size();
        let dims = src.dims.clone();
        self.each_element(&[src, dst], &dims, &mut |cg, p| {
            cg.a.load(W64, Rsi, p[0].mem(0));
            cg.a.load(W64, Rdi, p[1].mem(0));
            if size == 1 || size == 2 || size == 4 || size == 8 {
                cg.load_elem(Rax, src.elem, Mem::Base(Rsi, 0));
                cg.store_elem(src.elem, Mem::Base(Rdi, 0), Rax);
            } else {
                cg.imm(Rcx, size as i64);
                cg.a.rep_movsb();
            }
            Ok(())
        })?;
        if pad {
            // The rest of `dst`: from `src`'s length on, spaces.
            let (i, p) = (self.temp(), self.temp());
            self.dim(Rax, src.dims[0]);
            self.a.store(W64, i.mem(0), Rax);
            self.step(Rcx, dst, 0);
            self.a.imul_rr(W64, Rax, Rcx);
            let dst_base = dst.base;
            self.addr_of(Rcx, dst_base);
            self.a.alu_rr(Alu::Add, W64, Rax, Rcx);
            self.a.store(W64, p.mem(0), Rax);
            let (top, done) = (self.a.new_label(), self.a.new_label());
            self.a.bind(top);
            self.a.load(W64, Rax, i.mem(0));
            self.dim(Rcx, dst.dims[0]);
            self.a.cmp_rr(W64, Rax, Rcx);
            self.a.jcc(Cond::Ge, done);
            self.a.load(W64, Rdi, p.mem(0));
            self.a.mov_ri(W32, Rax, b' ' as i32);
            self.a.store8(Mem::Base(Rdi, 0), Rax);
            self.step(Rcx, dst, 0);
            self.a.alu_rr(Alu::Add, W64, Rdi, Rcx);
            self.a.store(W64, p.mem(0), Rdi);
            self.a.load(W64, Rax, i.mem(0));
            self.a.alu_ri(Alu::Add, W64, Rax, 1);
            self.a.store(W64, i.mem(0), Rax);
            self.a.jmp(top);
            self.a.bind(done);
        }
        Ok(())
    }

    /// rax = 1 if `l` and `r` (one of them with steps of its own) hold the
    /// same elements; their lengths were checked.
    pub(super) fn equal_strided(&mut self, l: &ArrRef, r: &ArrRef) -> CR<()> {
        let size = l.elem.size();
        let differ = self.a.new_label();
        let done = self.a.new_label();
        let dims = l.dims.clone();
        self.each_element(&[l, r], &dims, &mut |cg, p| {
            cg.a.load(W64, Rsi, p[0].mem(0));
            cg.a.load(W64, Rdi, p[1].mem(0));
            if size == 1 || size == 2 || size == 4 || size == 8 {
                cg.load_elem(Rax, l.elem, Mem::Base(Rsi, 0));
                cg.load_elem(Rcx, l.elem, Mem::Base(Rdi, 0));
                cg.a.cmp_rr(W64, Rax, Rcx);
            } else {
                cg.imm(Rcx, size as i64);
                cg.a.cmp_rr(W32, Rax, Rax);
                cg.a.repe_cmpsb();
            }
            cg.a.jcc(Cond::Ne, differ);
            Ok(())
        })?;
        self.a.mov_ri(W32, Rax, 1);
        self.a.jmp(done);
        self.a.bind(differ);
        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        self.a.bind(done);
        Ok(())
    }

    /// Fill every element of `dst` (with steps of its own) with the value
    /// in slot `v` (a single value), or the `size` bytes at the address in
    /// slot `v` (a record or nullable value).
    pub(super) fn fill_strided(&mut self, dst: &ArrRef, v: Loc) -> CR<()> {
        let elem = dst.elem;
        let dims = dst.dims.clone();
        self.each_element(&[dst], &dims, &mut |cg, p| {
            cg.a.load(W64, Rdi, p[0].mem(0));
            if elem.is_agg() {
                cg.a.load(W64, Rsi, v.mem(0));
                cg.imm(Rcx, elem.size() as i64);
                cg.a.rep_movsb();
            } else {
                cg.a.load(W64, Rax, v.mem(0));
                cg.store_elem(elem, Mem::Base(Rdi, 0), Rax);
            }
            Ok(())
        })
    }

    /// `view := value;` (R84, R113, an IR `ViewStore`): the value first,
    /// then the view (its brackets checked), then the store into the
    /// view's array, in place. A value read from the same variable may
    /// overlap the view, so it is copied apart first, into room as large
    /// as the whole variable.
    pub(super) fn assign_view(&mut self, at: X) -> CR<()> {
        let span = self.sp(at);
        let value = self.arg(at, 0);
        if let Op::FillLike | Op::FitLike = self.op(value) {
            return self.assign_list(at, value);
        }
        if let Op::CallBuiltin(ir::Builtin::ReadFile, _) = self.op(value) {
            // Into a view laid out as one row, as into an array (LN-382).
            let path = self.argv(value)[0];
            // A view's place is written as an array of its length, even a
            // view of text.
            let mut dst = self.view_place(at)?;
            dst.text = None;
            self.needs_rows(&dst, span, "`read_file` into a view")?;
            return self.read_file_into(&dst, path, self.sp(value), span, StoreMode::Assign);
        }
        if !self.is_array(value)? && !self.is_single(value)? {
            return Err(unsupported(self.sp(value), "an array is needed here"));
        }
        let mut src = self.text_source(value)?;
        let Op::ViewStore(target, ..) = *self.op(at) else {
            unreachable!("a view store")
        };
        let same = self.root_slot(value) == Some(target);
        if let (true, Source::Arr(r)) = (same, &src) {
            let r = r.clone();
            let room = match self.var(target)?.var {
                Var::Array(whole) => whole.fixed_dims().map(|d| d.iter().product::<u64>()),
                _ => r.fixed_dims().map(|d| d.iter().product::<u64>()),
            };
            let Some(room) = room else {
                return Err(unsupported(
                    self.sp(value),
                    "assigning a view part of the same array is not supported natively here yet",
                ));
            };
            let buf = self.temp_array(r.elem, &[room], span)?;
            let apart = ArrRef {
                base: buf.base,
                elem: r.elem,
                dims: r.dims.clone(),
                steps: None,
                text: None,
            };
            let old = self.tag_item(Ins::Snapshot);
            self.copy_array(&r, &apart, span, StoreMode::Declare)?;
            self.untag(old);
            src = Source::Arr(apart);
        }
        // A view's place is written as an array of its length, in
        // place, even a view of text (its length doesn't change).
        let mut dst = self.view_place(at)?;
        dst.text = None;
        self.store_source(src, &dst, span)
    }

    /// Stop compiling when `r` has steps of its own where only an array
    /// laid out row after row can be read natively for now.
    pub(super) fn needs_rows(&self, r: &ArrRef, span: Span, what: &str) -> CR<()> {
        if r.steps.is_some() {
            return Err(unsupported(
                span,
                format!("{what} of a view with steps of its own (a block or a column) is not supported natively yet; copy it into an array first"),
            ));
        }
        Ok(())
    }
}
