//! Floats natively (R116; LN-025, LN-202): the same operations as
//! `crate::floats`, which the VM uses, with SSE2 scalar double-precision
//! instructions and nothing else. No x87 instruction is ever emitted, and
//! no fused multiply-add, so each operation rounds once, to nearest even
//! (the control word every process starts with, which nothing changes):
//! the bits match the VM's. A float travels in the general registers like
//! a whole number and is computed in `xmm0` and `xmm1`.
//!
//! Every check is kept: the ranges prove nothing about floats yet
//! (LN-623). A divisor of zero (either sign) is L1002, and a result whose
//! exponent is all ones (an infinity; a NaN can't arise from finite
//! operands without a zero divisor) is L1009.
//!
//! A binary32 float (LN-620) travels as the binary64 value equal to it.
//! Each operation narrows its operands to single precision (`cvtsd2ss`,
//! exact, since each is a binary32 value), computes with the
//! single-precision instruction (`addss`, `subss`, `mulss`, `divss`,
//! `sqrtss`, `cvtsi2ss`), which rounds once to nearest even at binary32,
//! and widens the result (`cvtss2sd`, exact): the VM's `f32` bits. A
//! binary32 result too large is a single-precision infinity, which widens
//! to a binary64 one, so the same check finds it.

use super::super::x86::{Sse, Xmm};
use super::*;

const X0: Xmm = Xmm(0);
const X1: Xmm = Xmm(1);

/// The sign bit of a binary64 value.
const SIGN: i64 = i64::MIN;
/// The bits of -2^63, the one float at or beyond 2^63 in size that is a
/// whole number.
const MINUS_TWO_TO_63: i64 = 0xC3E0_0000_0000_0000_u64 as i64;
/// The biased exponent of 2^63: every float with this exponent or more is
/// 2^63 or more in size.
const EXP_TWO_TO_63: i32 = 1023 + 63;
const HALF: i64 = 0x3FE0_0000_0000_0000;
const MINUS_HALF: i64 = 0xBFE0_0000_0000_0000_u64 as i64;

impl<'p> Cg<'p> {
    /// `rax op rcx` on two floats, into rax (`floats::binary`), or on two
    /// binary32 floats (`floats::binary32`, LN-620) when `single`.
    pub(super) fn float_op(&mut self, op: BinOp, x: X, single: bool) -> CR<()> {
        let span = self.sp(x);
        let sse = match op {
            BinOp::Add => Sse::Add,
            BinOp::Sub => Sse::Sub,
            BinOp::Mul => Sse::Mul,
            BinOp::Div(_) => Sse::Div,
            other => {
                let o = if single {
                    Operand::Float32
                } else {
                    Operand::Float
                };
                let f = types::binary(other, o, o)
                    .err()
                    .unwrap_or_else(types::float_order);
                return Err(type_error(f.at(span)));
            }
        };
        if sse == Sse::Div {
            // Either zero: the bits without the sign are 0.
            let zero = self.fail_stub("L1002", span, Fault::DivideByZero.message(), vec![]);
            self.a.mov_rr(W64, Rdx, Rcx);
            self.a.shift_ri(Shift::Shl, W64, Rdx, 1);
            self.a.jcc(Cond::E, zero);
        }
        self.a.movq_to_xmm(X0, Rax);
        self.a.movq_to_xmm(X1, Rcx);
        if single {
            self.a.cvtsd2ss(X0, X0);
            self.a.cvtsd2ss(X1, X1);
            self.a.sse_single(sse, X0, X1);
            self.a.cvtss2sd(X0, X0);
        } else {
            self.a.sse(sse, X0, X1);
        }
        self.a.movq_from_xmm(Rax, X0);
        self.finite_check(span);
        Ok(())
    }

    /// The binary64 float in rax rounded to the nearest binary32
    /// (`floats::narrow`, LN-620), `cvtsd2ss`, and held widened again; one
    /// too large is L1009.
    pub(super) fn float_narrow(&mut self, message: &str, span: Span) {
        let message = format!("{} {message}", Fault::Overflow.message());
        self.a.movq_to_xmm(X0, Rax);
        self.a.cvtsd2ss(X0, X0);
        self.a.cvtss2sd(X0, X0);
        self.a.movq_from_xmm(Rax, X0);
        self.finite_check_saying(span, &message);
    }

