//! 128-bit whole numbers (LN-1403): a whole number whose range goes beyond
//! 64 bits. Its value is held in memory, as a record's is (`AggKind::Wide`:
//! its low word, then its high word, two's complement), so it is stored,
//! copied, passed by address, returned through a result slot, and kept in
//! arrays, records and collections by the code that does those for
//! records. Here are its templates: each value it computes goes to a new
//! temporary of the frame, worked out in a register pair (LN-1577), as
//! GCC and Clang do `__int128`: a sum, a difference and a negation with
//! `add`/`adc`, `sub`/`sbb` (the overflow flag of the high word); a
//! comparison with `cmp`/`sbb` (or `xor` and `or` for equality); a product
//! of two numbers that fit 64 bits with one `imul` (exact in 128 bits),
//! and a quotient or remainder toward zero of such numbers, by a positive
//! divisor, with one `idiv`. The rest call the routines of
//! `wide_runtime.rs`: a larger product, other quotients, `mod`, a
//! conversion, text and parsing.
//!
//! A 64-bit operand meeting a 128-bit one is widened (`cqo`) into a
//! temporary, exactly as the VM widens it. A 128-bit value narrows to 64
//! bits only where it is stored into a 64-bit range: its low word, the
//! value itself, once the range is checked or proved (no check of its own
//! is emitted, R100).

use super::*;
use crate::native::wide_runtime::division_code;

impl<'p> Cg<'p> {
    /// The machine type of a 128-bit whole number: 16 bytes, aligned to 8.
    pub(super) fn wide_sc(&mut self) -> Sc {
        if let Some(s) = self.wide_type {
            return s;
        }
        let id = self.aggs.len() as u16;
        self.aggs.push(AggInfo {
            kind: AggKind::Wide,
            align: 8,
        });
        let sc = Sc::Agg(id, 16);
        self.wide_type = Some(sc);
        sc
    }

    pub(super) fn is_wide(&self, sc: Sc) -> bool {
        matches!(self.agg_kind(sc), Some(AggKind::Wide))
    }

    /// Does instruction `e` give a 128-bit whole number?
    pub(super) fn wide_at(&self, e: X) -> bool {
        *self.ir.ty(e) == Type::Wide
    }

    /// `imp` (what a name says) with its whole numbers in 128 bits, when
    /// the static type `ty` holds them so (its range goes beyond 64 bits,
    /// which the name doesn't say).
    pub(super) fn widen_implied(&mut self, imp: Option<Implied>, ty: &Type) -> Option<Implied> {
        if !crate::typed::holds_wide(ty) {
            return imp;
        }
        let w = self.wide_sc();
        let int = self.nullable(Sc::Int);
        let wide_n = self.nullable(w);
        let widen = |s: Sc| {
            if s == Sc::Int {
                w
            } else if s == int {
                wide_n
            } else {
                s
            }
        };
        Some(match imp? {
            Implied::Sc(s) => Implied::Sc(widen(s)),
            Implied::Coll(c) => Implied::Coll(CollTy {
                item: widen(c.item),
                value: widen(c.value),
                ..c
            }),
            other => other,
        })
    }

    /// What a slot's name says of its type, with its 128-bit whole numbers.
    pub(super) fn implied_ty(&mut self, name: &Name, at: Span, ty: &Type) -> CR<Option<Implied>> {
        let imp = self.implied(name, at)?;
        Ok(self.widen_implied(imp, ty))
    }

    /// `e` as a 128-bit number in memory: one already, or a 64-bit one
    /// (in rax) widened into a new temporary, exactly.
    pub(super) fn wide_obj(&mut self, e: X) -> CR<ObjRef> {
        let w = self.wide_sc();
        let span = self.sp(e);
        match self.shape(e)? {
            Shape::Obj(s) if s == w => return self.obj(e),
            // A nullable one known present: its value at offset 0.
            Shape::Obj(s) if self.nullable_base(s) == Some(w) => {
                let o = self.obj(e)?;
                return Ok(ObjRef {
                    base: o.base,
                    sc: w,
                });
            }
            _ => {}
        }
        let v = self.expr(e)?;
        if v.sc != Sc::Int {
            return Err(unsupported(
                span,
                format!("a {} is no whole number", v.sc.describe()),
            ));
        }
        let t = ABase::At(self.temp_obj(w, span)?);
        self.widen_rax(t);
        Ok(ObjRef { base: t, sc: w })
    }

