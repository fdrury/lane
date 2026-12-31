//! 128-bit whole numbers (LN-1403): a whole number whose range goes beyond
//! 64 bits.
//!
//! As natively (`../native/codegen/wide.rs`), a 128-bit value is held in
//! memory, 16 bytes, its low word then its high word, two's complement:
//! an object of its own, as a record is (`records::WIDE` names its
//! layout), so it is stored, copied, passed, returned and kept in arrays
//! and records by the code that does those for records. Each instruction
//! that computes one has its own 16 bytes of static memory. A sum, a
//! difference, a negation and a comparison are worked out inline in two
//! `i64`s, with a carry or a borrow, as Clang and Rust lower `i128` for
//! WebAssembly; a product and a quotient call routines added to the module
//! when first needed (`WideRt`), as Clang calls compiler-rt's `__multi3`
//! and `__divti3`, with Lane's checks: an overflow is L1009 and a divisor
//! of zero L1002, as on the VM.
//!
//! A 64-bit operand meeting a 128-bit one is widened, its sign copied into
//! the high word, as the VM widens it. A 128-bit value narrows to 64 bits
//! only where it is stored in a 64-bit place, after its range check: its
//! low word.

use super::encode::{Code, Module, Val};
use super::gen::{describe, plain, unsupported, FnGen, G};
use crate::ast::BinOp;
use crate::builtins::Id as B;
use crate::taster::CheckKind;
use crate::types::Type;

/// The routines, and the two globals their result comes back in.
#[derive(Clone, Copy)]
pub struct WideRt {
    /// `umul(a, b)`: the unsigned 128-bit product, in the globals.
    pub umul: u32,
    /// `mul(alo, ahi, blo, bhi) -> overflowed`.
    pub mul: u32,
    /// `div(alo, ahi, blo, bhi, code) -> status`: `code` is
    /// `runtime::rounding_code` for a quotient, 10 for `rem`, 11 for `mod`;
    /// the status is 0, 1 for an overflow, 2 for a divisor of zero.
    pub div: u32,
    pub lo: u32,
    pub hi: u32,
}

/// `code` for `rem` and `mod`.
const REM: i32 = 10;
const MOD: i32 = 11;