    /// A float stored at another scale of its unit (`floats::convert`,
    /// LN-900): the float in rax times the factor's nearest binary64,
    /// `mulsd`, then plus a reading's change of zero, `addsd`, each a
    /// constant worked out once here; an infinity is L1009. At binary32
    /// (`floats::convert32`, LN-620) the constants are the binary32 nearest
    /// each, and the instructions `mulss` and `addss`. A change of width
    /// alone multiplies by nothing.
    pub(super) fn float_convert(
        &mut self,
        (num, add, den): (i64, i64, i64),
        single: bool,
        message: &str,
        span: Span,
    ) {
        if num == den && add == 0 {
            return;
        }
        let message = format!("{} {message}", Fault::Overflow.message());
        self.a.movq_to_xmm(X0, Rax);
        for (k, sse) in [(num, Sse::Mul), (add, Sse::Add)] {
            if sse == Sse::Add && k == 0 {
                break;
            }
            if single {
                let c = f64::from(crate::floats::ratio32(k, den));
                self.imm(Rcx, c.to_bits() as i64);
                self.a.movq_to_xmm(X1, Rcx);
                self.a.cvtsd2ss(X0, X0);
                self.a.cvtsd2ss(X1, X1);
                self.a.sse_single(sse, X0, X1);
                self.a.cvtss2sd(X0, X0);
            } else {
                self.imm(Rcx, crate::floats::ratio(k, den).to_bits() as i64);
                self.a.movq_to_xmm(X1, Rcx);
                self.a.sse(sse, X0, X1);
            }
            self.a.movq_from_xmm(Rax, X0);
            self.finite_check_saying(span, &message);
        }
    }

    /// Stop with L1009 if the float in rax is an infinity: its exponent is
    /// all ones. Uses rdx.
    fn finite_check(&mut self, span: Span) {
        self.finite_check_saying(span, Fault::Overflow.message());
    }

    fn finite_check_saying(&mut self, span: Span, message: &str) {
        let overflow = self.fail_stub("L1009", span, message, vec![]);
        self.a.mov_rr(W64, Rdx, Rax);
        self.a.shift_ri(Shift::Shr, W64, Rdx, 52);
        self.a.alu_ri(Alu::And, W32, Rdx, 0x7FF);
        self.a.cmp_ri(W32, Rdx, 0x7FF);
        self.a.jcc(Cond::E, overflow);
    }

    /// `-x` on the float in rax: only the sign changes, exactly.
    pub(super) fn float_negate(&mut self) {
        self.imm(Rcx, SIGN);
        self.a.alu_rr(Alu::Xor, W64, Rax, Rcx);
    }

    /// `square_root(x)` (`floats::square_root`, LN-906): the float in rax
    /// through `sqrtsd`, IEEE 754's correctly rounded root, the VM's bits.
    /// A value below zero stops with L1110 unless its form proves it
    /// never is (`ranges::never_negative`); `-0.0` compares equal to zero
    /// and is its own root.
    pub(super) fn square_root(&mut self, x: X, span: Span, single: bool) {
        self.a.movq_to_xmm(X0, Rax);
        if !self.proved_at(x, CheckKind::SquareRoot, "L1110 square root") {
            let below = self.fail_stub("L1110", span, Fault::NegativeRoot.message(), vec![]);
            self.imm(Rcx, 0);
            self.a.movq_to_xmm(X1, Rcx);
            self.a.ucomisd(X0, X1);
            self.a.jcc(Cond::B, below);
        }
        if single {
            // `sqrtss` (`floats::square_root32`, LN-620).
            self.a.cvtsd2ss(X0, X0);
            self.a.sse_single(Sse::Sqrt, X0, X0);
            self.a.cvtss2sd(X0, X0);
        } else {
            self.a.sse(Sse::Sqrt, X0, X0);
        }
        self.a.movq_from_xmm(Rax, X0);
    }

    /// `to_float(n)`: the whole number in rax as the nearest float; when
    /// `single`, the nearest binary32 (`cvtsi2ss`, one rounding, LN-620),
    /// held widened.
    pub(super) fn to_float(&mut self, single: bool) {
        if single {
            self.a.cvtsi2ss(X0, Rax);
            self.a.cvtss2sd(X0, X0);
        } else {
            self.a.cvtsi2sd(X0, Rax);
        }
        self.a.movq_from_xmm(Rax, X0);
    }