    /// The 64-bit number in rax, widened, stored at `dst`. Uses rcx, rdx.
    pub(super) fn widen_rax(&mut self, dst: ABase) {
        self.addr_of(Rcx, dst);
        self.a.cqo();
        self.a.store(W64, Mem::Base(Rcx, 0), Rax);
        self.a.store(W64, Mem::Base(Rcx, 8), Rdx);
    }

    /// The 128-bit number at `o`, narrowed: its low word in rax. Only where
    /// a 64-bit range was checked or proved (see the module comment).
    pub(super) fn narrow_into_rax(&mut self, o: &ObjRef) -> Val {
        self.addr_of(Rax, o.base);
        self.a.load(W64, Rax, Mem::Base(Rax, 0));
        Val::of(Sc::Int)
    }

    /// The 128-bit constant `v`, in read-only memory.
    fn wide_const(&mut self, v: i128) -> ObjRef {
        let sc = self.wide_sc();
        let sym = self.img.rdata(&v.to_le_bytes(), 8);
        ObjRef {
            base: ABase::At(Loc::Sym(sym, 0)),
            sc,
        }
    }

    /// A 128-bit value an instruction computes, in a new temporary (a
    /// constant in read-only memory): arithmetic, a negation, `minimum`,
    /// `maximum`, `absolute_value`, `to_count`, a unit conversion.
    pub(super) fn wide_value(&mut self, e: X) -> CR<ObjRef> {
        let span = self.sp(e);
        match *self.op(e) {
            Op::Const(k) => match self.ir.consts[k as usize] {
                Value::Wide(v) => Ok(self.wide_const(v)),
                Value::Int(v) => Ok(self.wide_const(i128::from(v))),
                _ => Err(unsupported(span, "this constant is no whole number")),
            },
            Op::Binary(op) => self.wide_arith(op, e),
            Op::Negate => {
                let x = self.wide_obj(self.arg(e, 0))?;
                self.wide_negate(e, x)
            }
            Op::CallBuiltin(b, _) => {
                let name = ir::builtin_name(b);
                let args = self.argv(e);
                match name.as_str() {
                    "to_count" => self.wide_obj(args[0]),
                    "absolute_value" => {
                        let x = self.wide_obj(args[0])?;
                        let w = self.wide_sc();
                        let (dst, done) = (ABase::At(self.temp_obj(w, span)?), self.a.new_label());
                        self.copy_bytes(x.base, dst, 16);
                        self.addr_of(Rax, dst);
                        self.a.load(W64, Rcx, Mem::Base(Rax, 8));
                        self.a.test_rr(W64, Rcx, Rcx);
                        self.a.jcc(Cond::Ns, done);
                        let n = self.wide_negate(e, ObjRef { base: dst, sc: w })?;
                        self.copy_bytes(n.base, dst, 16);
                        self.a.bind(done);
                        Ok(ObjRef { base: dst, sc: w })
                    }
                    "minimum" | "maximum" => {
                        let l = self.wide_obj(args[0])?;
                        let r = self.wide_obj(args[1])?;
                        let w = self.wide_sc();
                        let (dst, take_r, done) = (
                            ABase::At(self.temp_obj(w, span)?),
                            self.a.new_label(),
                            self.a.new_label(),
                        );
                        // As the VM: `minimum` takes the left one only
                        // when it is less, `maximum` unless it is less.
                        let less = self.wide_flags(BinOp::Lt, &l, &r);
                        let cond = if name == "minimum" {
                            opposite(less)
                        } else {
                            less
                        };
                        self.a.jcc(cond, take_r);
                        self.copy_bytes(l.base, dst, 16);
                        self.a.jmp(done);
                        self.a.bind(take_r);
                        self.copy_bytes(r.base, dst, 16);
                        self.a.bind(done);
                        Ok(ObjRef { base: dst, sc: w })
                    }
                    other => Err(unsupported(
                        span,
                        format!("`{other}` gives no 128-bit whole number"),
                    )),
                }
            }
            Op::Convert(id) => self.wide_convert(e, id),
            Op::ProductConvert(id) => self.wide_product_convert(e, id),
            ref other => Err(unsupported(
                span,
                format!(
                    "`{}` can't give a 128-bit whole number natively",
                    ir::opcode(other)
                ),
            )),
        }
    }