/// Declare and define the routines.
pub fn emit(m: &mut Module) -> WideRt {
    use Val::*;
    let lo = m.global(I64, 0);
    let hi = m.global(I64, 0);
    let umul = m.declare(&[I64, I64], &[], "wide_umul64");
    let mul = m.declare(&[I64, I64, I64, I64], &[I32], "wide_mul");
    let div = m.declare(&[I64, I64, I64, I64, I32], &[I32], "wide_div");
    const M32: i64 = 0xffff_ffff;

    // umul(a, b): the 128-bit product of two unsigned 64-bit numbers, in
    // the globals, from four 32-bit products. Locals: 2 = p00, 3 = p01,
    // 4 = p10, 5 = mid.
    let mut c = Code::default();
    let half = |c: &mut Code, x: u32, high: bool| {
        c.local_get(x);
        if high {
            c.i64_const(32);
            c.i64_shr_u();
        } else {
            c.i64_const(M32);
            c.i64_and();
        }
    };
    half(&mut c, 0, false);
    half(&mut c, 1, false);
    c.i64_mul();
    c.local_set(2);
    half(&mut c, 0, false);
    half(&mut c, 1, true);
    c.i64_mul();
    c.local_set(3);
    half(&mut c, 0, true);
    half(&mut c, 1, false);
    c.i64_mul();
    c.local_set(4);
    // mid = (p00 >> 32) + (p01 & M32) + (p10 & M32)
    half(&mut c, 2, true);
    half(&mut c, 3, false);
    c.i64_add();
    half(&mut c, 4, false);
    c.i64_add();
    c.local_set(5);
    // lo = (p00 & M32) | (mid << 32)
    half(&mut c, 2, false);
    c.local_get(5);
    c.i64_const(32);
    c.i64_shl();
    c.i64_or();
    c.global_set(lo);
    // hi = a1 * b1 + (p01 >> 32) + (p10 >> 32) + (mid >> 32)
    half(&mut c, 0, true);
    half(&mut c, 1, true);
    c.i64_mul();
    half(&mut c, 3, true);
    c.i64_add();
    half(&mut c, 4, true);
    c.i64_add();
    half(&mut c, 5, true);
    c.i64_add();
    c.global_set(hi);
    c.end();
    m.define(umul, vec![I64; 4], c.bytes);

    // Negate the 128-bit number in locals (l, h), in place.
    let negate = |c: &mut Code, l: u32, h: u32| {
        c.i64_const(0);
        c.local_get(h);
        c.i64_sub();
        c.local_get(l);
        c.i64_const(0);
        c.i64_ne();
        c.i64_extend_i32_u();
        c.i64_sub();
        c.local_set(h);
        c.i64_const(0);
        c.local_get(l);
        c.i64_sub();
        c.local_set(l);
    };
    // The magnitude of (l, h), in place (the smallest stays 2^127,
    // unsigned).
    let magnitude = |c: &mut Code, l: u32, h: u32| {
        c.local_get(h);
        c.i64_const(0);
        c.i64_lt_s();
        c.if_();
        negate(c, l, h);
        c.end();
    };

    // mul(alo, ahi, blo, bhi) -> overflowed. Locals: 4 = negative (i32),
    // 5 = t, 6 = plo, 7 = phi.
    let mut c = Code::default();
    c.local_get(1);
    c.local_get(3);
    c.i64_xor();
    c.i64_const(0);
    c.i64_lt_s();
    c.local_set(4);
    magnitude(&mut c, 0, 1);
    magnitude(&mut c, 2, 3);
    // One of them must be below 2^64: make it b.
    c.local_get(3);
    c.i64_const(0);
    c.i64_ne();
    c.if_();
    {
        c.local_get(1);
        c.i64_const(0);
        c.i64_ne();
        c.if_();
        c.i32_const(1);
        c.return_();
        c.end();
        for (x, y) in [(0, 2), (1, 3)] {
            c.local_get(x);
            c.local_set(5);
            c.local_get(y);
            c.local_set(x);
            c.local_get(5);
            c.local_set(y);
        }
    }
    c.end();
    // a.lo * b.lo, then a.hi * b.lo shifted up a word.
    c.local_get(0);
    c.local_get(2);
    c.call(umul);
    c.global_get(lo);
    c.local_set(6);
    c.global_get(hi);
    c.local_set(7);
    c.local_get(1);
    c.local_get(2);
    c.call(umul);
    c.global_get(hi);
    c.i64_const(0);
    c.i64_ne();
    c.if_();
    c.i32_const(1);
    c.return_();
    c.end();
    c.local_get(7);
    c.global_get(lo);
    c.i64_add();
    c.local_tee(5);
    c.local_get(7);
    c.i64_lt_u();
    c.if_();
    c.i32_const(1);
    c.return_();
    c.end();
    c.local_get(5);
    c.local_set(7);
    // The magnitude must be below 2^127, or exactly 2^127 if negative.
    c.local_get(4);
    c.if_();
    {
        c.local_get(7);
        c.i64_const(i64::MIN);
        c.i64_gt_u();
        c.local_get(7);
        c.i64_const(i64::MIN);
        c.i64_eq();
        c.local_get(6);
        c.i64_const(0);
        c.i64_ne();
        c.i32_and();
        c.i32_or();
        c.if_();
        c.i32_const(1);
        c.return_();
        c.end();
        negate(&mut c, 6, 7);
    }
    c.else_();
    {
        c.local_get(7);
        c.i64_const(0);
        c.i64_lt_s();
        c.if_();
        c.i32_const(1);
        c.return_();
        c.end();
    }
    c.end();
    c.local_get(6);
    c.global_set(lo);
    c.local_get(7);
    c.global_set(hi);
    c.i32_const(0);
    c.end();
    m.define(mul, vec![I32, I64, I64, I64], c.bytes);

    // div(alo, ahi, blo, bhi, code) -> status, as `semantics::wide`'s
    // `divide`, `remainder` and `modulo`. Locals: 5 = a negative, 6 = b
    // negative (i32), 7 = qlo, 8 = qhi, 9 = rlo, 10 = rhi, 11 = i (i32),
    // 12 = top, 13 = away (i32), 14 = dlo, 15 = dhi, 16, 17 = b kept.
    let mut c = Code::default();
    c.local_get(2);
    c.local_get(3);
    c.i64_or();
    c.i64_eqz();
    c.if_();
    c.i32_const(2);
    c.return_();
    c.end();
    c.local_get(2);
    c.local_set(16);
    c.local_get(3);
    c.local_set(17);
    c.local_get(1);
    c.i64_const(0);
    c.i64_lt_s();
    c.local_set(5);
    c.local_get(3);
    c.i64_const(0);
    c.i64_lt_s();
    c.local_set(6);
    magnitude(&mut c, 0, 1);
    magnitude(&mut c, 2, 3);
    // Long division, a bit at a time from the top: r = r * 2 + the next
    // bit of a; where r >= b, take b away and set the quotient's bit.
    c.i32_const(128);
    c.local_set(11);
    c.loop_();
    {
        // top = a's top bit; a <<= 1
        c.local_get(1);
        c.i64_const(63);
        c.i64_shr_u();
        c.local_set(12);
        c.local_get(1);
        c.i64_const(1);
        c.i64_shl();
        c.local_get(0);
        c.i64_const(63);
        c.i64_shr_u();
        c.i64_or();
        c.local_set(1);
        c.local_get(0);
        c.i64_const(1);
        c.i64_shl();
        c.local_set(0);
        // r = r << 1 | top
        c.local_get(10);
        c.i64_const(1);
        c.i64_shl();
        c.local_get(9);
        c.i64_const(63);
        c.i64_shr_u();
        c.i64_or();
        c.local_set(10);
        c.local_get(9);
        c.i64_const(1);
        c.i64_shl();
        c.local_get(12);
        c.i64_or();
        c.local_set(9);
        // q <<= 1
        c.local_get(8);
        c.i64_const(1);
        c.i64_shl();
        c.local_get(7);
        c.i64_const(63);
        c.i64_shr_u();
        c.i64_or();
        c.local_set(8);
        c.local_get(7);
        c.i64_const(1);
        c.i64_shl();
        c.local_set(7);
        // r >= b (unsigned)?
        c.local_get(10);
        c.local_get(3);
        c.i64_gt_u();
        c.local_get(10);
        c.local_get(3);
        c.i64_eq();
        c.local_get(9);
        c.local_get(2);
        c.i64_ge_u();
        c.i32_and();
        c.i32_or();
        c.if_();
        {
            c.local_get(10);
            c.local_get(3);
            c.i64_sub();
            c.local_get(9);
            c.local_get(2);
            c.i64_lt_u();
            c.i64_extend_i32_u();
            c.i64_sub();
            c.local_set(10);
            c.local_get(9);
            c.local_get(2);
            c.i64_sub();
            c.local_set(9);
            c.local_get(7);
            c.i64_const(1);
            c.i64_or();
            c.local_set(7);
        }
        c.end();
        c.local_get(11);
        c.i32_const(1);
        c.i32_sub();
        c.local_tee(11);
        c.br_if(0);
    }
    c.end();
    c.local_get(4);
    c.i32_const(REM);
    c.i32_ge_u();
    c.if_();
    {
        // The remainder has a's sign; `mod` then adds b where it and b's
        // signs differ.
        c.local_get(5);
        c.if_();
        negate(&mut c, 9, 10);
        c.end();
        c.local_get(4);
        c.i32_const(MOD);
        c.i32_eq();
        c.local_get(9);
        c.local_get(10);
        c.i64_or();
        c.i64_const(0);
        c.i64_ne();
        c.i32_and();
        c.local_get(10);
        c.i64_const(0);
        c.i64_lt_s();
        c.local_get(6);
        c.i32_ne();
        c.i32_and();
        c.if_();
        {
            // r + b: the carry out of the low word.
            c.local_get(9);
            c.local_get(16);
            c.i64_add();
            c.local_set(14);
            c.local_get(10);
            c.local_get(17);
            c.i64_add();
            c.local_get(14);
            c.local_get(9);
            c.i64_lt_u();
            c.i64_extend_i32_u();
            c.i64_add();
            c.local_set(10);
            c.local_get(14);
            c.local_set(9);
        }
        c.end();
        c.local_get(9);
        c.global_set(lo);
        c.local_get(10);
        c.global_set(hi);
        c.i32_const(0);
        c.return_();
    }
    c.end();
    // A quotient: rounded away from zero as the code says, when anything
    // is left over (`semantics::wide::divide`).
    c.local_get(9);
    c.local_get(10);
    c.i64_or();
    c.i64_const(0);
    c.i64_ne();
    c.if_();
    {
        // negative = the exact quotient's sign
        c.local_get(5);
        c.local_get(6);
        c.i32_ne();
        c.local_set(5);
        c.i32_const(0);
        c.local_set(13);
        c.local_get(4);
        c.i32_const(1);
        c.i32_eq();
        c.if_();
        c.i32_const(1);
        c.local_set(13);
        c.end();
        c.local_get(4);
        c.i32_const(2);
        c.i32_eq();
        c.if_();
        c.local_get(5);
        c.local_set(13);
        c.end();
        c.local_get(4);
        c.i32_const(3);
        c.i32_eq();
        c.if_();
        c.local_get(5);
        c.i32_eqz();
        c.local_set(13);
        c.end();
        c.local_get(4);
        c.i32_const(4);
        c.i32_eq();
        c.if_();
        {
            // Nearest, ties to even: r against b - r.
            c.local_get(3);
            c.local_get(10);
            c.i64_sub();
            c.local_get(2);
            c.local_get(9);
            c.i64_lt_u();
            c.i64_extend_i32_u();
            c.i64_sub();
            c.local_set(15);
            c.local_get(2);
            c.local_get(9);
            c.i64_sub();
            c.local_set(14);
            // r > d, or r == d and q odd
            c.local_get(10);
            c.local_get(15);
            c.i64_gt_u();
            c.local_get(10);
            c.local_get(15);
            c.i64_eq();
            c.local_get(9);
            c.local_get(14);
            c.i64_gt_u();
            c.i32_and();
            c.i32_or();
            c.local_get(9);
            c.local_get(14);
            c.i64_eq();
            c.local_get(10);
            c.local_get(15);
            c.i64_eq();
            c.i32_and();
            c.local_get(7);
            c.i32_wrap_i64();
            c.i32_const(1);
            c.i32_and();
            c.i32_and();
            c.i32_or();
            c.local_set(13);
        }
        c.end();
        c.local_get(13);
        c.if_();
        {
            c.local_get(7);
            c.i64_const(1);
            c.i64_add();
            c.local_tee(7);
            c.i64_eqz();
            c.i64_extend_i32_u();
            c.local_get(8);
            c.i64_add();
            c.local_set(8);
        }
        c.end();
    }
    c.else_();
    {
        c.local_get(5);
        c.local_get(6);
        c.i32_ne();
        c.local_set(5);
    }
    c.end();
    // The quotient's magnitude must fit: below 2^127, or 2^127 if negative.
    c.local_get(5);
    c.if_();
    {
        c.local_get(8);
        c.i64_const(i64::MIN);
        c.i64_gt_u();
        c.local_get(8);
        c.i64_const(i64::MIN);
        c.i64_eq();
        c.local_get(7);
        c.i64_const(0);
        c.i64_ne();
        c.i32_and();
        c.i32_or();
        c.if_();
        c.i32_const(1);
        c.return_();
        c.end();
        negate(&mut c, 7, 8);
    }
    c.else_();
    {
        c.local_get(8);
        c.i64_const(0);
        c.i64_lt_s();
        c.if_();
        c.i32_const(1);
        c.return_();
        c.end();
    }
    c.end();
    c.local_get(7);
    c.global_set(lo);
    c.local_get(8);
    c.global_set(hi);
    c.i32_const(0);
    c.end();
    m.define(
        div,
        vec![
            I32, I32, I64, I64, I64, I64, I32, I64, I32, I64, I64, I64, I64,
        ],
        c.bytes,
    );
    WideRt {
        umul,
        mul,
        div,
        lo,
        hi,
    }
}

