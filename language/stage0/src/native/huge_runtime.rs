//! Runtime routines for whole numbers wider than 128 bits (LN-1940), in
//! the widest width (`semantics::MAX_BITS`, 256 bits: four words), written
//! with the encoder: multiplication and division with their overflow,
//! every rounding of a quotient, `rem` and `mod`, a unit conversion exact
//! inside (five words), the nearest binary64 float, decimal text, and
//! parsing. They are `wide_runtime.rs`'s routines for 128 bits made for
//! more words: each works on numbers in memory, least significant word
//! first (two's complement), and keeps its working numbers in a frame of
//! its own on the stack; a sum, a difference, a negation and a comparison
//! are written inline (`codegen/wide.rs`).
//!
//! The semantics are `semantics::huge`, which the VM runs: every result
//! must fit 256 bits, or the operation stops (L1009); a divisor of zero
//! stops (L1002). Every routine takes the same time whatever its operands
//! but for a few words' difference (a division always shifts all 256
//! bits), so a program's worst case stays known. They follow the
//! runtime's convention (`runtime.rs`): arguments in rcx, rdx, r8, r9; any
//! register may change but rsp, rbp, and r12 to r15. Each is a leaf, and
//! each is emitted only when a program uses a 256-bit number.

use super::pe::Image;
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Shift, Symbol, Width};
use crate::semantics::MAX_WORDS;

use Reg::*;
use Width::*;

/// The words of a number of the widest width.
const N: i32 = MAX_WORDS as i32;

/// Room for a 256-bit number's text: a sign and 78 digits.
pub(super) const TEXT: i32 = 96;

/// Labels of the routines, and the text buffer once a program uses them.
pub struct HugeRuntime {
    /// `mul(rcx = &a, rdx = &b, r8 = &result) -> rax = 0, or 1 when the
    /// product doesn't fit` (the result is then unwritten).
    pub mul: Label,
    /// `div(rcx = &a, rdx = &b, r8 = &result, r9 = division_code) -> rax =
    /// 0, 1 when the quotient doesn't fit (only the smallest number by
    /// -1), or 2 for a divisor of 0` (`wide_runtime::division_code`).
    pub div: Label,
    /// `fmt(rcx = &a, rdx = end of buffer) -> rax = first character`: its
    /// decimal text, written backwards.
    pub fmt: Label,
    /// `parse(rcx = text, rdx = length, r8 = &result) -> rax = 1 (a
    /// number, written to the result) or 0 (no digits, or digits beyond
    /// 256 bits: null)`: an optional sign and the digits after it, as
    /// `collections::parse_huge`.
    pub parse: Label,
    /// `float(rcx = &a) -> rax`: the binary64 float nearest `a`, ties to
    /// even, rounded once.
    pub float: Label,
    /// `convert(rcx = &x, rdx = &[num, add, den, division_code], r8 =
    /// &result) -> rax = 0, or 1 when the result doesn't fit`: a unit
    /// conversion `(x * num + add) / den`, exact inside.
    pub convert: Label,
    text: Option<Symbol>,
}

/// Word `k` of the number at `off` in the frame.
fn at(off: i32, k: i32) -> Mem {
    Mem::Base(Rsp, off + 8 * k)
}

impl HugeRuntime {
    pub fn new(a: &mut Asm) -> HugeRuntime {
        HugeRuntime {
            mul: a.new_label(),
            div: a.new_label(),
            fmt: a.new_label(),
            parse: a.new_label(),
            float: a.new_label(),
            convert: a.new_label(),
            text: None,
        }
    }

    pub fn used(&self) -> bool {
        self.text.is_some()
    }

    /// Mark the routines used; the buffer a number's text is made in
    /// (`TEXT` bytes).
    pub fn text(&mut self, img: &mut Image) -> Symbol {
        *self.text.get_or_insert_with(|| img.bss(TEXT as u32, 16))
    }

    pub fn name_labels(&self, a: &mut Asm) {
        for (label, name) in [
            (self.mul, "huge_mul"),
            (self.div, "huge_div"),
            (self.fmt, "huge_fmt"),
            (self.parse, "huge_parse"),
            (self.float, "huge_float"),
            (self.convert, "huge_convert"),
        ] {
            a.name_label(label, name);
        }
    }