    /// `x.round_toward_zero()` and the other methods (`floats::to_whole`):
    /// the float in rax as a whole number. A float 2^63 or more in size,
    /// but -2^63, overflows (L1009); otherwise `cvttsd2si` gives the part
    /// toward zero exactly, and the fraction left over (exact) says which
    /// way to move it.
    pub(super) fn float_to_whole(&mut self, rounding: Rounding, span: Span) {
        let overflow = self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]);
        let fits = self.a.new_label();
        self.a.mov_rr(W64, Rcx, Rax);
        self.a.shift_ri(Shift::Shr, W64, Rcx, 52);
        self.a.alu_ri(Alu::And, W32, Rcx, 0x7FF);
        self.a.cmp_ri(W32, Rcx, EXP_TWO_TO_63);
        self.a.jcc(Cond::B, fits);
        self.imm(Rcx, MINUS_TWO_TO_63);
        self.a.cmp_rr(W64, Rax, Rcx);
        self.a.jcc(Cond::Ne, overflow);
        self.a.bind(fits);
        self.a.movq_to_xmm(X0, Rax);
        self.a.cvttsd2si(Rax, X0);
        if matches!(rounding, Rounding::TowardZero | Rounding::Exact) {
            return;
        }
        // xmm0 := the fraction, x - t.
        self.a.cvtsi2sd(X1, Rax);
        self.a.sse(Sse::Sub, X0, X1);
        let done = self.a.new_label();
        // Compare the fraction with `bits` (in xmm1); `above` and `below`
        // are where each outcome goes (equal falls through).
        let against = |cg: &mut Self, bits: i64| {
            cg.imm(Rcx, bits);
            cg.a.movq_to_xmm(X1, Rcx);
            cg.a.ucomisd(X0, X1);
        };
        match rounding {
            Rounding::TowardNegative | Rounding::TowardPositive | Rounding::AwayFromZero => {
                against(self, 0);
                let (down, up) = (self.a.new_label(), self.a.new_label());
                if rounding != Rounding::TowardPositive {
                    self.a.jcc(Cond::B, down);
                }
                if rounding != Rounding::TowardNegative {
                    self.a.jcc(Cond::A, up);
                }
                self.a.jmp(done);
                self.a.bind(down);
                self.a.alu_ri(Alu::Sub, W64, Rax, 1);
                self.a.jmp(done);
                self.a.bind(up);
                self.a.alu_ri(Alu::Add, W64, Rax, 1);
            }
            Rounding::NearestEven => {
                let (up, tie_up, low, tie_down) = (
                    self.a.new_label(),
                    self.a.new_label(),
                    self.a.new_label(),
                    self.a.new_label(),
                );
                against(self, HALF);
                self.a.jcc(Cond::A, up);
                self.a.jcc(Cond::E, tie_up);
                against(self, MINUS_HALF);
                self.a.jcc(Cond::B, low);
                self.a.jcc(Cond::E, tie_down);
                self.a.jmp(done);
                self.a.bind(up);
                self.a.alu_ri(Alu::Add, W64, Rax, 1);
                self.a.jmp(done);
                // A tie goes to the even neighbour: t, or t moved by its
                // lowest bit.
                self.a.bind(tie_up);
                self.a.mov_rr(W64, Rcx, Rax);
                self.a.alu_ri(Alu::And, W64, Rcx, 1);
                self.a.alu_rr(Alu::Add, W64, Rax, Rcx);
                self.a.jmp(done);
                self.a.bind(low);
                self.a.alu_ri(Alu::Sub, W64, Rax, 1);
                self.a.jmp(done);
                self.a.bind(tie_down);
                self.a.mov_rr(W64, Rcx, Rax);
                self.a.alu_ri(Alu::And, W64, Rcx, 1);
                self.a.alu_rr(Alu::Sub, W64, Rax, Rcx);
            }
            Rounding::TowardZero | Rounding::Exact => unreachable!("returned above"),
        }
        self.a.bind(done);
    }

    /// `to_float(x)` of a fixed-point value (`floats::fixed_to_float`,
    /// LN-923): the stored whole number in rax over N in r8, rounded once
    /// to the nearest binary64 (binary32 when `single`, held widened),
    /// into rax, in whole-number instructions, as `floats::nearest_ratio`
    /// works it out: the quotient `q` and remainder of `|k| / N`, then `q`
    /// doubled with the next quotient bit until it has `p + 2` bits, then
    /// the bits beyond `p` dropped and rounded to nearest even (the
    /// remainder breaks a tie upward), and the `p`-bit result times 2^e,
    /// exact (`cvtsi2sd`, `mulsd` by a power of two). Uses rax, rcx, rdx,
    /// r8 to r11, xmm0 and xmm1.
    pub(super) fn fixed_to_float(&mut self, single: bool) {
        let (done, positive) = (self.a.new_label(), self.a.new_label());
        // 0 is +0.0, all bits clear.
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, done);
        self.a.mov_rr(W64, R11, Rax);
        self.a.jcc(Cond::Ns, positive);
        self.a.neg(W64, Rax);
        self.a.bind(positive);
        // rax := |k| / N, rdx := the remainder.
        self.a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        self.a.div(W64, R8);
        self.quotient_to_float(single);
        self.a.bind(done);
    }

    /// The rest of `fixed_to_float`, from the quotient: rax = `|k| / N`
    /// (unsigned, any 64 bits), rdx = the remainder, r8 = N, r11's top bit
    /// the sign; not both rax and rdx 0. The float into rax.
    pub(super) fn quotient_to_float(&mut self, single: bool) {
        let p: u8 = if single { 24 } else { 53 };
        let (grow, grown, kept, count, counted, up, rounded) = (
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
        );
        // r10 := e, 0.
        self.a.alu_rr(Alu::Xor, W32, R10, R10);
        self.imm(R9, 1_i64 << (p + 1));
        self.a.bind(grow);
        self.a.cmp_rr(W64, Rax, R9);
        self.a.jcc(Cond::Ae, grown);
        self.a.alu_rr(Alu::Add, W64, Rdx, Rdx);
        self.a.alu_rr(Alu::Add, W64, Rax, Rax);
        self.a.alu_ri(Alu::Sub, W64, R10, 1);
        self.a.cmp_rr(W64, Rdx, R8);
        self.a.jcc(Cond::B, grow);
        self.a.alu_rr(Alu::Sub, W64, Rdx, R8);
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.jmp(grow);
        self.a.bind(grown);
        // rcx := the bits beyond p, at least 2.
        self.a.mov_rr(W64, R9, Rax);
        self.a.shift_ri(Shift::Shr, W64, R9, p);
        self.a.alu_rr(Alu::Xor, W32, Rcx, Rcx);
        self.a.bind(count);
        self.a.test_rr(W64, R9, R9);
        self.a.jcc(Cond::E, counted);
        self.a.shift_ri(Shift::Shr, W64, R9, 1);
        self.a.alu_ri(Alu::Add, W32, Rcx, 1);
        self.a.jmp(count);
        self.a.bind(counted);
        // r9 := the bits dropped, r8 := half of their place.
        self.a.mov_ri(W64, R9, 1);
        self.a.shift_cl(Shift::Shl, W64, R9);
        self.a.alu_ri(Alu::Sub, W64, R9, 1);
        self.a.alu_rr(Alu::And, W64, R9, Rax);
        self.a.mov_ri(W64, R8, 1);
        self.a.alu_ri(Alu::Sub, W32, Rcx, 1);
        self.a.shift_cl(Shift::Shl, W64, R8);
        self.a.alu_ri(Alu::Add, W32, Rcx, 1);
        self.a.shift_cl(Shift::Shr, W64, Rax);
        self.a.alu_rr(Alu::Add, W64, R10, Rcx);
        // Up past half, or at half with a remainder or an odd result.
        self.a.cmp_rr(W64, R9, R8);
        self.a.jcc(Cond::A, up);
        self.a.jcc(Cond::B, rounded);
        self.a.test_rr(W64, Rdx, Rdx);
        self.a.jcc(Cond::Ne, up);
        self.a.test_ri(W32, Rax, 1);
        self.a.jcc(Cond::E, rounded);
        self.a.bind(up);
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.imm(R9, 1_i64 << p);
        self.a.cmp_rr(W64, Rax, R9);
        self.a.jcc(Cond::B, rounded);
        self.a.shift_ri(Shift::Shr, W64, Rax, 1);
        self.a.alu_ri(Alu::Add, W64, R10, 1);
        self.a.bind(rounded);
        // rax := q * 2^e, exact: q has at most p bits, and 2^e is a normal
        // binary64 (a quotient of N up to 10^18 is above 2^-60).
        self.a.cvtsi2sd(X0, Rax);
        self.a.mov_rr(W64, Rcx, R10);
        self.a.alu_ri(Alu::Add, W64, Rcx, 1023);
        self.a.shift_ri(Shift::Shl, W64, Rcx, 52);
        self.a.movq_to_xmm(X1, Rcx);
        self.a.sse(Sse::Mul, X0, X1);
        self.a.movq_from_xmm(Rax, X0);
        self.a.test_rr(W64, R11, R11);
        self.a.jcc(Cond::Ns, kept);
        self.float_negate();
        self.a.bind(kept);
    }

    /// `to_fixed(y).round_x()` of a float (`floats::to_fixed`, LN-923): the
    /// float in rax times N in r8, as a whole number rounded by `rounding`,
    /// into rax, worked out exactly: `y` is `m * 2^e`, `m * N` is at most
    /// 113 bits (`imul`, rdx:rax), and it is shifted left by `e`, or right
    /// one bit at a time keeping the first bit shifted out (r9) and
    /// whether any other was set (r10), which say how it rounds. A result
    /// beyond a whole number is L1009. Uses rax, rcx, rdx, r8 to r11.
    pub(super) fn float_to_fixed(&mut self, rounding: Rounding, span: Span) {
        let overflow = self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]);
        let l = |cg: &mut Self| cg.a.new_label();
        let (subnormal, have, zero, right, left, shifted, rloop, rdone, keep) = (
            l(self),
            l(self),
            l(self),
            l(self),
            l(self),
            l(self),
            l(self),
            l(self),
            l(self),
        );
        let (fits, done, tiny) = (l(self), l(self), l(self));
        self.a.mov_rr(W64, R11, Rax);
        self.a.mov_rr(W64, Rcx, Rax);
        self.a.shift_ri(Shift::Shr, W64, Rcx, 52);
        self.a.alu_ri(Alu::And, W32, Rcx, 0x7FF);
        self.imm(R9, (1_i64 << 52) - 1);
        self.a.alu_rr(Alu::And, W64, Rax, R9);
        self.a.test_rr(W64, Rcx, Rcx);
        self.a.jcc(Cond::E, subnormal);
        self.imm(R9, 1_i64 << 52);
        self.a.alu_rr(Alu::Or, W64, Rax, R9);
        self.a.alu_ri(Alu::Sub, W64, Rcx, 1075);
        self.a.jmp(have);
        self.a.bind(subnormal);
        self.a.mov_ri(W64, Rcx, -1074);
        self.a.bind(have);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, zero);
        // rdx:rax := m * N, both positive and below 2^63.
        self.a.imul_wide(W64, R8);
        self.a.alu_rr(Alu::Xor, W32, R9, R9);
        self.a.alu_rr(Alu::Xor, W32, R10, R10);
        self.a.test_rr(W64, Rcx, Rcx);
        self.a.jcc(Cond::S, right);
        // e >= 0: a whole number already; shifted left within 64 bits.
        self.a.cmp_ri(W64, Rcx, 64);
        self.a.jcc(Cond::Ge, overflow);
        self.a.test_rr(W64, Rdx, Rdx);
        self.a.jcc(Cond::Ne, overflow);
        self.a.bind(left);
        self.a.test_rr(W64, Rcx, Rcx);
        self.a.jcc(Cond::E, shifted);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::S, overflow);
        self.a.alu_rr(Alu::Add, W64, Rax, Rax);
        self.a.alu_ri(Alu::Sub, W64, Rcx, 1);
        self.a.jmp(left);
        // e < 0: shift right by -e; past 120 every bit of m * N is gone,
        // below the half.
        self.a.bind(right);
        self.a.neg(W64, Rcx);
        self.a.cmp_ri(W64, Rcx, 120);
        self.a.jcc(Cond::A, tiny);
        self.a.bind(rloop);
        self.a.test_rr(W64, Rcx, Rcx);
        self.a.jcc(Cond::E, rdone);
        self.a.alu_rr(Alu::Or, W64, R10, R9);
        self.a.mov_rr(W64, R9, Rax);
        self.a.alu_ri(Alu::And, W32, R9, 1);
        self.a.shift_ri(Shift::Shr, W64, Rax, 1);
        self.a.mov_rr(W64, R8, Rdx);
        self.a.shift_ri(Shift::Shl, W64, R8, 63);
        self.a.alu_rr(Alu::Or, W64, Rax, R8);
        self.a.shift_ri(Shift::Shr, W64, Rdx, 1);
        self.a.alu_ri(Alu::Sub, W64, Rcx, 1);
        self.a.jmp(rloop);
        self.a.bind(tiny);
        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        self.a.mov_ri(W32, R10, 1);
        self.a.jmp(shifted);
        self.a.bind(rdone);
        self.a.test_rr(W64, Rdx, Rdx);
        self.a.jcc(Cond::Ne, overflow);
        self.a.bind(shifted);
        // rax: the magnitude, rounded toward zero; r9: the half; r10: the
        // rest. Above 2^63 nothing fits, so moving it by one can't wrap.
        self.imm(R8, i64::MIN);
        self.a.cmp_rr(W64, Rax, R8);
        self.a.jcc(Cond::A, overflow);
        // rdx := 1 if the magnitude moves away from zero.
        match rounding {
            Rounding::TowardZero | Rounding::Exact => {
                self.a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
            }
            Rounding::AwayFromZero | Rounding::TowardNegative | Rounding::TowardPositive => {
                self.a.mov_rr(W64, Rdx, R9);
                self.a.alu_rr(Alu::Or, W64, Rdx, R10);
                if rounding != Rounding::AwayFromZero {
                    // Only on the side the method rounds away from zero.
                    let moves = self.a.new_label();
                    self.a.test_rr(W64, R11, R11);
                    let toward = if rounding == Rounding::TowardNegative {
                        Cond::S
                    } else {
                        Cond::Ns
                    };
                    self.a.jcc(toward, moves);
                    self.a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
                    self.a.bind(moves);
                }
            }
            Rounding::NearestEven => {
                // half and (rest or odd).
                self.a.mov_rr(W64, Rdx, Rax);
                self.a.alu_ri(Alu::And, W32, Rdx, 1);
                self.a.alu_rr(Alu::Or, W64, Rdx, R10);
                self.a.alu_rr(Alu::And, W64, Rdx, R9);
            }
        }
        self.a.alu_rr(Alu::Add, W64, Rax, Rdx);
        // At most 2^63 - 1, or 2^63 when negative (-2^63).
        self.a.cmp_rr(W64, Rax, R8);
        self.a.jcc(Cond::B, fits);
        self.a.jcc(Cond::A, overflow);
        self.a.test_rr(W64, R11, R11);
        self.a.jcc(Cond::Ns, overflow);
        self.a.bind(fits);
        self.a.test_rr(W64, R11, R11);
        self.a.jcc(Cond::Ns, keep);
        self.a.neg(W64, Rax);
        self.a.bind(keep);
        self.a.jmp(done);
        self.a.bind(zero);
        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        self.a.bind(done);
    }

    /// `compare(a, b)` on the values in rax and rcx (`operators::compare`):
    /// rax := 0 above, 1 overlap (equal), 2 below, the positions of
    /// `compare_outcome`'s members.
    pub(super) fn compare_values(&mut self, float: bool) {
        let done = self.a.new_label();
        if float {
            self.a.movq_to_xmm(X0, Rax);
            self.a.movq_to_xmm(X1, Rcx);
            self.a.ucomisd(X0, X1);
        } else {
            self.a.cmp_rr(W64, Rax, Rcx);
        }
        // `mov` leaves the flags as they are.
        self.a.mov_ri(W32, Rax, 1);
        self.a.jcc(Cond::E, done);
        self.a.mov_ri(W32, Rax, 0);
        self.a.jcc(if float { Cond::A } else { Cond::G }, done);
        self.a.mov_ri(W32, Rax, 2);
        self.a.bind(done);
    }
}