impl FnGen<'_, '_> {
    /// The 128-bit routines, added when first needed.
    fn wide_rt(&mut self) -> WideRt {
        self.g.wide_rt()
    }

    /// 16 bytes of static memory for the value instruction `at` gives.
    pub(super) fn wide_buffer(&mut self, at: u32) -> G<u32> {
        self.no_objects_here(at, "128-bit whole numbers")?;
        self.g.statics.align(8);
        let addr = self.g.statics.addr();
        let len = self.g.statics.image.len();
        self.g.statics.image.resize(len + 16, 0);
        Ok(addr)
    }

    /// Pop a value of type `t`, a 128-bit one's address or a 64-bit whole
    /// number (widened), into the locals `lo` and `hi`.
    pub(super) fn wide_pop(&mut self, t: &Type, lo: u32, hi: u32, at: u32) -> G<()> {
        match plain(t) {
            Type::Wide(_) => {
                let p = self.temp(Val::I32, 950);
                self.code.local_tee(p);
                self.code.i64_load(0);
                self.code.local_set(lo);
                self.code.local_get(p);
                self.code.i64_load(8);
                self.code.local_set(hi);
            }
            Type::Whole => {
                self.code.local_tee(lo);
                self.code.i64_const(63);
                self.code.i64_shr_s();
                self.code.local_set(hi);
            }
            t => {
                return Err(unsupported(
                    self.span(at),
                    format!("{} beside 128-bit whole numbers", describe(t)),
                ))
            }
        }
        Ok(())
    }