    /// Emit the routines (only if used).
    pub fn emit(&self, a: &mut Asm) {
        if !self.used() {
            return;
        }
        self.emit_mul(a);
        self.emit_div(a);
        self.emit_fmt(a);
        self.emit_parse(a);
        self.emit_float(a);
        self.emit_convert(a);
    }

    /// The number at `[src + 8k]` copied to `[dst + 8k]`. Uses rax.
    fn copy(a: &mut Asm, src: (Reg, i32), dst: (Reg, i32)) {
        for k in 0..N {
            a.load(W64, Rax, Mem::Base(src.0, src.1 + 8 * k));
            a.store(W64, Mem::Base(dst.0, dst.1 + 8 * k), Rax);
        }
    }

    /// The frame's number at `off` zeroed (`words` words). Uses rax.
    fn zero(a: &mut Asm, off: i32, words: i32) {
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        for k in 0..words {
            a.store(W64, at(off, k), Rax);
        }
    }

    /// The frame's number at `off` negated, modulo 2^256: `0 - x`, the
    /// borrow carried word to word (a `mov` keeps the flags). Uses rax.
    fn negate(a: &mut Asm, off: i32) {
        for k in 0..N {
            a.mov_ri(W32, Rax, 0);
            let op = if k == 0 { Alu::Sub } else { Alu::Sbb };
            a.alu_rm(op, W64, Rax, at(off, k));
            a.store(W64, at(off, k), Rax);
        }
    }