    /// `l op r` in 128 bits, into a new temporary.
    fn wide_arith(&mut self, op: BinOp, e: X) -> CR<ObjRef> {
        let span = self.sp(e);
        let l = self.wide_obj(self.arg(e, 0))?;
        let r = self.wide_obj(self.arg(e, 1))?;
        let w = self.wide_sc();
        let dst = ABase::At(self.temp_obj(w, span)?);
        match op {
            BinOp::Add | BinOp::Sub => {
                let stub = (!self.proved_at(e, CheckKind::Overflow, "L1009 overflow"))
                    .then(|| self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]));
                self.addr_of(Rcx, l.base);
                self.addr_of(Rdx, r.base);
                self.a.load(W64, Rax, Mem::Base(Rcx, 0));
                self.a.load(W64, R8, Mem::Base(Rcx, 8));
                let (lo, hi) = if op == BinOp::Add {
                    (Alu::Add, Alu::Adc)
                } else {
                    (Alu::Sub, Alu::Sbb)
                };
                self.a.alu_rm(lo, W64, Rax, Mem::Base(Rdx, 0));
                self.a.alu_rm(hi, W64, R8, Mem::Base(Rdx, 8));
                if let Some(stub) = stub {
                    self.a.jcc(Cond::O, stub);
                }
                self.addr_of(Rcx, dst);
                self.a.store(W64, Mem::Base(Rcx, 0), Rax);
                self.a.store(W64, Mem::Base(Rcx, 8), R8);
            }
            BinOp::Mul => {
                let stub = (!self.proved_at(e, CheckKind::Overflow, "L1009 overflow"))
                    .then(|| self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]));
                // Both within 64 bits: one `imul`, exact in 128 bits.
                let (slow, done) = (self.a.new_label(), self.a.new_label());
                let (lfits, rfits) = (self.a.new_label(), self.a.new_label());
                self.addr_of(Rcx, l.base);
                self.jump_if_fits64(lfits);
                self.a.jmp(slow);
                self.a.bind(lfits);
                self.addr_of(Rcx, r.base);
                self.jump_if_fits64(rfits);
                self.a.jmp(slow);
                self.a.bind(rfits);
                self.a.load(W64, R8, Mem::Base(Rcx, 0));
                self.addr_of(Rcx, l.base);
                self.a.load(W64, Rax, Mem::Base(Rcx, 0));
                self.a.imul_wide(W64, R8);
                self.addr_of(Rcx, dst);
                self.a.store(W64, Mem::Base(Rcx, 0), Rax);
                self.a.store(W64, Mem::Base(Rcx, 8), Rdx);
                self.a.jmp(done);
                self.a.bind(slow);
                self.wide_routine_args(&l, &r, dst);
                self.a.call(self.wide.mul);
                if let Some(stub) = stub {
                    self.a.test_rr(W32, Rax, Rax);
                    self.a.jcc(Cond::Ne, stub);
                }
                self.a.bind(done);
            }
            BinOp::Div(_) | BinOp::Rem | BinOp::Mod => {
                let zero = (!self.proved_at(e, CheckKind::Division, "L1002 divisor"))
                    .then(|| self.fail_stub("L1002", span, Fault::DivideByZero.message(), vec![]));
                let overflow = (matches!(op, BinOp::Div(_))
                    && !self.proved_at(e, CheckKind::Overflow, "L1009 overflow"))
                .then(|| self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]));
                // Toward zero, or `rem`, of two numbers within 64 bits by
                // a positive divisor: one `idiv`, which can't overflow.
                let code = division_code(op);
                let done = self.a.new_label();
                if code == 0 || code == 5 {
                    let (slow, lfits, rfits) =
                        (self.a.new_label(), self.a.new_label(), self.a.new_label());
                    self.addr_of(Rcx, r.base);
                    self.jump_if_fits64(rfits);
                    self.a.jmp(slow);
                    self.a.bind(rfits);
                    self.a.load(W64, R8, Mem::Base(Rcx, 0));
                    self.a.test_rr(W64, R8, R8);
                    self.a.jcc(Cond::Le, slow);
                    self.addr_of(Rcx, l.base);
                    self.jump_if_fits64(lfits);
                    self.a.jmp(slow);
                    self.a.bind(lfits);
                    self.a.load(W64, Rax, Mem::Base(Rcx, 0));
                    self.a.cqo();
                    self.a.idiv(W64, R8);
                    if code == 5 {
                        self.a.mov_rr(W64, Rax, Rdx);
                    }
                    self.store_sign_extended(dst);
                    self.a.jmp(done);
                    self.a.bind(slow);
                }
                self.wide_routine_args(&l, &r, dst);
                self.a.mov_ri(W32, R9, code);
                self.a.call(self.wide.div);
                if let Some(stub) = zero {
                    self.a.cmp_ri(W32, Rax, 2);
                    self.a.jcc(Cond::E, stub);
                }
                if let Some(stub) = overflow {
                    self.a.cmp_ri(W32, Rax, 1);
                    self.a.jcc(Cond::E, stub);
                }
                self.a.bind(done);
            }
            _ => {
                return Err(unsupported(
                    span,
                    format!("`{}` on 128-bit whole numbers", op.symbol()),
                ))
            }
        }
        Ok(ObjRef { base: dst, sc: w })
    }

    /// rcx = &l, rdx = &r, r8 = &dst, for a routine, and the routines
    /// marked used.
    fn wide_routine_args(&mut self, l: &ObjRef, r: &ObjRef, dst: ABase) {
        self.wide.text(&mut self.img);
        self.addr_of(R8, dst);
        self.addr_of(Rdx, r.base);
        self.addr_of(Rcx, l.base);
    }

    /// The flags of `l` against `r`, inline (LN-1577), and the condition
    /// that holds when `l op r`: for `=` and `!=` the words `xor`ed and
    /// `or`ed (ZF); for `<` and `>=` `l - r` by `cmp` and `sbb` (SF and OF,
    /// signed); for `>` and `<=` `r - l` the same way. Uses rax, rcx, rdx.
    fn wide_flags(&mut self, op: BinOp, l: &ObjRef, r: &ObjRef) -> Cond {
        let (first, second, cond) = match op {
            BinOp::Eq => (l, r, Cond::E),
            BinOp::Ne => (l, r, Cond::Ne),
            BinOp::Lt => (l, r, Cond::L),
            BinOp::Ge => (l, r, Cond::Ge),
            BinOp::Gt => (r, l, Cond::L),
            _ => (r, l, Cond::Ge),
        };
        self.addr_of(Rcx, first.base);
        self.a.load(W64, Rax, Mem::Base(Rcx, 0));
        self.a.load(W64, Rdx, Mem::Base(Rcx, 8));
        self.addr_of(Rcx, second.base);
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            self.a.alu_rm(Alu::Xor, W64, Rax, Mem::Base(Rcx, 0));
            self.a.alu_rm(Alu::Xor, W64, Rdx, Mem::Base(Rcx, 8));
            self.a.alu_rr(Alu::Or, W64, Rax, Rdx);
        } else {
            self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Base(Rcx, 0));
            self.a.alu_rm(Alu::Sbb, W64, Rdx, Mem::Base(Rcx, 8));
        }
        cond
    }

    /// Jumps to `fits` when the 128-bit number at `rcx` fits 64 bits (its
    /// high word is its low word's sign). Uses rax.
    fn jump_if_fits64(&mut self, fits: Label) {
        self.a.load(W64, Rax, Mem::Base(Rcx, 0));
        self.a.shift_ri(Shift::Sar, W64, Rax, 63);
        self.a.alu_rm(Alu::Cmp, W64, Rax, Mem::Base(Rcx, 8));
        self.a.jcc(Cond::E, fits);
    }

    /// rax:rdx's low word stored at `dst` with its sign above it.
    fn store_sign_extended(&mut self, dst: ABase) {
        self.addr_of(Rcx, dst);
        self.a.cqo();
        self.a.store(W64, Mem::Base(Rcx, 0), Rax);
        self.a.store(W64, Mem::Base(Rcx, 8), Rdx);
    }

    /// `-x` into a new temporary, stopping when `x` is the smallest number
    /// (L1009), unless `e`'s overflow check is proved absent.
    fn wide_negate(&mut self, e: X, x: ObjRef) -> CR<ObjRef> {
        let span = self.sp(e);
        let w = self.wide_sc();
        let dst = ABase::At(self.temp_obj(w, span)?);
        let stub = (!self.proved_at(e, CheckKind::Overflow, "L1009 overflow"))
            .then(|| self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]));
        // 0 - x: the borrow carries into the high word, whose overflow
        // flag is the whole subtraction's (only the smallest overflows).
        self.addr_of(Rcx, x.base);
        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        self.a.alu_rr(Alu::Xor, W32, R8, R8);
        self.a.alu_rm(Alu::Sub, W64, Rax, Mem::Base(Rcx, 0));
        self.a.alu_rm(Alu::Sbb, W64, R8, Mem::Base(Rcx, 8));
        if let Some(stub) = stub {
            self.a.jcc(Cond::O, stub);
        }
        self.addr_of(Rcx, dst);
        self.a.store(W64, Mem::Base(Rcx, 0), Rax);
        self.a.store(W64, Mem::Base(Rcx, 8), R8);
        Ok(ObjRef { base: dst, sc: w })
    }

    /// A comparison with a 128-bit operand (the other widened): rax = 0
    /// or 1, or a jump when the condition is fused (13.1a, rule 4).
    pub(super) fn wide_compare(&mut self, op: BinOp, e: X) -> CR<Val> {
        let span = self.sp(e);
        if !matches!(
            op,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        ) {
            return Err(unsupported(
                span,
                format!("`{}` on 128-bit whole numbers", op.symbol()),
            ));
        }
        let fuse = match self.f.fuse {
            Some((x, l, when)) if x == e => {
                self.f.fuse = None;
                Some((l, when))
            }
            _ => None,
        };
        let l = self.wide_obj(self.arg(e, 0))?;
        let r = self.wide_obj(self.arg(e, 1))?;
        let cond = self.wide_flags(op, &l, &r);
        if let Some((label, when)) = fuse {
            // 13.1a, rule 4: the jump reads the comparison's flags.
            self.a.jcc(if when { cond } else { opposite(cond) }, label);
            self.f.fused = true;
        } else {
            self.a.setcc(cond, Rax);
            self.a.movzx_r8(W32, Rax, Rax);
        }
        Ok(Val::of(Sc::Bool))
    }

    /// A range check on a 128-bit number (`o`): against bounds of 128
    /// bits, with the VM's message (L1020). It is kept as it was.
    pub(super) fn wide_range_check(
        &mut self,
        o: &ObjRef,
        (low, high, den): (i128, i128, u64),
        dest: &str,
        span: Span,
    ) {
        let at = self.temp();
        self.addr_of(Rax, o.base);
        self.a.store(W64, at.mem(0), Rax);
        // A fixed-point value and its bounds show as decimals (LN-1573).
        let show = |k: i128| {
            if den > 0 {
                crate::fixed::show(k, den)
            } else {
                k.to_string()
            }
        };
        let msg = format!(
            "{} is outside the range {} to {} of {dest}",
            ph('t', 0),
            show(low),
            show(high)
        );
        self.wide.text(&mut self.img);
        let pre = if den > 0 {
            Pre::WideFixed(at, den)
        } else {
            Pre::Wide(at)
        };
        let stub = self.fail_stub("L1020", span, &msg, vec![pre]);
        let old = self.tag_item(Ins::Check("L1020"));
        let w = self.wide_sc();
        for (bound, op) in [(low, BinOp::Lt), (high, BinOp::Gt)] {
            let b = self.wide_const(bound);
            let cond = self.wide_flags(
                op,
                &ObjRef {
                    base: o.base,
                    sc: w,
                },
                &b,
            );
            self.a.jcc(cond, stub);
        }
        self.untag(old);
    }

    /// In a failure path: the text of the 128-bit number whose address is
    /// in `at`, as the `t` argument (rdx = its first character, r8 = its
    /// length).
    pub(super) fn wide_text_args(&mut self, at: Loc) {
        let text = self.wide.text(&mut self.img);
        self.a.load(W64, Rcx, at.mem(0));
        self.a
            .lea(Rdx, Mem::Symbol(text, crate::native::wide_runtime::TEXT));
        self.a.call(self.wide.fmt);
        self.a.mov_rr(W64, Rdx, Rax);
        self.a
            .lea(R8, Mem::Symbol(text, crate::native::wide_runtime::TEXT));
        self.a.alu_rr(Alu::Sub, W64, R8, Rax);
    }

    /// In a failure path: the exact decimal of the 128-bit fixed-point
    /// value whose address is in `at`, at delta 1/`den`, as the `t`
    /// argument (rdx = its first character, r8 = its length).
    pub(super) fn wide_fixed_text_args(&mut self, at: Loc, den: u64) {
        self.wide.text(&mut self.img);
        let text = self.rt.float_text;
        self.a.load(W64, Rcx, at.mem(0));
        self.a.lea(Rdx, Mem::Symbol(text, 0));
        self.fixed_args(den);
        self.a.call(self.wide.fmt_fixed);
        self.a.lea(Rdx, Mem::Symbol(text, 0));
        self.a.mov_rr(W64, R8, Rax);
        self.a.alu_rr(Alu::Sub, W64, R8, Rdx);
    }

    /// The text of the 128-bit value at `o`, its exact decimal at delta
    /// 1/`den` when fixed point (`den` above 0, LN-1573): rax = its first
    /// character, rdx = one past its last.
    pub(super) fn wide_shown(&mut self, o: &ObjRef, den: u64) {
        if den == 0 {
            return self.wide_text(o);
        }
        self.wide.text(&mut self.img);
        let text = self.rt.float_text;
        self.addr_of(Rcx, o.base);
        self.a.lea(Rdx, Mem::Symbol(text, 0));
        self.fixed_args(den);
        self.a.call(self.wide.fmt_fixed);
        self.a.mov_rr(W64, Rdx, Rax);
        self.a.lea(Rax, Mem::Symbol(text, 0));
    }

    /// The text of the 128-bit number at `o`: rax = its first character,
    /// rdx = one past its last (in the routines' buffer).
    pub(super) fn wide_text(&mut self, o: &ObjRef) {
        let text = self.wide.text(&mut self.img);
        self.addr_of(Rcx, o.base);
        self.a
            .lea(Rdx, Mem::Symbol(text, crate::native::wide_runtime::TEXT));
        self.a.call(self.wide.fmt);
        self.a
            .lea(Rdx, Mem::Symbol(text, crate::native::wide_runtime::TEXT));
    }

    /// `to_float(n)` of a 128-bit number (LN-1575): the nearest float,
    /// ties to even, rounded once (binary32 when `single`, held widened).
    pub(super) fn wide_to_float(&mut self, n: X, single: bool) -> CR<Val> {
        let o = self.wide_obj(n)?;
        self.wide.text(&mut self.img);
        self.addr_of(Rcx, o.base);
        self.a.mov_ri(W32, Rdx, i32::from(single));
        self.a.call(self.wide.float);
        Ok(Val::of(if single { Sc::Float32 } else { Sc::Float }))
    }

    /// `to_float(x)` of a 128-bit fixed-point value (LN-1573), its stored
    /// whole number `k` over the N of its delta, rounded once as
    /// `floats::fixed_to_float`: `|k| / N` a word at a time; a quotient
    /// below 2^64 goes on as a 64-bit one does (`quotient_to_float`); a
    /// larger one keeps at least 11 bits beyond the float's, so a
    /// remainder only needs marking in its lowest bit (it then never
    /// looks like a tie) before the 128-bit `to_float` rounds it.
    pub(super) fn wide_fixed_to_float(&mut self, k: X, n: X, single: bool) -> CR<Val> {
        let o = self.wide_obj(k)?;
        let (w, span) = (self.wide_sc(), self.sp(k));
        let q = self.temp_obj(w, span)?;
        self.expr(n)?;
        let (positive, big, exact, zero, done) = (
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
        );
        self.a.mov_rr(W64, R8, Rax);
        self.addr_of(Rcx, o.base);
        self.a.load(W64, Rsi, Mem::Base(Rcx, 0));
        self.a.load(W64, Rdi, Mem::Base(Rcx, 8));
        self.a.mov_rr(W64, R11, Rdi);
        self.a.test_rr(W64, Rdi, Rdi);
        self.a.jcc(Cond::Ns, positive);
        self.a.neg(W64, Rsi);
        self.a.alu_ri(Alu::Adc, W64, Rdi, 0);
        self.a.neg(W64, Rdi);
        self.a.bind(positive);
        self.a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        self.a.mov_rr(W64, Rax, Rdi);
        self.a.div(W64, R8);
        self.a.mov_rr(W64, Rdi, Rax);
        self.a.mov_rr(W64, Rax, Rsi);
        self.a.div(W64, R8);
        self.a.test_rr(W64, Rdi, Rdi);
        self.a.jcc(Cond::Ne, big);
        // 0 is +0.0, all bits clear.
        self.a.mov_rr(W64, Rcx, Rax);
        self.a.alu_rr(Alu::Or, W64, Rcx, Rdx);
        self.a.jcc(Cond::E, zero);
        self.quotient_to_float(single);
        self.a.jmp(done);
        self.a.bind(zero);
        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        self.a.jmp(done);
        self.a.bind(big);
        self.a.test_rr(W64, Rdx, Rdx);
        self.a.jcc(Cond::E, exact);
        self.a.alu_ri(Alu::Or, W64, Rax, 1);
        self.a.bind(exact);
        // The quotient signed again (below 2^127), then rounded.
        self.a.test_rr(W64, R11, R11);
        let unsigned = self.a.new_label();
        self.a.jcc(Cond::Ns, unsigned);
        self.a.neg(W64, Rax);
        self.a.alu_ri(Alu::Adc, W64, Rdi, 0);
        self.a.neg(W64, Rdi);
        self.a.bind(unsigned);
        self.addr_of(Rcx, ABase::At(q));
        self.a.store(W64, Mem::Base(Rcx, 0), Rax);
        self.a.store(W64, Mem::Base(Rcx, 8), Rdi);
        self.wide.text(&mut self.img);
        self.a.mov_ri(W32, Rdx, i32::from(single));
        self.a.call(self.wide.float);
        self.a.bind(done);
        Ok(Val::of(if single { Sc::Float32 } else { Sc::Float }))
    }

    /// `t.parse_integer()` where 128 bits are wanted (LN-1571): the
    /// nullable 128-bit number at `dest`, from the text in (`tp`, `tn`).
    pub(super) fn wide_parse(&mut self, tp: Loc, tn: Loc, dest: ABase) {
        let w = self.wide_sc();
        let n = self.nullable(w);
        self.zero(dest, n.size() as u64);
        self.wide.text(&mut self.img);
        self.a.load(W64, Rcx, tp.mem(0));
        self.a.load(W64, Rdx, tn.mem(0));
        self.addr_of(R8, dest);
        self.a.call(self.wide.parse);
        // The presence byte after the value.
        self.addr_of(Rcx, dest);
        self.a.store8(Mem::Base(Rcx, 16), Rax);
    }

    /// The factors of `conversions[id]` and its division code, in
    /// read-only memory, as the routines `convert` and `product_convert`
    /// read them.
    fn conversion_factors(&mut self, id: u32) -> ObjRef {
        let (num, add, den, rounding, ..) = self.ir.conversions[id as usize].clone();
        let mut params = Vec::with_capacity(32);
        let code = i64::from(division_code(BinOp::Div(rounding)));
        for word in [num, add, den, code] {
            params.extend_from_slice(&word.to_le_bytes());
        }
        let sym = self.img.rdata(&params, 8);
        let w = self.wide_sc();
        ObjRef {
            base: ABase::At(Loc::Sym(sym, 0)),
            sc: w,
        }
    }

    /// The routine `product_convert` on `l` and `r` into `dst`, with the
    /// stub for its overflow, if not proved away.
    fn call_product_convert(
        &mut self,
        (l, r): (&ObjRef, &ObjRef),
        id: u32,
        dst: ABase,
        overflow: Option<Label>,
    ) {
        let factors = self.conversion_factors(id);
        self.wide_routine_args(l, &factors, dst);
        self.addr_of(R9, r.base);
        self.a.call(self.wide.product_convert);
        if let Some(o) = overflow {
            self.a.test_rr(W32, Rax, Rax);
            self.a.jcc(Cond::Ne, o);
        }
    }

    /// The stub for an overflow of conversion `e`, unless the ranges
    /// prove its result fits.
    fn conversion_overflow(&mut self, e: X, id: u32) -> Option<Label> {
        let span = self.sp(e);
        let (.., from, to, _) = &self.ir.conversions[id as usize];
        let message = format!("arithmetic overflow converting {from} to {to}");
        (!self.proved_at(e, CheckKind::Overflow, "L1009 overflow"))
            .then(|| self.fail_stub("L1009", span, &message, vec![]))
    }

    /// A fixed-point product converted (LN-1746) where 64 bits are held:
    /// one operation, exact inside, as `semantics::product_convert`. The
    /// product by one `imul` and the conversion inline (`convert`) when
    /// the product fits 64 bits, which gives the same result; otherwise
    /// both operands widened and the routine `product_convert`, whose
    /// result must fit 64 bits.
    pub(super) fn product_convert(&mut self, e: X, id: u32) -> CR<Val> {
        let span = self.sp(e);
        let (lhs, rhs) = (self.arg(e, 0), self.arg(e, 1));
        let operand = |cg: &mut Self, x: X| -> CR<Loc> {
            let v = cg.expr(x)?;
            if v.sc != Sc::Int {
                return Err(unsupported(
                    span,
                    format!("a {} is no whole number", v.sc.describe()),
                ));
            }
            let t = cg.temp();
            cg.a.store(W64, t.mem(0), Rax);
            Ok(t)
        };
        let l = operand(self, lhs)?;
        let r = operand(self, rhs)?;
        let overflow = self.conversion_overflow(e, id);
        let (slow, done) = (self.a.new_label(), self.a.new_label());
        self.a.load(W64, Rax, l.mem(0));
        self.a.load(W64, Rcx, r.mem(0));
        self.a.imul_rr(W64, Rax, Rcx);
        self.a.jcc(Cond::O, slow);
        let (num, add, den, rounding, ..) = self.ir.conversions[id as usize].clone();
        self.convert_with((num, add, den, rounding), overflow);
        self.a.jmp(done);
        self.a.bind(slow);
        let old = self.tag_item(Ins::Convert);
        let w = self.wide_sc();
        let widened = |cg: &mut Self, t: Loc| -> CR<ObjRef> {
            let o = ABase::At(cg.temp_obj(w, span)?);
            cg.a.load(W64, Rax, t.mem(0));
            cg.widen_rax(o);
            Ok(ObjRef { base: o, sc: w })
        };
        let lw = widened(self, l)?;
        let rw = widened(self, r)?;
        let dst = ABase::At(self.temp_obj(w, span)?);
        self.call_product_convert((&lw, &rw), id, dst, overflow);
        // Its result within 64 bits: the high word the low word's sign.
        self.addr_of(Rcx, dst);
        self.a.load(W64, Rax, Mem::Base(Rcx, 0));
        self.a.load(W64, Rdx, Mem::Base(Rcx, 8));
        if let Some(o) = overflow {
            self.a.mov_rr(W64, R8, Rax);
            self.a.shift_ri(Shift::Sar, W64, R8, 63);
            self.a.cmp_rr(W64, R8, Rdx);
            self.a.jcc(Cond::Ne, o);
        }
        self.untag(old);
        self.a.bind(done);
        Ok(Val::of(Sc::Int))
    }

    /// A fixed-point product converted (LN-1746) where 128 bits are held:
    /// the routine `product_convert`, exact inside in 320 bits; only its
    /// result must fit 128 bits.
    fn wide_product_convert(&mut self, e: X, id: u32) -> CR<ObjRef> {
        let span = self.sp(e);
        let l = self.wide_obj(self.arg(e, 0))?;
        let r = self.wide_obj(self.arg(e, 1))?;
        let w = self.wide_sc();
        let overflow = self.conversion_overflow(e, id);
        let old = self.tag_item(Ins::Convert);
        let dst = ABase::At(self.temp_obj(w, span)?);
        self.call_product_convert((&l, &r), id, dst, overflow);
        self.untag(old);
        Ok(ObjRef { base: dst, sc: w })
    }

    /// A unit conversion (R25) of a 128-bit number: `(x * num + add) /
    /// den`, rounded as written; its product and sum must fit 128 bits too
    /// (LN-1574), as on the VM.
    fn wide_convert(&mut self, e: X, id: u32) -> CR<ObjRef> {
        let span = self.sp(e);
        let (num, add, den, rounding, from, to, _) = self.ir.conversions[id as usize].clone();
        let x = self.wide_obj(self.arg(e, 0))?;
        let w = self.wide_sc();
        let overflow = (!self.proved_at(e, CheckKind::Overflow, "L1009 overflow")).then(|| {
            self.fail_stub(
                "L1009",
                span,
                &format!("arithmetic overflow converting {from} to {to}"),
                vec![],
            )
        });
        let old = self.tag_item(Ins::Convert);
        // `(x * num + add) / den` exact inside, in 256 bits (LN-1574): the
        // factors in read-only memory, one routine call.
        let mut params = Vec::with_capacity(32);
        let code = i64::from(division_code(BinOp::Div(rounding)));
        for word in [num, add, den, code] {
            params.extend_from_slice(&word.to_le_bytes());
        }
        let sym = self.img.rdata(&params, 8);
        let factors = ObjRef {
            base: ABase::At(Loc::Sym(sym, 0)),
            sc: w,
        };
        let dst = ABase::At(self.temp_obj(w, span)?);
        self.wide_routine_args(&x, &factors, dst);
        self.a.call(self.wide.convert);
        if let Some(o) = overflow {
            self.a.test_rr(W32, Rax, Rax);
            self.a.jcc(Cond::Ne, o);
        }
        self.untag(old);
        Ok(ObjRef { base: dst, sc: w })
    }
}