    /// Store (lo, hi) in `at`'s own 16 bytes and push their address.
    fn wide_push(&mut self, at: u32, lo: u32, hi: u32) -> G<()> {
        let buf = self.wide_buffer(at)? as i32;
        self.code.i32_const(buf);
        self.code.local_get(lo);
        self.code.i64_store(0);
        self.code.i32_const(buf);
        self.code.local_get(hi);
        self.code.i64_store(8);
        self.code.i32_const(buf);
        Ok(())
    }

    /// The two operands of a binary instruction, into (alo, ahi, blo, bhi).
    fn wide_operands(&mut self, at: u32) -> G<[u32; 4]> {
        let l: [u32; 4] = [951, 952, 953, 954].map(|k| self.temp(Val::I64, k));
        let lt = self.ty(self.operand(at, 0)).clone();
        let rt = self.ty(self.operand(at, 1)).clone();
        self.wide_pop(&rt, l[2], l[3], at)?;
        self.wide_pop(&lt, l[0], l[1], at)?;
        Ok(l)
    }

    /// A 64-bit widened into 128 bits where a 128-bit one is wanted
    /// (`adapt`): `at`'s value, on the stack, becomes the address of its
    /// own 16 bytes.
    pub(super) fn widen(&mut self, at: u32) -> G<()> {
        let (lo, hi) = (self.temp(Val::I64, 955), self.temp(Val::I64, 956));
        self.wide_pop(&Type::Whole, lo, hi, at)?;
        self.wide_push(at, lo, hi)
    }