    /// The frame's number at `off` made its magnitude (2^255 for the
    /// smallest, unsigned). Uses rax.
    fn magnitude(a: &mut Asm, off: i32) {
        let positive = a.new_label();
        a.load(W64, Rax, at(off, N - 1));
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ns, positive);
        Self::negate(a, off);
        a.bind(positive);
    }

    /// rax = the words of the frame's number at `off` or'ed: ZF when it is
    /// 0.
    fn or_words(a: &mut Asm, off: i32, words: i32) {
        a.load(W64, Rax, at(off, 0));
        for k in 1..words {
            a.alu_rm(Alu::Or, W64, Rax, at(off, k));
        }
    }

    /// The frame's number at `off` plus 1, the carry out in CF. Uses rax.
    fn increment(a: &mut Asm, off: i32) {
        for k in 0..N {
            a.load(W64, Rax, at(off, k));
            a.alu_ri(
                if k == 0 { Alu::Add } else { Alu::Adc },
                W64,
                Rax,
                i32::from(k == 0),
            );
            a.store(W64, at(off, k), Rax);
        }
    }

    /// The end of a routine that gives a number: the magnitude at `off`
    /// given the sign of rbx's top bit and stored at `[rdi]`, rax = 0; or,
    /// when it doesn't fit (2^255 or more, or more than 2^255 when
    /// negative), rax = 1 and nothing stored. The frame (`frame` bytes)
    /// is given back either way.
    fn finish(a: &mut Asm, off: i32, frame: u32) {
        let (negative, store, overflow) = (a.new_label(), a.new_label(), a.new_label());
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::S, negative);
        a.load(W64, Rax, at(off, N - 1));
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, overflow);
        a.jmp(store);
        // Negated: a magnitude up to 2^255 gives a negative number (or 0).
        a.bind(negative);
        Self::negate(a, off);
        a.load(W64, Rax, at(off, N - 1));
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, store);
        Self::or_words(a, off, N);
        a.jcc(Cond::Ne, overflow);
        a.bind(store);
        Self::copy(a, (Rsp, off), (Rdi, 0));
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.add_rsp_imm32(frame);
        a.ret();
        a.bind(overflow);
        a.mov_ri(W32, Rax, 1);
        a.add_rsp_imm32(frame);
        a.ret();
    }

    /// The operands' magnitudes multiplied word by word into eight words
    /// (sixteen `mul`s, as on paper); the top four must be 0, then the
    /// product is signed (`finish`).
    fn emit_mul(&self, a: &mut Asm) {
        // The frame: |a| at 0, |b| at 32, the product at 64 (8 words).
        const FRAME: u32 = 128;
        let (aa, bb, p) = (0, 8 * N, 16 * N);
        let overflow = a.new_label();
        a.bind(self.mul);
        a.sub_rsp_imm32(FRAME);
        a.mov_rr(W64, Rdi, R8);
        a.load(W64, Rbx, Mem::Base(Rcx, 8 * (N - 1)));
        a.load(W64, Rax, Mem::Base(Rdx, 8 * (N - 1)));
        a.alu_rr(Alu::Xor, W64, Rbx, Rax);
        Self::copy(a, (Rcx, 0), (Rsp, aa));
        Self::copy(a, (Rdx, 0), (Rsp, bb));
        Self::magnitude(a, aa);
        Self::magnitude(a, bb);
        Self::zero(a, p, 2 * N);
        for i in 0..N {
            a.load(W64, R9, at(aa, i));
            a.alu_rr(Alu::Xor, W32, R10, R10);
            for j in 0..N {
                a.load(W64, Rax, at(bb, j));
                a.mul(W64, R9);
                a.alu_rm(Alu::Add, W64, Rax, at(p, i + j));
                a.alu_ri(Alu::Adc, W64, Rdx, 0);
                a.alu_rr(Alu::Add, W64, Rax, R10);
                a.alu_ri(Alu::Adc, W64, Rdx, 0);
                a.store(W64, at(p, i + j), Rax);
                a.mov_rr(W64, R10, Rdx);
            }
            a.store(W64, at(p, i + N), R10);
        }
        Self::or_words(a, p + 8 * N, N);
        a.jcc(Cond::Ne, overflow);
        Self::finish(a, p, FRAME);
        a.bind(overflow);
        a.mov_ri(W32, Rax, 1);
        a.add_rsp_imm32(FRAME);
        a.ret();
    }

    /// Shift and subtract over the magnitudes, all 256 bits of the
    /// dividend one at a time (the quotient's bits shift in where the
    /// dividend's shift out): the quotient's magnitude, then the
    /// remainder's; then the quotient rounded on its magnitude and signed,
    /// or the remainder signed (`rem`), or moved to the divisor's sign
    /// (`mod`).
    fn emit_div(&self, a: &mut Asm) {
        // The frame: |a| becoming the quotient at 0, the remainder at 32,
        // |b| at 64; the code, the result's address and the operands'
        // top words after them.
        const FRAME: u32 = 128;
        let (q, r, d) = (0, 8 * N, 16 * N);
        let (code, result, sign_a, sign_b) = (24 * N, 24 * N + 8, 24 * N + 16, 24 * N + 24);
        let l = |a: &mut Asm| a.new_label();
        let (nonzero, step, smaller, remainder, modulo, rounded) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        let (toward_negative, toward_positive, nearest, away, not_tie, signed) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        a.bind(self.div);
        a.load(W64, Rax, Mem::Base(Rdx, 0));
        for k in 1..N {
            a.alu_rm(Alu::Or, W64, Rax, Mem::Base(Rdx, 8 * k));
        }
        a.jcc(Cond::Ne, nonzero);
        a.mov_ri(W32, Rax, 2);
        a.ret();
        a.bind(nonzero);
        a.sub_rsp_imm32(FRAME);
        a.store(W64, Mem::Base(Rsp, code), R9);
        a.store(W64, Mem::Base(Rsp, result), R8);
        a.load(W64, Rax, Mem::Base(Rcx, 8 * (N - 1)));
        a.store(W64, Mem::Base(Rsp, sign_a), Rax);
        a.load(W64, Rax, Mem::Base(Rdx, 8 * (N - 1)));
        a.store(W64, Mem::Base(Rsp, sign_b), Rax);
        Self::copy(a, (Rcx, 0), (Rsp, q));
        Self::copy(a, (Rdx, 0), (Rsp, d));
        Self::magnitude(a, q);
        Self::magnitude(a, d);
        Self::zero(a, r, N);
        a.mov_ri(W32, Rsi, 64 * N);
        a.bind(step);
        // (remainder : dividend) shifted left a bit, as one number.
        for k in 0..2 * N {
            a.load(W64, Rax, at(q, k));
            a.alu_rr(if k == 0 { Alu::Add } else { Alu::Adc }, W64, Rax, Rax);
            a.store(W64, at(q, k), Rax);
        }
        // The divisor taken away from the remainder when it is no larger
        // (a remainder below 2^255 shifted stays below 2^256).
        let regs = [R8, R9, R10, R11];
        for k in 0..N {
            a.load(W64, regs[k as usize], at(r, k));
            let op = if k == 0 { Alu::Sub } else { Alu::Sbb };
            a.alu_rm(op, W64, regs[k as usize], at(d, k));
        }
        a.jcc(Cond::B, smaller);
        for k in 0..N {
            a.store(W64, at(r, k), regs[k as usize]);
        }
        a.load(W64, Rax, at(q, 0));
        a.alu_ri(Alu::Or, W64, Rax, 1);
        a.store(W64, at(q, 0), Rax);
        a.bind(smaller);
        a.alu_ri(Alu::Sub, W32, Rsi, 1);
        a.jcc(Cond::Ne, step);
        a.load(W64, Rdi, Mem::Base(Rsp, result));
        a.load(W64, Rcx, Mem::Base(Rsp, code));
        a.cmp_ri(W32, Rcx, 5);
        a.jcc(Cond::E, remainder);
        a.cmp_ri(W32, Rcx, 6);
        a.jcc(Cond::E, modulo);
        // A quotient: its sign rbx's top bit; rounded by the remainder.
        a.load(W64, Rbx, Mem::Base(Rsp, sign_a));
        a.alu_rm(Alu::Xor, W64, Rbx, Mem::Base(Rsp, sign_b));
        Self::or_words(a, r, N);
        a.jcc(Cond::E, rounded);
        a.cmp_ri(W32, Rcx, 3);
        a.jcc(Cond::E, away);
        a.cmp_ri(W32, Rcx, 1);
        a.jcc(Cond::E, toward_negative);
        a.cmp_ri(W32, Rcx, 2);
        a.jcc(Cond::E, toward_positive);
        a.cmp_ri(W32, Rcx, 4);
        a.jcc(Cond::E, nearest);
        a.jmp(rounded);
        a.bind(toward_negative);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::S, away);
        a.jmp(rounded);
        a.bind(toward_positive);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::Ns, away);
        a.jmp(rounded);
        // The remainder against what is left of the divisor (r8..r11 =
        // |b| - r): more goes away from zero, a tie to the even quotient.
        a.bind(nearest);
        for k in 0..N {
            a.load(W64, regs[k as usize], at(d, k));
            let op = if k == 0 { Alu::Sub } else { Alu::Sbb };
            a.alu_rm(op, W64, regs[k as usize], at(r, k));
        }
        a.load(W64, Rax, at(r, 0));
        a.alu_rr(Alu::Xor, W64, Rax, regs[0]);
        for k in 1..N {
            a.load(W64, Rdx, at(r, k));
            a.alu_rr(Alu::Xor, W64, Rdx, regs[k as usize]);
            a.alu_rr(Alu::Or, W64, Rax, Rdx);
        }
        a.jcc(Cond::Ne, not_tie);
        a.load(W64, Rax, at(q, 0));
        a.test_ri(W32, Rax, 1);
        a.jcc(Cond::E, rounded);
        a.jmp(away);
        a.bind(not_tie);
        // r - (|b| - r): no borrow when the remainder is the larger.
        for k in 0..N {
            a.load(W64, Rax, at(r, k));
            let op = if k == 0 { Alu::Sub } else { Alu::Sbb };
            a.alu_rr(op, W64, Rax, regs[k as usize]);
        }
        a.jcc(Cond::B, rounded);
        // A remainder means a divisor of 2 or more, so the quotient is at
        // most 2^254 and one more fits.
        a.bind(away);
        Self::increment(a, q);
        a.bind(rounded);
        Self::finish(a, q, FRAME);
        // `rem`: the remainder with the dividend's sign.
        a.bind(remainder);
        a.load(W64, Rbx, Mem::Base(Rsp, sign_a));
        Self::finish(a, r, FRAME);
        // `mod`: the divisor's sign; a remainder of the other sign has the
        // divisor's magnitude taken from it, `|b| - r`.
        a.bind(modulo);
        a.load(W64, Rbx, Mem::Base(Rsp, sign_b));
        Self::or_words(a, r, N);
        a.jcc(Cond::E, signed);
        a.load(W64, Rax, Mem::Base(Rsp, sign_a));
        a.alu_rr(Alu::Xor, W64, Rax, Rbx);
        a.jcc(Cond::Ns, signed);
        for k in 0..N {
            a.load(W64, Rax, at(d, k));
            let op = if k == 0 { Alu::Sub } else { Alu::Sbb };
            a.alu_rm(op, W64, Rax, at(r, k));
            a.store(W64, at(r, k), Rax);
        }
        a.bind(signed);
        Self::finish(a, r, FRAME);
    }

    /// The magnitude divided by 10 until nothing is left, each remainder a
    /// digit, from the last: a word at a time from the top.
    fn emit_fmt(&self, a: &mut Asm) {
        const FRAME: u32 = 32;
        let (digit, unsigned) = (a.new_label(), a.new_label());
        a.bind(self.fmt);
        a.sub_rsp_imm32(FRAME);
        a.mov_rr(W64, Rdi, Rdx);
        a.load(W64, Rsi, Mem::Base(Rcx, 8 * (N - 1)));
        Self::copy(a, (Rcx, 0), (Rsp, 0));
        Self::magnitude(a, 0);
        a.mov_ri(W32, R11, 10);
        a.bind(digit);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        for k in (0..N).rev() {
            a.load(W64, Rax, at(0, k));
            a.div(W64, R11);
            a.store(W64, at(0, k), Rax);
        }
        a.alu_ri(Alu::Add, W32, Rdx, b'0' as i32);
        a.alu_ri(Alu::Sub, W64, Rdi, 1);
        a.store8(Mem::Base(Rdi, 0), Rdx);
        Self::or_words(a, 0, N);
        a.jcc(Cond::Ne, digit);
        a.test_rr(W64, Rsi, Rsi);
        a.jcc(Cond::Ns, unsigned);
        a.alu_ri(Alu::Sub, W64, Rdi, 1);
        a.mov_ri(W32, Rax, b'-' as i32);
        a.store8(Mem::Base(Rdi, 0), Rax);
        a.bind(unsigned);
        a.mov_rr(W64, Rax, Rdi);
        a.add_rsp_imm32(FRAME);
        a.ret();
    }

    /// The magnitude accumulated digit by digit, at most 2^255 throughout
    /// (or null at once, as on the VM), then signed: 2^255 only as the
    /// smallest number.
    fn emit_parse(&self, a: &mut Asm) {
        // The frame: the magnitude at 0, the result's address after it.
        const FRAME: u32 = 48;
        let result = 8 * N;
        let l = |a: &mut Asm| a.new_label();
        let (plus, digits, top, next, end, none, negative, store) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        a.bind(self.parse);
        a.sub_rsp_imm32(FRAME);
        a.store(W64, Mem::Base(Rsp, result), R8);
        a.mov_rr(W64, Rsi, Rdx);
        // rbx = 1 if negative; r9 = the next position; r10 = the first
        // digit's.
        a.alu_rr(Alu::Xor, W32, Rbx, Rbx);
        a.alu_rr(Alu::Xor, W32, R9, R9);
        a.test_rr(W64, Rsi, Rsi);
        a.jcc(Cond::E, none);
        a.load_u8(Rax, Mem::Base(Rcx, 0));
        a.cmp_ri(W32, Rax, b'-' as i32);
        a.jcc(Cond::Ne, plus);
        a.mov_ri(W32, Rbx, 1);
        a.mov_ri(W32, R9, 1);
        a.jmp(digits);
        a.bind(plus);
        a.cmp_ri(W32, Rax, b'+' as i32);
        a.jcc(Cond::Ne, digits);
        a.mov_ri(W32, R9, 1);
        a.bind(digits);
        a.mov_rr(W64, R10, R9);
        Self::zero(a, 0, N);
        a.mov_ri(W32, R8, 10);
        a.bind(top);
        a.cmp_rr(W64, R9, Rsi);
        a.jcc(Cond::Ae, end);
        a.mov_rr(W64, Rdi, Rcx);
        a.alu_rr(Alu::Add, W64, Rdi, R9);
        a.load_u8(Rdi, Mem::Base(Rdi, 0));
        a.alu_ri(Alu::Sub, W32, Rdi, b'0' as i32);
        a.cmp_ri(W32, Rdi, 9);
        a.jcc(Cond::A, end);
        // The magnitude times 10, plus the digit (r11 carries).
        a.mov_rr(W64, R11, Rdi);
        for k in 0..N {
            a.load(W64, Rax, at(0, k));
            a.mul(W64, R8);
            a.alu_rr(Alu::Add, W64, Rax, R11);
            a.alu_ri(Alu::Adc, W64, Rdx, 0);
            a.store(W64, at(0, k), Rax);
            a.mov_rr(W64, R11, Rdx);
        }
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::Ne, none);
        // Beyond 2^255: no 256-bit number.
        a.mov_ri64(Rax, i64::MIN);
        a.load(W64, Rdx, at(0, N - 1));
        a.cmp_rr(W64, Rdx, Rax);
        a.jcc(Cond::B, next);
        a.jcc(Cond::A, none);
        Self::or_words(a, 0, N - 1);
        a.jcc(Cond::Ne, none);
        a.bind(next);
        a.alu_ri(Alu::Add, W64, R9, 1);
        a.jmp(top);
        a.bind(end);
        a.cmp_rr(W64, R9, R10);
        a.jcc(Cond::E, none);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::Ne, negative);
        // Positive: 2^255 itself doesn't fit.
        a.load(W64, Rax, at(0, N - 1));
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, none);
        a.jmp(store);
        a.bind(negative);
        Self::negate(a, 0);
        a.bind(store);
        a.load(W64, Rdi, Mem::Base(Rsp, result));
        Self::copy(a, (Rsp, 0), (Rdi, 0));
        a.mov_ri(W32, Rax, 1);
        a.add_rsp_imm32(FRAME);
        a.ret();
        a.bind(none);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.add_rsp_imm32(FRAME);
        a.ret();
    }

    /// As `wide_runtime`'s `float`: one that fits 64 bits is converted as
    /// a 64-bit one is (`cvtsi2sd`). Any other has its magnitude's top 64
    /// bits taken from its top word and the one below, a bit below them
    /// that is set kept in the lowest (sticky), so they round as the whole
    /// magnitude does; then halved, the lowest bit kept again, so the
    /// signed conversion takes it and rounds once; then scaled back by a
    /// power of two, exactly, and given its sign.
    fn emit_float(&self, a: &mut Asm) {
        use super::x86::{Sse, Xmm};
        const FRAME: u32 = 32;
        let l = |a: &mut Asm| a.new_label();
        let (wide, common, no_sticky, low, halve, positive, done) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        a.bind(self.float);
        a.load(W64, Rax, Mem::Base(Rcx, 0));
        a.shift_ri(Shift::Sar, W64, Rax, 63);
        for k in 1..N {
            a.alu_rm(Alu::Cmp, W64, Rax, Mem::Base(Rcx, 8 * k));
            a.jcc(Cond::Ne, wide);
        }
        a.load(W64, R8, Mem::Base(Rcx, 0));
        a.cvtsi2sd(Xmm(0), R8);
        a.movq_from_xmm(Rax, Xmm(0));
        a.ret();
        a.bind(wide);
        a.sub_rsp_imm32(FRAME);
        // r11's top bit: the sign; the magnitude at 0, at least 2^63.
        a.load(W64, R11, Mem::Base(Rcx, 8 * (N - 1)));
        Self::copy(a, (Rcx, 0), (Rsp, 0));
        Self::magnitude(a, 0);
        // The top word that isn't 0 (word k, k of 1 or more): r9 = it, r8
        // = the word below, r10 = the words below that or'ed, rdi = the
        // scale of the word below, 64 (k - 1).
        for k in (1..N).rev() {
            let next = a.new_label();
            a.load(W64, R9, at(0, k));
            a.test_rr(W64, R9, R9);
            a.jcc(Cond::E, next);
            a.load(W64, R8, at(0, k - 1));
            a.alu_rr(Alu::Xor, W32, R10, R10);
            for j in 0..k - 1 {
                a.alu_rm(Alu::Or, W64, R10, at(0, j));
            }
            a.mov_ri(W32, Rdi, 64 * (k - 1));
            a.jmp(common);
            a.bind(next);
        }
        a.jmp(low);
        // i = the top word's top bit: the top 64 bits are the word below
        // shifted right by i + 1 (two shifts, as one by 64 is none) under
        // the top word shifted left by 63 - i; the bits shifted out are the
        // word below's shifted left by 63 - i, then by 1, and the scale is
        // 2^(64 (k - 1) + i + 2).
        a.bind(common);
        a.bsr(W64, Rcx, R9);
        a.mov_rr(W64, Rsi, Rcx);
        a.mov_rr(W64, Rax, R8);
        a.shift_cl(Shift::Shr, W64, Rax);
        a.shift_ri(Shift::Shr, W64, Rax, 1);
        a.mov_rr(W64, Rdx, R8);
        a.mov_ri(W32, Rcx, 63);
        a.alu_rr(Alu::Sub, W32, Rcx, Rsi);
        a.shift_cl(Shift::Shl, W64, Rdx);
        a.shift_ri(Shift::Shl, W64, Rdx, 1);
        a.shift_cl(Shift::Shl, W64, R9);
        a.alu_rr(Alu::Or, W64, Rax, R9);
        a.alu_rr(Alu::Add, W64, Rsi, Rdi);
        a.alu_ri(Alu::Add, W64, Rsi, 2);
        a.alu_rr(Alu::Or, W64, Rdx, R10);
        a.jcc(Cond::E, no_sticky);
        a.alu_ri(Alu::Or, W64, Rax, 1);
        a.bind(no_sticky);
        a.jmp(halve);
        // Only the lowest word: it is the top 64 bits, scale 2^1.
        a.bind(low);
        a.load(W64, Rax, at(0, 0));
        a.mov_ri(W32, Rsi, 1);
        // Halved, its lowest bit kept: the rounding bit and the sticky
        // bits stay below the 53 kept.
        a.bind(halve);
        a.mov_rr(W64, Rdx, Rax);
        a.alu_ri(Alu::And, W64, Rdx, 1);
        a.shift_ri(Shift::Shr, W64, Rax, 1);
        a.alu_rr(Alu::Or, W64, Rax, Rdx);
        a.cvtsi2sd(Xmm(0), Rax);
        // Times 2^scale, exactly: (scale + 1023) << 52 is that float.
        a.mov_rr(W64, Rax, Rsi);
        a.alu_ri(Alu::Add, W64, Rax, 1023);
        a.shift_ri(Shift::Shl, W64, Rax, 52);
        a.movq_to_xmm(Xmm(1), Rax);
        a.sse(Sse::Mul, Xmm(0), Xmm(1));
        a.movq_from_xmm(Rax, Xmm(0));
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::Ns, positive);
        a.mov_ri64(Rcx, i64::MIN);
        a.alu_rr(Alu::Xor, W64, Rax, Rcx);
        a.bind(positive);
        a.bind(done);
        a.add_rsp_imm32(FRAME);
        a.ret();
    }

    /// A conversion exact inside, as `semantics::huge::convert`: the
    /// product's magnitude in five words (four `mul`s), `add` added or
    /// taken away on the magnitude, which may change its sign; then five
    /// `div`s by `den`, a word at a time from the top; the quotient
    /// rounded on its magnitude by the remainder, and signed (`finish`).
    fn emit_convert(&self, a: &mut Asm) {
        // The frame: the product at 0 (five words), |x| at 48, the
        // result's address at 80.
        const FRAME: u32 = 96;
        let (p, x, result) = (0, 48, 80);
        let l = |a: &mut Asm| a.new_label();
        let (nonzero, opposite, added, big, rounded, away) = (l(a), l(a), l(a), l(a), l(a), l(a));
        let (toward_negative, toward_positive, nearest, overflow, positive_num) =
            (l(a), l(a), l(a), l(a), l(a));
        a.bind(self.convert);
        a.sub_rsp_imm32(FRAME);
        a.store(W64, Mem::Base(Rsp, result), R8);
        a.mov_rr(W64, Rsi, Rdx);
        // rbx's top bit: the product's sign.
        a.load(W64, Rbx, Mem::Base(Rcx, 8 * (N - 1)));
        a.load(W64, R11, Mem::Base(Rsi, 0));
        a.alu_rr(Alu::Xor, W64, Rbx, R11);
        Self::copy(a, (Rcx, 0), (Rsp, x));
        Self::magnitude(a, x);
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::Ns, positive_num);
        a.neg(W64, R11);
        a.bind(positive_num);
        a.alu_rr(Alu::Xor, W32, R10, R10);
        for k in 0..N {
            a.load(W64, Rax, at(x, k));
            a.mul(W64, R11);
            a.alu_rr(Alu::Add, W64, Rax, R10);
            a.alu_ri(Alu::Adc, W64, Rdx, 0);
            a.store(W64, at(p, k), Rax);
            a.mov_rr(W64, R10, Rdx);
        }
        a.store(W64, at(p, N), R10);
        // A product of 0 has no sign.
        Self::or_words(a, p, N + 1);
        a.jcc(Cond::Ne, nonzero);
        a.alu_rr(Alu::Xor, W32, Rbx, Rbx);
        a.bind(nonzero);
        // Plus `add`: its magnitude in rdx.
        a.load(W64, Rcx, Mem::Base(Rsi, 8));
        a.test_rr(W64, Rcx, Rcx);
        a.jcc(Cond::E, added);
        a.mov_rr(W64, Rdx, Rcx);
        let positive_add = a.new_label();
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::Ns, positive_add);
        a.neg(W64, Rdx);
        a.bind(positive_add);
        a.alu_rr(Alu::Xor, W64, Rcx, Rbx);
        a.jcc(Cond::S, opposite);
        for k in 0..=N {
            a.load(W64, Rax, at(p, k));
            if k == 0 {
                a.alu_rr(Alu::Add, W64, Rax, Rdx);
            } else {
                a.alu_ri(Alu::Adc, W64, Rax, 0);
            }
            a.store(W64, at(p, k), Rax);
        }
        a.jmp(added);
        // The other sign: the smaller magnitude from the larger.
        a.bind(opposite);
        Self::or_words(a, p + 8, N);
        a.jcc(Cond::Ne, big);
        a.load(W64, Rax, at(p, 0));
        a.cmp_rr(W64, Rax, Rdx);
        a.jcc(Cond::Ae, big);
        a.alu_rr(Alu::Sub, W64, Rdx, Rax);
        a.store(W64, at(p, 0), Rdx);
        a.not(W64, Rbx);
        a.jmp(added);
        a.bind(big);
        for k in 0..=N {
            a.load(W64, Rax, at(p, k));
            if k == 0 {
                a.alu_rr(Alu::Sub, W64, Rax, Rdx);
            } else {
                a.alu_ri(Alu::Sbb, W64, Rax, 0);
            }
            a.store(W64, at(p, k), Rax);
        }
        a.bind(added);
        // Divided by `den`, a word at a time: each remainder is below
        // `den`, so each quotient word fits.
        a.load(W64, Rcx, Mem::Base(Rsi, 16));
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        for k in (0..=N).rev() {
            a.load(W64, Rax, at(p, k));
            a.div(W64, Rcx);
            a.store(W64, at(p, k), Rax);
        }
        a.load(W64, Rax, at(p, N));
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, overflow);
        // Rounded by the remainder (rdx), as the division code says.
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::E, rounded);
        a.load(W64, Rax, Mem::Base(Rsi, 24));
        a.cmp_ri(W32, Rax, 3);
        a.jcc(Cond::E, away);
        a.cmp_ri(W32, Rax, 1);
        a.jcc(Cond::E, toward_negative);
        a.cmp_ri(W32, Rax, 2);
        a.jcc(Cond::E, toward_positive);
        a.cmp_ri(W32, Rax, 4);
        a.jcc(Cond::E, nearest);
        a.jmp(rounded);
        a.bind(toward_negative);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::S, away);
        a.jmp(rounded);
        a.bind(toward_positive);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::Ns, away);
        a.jmp(rounded);
        // The remainder against what is left of `den`: a tie goes to the
        // even quotient.
        a.bind(nearest);
        a.mov_rr(W64, Rax, Rcx);
        a.alu_rr(Alu::Sub, W64, Rax, Rdx);
        a.cmp_rr(W64, Rdx, Rax);
        a.jcc(Cond::B, rounded);
        a.jcc(Cond::A, away);
        a.load(W64, Rax, at(p, 0));
        a.test_ri(W32, Rax, 1);
        a.jcc(Cond::E, rounded);
        a.bind(away);
        Self::increment(a, p);
        a.jcc(Cond::B, overflow);
        a.bind(rounded);
        a.load(W64, Rdi, Mem::Base(Rsp, result));
        Self::finish(a, p, FRAME);
        a.bind(overflow);
        a.mov_ri(W32, Rax, 1);
        a.add_rsp_imm32(FRAME);
        a.ret();
    }
}