    /// `l op r` where either is 128 bits: arithmetic (the instruction is
    /// 128 bits) or a comparison (a flag).
    pub(super) fn wide_binary(&mut self, op: BinOp, at: u32) -> G<()> {
        let span = self.span(at);
        let overflow = || crate::value::rt("L1009", span, "arithmetic overflow");
        let zero = || crate::value::rt("L1002", span, "division by zero");
        let [alo, ahi, blo, bhi] = self.wide_operands(at)?;
        let (lo, hi) = (self.temp(Val::I64, 957), self.temp(Val::I64, 958));
        let cmp = |c: &mut super::encode::Code, (xl, xh, yl, yh): (u32, u32, u32, u32)| {
            // x < y, signed: the high words, then the low words unsigned.
            c.local_get(xh);
            c.local_get(yh);
            c.i64_lt_s();
            c.local_get(xh);
            c.local_get(yh);
            c.i64_eq();
            c.local_get(xl);
            c.local_get(yl);
            c.i64_lt_u();
            c.i32_and();
            c.i32_or();
        };
        match op {
            BinOp::Eq | BinOp::Ne => {
                self.code.local_get(alo);
                self.code.local_get(blo);
                self.code.i64_xor();
                self.code.local_get(ahi);
                self.code.local_get(bhi);
                self.code.i64_xor();
                self.code.i64_or();
                if op == BinOp::Eq {
                    self.code.i64_eqz();
                } else {
                    self.code.i64_const(0);
                    self.code.i64_ne();
                }
                return Ok(());
            }
            BinOp::Lt => {
                cmp(&mut self.code, (alo, ahi, blo, bhi));
                return Ok(());
            }
            BinOp::Gt => {
                cmp(&mut self.code, (blo, bhi, alo, ahi));
                return Ok(());
            }
            BinOp::Ge => {
                cmp(&mut self.code, (alo, ahi, blo, bhi));
                self.code.i32_eqz();
                return Ok(());
            }
            BinOp::Le => {
                cmp(&mut self.code, (blo, bhi, alo, ahi));
                self.code.i32_eqz();
                return Ok(());
            }
            BinOp::Add | BinOp::Sub => {
                let add = op == BinOp::Add;
                self.code.local_get(alo);
                self.code.local_get(blo);
                if add {
                    self.code.i64_add();
                } else {
                    self.code.i64_sub();
                }
                self.code.local_set(lo);
                self.code.local_get(ahi);
                self.code.local_get(bhi);
                if add {
                    // the carry: the sum's low word below an addend's
                    self.code.i64_add();
                    self.code.local_get(lo);
                    self.code.local_get(alo);
                    self.code.i64_lt_u();
                    self.code.i64_extend_i32_u();
                    self.code.i64_add();
                } else {
                    // the borrow: a's low word below b's
                    self.code.i64_sub();
                    self.code.local_get(alo);
                    self.code.local_get(blo);
                    self.code.i64_lt_u();
                    self.code.i64_extend_i32_u();
                    self.code.i64_sub();
                }
                self.code.local_set(hi);
                if !self.g.proved(at, CheckKind::Overflow) {
                    // Signed overflow of the high words: for a sum, both
                    // signs differ from the result's; for a difference,
                    // a's and b's differ and the result's differs from a's.
                    if add {
                        self.code.local_get(ahi);
                        self.code.local_get(hi);
                        self.code.i64_xor();
                        self.code.local_get(bhi);
                        self.code.local_get(hi);
                        self.code.i64_xor();
                    } else {
                        self.code.local_get(ahi);
                        self.code.local_get(bhi);
                        self.code.i64_xor();
                        self.code.local_get(ahi);
                        self.code.local_get(hi);
                        self.code.i64_xor();
                    }
                    self.code.i64_and();
                    self.code.i64_const(0);
                    self.code.i64_lt_s();
                    self.stop_if(&overflow(), &[]);
                }
            }
            BinOp::Mul => {
                let w = self.wide_rt();
                for l in [alo, ahi, blo, bhi] {
                    self.code.local_get(l);
                }
                self.code.call(w.mul);
                if self.g.proved(at, CheckKind::Overflow) {
                    self.code.drop();
                } else {
                    self.stop_if(&overflow(), &[]);
                }
                self.code.global_get(w.lo);
                self.code.local_set(lo);
                self.code.global_get(w.hi);
                self.code.local_set(hi);
            }
            BinOp::Div(_) | BinOp::Rem | BinOp::Mod => {
                let w = self.wide_rt();
                let code = match op {
                    BinOp::Div(r) => super::runtime::rounding_code(r),
                    BinOp::Rem => REM,
                    _ => MOD,
                };
                for l in [alo, ahi, blo, bhi] {
                    self.code.local_get(l);
                }
                self.code.i32_const(code);
                self.code.call(w.div);
                let status = self.temp(Val::I32, 959);
                self.code.local_set(status);
                if !self.g.proved(at, CheckKind::Division) {
                    self.code.local_get(status);
                    self.code.i32_const(2);
                    self.code.i32_eq();
                    self.stop_if(&zero(), &[]);
                }
                if !self.g.proved(at, CheckKind::Overflow) {
                    self.code.local_get(status);
                    self.code.i32_const(1);
                    self.code.i32_eq();
                    self.stop_if(&overflow(), &[]);
                }
                self.code.global_get(w.lo);
                self.code.local_set(lo);
                self.code.global_get(w.hi);
                self.code.local_set(hi);
            }
            _ => {
                return Err(unsupported(
                    span,
                    format!("`{}` of 128-bit whole numbers", op.symbol()),
                ))
            }
        }
        self.wide_push(at, lo, hi)
    }

    /// Put `-x` of (lo, hi) in (lo, hi), stopping when x is the smallest
    /// number (L1009) unless proved.
    fn wide_negate_in(&mut self, lo: u32, hi: u32, at: u32) {
        let span = self.span(at);
        if !self.g.proved(at, CheckKind::Overflow) {
            self.code.local_get(lo);
            self.code.i64_eqz();
            self.code.local_get(hi);
            self.code.i64_const(i64::MIN);
            self.code.i64_eq();
            self.code.i32_and();
            let d = crate::value::rt("L1009", span, "arithmetic overflow");
            self.stop_if(&d, &[]);
        }
        self.code.i64_const(0);
        self.code.local_get(hi);
        self.code.i64_sub();
        self.code.local_get(lo);
        self.code.i64_const(0);
        self.code.i64_ne();
        self.code.i64_extend_i32_u();
        self.code.i64_sub();
        self.code.local_set(hi);
        self.code.i64_const(0);
        self.code.local_get(lo);
        self.code.i64_sub();
        self.code.local_set(lo);
    }

    /// `-x` in 128 bits.
    pub(super) fn wide_negate(&mut self, at: u32) -> G<()> {
        let (lo, hi) = (self.temp(Val::I64, 957), self.temp(Val::I64, 958));
        let t = self.ty(self.operand(at, 0)).clone();
        self.wide_pop(&t, lo, hi, at)?;
        self.wide_negate_in(lo, hi, at);
        self.wide_push(at, lo, hi)
    }

    /// A built-in that gives 128 bits: `minimum`, `maximum`,
    /// `absolute_value`, `to_count`.
    pub(super) fn wide_builtin(&mut self, b: B, at: u32) -> G<()> {
        let span = self.span(at);
        match b {
            B::Minimum | B::Maximum => {
                let [alo, ahi, blo, bhi] = self.wide_operands(at)?;
                let (lo, hi) = (self.temp(Val::I64, 957), self.temp(Val::I64, 958));
                // As the VM: `minimum` takes a only when a < b, `maximum`
                // unless a < b.
                let less = self.temp(Val::I32, 960);
                self.code.local_get(ahi);
                self.code.local_get(bhi);
                self.code.i64_lt_s();
                self.code.local_get(ahi);
                self.code.local_get(bhi);
                self.code.i64_eq();
                self.code.local_get(alo);
                self.code.local_get(blo);
                self.code.i64_lt_u();
                self.code.i32_and();
                self.code.i32_or();
                if b == B::Maximum {
                    self.code.i32_eqz();
                }
                self.code.local_set(less);
                for (dst, x, y) in [(lo, alo, blo), (hi, ahi, bhi)] {
                    self.code.local_get(x);
                    self.code.local_get(y);
                    self.code.local_get(less);
                    self.code.select();
                    self.code.local_set(dst);
                }
                self.wide_push(at, lo, hi)
            }
            B::AbsoluteValue => {
                let (lo, hi) = (self.temp(Val::I64, 957), self.temp(Val::I64, 958));
                let t = self.ty(self.operand(at, 0)).clone();
                self.wide_pop(&t, lo, hi, at)?;
                self.code.local_get(hi);
                self.code.i64_const(0);
                self.code.i64_lt_s();
                self.code.if_();
                self.wide_negate_in(lo, hi, at);
                self.code.end();
                self.wide_push(at, lo, hi)
            }
            B::ToCount => {
                let (lo, hi) = (self.temp(Val::I64, 957), self.temp(Val::I64, 958));
                let t = self.ty(self.operand(at, 0)).clone();
                self.wide_pop(&t, lo, hi, at)?;
                self.wide_push(at, lo, hi)
            }
            _ => Err(unsupported(
                span,
                format!(
                    "the built-in `{}` of 128-bit whole numbers",
                    crate::ir::builtin_name(b)
                ),
            )),
        }
    }

    /// A range check of a 128-bit value (L1020), its address left on the
    /// stack: against bounds of 128 bits.
    pub(super) fn wide_range_check(&mut self, id: u32, at: u32) -> G<()> {
        let span = self.span(at);
        let (low, high, dest, _, den) = self.ir().ranges[id as usize].clone();
        if den != 0 {
            return Err(unsupported(
                span,
                "range checks of 128-bit fixed-point values",
            ));
        }
        let p = self.temp(Val::I32, 961);
        let t = self.ty(self.operand(at, 0)).clone();
        if *plain(&t) == Type::Whole {
            self.widen(self.operand(at, 0))?;
        }
        self.code.local_set(p);
        if self.g.proved(at, CheckKind::Range) {
            self.code.local_get(p);
            return Ok(());
        }
        let (lo, hi) = (self.temp(Val::I64, 957), self.temp(Val::I64, 958));
        self.code.local_get(p);
        self.wide_pop(&Type::Wide(crate::types::Width::W128), lo, hi, at)?;
        let less = |c: &mut super::encode::Code, (xl, xh): (u32, u32), v: i128, below: bool| {
            // x < v (below) or x > v, v a constant.
            let (vl, vh) = (v as i64, (v >> 64) as i64);
            c.local_get(xh);
            c.i64_const(vh);
            if below {
                c.i64_lt_s();
            } else {
                c.i64_gt_s();
            }
            c.local_get(xh);
            c.i64_const(vh);
            c.i64_eq();
            c.local_get(xl);
            c.i64_const(vl);
            if below {
                c.i64_lt_u();
            } else {
                c.i64_gt_u();
            }
            c.i32_and();
            c.i32_or();
        };
        less(&mut self.code, (lo, hi), low.clamp_i128(), true);
        less(&mut self.code, (lo, hi), high.clamp_i128(), false);
        self.code.i32_or();
        let d = crate::value::rt(
            "L1020",
            span,
            format!("\u{1}w0\u{1} is outside the range {low} to {high} of {dest}"),
        );
        self.stop_if(&d, &[p]);
        self.code.local_get(p);
        Ok(())
    }
}

impl FnGen<'_, '_> {
    /// A unit conversion of a 64-bit whole number with an offset or a
    /// fraction, `(x * num + add) / den` (`semantics::convert`), or a
    /// fixed-point product converted where it is stored, `(a * b * num +
    /// add) / den` (`product`, `semantics::product_convert`, LN-1746):
    /// exact inside in 128 bits, by the routines of 128-bit numbers,
    /// rounded once as written, then narrowed to 64 bits (L1009 if it
    /// doesn't fit, as on the VM). A product times `num` that passes 128
    /// bits can't narrow to 64 bits after the division (`den` is below
    /// 2^63, so the quotient is at least 2^64), so that is the same
    /// overflow, found sooner.
    pub(super) fn convert_in_128(&mut self, id: u32, product: bool, at: u32) -> G<()> {
        let span = self.span(at);
        let (num, add, den, rounding, from, to, _) = self.ir().conversions[id as usize].clone();
        if den <= 0 {
            return Err(unsupported(span, "this conversion"));
        }
        let w = self.wide_rt();
        let (a, b) = (self.temp(Val::I64, 960), self.temp(Val::I64, 961));
        let (lo, hi, nhi) = (
            self.temp(Val::I64, 962),
            self.temp(Val::I64, 963),
            self.temp(Val::I64, 964),
        );
        let over = self.temp(Val::I32, 965);
        let sign = |f: &mut Self, x: u32| {
            f.code.local_get(x);
            f.code.local_get(x);
            f.code.i64_const(63);
            f.code.i64_shr_s();
        };
        let msg = crate::value::rt(
            "L1009",
            span,
            format!("arithmetic overflow converting {from} to {to}"),
        );
        if product {
            self.code.local_set(b);
            self.code.local_set(a);
            sign(self, a);
            sign(self, b);
            self.code.call(w.mul);
            self.code.drop();
            self.code.global_get(w.lo);
            self.code.global_get(w.hi);
            self.code.i64_const(num);
            self.code.i64_const(num >> 63);
            self.code.call(w.mul);
            self.code.local_set(over);
        } else {
            self.code.local_set(a);
            sign(self, a);
            self.code.i64_const(num);
            self.code.i64_const(num >> 63);
            self.code.call(w.mul);
            self.code.drop();
            self.code.i32_const(0);
            self.code.local_set(over);
        }
        // Plus `add`, sign-extended, with its carry; an overflow when the
        // sum's sign differs from both operands'.
        self.code.global_get(w.lo);
        self.code.local_set(lo);
        self.code.global_get(w.hi);
        self.code.local_set(hi);
        self.code.local_get(lo);
        self.code.i64_const(add);
        self.code.i64_add();
        self.code.local_set(b);
        self.code.local_get(hi);
        self.code.i64_const(add >> 63);
        self.code.i64_add();
        self.code.local_get(b);
        self.code.local_get(lo);
        self.code.i64_lt_u();
        self.code.i64_extend_i32_u();
        self.code.i64_add();
        self.code.local_set(nhi);
        self.code.local_get(hi);
        self.code.local_get(nhi);
        self.code.i64_xor();
        self.code.i64_const(add >> 63);
        self.code.local_get(nhi);
        self.code.i64_xor();
        self.code.i64_and();
        self.code.i64_const(0);
        self.code.i64_lt_s();
        self.code.local_get(over);
        self.code.i32_or();
        self.stop_if(&msg, &[]);
        // Divided by `den` (positive: no overflow, no zero), then narrowed.
        self.code.local_get(b);
        self.code.local_get(nhi);
        self.code.i64_const(den);
        self.code.i64_const(0);
        self.code.i32_const(super::runtime::rounding_code(rounding));
        self.code.call(w.div);
        self.code.drop();
        self.code.global_get(w.lo);
        self.code.local_set(lo);
        self.code.global_get(w.hi);
        self.code.local_get(lo);
        self.code.i64_const(63);
        self.code.i64_shr_s();
        self.code.i64_ne();
        self.stop_if(&msg, &[]);
        self.code.local_get(lo);
        Ok(())
    }
}

impl super::gen::Gen<'_> {
    /// The 128-bit routines, added when first needed.
    pub fn wide_rt(&mut self) -> WideRt {
        if let Some(w) = self.wide {
            return w;
        }
        let w = emit(&mut self.m);
        self.wide = Some(w);
        w
    }

    /// `floats::to_fixed` (LN-923): a routine `(y, n, rounding) -> status`
    /// giving the stored whole number nearest `y * n` in the direction
    /// the rounding code says (`runtime::rounding_code`), in the global
    /// `lo`; the status is 1 if it doesn't fit 64 bits. It is
    /// `to_fixed` step by step: the float's `m * 2^e`, `m * n` exact in
    /// 128 bits, shifted by `e`, the bits shifted out saying which way
    /// it rounds.
    pub fn to_fixed(&mut self) -> u32 {
        if let Some(f) = self.to_fixed {
            return f;
        }
        use Val::{F64, I32, I64};
        let w = self.wide_rt();
        let f = self.m.declare(&[F64, I64, I32], &[I32], "to_fixed");
        // Locals: 0 = y, 1 = n, 2 = rounding, 3 = y's bits, 4 = negative
        // (i32), 5 = e, 6 = m, 7 = product low, 8 = product high,
        // 9 = magnitude low, 10 = magnitude high, 11 = half (i32),
        // 12 = rest (i32), 13 = a shift, 14 = up (i32).
        let mut c = Code::default();
        let overflow = |c: &mut Code| {
            c.i32_const(1);
            c.return_();
        };
        c.local_get(0);
        c.i64_reinterpret_f64();
        c.local_tee(3);
        c.i64_const(0);
        c.i64_lt_s();
        c.local_set(4);
        // m and e: a subnormal's exponent field is 0.
        c.local_get(3);
        c.i64_const((1 << 52) - 1);
        c.i64_and();
        c.local_set(6);
        c.local_get(3);
        c.i64_const(52);
        c.i64_shr_u();
        c.i64_const(0x7ff);
        c.i64_and();
        c.local_tee(5);
        c.i64_eqz();
        c.if_();
        c.i64_const(-1074);
        c.local_set(5);
        c.else_();
        c.local_get(6);
        c.i64_const(1 << 52);
        c.i64_or();
        c.local_set(6);
        c.local_get(5);
        c.i64_const(1075);
        c.i64_sub();
        c.local_set(5);
        c.end();
        c.local_get(6);
        c.i64_eqz();
        c.if_();
        c.i64_const(0);
        c.global_set(w.lo);
        c.i32_const(0);
        c.return_();
        c.end();
        // m * |n|.
        c.local_get(6);
        c.i64_const(0);
        c.local_get(1);
        c.i64_sub();
        c.local_get(1);
        c.local_get(1);
        c.i64_const(0);
        c.i64_lt_s();
        c.select();
        c.call(w.umul);
        c.global_get(w.lo);
        c.local_set(7);
        c.global_get(w.hi);
        c.local_set(8);
        c.local_get(5);
        c.i64_const(0);
        c.i64_ge_s();
        c.if_();
        {
            // Shifted left: it must stay below 2^64.
            c.local_get(5);
            c.i64_const(64);
            c.i64_ge_s();
            c.local_get(8);
            c.i64_const(0);
            c.i64_ne();
            c.i32_or();
            c.local_get(7);
            c.i64_clz();
            c.local_get(5);
            c.i64_lt_s();
            c.i32_or();
            c.if_();
            overflow(&mut c);
            c.end();
            c.local_get(7);
            c.local_get(5);
            c.i64_shl();
            c.local_set(9);
        }
        c.else_();
        {
            // Shifted right by s = -e: the first bit out is the half.
            c.i64_const(0);
            c.local_get(5);
            c.i64_sub();
            c.local_tee(13);
            c.i64_const(120);
            c.i64_gt_s();
            c.if_();
            c.i32_const(1);
            c.local_set(12);
            c.else_();
            {
                // t = s - 1 in local 5 (e isn't needed again).
                c.local_get(13);
                c.i64_const(1);
                c.i64_sub();
                c.local_tee(5);
                c.i64_const(64);
                c.i64_ge_s();
                c.if_();
                {
                    c.local_get(8);
                    c.local_get(5);
                    c.i64_const(64);
                    c.i64_sub();
                    c.i64_shr_u();
                    c.i64_const(1);
                    c.i64_and();
                    c.i32_wrap_i64();
                    c.local_set(11);
                    c.local_get(7);
                    c.i64_const(0);
                    c.i64_ne();
                    c.local_get(8);
                    c.i64_const(1);
                    c.local_get(5);
                    c.i64_const(64);
                    c.i64_sub();
                    c.i64_shl();
                    c.i64_const(1);
                    c.i64_sub();
                    c.i64_and();
                    c.i64_const(0);
                    c.i64_ne();
                    c.i32_or();
                    c.local_set(12);
                }
                c.else_();
                {
                    c.local_get(7);
                    c.local_get(5);
                    c.i64_shr_u();
                    c.i64_const(1);
                    c.i64_and();
                    c.i32_wrap_i64();
                    c.local_set(11);
                    c.local_get(7);
                    c.i64_const(1);
                    c.local_get(5);
                    c.i64_shl();
                    c.i64_const(1);
                    c.i64_sub();
                    c.i64_and();
                    c.i64_const(0);
                    c.i64_ne();
                    c.local_set(12);
                }
                c.end();
                // The magnitude, p >> s.
                c.local_get(13);
                c.i64_const(64);
                c.i64_ge_s();
                c.if_();
                c.local_get(8);
                c.local_get(13);
                c.i64_const(64);
                c.i64_sub();
                c.i64_shr_u();
                c.local_set(9);
                c.else_();
                c.local_get(7);
                c.local_get(13);
                c.i64_shr_u();
                c.local_get(8);
                c.i64_const(64);
                c.local_get(13);
                c.i64_sub();
                c.i64_shl();
                c.i64_or();
                c.local_set(9);
                c.local_get(8);
                c.local_get(13);
                c.i64_shr_u();
                c.local_set(10);
                c.end();
            }
            c.end();
        }
        c.end();
        // Up or not, by the rounding.
        let inexact = |c: &mut Code| {
            c.local_get(11);
            c.local_get(12);
            c.i32_or();
        };
        // NearestEven (4): half and (rest or odd).
        c.local_get(11);
        c.local_get(12);
        c.local_get(9);
        c.i64_const(1);
        c.i64_and();
        c.i32_wrap_i64();
        c.i32_or();
        c.i32_and();
        c.local_set(14);
        for (code, sign) in [(1, None), (2, Some(true)), (3, Some(false))] {
            c.local_get(2);
            c.i32_const(code);
            c.i32_eq();
            c.if_();
            inexact(&mut c);
            match sign {
                None => {}
                Some(true) => {
                    c.local_get(4);
                    c.i32_and();
                }
                Some(false) => {
                    c.local_get(4);
                    c.i32_eqz();
                    c.i32_and();
                }
            }
            c.local_set(14);
            c.end();
        }
        // Exact and toward zero (0) never go up.
        c.local_get(2);
        c.i32_eqz();
        c.if_();
        c.i32_const(0);
        c.local_set(14);
        c.end();
        // Beyond 64 bits, or 2^64 after going up, doesn't fit.
        c.local_get(10);
        c.i64_const(0);
        c.i64_ne();
        c.local_get(9);
        c.i64_const(-1);
        c.i64_eq();
        c.local_get(14);
        c.i32_and();
        c.i32_or();
        c.if_();
        overflow(&mut c);
        c.end();
        c.local_get(9);
        c.local_get(14);
        c.i64_extend_i32_u();
        c.i64_add();
        c.local_set(9);
        // Below 2^63, or 2^63 itself when negative.
        c.local_get(9);
        c.i64_const(i64::MIN);
        c.i64_gt_u();
        c.local_get(9);
        c.i64_const(i64::MIN);
        c.i64_ge_u();
        c.local_get(4);
        c.select();
        c.if_();
        overflow(&mut c);
        c.end();
        c.i64_const(0);
        c.local_get(9);
        c.i64_sub();
        c.local_get(9);
        c.local_get(4);
        c.select();
        c.global_set(w.lo);
        c.i32_const(0);
        c.end();
        let locals = vec![I64, I32, I64, I64, I64, I64, I64, I64, I32, I32, I64, I32];
        self.m.define(f, locals, c.bytes);
        self.to_fixed = Some(f);
        f
    }
}
