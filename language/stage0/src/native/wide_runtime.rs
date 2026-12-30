//! Runtime routines for 128-bit whole numbers (LN-1403), written with
//! the encoder: multiplication and division with their overflow, every
//! rounding of a quotient, `rem` and `mod`, a unit conversion exact in 256
//! bits (LN-1574), a fixed-point product converted, exact in 320 bits
//! (LN-1746), the nearest float (LN-1575), decimal text (a
//! fixed-point value's too, LN-1573), and parsing. Each works on numbers
//! in memory, a value's low word then its high word (two's complement, as
//! `i128` is held on x86-64), so the generated code passes addresses; a
//! sum, a difference, a negation, a comparison, and a product or quotient
//! of numbers within 64 bits are short enough to be written inline
//! (`codegen/wide.rs`, LN-1577).
//!
//! The semantics are `semantics::wide`, which the VM runs: every result
//! must fit 128 bits, or the operation stops (L1009); a divisor of zero
//! stops (L1002). The routines are emitted only when a program uses a
//! 128-bit number, so other programs stay as they were, and follow the
//! runtime's convention (`runtime.rs`): arguments in rcx, rdx, r8, r9; any
//! register may change but rsp, rbp, and r12 to r15, which hold generated
//! code's locals and are saved here when used. Each is a leaf.

use super::pe::Image;
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Symbol, Width};

use Reg::*;
use Width::*;

/// Room for a 128-bit number's text: a sign and 39 digits.
pub(super) const TEXT: i32 = 48;

/// The code of each division a call of `div` asks for (in r9): a quotient
/// below 5, by its rounding; then `rem`, then `mod`.
pub(super) fn division_code(op: crate::ast::BinOp) -> i32 {
    use crate::ast::{BinOp, Rounding};
    match op {
        BinOp::Div(Rounding::Exact | Rounding::TowardZero) => 0,
        BinOp::Div(Rounding::TowardNegative) => 1,
        BinOp::Div(Rounding::TowardPositive) => 2,
        BinOp::Div(Rounding::AwayFromZero) => 3,
        BinOp::Div(Rounding::NearestEven) => 4,
        BinOp::Rem => 5,
        _ => 6,
    }
}

/// Labels of the routines, and the text buffer once a program uses them.
pub struct WideRuntime {
    /// `mul(rcx = &a, rdx = &b, r8 = &result) -> rax = 0, or 1 when the
    /// product doesn't fit 128 bits` (the result is then unwritten).
    pub mul: Label,
    /// `div(rcx = &a, rdx = &b, r8 = &result, r9 = division_code) -> rax =
    /// 0, 1 when the quotient doesn't fit (only `MIN / -1`), or 2 for a
    /// divisor of 0`.
    pub div: Label,
    /// `fmt(rcx = &a, rdx = end of buffer) -> rax = first character`: its
    /// decimal text, written backwards.
    pub fmt: Label,
    /// `parse(rcx = text, rdx = length, r8 = &result) -> rax = 1 (a
    /// number, written to the result) or 0 (no digits, or digits beyond
    /// 128 bits: null)`: an optional sign and the digits after it, as
    /// `collections::parse_wide`.
    pub parse: Label,
    /// `float(rcx = &a, rdx = 1 for binary32, else 0) -> rax`: the float
    /// nearest `a`, ties to even, rounded once (LN-1575); a binary32 one
    /// held widened to binary64, as `codegen/floats.rs` holds it.
    pub float: Label,
    /// `convert(rcx = &x, rdx = &[num, add, den, division_code], r8 =
    /// &result) -> rax = 0, or 1 when the result doesn't fit 128 bits`: a
    /// unit conversion `(x * num + add) / den`, exact inside (LN-1574).
    pub convert: Label,
    /// `product_convert(rcx = &a, rdx = &[num, add, den, division_code],
    /// r8 = &result, r9 = &b) -> rax = 0, or 1 when the result doesn't
    /// fit 128 bits`: a fixed-point product converted, `(a * b * num +
    /// add) / den`, exact inside (LN-1746, `semantics::product_convert`).
    pub product_convert: Label,
    /// `fmt_fixed(rcx = &a, rdx = destination, r8 = N of the delta 1/N,
    /// r10 = its places) -> rax = one past the last character`: a 128-bit
    /// fixed-point value's exact decimal, written forwards, as
    /// `fixed::show` (LN-1573).
    pub fmt_fixed: Label,
    /// The text buffer, made on first use, which also marks them used.
    text: Option<Symbol>,
}

impl WideRuntime {
    /// The labels; bound by [`WideRuntime::emit`] if a program uses them.
    pub fn new(a: &mut Asm) -> WideRuntime {
        WideRuntime {
            mul: a.new_label(),
            div: a.new_label(),
            fmt: a.new_label(),
            parse: a.new_label(),
            float: a.new_label(),
            convert: a.new_label(),
            product_convert: a.new_label(),
            fmt_fixed: a.new_label(),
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
            (self.mul, "wide_mul"),
            (self.div, "wide_div"),
            (self.fmt, "wide_fmt"),
            (self.parse, "wide_parse"),
            (self.float, "wide_float"),
            (self.convert, "wide_convert"),
            (self.product_convert, "wide_product_convert"),
            (self.fmt_fixed, "wide_fmt_fixed"),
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
        self.emit_product_convert(a);
        self.emit_fmt_fixed(a);
    }

    /// As the 64-bit `fmt_fixed`: a sign, the magnitude's whole part (it
    /// divided by N, a word at a time), its digits counted on a copy and
    /// then written backwards, then a point and each place, the
    /// remainder times 10 divided by N (below 10^19, one digit each).
    fn emit_fmt_fixed(&self, a: &mut Asm) {
        let l = |a: &mut Asm| a.new_label();
        let (positive, count, whole, fraction, done) = (l(a), l(a), l(a), l(a), l(a));
        a.bind(self.fmt_fixed);
        a.mov_rr(W64, R11, Rdx);
        a.load(W64, Rsi, Mem::Base(Rcx, 0));
        a.load(W64, Rdi, Mem::Base(Rcx, 8));
        a.test_rr(W64, Rdi, Rdi);
        a.jcc(Cond::Ns, positive);
        a.mov_ri(W32, Rcx, b'-' as i32);
        a.store8(Mem::Base(R11, 0), Rcx);
        a.alu_ri(Alu::Add, W64, R11, 1);
        Self::negate(a, Rsi, Rdi);
        a.bind(positive);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.mov_rr(W64, Rax, Rdi);
        a.div(W64, R8);
        a.mov_rr(W64, Rdi, Rax);
        a.mov_rr(W64, Rax, Rsi);
        a.div(W64, R8);
        a.mov_rr(W64, Rsi, Rax);
        a.push(Rdx);
        a.push(R8);
        a.push(R10);
        a.mov_ri(W32, Rcx, 10);
        // r10 = how many digits the whole part has, from a copy in r8:r9.
        a.mov_rr(W64, R8, Rdi);
        a.mov_rr(W64, R9, Rsi);
        a.alu_rr(Alu::Xor, W32, R10, R10);
        a.bind(count);
        a.alu_ri(Alu::Add, W64, R10, 1);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.mov_rr(W64, Rax, R8);
        a.div(W64, Rcx);
        a.mov_rr(W64, R8, Rax);
        a.mov_rr(W64, Rax, R9);
        a.div(W64, Rcx);
        a.mov_rr(W64, R9, Rax);
        a.alu_rr(Alu::Or, W64, Rax, R8);
        a.jcc(Cond::Ne, count);
        a.alu_rr(Alu::Add, W64, R11, R10);
        a.mov_rr(W64, R8, R11);
        a.bind(whole);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.mov_rr(W64, Rax, Rdi);
        a.div(W64, Rcx);
        a.mov_rr(W64, Rdi, Rax);
        a.mov_rr(W64, Rax, Rsi);
        a.div(W64, Rcx);
        a.mov_rr(W64, Rsi, Rax);
        a.alu_ri(Alu::Add, W32, Rdx, b'0' as i32);
        a.alu_ri(Alu::Sub, W64, R8, 1);
        a.store8(Mem::Base(R8, 0), Rdx);
        a.alu_rr(Alu::Or, W64, Rax, Rdi);
        a.jcc(Cond::Ne, whole);
        a.pop(R10);
        a.pop(R8);
        a.pop(R9);
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::E, done);
        a.mov_ri(W32, Rdx, b'.' as i32);
        a.store8(Mem::Base(R11, 0), Rdx);
        a.alu_ri(Alu::Add, W64, R11, 1);
        a.bind(fraction);
        a.mov_rr(W64, Rax, R9);
        a.mul(W64, Rcx);
        a.div(W64, R8);
        a.mov_rr(W64, R9, Rdx);
        a.alu_ri(Alu::Add, W32, Rax, b'0' as i32);
        a.store8(Mem::Base(R11, 0), Rax);
        a.alu_ri(Alu::Add, W64, R11, 1);
        a.alu_ri(Alu::Sub, W64, R10, 1);
        a.jcc(Cond::Ne, fraction);
        a.bind(done);
        a.mov_rr(W64, Rax, R11);
        a.ret();
    }

    /// A conversion exact inside, as `semantics::wide::convert`: the
    /// product's magnitude in 192 bits (`mul` twice), `add` added or
    /// taken away on the magnitude, which may change its sign; then three
    /// `div`s by `den`, a word at a time from the top; the quotient
    /// rounded on its magnitude by the remainder, and signed. It must fit
    /// 128 bits: below 2^127, or at most 2^127 when negative.
    fn emit_convert(&self, a: &mut Asm) {
        let l = |a: &mut Asm| a.new_label();
        let (nonzero, opposite, same_done, big, added, away, rounded) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        let (toward_negative, toward_positive, nearest, negative, store, overflow, positive_num) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        a.bind(self.convert);
        a.mov_rr(W64, Rdi, R8);
        a.mov_rr(W64, Rsi, Rdx);
        a.load(W64, R9, Mem::Base(Rcx, 0));
        a.load(W64, R10, Mem::Base(Rcx, 8));
        a.load(W64, R11, Mem::Base(Rsi, 0));
        // rbx's top bit: the product's sign.
        a.mov_rr(W64, Rbx, R10);
        a.alu_rr(Alu::Xor, W64, Rbx, R11);
        Self::magnitude(a, R9, R10);
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::Ns, positive_num);
        a.neg(W64, R11);
        a.bind(positive_num);
        // The product's magnitude in r11:r10:r8.
        a.mov_rr(W64, Rax, R9);
        a.mul(W64, R11);
        a.mov_rr(W64, R8, Rax);
        a.mov_rr(W64, Rcx, Rdx);
        a.mov_rr(W64, Rax, R10);
        a.mul(W64, R11);
        a.alu_rr(Alu::Add, W64, Rax, Rcx);
        a.alu_ri(Alu::Adc, W64, Rdx, 0);
        a.mov_rr(W64, R10, Rax);
        a.mov_rr(W64, R11, Rdx);
        // A product of 0 has no sign.
        a.mov_rr(W64, Rax, R8);
        a.alu_rr(Alu::Or, W64, Rax, R10);
        a.alu_rr(Alu::Or, W64, Rax, R11);
        a.jcc(Cond::Ne, nonzero);
        a.alu_rr(Alu::Xor, W32, Rbx, Rbx);
        a.bind(nonzero);
        // Plus `add`: its magnitude in rax.
        a.load(W64, Rcx, Mem::Base(Rsi, 8));
        a.test_rr(W64, Rcx, Rcx);
        a.jcc(Cond::E, added);
        a.mov_rr(W64, Rax, Rcx);
        Self::magnitude64(a, Rax);
        a.alu_rr(Alu::Xor, W64, Rcx, Rbx);
        a.jcc(Cond::S, opposite);
        a.alu_rr(Alu::Add, W64, R8, Rax);
        a.alu_ri(Alu::Adc, W64, R10, 0);
        a.alu_ri(Alu::Adc, W64, R11, 0);
        a.jmp(same_done);
        // The other sign: the smaller magnitude from the larger.
        a.bind(opposite);
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::Ne, big);
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::Ne, big);
        a.cmp_rr(W64, R8, Rax);
        a.jcc(Cond::Ae, big);
        a.alu_rr(Alu::Sub, W64, Rax, R8);
        a.mov_rr(W64, R8, Rax);
        a.not(W64, Rbx);
        a.jmp(same_done);
        a.bind(big);
        a.alu_rr(Alu::Sub, W64, R8, Rax);
        a.alu_ri(Alu::Sbb, W64, R10, 0);
        a.alu_ri(Alu::Sbb, W64, R11, 0);
        a.bind(same_done);
        a.bind(added);
        // Divided by `den`, a word at a time: each remainder is below
        // `den`, so each quotient word fits.
        a.load(W64, Rcx, Mem::Base(Rsi, 16));
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.mov_rr(W64, Rax, R11);
        a.div(W64, Rcx);
        a.mov_rr(W64, R11, Rax);
        a.mov_rr(W64, Rax, R10);
        a.div(W64, Rcx);
        a.mov_rr(W64, R10, Rax);
        a.mov_rr(W64, Rax, R8);
        a.div(W64, Rcx);
        a.mov_rr(W64, R8, Rax);
        a.test_rr(W64, R11, R11);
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
        a.test_ri(W32, R8, 1);
        a.jcc(Cond::E, rounded);
        a.bind(away);
        a.alu_ri(Alu::Add, W64, R8, 1);
        a.alu_ri(Alu::Adc, W64, R10, 0);
        a.jcc(Cond::B, overflow);
        a.bind(rounded);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::S, negative);
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::S, overflow);
        a.jmp(store);
        a.bind(negative);
        a.mov_rr(W64, Rax, R8);
        a.alu_rr(Alu::Or, W64, Rax, R10);
        a.jcc(Cond::E, store);
        Self::negate(a, R8, R10);
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::Ns, overflow);
        a.bind(store);
        a.store(W64, Mem::Base(Rdi, 0), R8);
        a.store(W64, Mem::Base(Rdi, 8), R10);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.ret();
        a.bind(overflow);
        a.mov_ri(W32, Rax, 1);
        a.ret();
    }

    /// As `semantics::product_convert`: the operands' magnitudes, their
    /// product in four words (four `mul`s), times the factor's magnitude
    /// in five; `add` added or taken away on the magnitude, which may
    /// change its sign; then five `div`s by `den`, a word at a time from
    /// the top; the quotient rounded on its magnitude by the remainder,
    /// and signed. It must fit 128 bits: below 2^127, or at most 2^127
    /// when negative. The sign and the two addresses wait on the stack.
    fn emit_product_convert(&self, a: &mut Asm) {
        let l = |a: &mut Asm| a.new_label();
        let (nonzero, opposite, big, added, away, rounded) = (l(a), l(a), l(a), l(a), l(a), l(a));
        let (toward_negative, toward_positive, nearest, negative, store, overflow) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        a.bind(self.product_convert);
        a.push(R8);
        a.push(Rdx);
        a.load(W64, R8, Mem::Base(Rcx, 0));
        a.load(W64, R10, Mem::Base(Rcx, 8));
        a.load(W64, R11, Mem::Base(R9, 0));
        a.load(W64, Rcx, Mem::Base(R9, 8));
        // The sign's top bit: a's, b's and the factor's together.
        a.mov_rr(W64, Rbx, R10);
        a.alu_rr(Alu::Xor, W64, Rbx, Rcx);
        a.load(W64, Rax, Mem::Base(Rdx, 0));
        a.alu_rr(Alu::Xor, W64, Rbx, Rax);
        a.push(Rbx);
        // [rsp] the sign, [rsp + 8] the factors, [rsp + 16] the result.
        Self::magnitude(a, R8, R10);
        Self::magnitude(a, R11, Rcx);
        // |a| * |b| in rbx:r9:rdi:rsi.
        a.mov_rr(W64, Rax, R8);
        a.mul(W64, R11);
        a.mov_rr(W64, Rsi, Rax);
        a.mov_rr(W64, Rdi, Rdx);
        a.mov_rr(W64, Rax, R8);
        a.mul(W64, Rcx);
        a.alu_rr(Alu::Add, W64, Rdi, Rax);
        a.alu_ri(Alu::Adc, W64, Rdx, 0);
        a.mov_rr(W64, R9, Rdx);
        a.alu_rr(Alu::Xor, W32, Rbx, Rbx);
        a.mov_rr(W64, Rax, R10);
        a.mul(W64, R11);
        a.alu_rr(Alu::Add, W64, Rdi, Rax);
        a.alu_rr(Alu::Adc, W64, R9, Rdx);
        a.alu_ri(Alu::Adc, W64, Rbx, 0);
        a.mov_rr(W64, Rax, R10);
        a.mul(W64, Rcx);
        a.alu_rr(Alu::Add, W64, R9, Rax);
        a.alu_rr(Alu::Adc, W64, Rbx, Rdx);
        // Times |num|: r10:rbx:r9:rdi:rsi.
        a.load(W64, Rcx, Mem::Base(Rsp, 8));
        a.load(W64, R11, Mem::Base(Rcx, 0));
        Self::magnitude64(a, R11);
        a.mov_rr(W64, Rax, Rsi);
        a.mul(W64, R11);
        a.mov_rr(W64, Rsi, Rax);
        a.mov_rr(W64, R8, Rdx);
        for word in [Rdi, R9, Rbx] {
            a.mov_rr(W64, Rax, word);
            a.mul(W64, R11);
            a.alu_rr(Alu::Add, W64, Rax, R8);
            a.alu_ri(Alu::Adc, W64, Rdx, 0);
            a.mov_rr(W64, word, Rax);
            a.mov_rr(W64, R8, Rdx);
        }
        a.mov_rr(W64, R10, R8);
        // r11's top bit: the sign; a product of 0 has none.
        a.load(W64, R11, Mem::Base(Rsp, 0));
        a.mov_rr(W64, Rax, Rsi);
        for word in [Rdi, R9, Rbx, R10] {
            a.alu_rr(Alu::Or, W64, Rax, word);
        }
        a.jcc(Cond::Ne, nonzero);
        a.alu_rr(Alu::Xor, W32, R11, R11);
        a.bind(nonzero);
        // Plus `add`: its magnitude in rax.
        a.load(W64, R8, Mem::Base(Rcx, 8));
        a.test_rr(W64, R8, R8);
        a.jcc(Cond::E, added);
        a.mov_rr(W64, Rax, R8);
        Self::magnitude64(a, Rax);
        a.alu_rr(Alu::Xor, W64, R8, R11);
        a.jcc(Cond::S, opposite);
        a.alu_rr(Alu::Add, W64, Rsi, Rax);
        for word in [Rdi, R9, Rbx, R10] {
            a.alu_ri(Alu::Adc, W64, word, 0);
        }
        a.jmp(added);
        // The other sign: the smaller magnitude from the larger.
        a.bind(opposite);
        for word in [Rdi, R9, Rbx, R10] {
            a.test_rr(W64, word, word);
            a.jcc(Cond::Ne, big);
        }
        a.cmp_rr(W64, Rsi, Rax);
        a.jcc(Cond::Ae, big);
        a.alu_rr(Alu::Sub, W64, Rax, Rsi);
        a.mov_rr(W64, Rsi, Rax);
        a.not(W64, R11);
        a.jmp(added);
        a.bind(big);
        a.alu_rr(Alu::Sub, W64, Rsi, Rax);
        for word in [Rdi, R9, Rbx, R10] {
            a.alu_ri(Alu::Sbb, W64, word, 0);
        }
        a.bind(added);
        // Divided by `den`, a word at a time: each remainder is below
        // `den`, so each quotient word fits.
        a.load(W64, R8, Mem::Base(Rsp, 8));
        a.load(W64, Rcx, Mem::Base(R8, 16));
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        for word in [R10, Rbx, R9, Rdi, Rsi] {
            a.mov_rr(W64, Rax, word);
            a.div(W64, Rcx);
            a.mov_rr(W64, word, Rax);
        }
        a.alu_rr(Alu::Or, W64, R10, Rbx);
        a.alu_rr(Alu::Or, W64, R10, R9);
        a.jcc(Cond::Ne, overflow);
        // Rounded by the remainder (rdx), as the division code says.
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::E, rounded);
        a.load(W64, Rax, Mem::Base(R8, 24));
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
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::S, away);
        a.jmp(rounded);
        a.bind(toward_positive);
        a.test_rr(W64, R11, R11);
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
        a.test_ri(W32, Rsi, 1);
        a.jcc(Cond::E, rounded);
        a.bind(away);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.alu_ri(Alu::Adc, W64, Rdi, 0);
        a.jcc(Cond::B, overflow);
        a.bind(rounded);
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::S, negative);
        a.test_rr(W64, Rdi, Rdi);
        a.jcc(Cond::S, overflow);
        a.jmp(store);
        a.bind(negative);
        a.mov_rr(W64, Rax, Rsi);
        a.alu_rr(Alu::Or, W64, Rax, Rdi);
        a.jcc(Cond::E, store);
        Self::negate(a, Rsi, Rdi);
        a.test_rr(W64, Rdi, Rdi);
        a.jcc(Cond::Ns, overflow);
        a.bind(store);
        a.load(W64, R8, Mem::Base(Rsp, 16));
        a.store(W64, Mem::Base(R8, 0), Rsi);
        a.store(W64, Mem::Base(R8, 8), Rdi);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.alu_ri(Alu::Add, W64, Rsp, 24);
        a.ret();
        a.bind(overflow);
        a.mov_ri(W32, Rax, 1);
        a.alu_ri(Alu::Add, W64, Rsp, 24);
        a.ret();
    }

    /// The magnitude of the 64-bit number in `r`, unsigned (2^63 for the
    /// smallest).
    fn magnitude64(a: &mut Asm, r: Reg) {
        let positive = a.new_label();
        a.test_rr(W64, r, r);
        a.jcc(Cond::Ns, positive);
        a.neg(W64, r);
        a.bind(positive);
    }

    /// One that fits 64 bits is converted as a 64-bit one is
    /// (`cvtsi2sd`). Any other has its magnitude's top 64 bits taken, a
    /// bit below them that is set kept in the lowest (sticky), so they
    /// round as the whole magnitude does; then halved, the lowest bit kept
    /// again, so the signed conversion takes it and rounds once; then
    /// scaled back by a power of two, exactly, and given its sign.
    fn emit_float(&self, a: &mut Asm) {
        use super::x86::{Shift, Sse, Xmm};
        let (wide, top, no_sticky, single, scale, positive, done, single_narrow) = (
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
        );
        a.bind(self.float);
        a.load(W64, R8, Mem::Base(Rcx, 0));
        a.load(W64, R9, Mem::Base(Rcx, 8));
        a.mov_rr(W64, R10, Rdx);
        a.mov_rr(W64, Rax, R8);
        a.shift_ri(Shift::Sar, W64, Rax, 63);
        a.cmp_rr(W64, Rax, R9);
        a.jcc(Cond::Ne, wide);
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::Ne, single_narrow);
        a.cvtsi2sd(Xmm(0), R8);
        a.jmp(done);
        a.bind(single_narrow);
        a.cvtsi2ss(Xmm(0), R8);
        a.cvtss2sd(Xmm(0), Xmm(0));
        a.jmp(done);
        a.bind(wide);
        // r11's top bit: the sign; r9:r8 the magnitude, at least 2^63.
        a.mov_rr(W64, R11, R9);
        Self::magnitude(a, R8, R9);
        // A high word of 0: the low word is the top 64 bits, scale 2^1.
        a.mov_rr(W64, Rax, R8);
        a.mov_ri(W32, Rsi, 1);
        a.test_rr(W64, R9, R9);
        a.jcc(Cond::E, top);
        // i = the high word's top bit: the top 64 bits are the magnitude
        // shifted right by i + 1 (two shifts, as one by 64 is none), the
        // bits shifted out are the low word's shifted left by 63 - i, then
        // by 1, and the scale is 2^(i + 2).
        a.bsr(W64, Rcx, R9);
        a.mov_rr(W64, Rsi, Rcx);
        a.shift_cl(Shift::Shr, W64, Rax);
        a.shift_ri(Shift::Shr, W64, Rax, 1);
        a.mov_rr(W64, Rdx, R8);
        a.mov_ri(W32, Rcx, 63);
        a.alu_rr(Alu::Sub, W32, Rcx, Rsi);
        a.shift_cl(Shift::Shl, W64, Rdx);
        a.shift_ri(Shift::Shl, W64, Rdx, 1);
        a.shift_cl(Shift::Shl, W64, R9);
        a.alu_rr(Alu::Or, W64, Rax, R9);
        a.alu_ri(Alu::Add, W64, Rsi, 2);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::E, no_sticky);
        a.alu_ri(Alu::Or, W64, Rax, 1);
        a.bind(no_sticky);
        a.bind(top);
        // Halved, its lowest bit kept: the rounding bit and the sticky
        // bits stay below the 53 (or 24) kept.
        a.mov_rr(W64, Rdx, Rax);
        a.alu_ri(Alu::And, W64, Rdx, 1);
        a.shift_ri(Shift::Shr, W64, Rax, 1);
        a.alu_rr(Alu::Or, W64, Rax, Rdx);
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::Ne, single);
        a.cvtsi2sd(Xmm(0), Rax);
        a.jmp(scale);
        a.bind(single);
        a.cvtsi2ss(Xmm(0), Rax);
        a.cvtss2sd(Xmm(0), Xmm(0));
        a.bind(scale);
        // Times 2^scale, exactly: (scale + 1023) << 52 is that float.
        a.mov_rr(W64, Rax, Rsi);
        a.alu_ri(Alu::Add, W64, Rax, 1023);
        a.shift_ri(Shift::Shl, W64, Rax, 52);
        a.movq_to_xmm(Xmm(1), Rax);
        a.sse(Sse::Mul, Xmm(0), Xmm(1));
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::Ns, positive);
        a.movq_from_xmm(Rax, Xmm(0));
        a.mov_ri64(Rcx, i64::MIN);
        a.alu_rr(Alu::Xor, W64, Rax, Rcx);
        a.ret();
        a.bind(positive);
        a.bind(done);
        a.movq_from_xmm(Rax, Xmm(0));
        a.ret();
    }

    /// The magnitude of the two-word number `hi:lo` in place (2^127 for
    /// the smallest, unsigned).
    fn magnitude(a: &mut Asm, lo: Reg, hi: Reg) {
        let positive = a.new_label();
        a.test_rr(W64, hi, hi);
        a.jcc(Cond::Ns, positive);
        Self::negate(a, lo, hi);
        a.bind(positive);
    }

    /// `hi:lo = -(hi:lo)`, modulo 2^128.
    fn negate(a: &mut Asm, lo: Reg, hi: Reg) {
        a.neg(W64, lo);
        a.alu_ri(Alu::Adc, W64, hi, 0);
        a.neg(W64, hi);
    }

    /// The product's magnitude from the operands', one of them below 2^64,
    /// then its sign: it must be below 2^127, or at most 2^127 when
    /// negative.
    fn emit_mul(&self, a: &mut Asm) {
        let (small, overflow, negative, store) =
            (a.new_label(), a.new_label(), a.new_label(), a.new_label());
        a.bind(self.mul);
        a.mov_rr(W64, Rdi, R8);
        a.load(W64, R9, Mem::Base(Rcx, 0));
        a.load(W64, R10, Mem::Base(Rcx, 8));
        a.load(W64, R11, Mem::Base(Rdx, 0));
        a.load(W64, Rsi, Mem::Base(Rdx, 8));
        // rbx's top bit: the product's sign.
        a.mov_rr(W64, Rbx, R10);
        a.alu_rr(Alu::Xor, W64, Rbx, Rsi);
        Self::magnitude(a, R9, R10);
        Self::magnitude(a, R11, Rsi);
        // r9 the magnitude below 2^64; the other r11 + rsi·2^64.
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::E, small);
        a.test_rr(W64, Rsi, Rsi);
        a.jcc(Cond::Ne, overflow);
        a.mov_rr(W64, Rax, R9);
        a.mov_rr(W64, R9, R11);
        a.mov_rr(W64, R11, Rax);
        a.mov_rr(W64, Rsi, R10);
        a.bind(small);
        // r9·r11 into r8:rcx, then r9·rsi added to the high word.
        a.mov_rr(W64, Rax, R9);
        a.mul(W64, R11);
        a.mov_rr(W64, Rcx, Rax);
        a.mov_rr(W64, R8, Rdx);
        a.mov_rr(W64, Rax, R9);
        a.mul(W64, Rsi);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::Ne, overflow);
        a.alu_rr(Alu::Add, W64, R8, Rax);
        a.jcc(Cond::B, overflow);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::S, negative);
        // Positive: below 2^127.
        a.test_rr(W64, R8, R8);
        a.jcc(Cond::S, overflow);
        a.jmp(store);
        // Negative: at most 2^127, so its negation is negative, or 0.
        a.bind(negative);
        a.mov_rr(W64, Rax, Rcx);
        a.alu_rr(Alu::Or, W64, Rax, R8);
        a.jcc(Cond::E, store);
        Self::negate(a, Rcx, R8);
        a.test_rr(W64, R8, R8);
        a.jcc(Cond::Ns, overflow);
        a.bind(store);
        a.store(W64, Mem::Base(Rdi, 0), Rcx);
        a.store(W64, Mem::Base(Rdi, 8), R8);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.ret();
        a.bind(overflow);
        a.mov_ri(W32, Rax, 1);
        a.ret();
    }

    /// Shift and subtract, one bit of the dividend's magnitude at a time:
    /// the quotient's magnitude in rdx:rax, the remainder's in rdi:rbx;
    /// then the quotient rounded on its magnitude and signed, or the
    /// remainder signed (`rem`), or moved to the divisor's sign (`mod`).
    fn emit_div(&self, a: &mut Asm) {
        let l = |a: &mut Asm| a.new_label();
        let (zero, overflow, go, top, no_sub) = (l(a), l(a), l(a), l(a), l(a));
        let (remainder, not_negative, not_positive, nearest, step) = (l(a), l(a), l(a), l(a), l(a));
        let (signed, store, r_signed, b_positive) = (l(a), l(a), l(a), l(a));
        let pops = |a: &mut Asm| {
            a.pop(R15);
            a.pop(R14);
            a.pop(R13);
            a.pop(R12);
        };
        a.bind(self.div);
        a.push(R12);
        a.push(R13);
        a.push(R14);
        a.push(R15);
        // r12 = &result, r13 = the division's code.
        a.mov_rr(W64, R12, R8);
        a.mov_rr(W64, R13, R9);
        a.load(W64, R9, Mem::Base(Rcx, 0));
        a.load(W64, R10, Mem::Base(Rcx, 8));
        a.load(W64, R11, Mem::Base(Rdx, 0));
        a.load(W64, Rsi, Mem::Base(Rdx, 8));
        a.mov_rr(W64, Rax, R11);
        a.alu_rr(Alu::Or, W64, Rax, Rsi);
        a.jcc(Cond::E, zero);
        // MIN / -1 has no 128-bit quotient (its `rem` and `mod` are 0).
        a.cmp_ri(W64, R11, -1);
        a.jcc(Cond::Ne, go);
        a.cmp_ri(W64, Rsi, -1);
        a.jcc(Cond::Ne, go);
        a.test_rr(W64, R9, R9);
        a.jcc(Cond::Ne, go);
        a.mov_ri64(Rax, i64::MIN);
        a.cmp_rr(W64, R10, Rax);
        a.jcc(Cond::Ne, go);
        a.cmp_ri(W64, R13, 5);
        a.jcc(Cond::B, overflow);
        a.bind(go);
        // The signs: the divisor's high word at [rsp], the dividend's at
        // [rsp + 8].
        a.push(R10);
        a.push(Rsi);
        Self::magnitude(a, R9, R10);
        Self::magnitude(a, R11, Rsi);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.alu_rr(Alu::Xor, W32, Rbx, Rbx);
        a.alu_rr(Alu::Xor, W32, Rdi, Rdi);
        a.mov_ri(W32, Rcx, 128);
        a.bind(top);
        // The dividend's top bit into the remainder; the quotient up one.
        a.alu_rr(Alu::Add, W64, R9, R9);
        a.alu_rr(Alu::Adc, W64, R10, R10);
        a.alu_rr(Alu::Adc, W64, Rbx, Rbx);
        a.alu_rr(Alu::Adc, W64, Rdi, Rdi);
        a.alu_rr(Alu::Add, W64, Rax, Rax);
        a.alu_rr(Alu::Adc, W64, Rdx, Rdx);
        // The remainder less the divisor, kept if it doesn't borrow.
        a.mov_rr(W64, R14, Rbx);
        a.alu_rr(Alu::Sub, W64, R14, R11);
        a.mov_rr(W64, R15, Rdi);
        a.alu_rr(Alu::Sbb, W64, R15, Rsi);
        a.jcc(Cond::B, no_sub);
        a.mov_rr(W64, Rbx, R14);
        a.mov_rr(W64, Rdi, R15);
        a.alu_ri(Alu::Or, W64, Rax, 1);
        a.bind(no_sub);
        a.alu_ri(Alu::Sub, W32, Rcx, 1);
        a.jcc(Cond::Ne, top);
        // r15 = the divisor's high word, r14 = the dividend's.
        a.pop(R15);
        a.pop(R14);
        a.cmp_ri(W64, R13, 5);
        a.jcc(Cond::Ae, remainder);
        // A quotient: r10's top bit is its sign.
        a.mov_rr(W64, R10, R14);
        a.alu_rr(Alu::Xor, W64, R10, R15);
        a.mov_rr(W64, R8, Rbx);
        a.alu_rr(Alu::Or, W64, R8, Rdi);
        a.jcc(Cond::E, signed);
        // A remainder: one step away from zero, by the rounding.
        a.cmp_ri(W64, R13, 0);
        a.jcc(Cond::E, signed);
        a.cmp_ri(W64, R13, 3);
        a.jcc(Cond::E, step);
        a.cmp_ri(W64, R13, 1);
        a.jcc(Cond::Ne, not_negative);
        // Toward negative: a step for a negative quotient.
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::S, step);
        a.jmp(signed);
        a.bind(not_negative);
        a.cmp_ri(W64, R13, 2);
        a.jcc(Cond::Ne, nearest);
        // Toward positive: a step for a positive one.
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::Ns, step);
        a.jmp(signed);
        a.bind(not_positive);
        a.bind(nearest);
        // Nearest, ties to even: the remainder against the divisor less
        // it (in r15:r14), unsigned.
        a.mov_rr(W64, R14, R11);
        a.alu_rr(Alu::Sub, W64, R14, Rbx);
        a.mov_rr(W64, R15, Rsi);
        a.alu_rr(Alu::Sbb, W64, R15, Rdi);
        a.cmp_rr(W64, Rdi, R15);
        a.jcc(Cond::A, step);
        a.jcc(Cond::B, signed);
        a.cmp_rr(W64, Rbx, R14);
        a.jcc(Cond::A, step);
        a.jcc(Cond::B, signed);
        a.test_ri(W32, Rax, 1);
        a.jcc(Cond::E, signed);
        a.bind(step);
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.alu_ri(Alu::Adc, W64, Rdx, 0);
        a.bind(signed);
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::Ns, store);
        Self::negate(a, Rax, Rdx);
        a.bind(store);
        a.store(W64, Mem::Base(R12, 0), Rax);
        a.store(W64, Mem::Base(R12, 8), Rdx);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        pops(a);
        a.ret();
        // `rem`: the remainder with the dividend's sign; `mod`: with the
        // divisor's, the divisor added when the signs differ.
        a.bind(remainder);
        a.mov_rr(W64, Rax, Rbx);
        a.mov_rr(W64, Rdx, Rdi);
        a.test_rr(W64, R14, R14);
        a.jcc(Cond::Ns, r_signed);
        Self::negate(a, Rax, Rdx);
        a.bind(r_signed);
        a.cmp_ri(W64, R13, 6);
        a.jcc(Cond::Ne, store);
        a.mov_rr(W64, R8, Rax);
        a.alu_rr(Alu::Or, W64, R8, Rdx);
        a.jcc(Cond::E, store);
        a.mov_rr(W64, R8, Rdx);
        a.alu_rr(Alu::Xor, W64, R8, R15);
        a.jcc(Cond::Ns, store);
        a.mov_rr(W64, R14, R11);
        a.mov_rr(W64, R8, Rsi);
        a.test_rr(W64, R15, R15);
        a.jcc(Cond::Ns, b_positive);
        Self::negate(a, R14, R8);
        a.bind(b_positive);
        a.alu_rr(Alu::Add, W64, Rax, R14);
        a.alu_rr(Alu::Adc, W64, Rdx, R8);
        a.jmp(store);
        a.bind(zero);
        a.mov_ri(W32, Rax, 2);
        pops(a);
        a.ret();
        a.bind(overflow);
        a.mov_ri(W32, Rax, 1);
        pops(a);
        a.ret();
    }

    /// The magnitude divided by 10 until nothing is left, each remainder a
    /// digit, from the last: the high word by 10, then the remainder and
    /// the low word.
    fn emit_fmt(&self, a: &mut Asm) {
        let (digit, unsigned) = (a.new_label(), a.new_label());
        a.bind(self.fmt);
        a.mov_rr(W64, Rdi, Rdx);
        a.load(W64, R9, Mem::Base(Rcx, 0));
        a.load(W64, R10, Mem::Base(Rcx, 8));
        a.mov_rr(W64, Rsi, R10);
        Self::magnitude(a, R9, R10);
        a.mov_ri(W32, R11, 10);
        a.bind(digit);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.mov_rr(W64, Rax, R10);
        a.div(W64, R11);
        a.mov_rr(W64, R10, Rax);
        a.mov_rr(W64, Rax, R9);
        a.div(W64, R11);
        a.mov_rr(W64, R9, Rax);
        a.alu_ri(Alu::Add, W32, Rdx, b'0' as i32);
        a.alu_ri(Alu::Sub, W64, Rdi, 1);
        a.store8(Mem::Base(Rdi, 0), Rdx);
        a.mov_rr(W64, Rax, R9);
        a.alu_rr(Alu::Or, W64, Rax, R10);
        a.jcc(Cond::Ne, digit);
        a.test_rr(W64, Rsi, Rsi);
        a.jcc(Cond::Ns, unsigned);
        a.alu_ri(Alu::Sub, W64, Rdi, 1);
        a.mov_ri(W32, Rax, b'-' as i32);
        a.store8(Mem::Base(Rdi, 0), Rax);
        a.bind(unsigned);
        a.mov_rr(W64, Rax, Rdi);
        a.ret();
    }

    /// The magnitude accumulated digit by digit, at most 2^127 throughout
    /// (or null at once, as on the VM), then signed: 2^127 only as the
    /// smallest number.
    fn emit_parse(&self, a: &mut Asm) {
        let l = |a: &mut Asm| a.new_label();
        let (plus, digits, top, next, end, none, negative, store) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        a.bind(self.parse);
        // The result's address at [rsp].
        a.push(R8);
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
        // The magnitude: r8 its high word, r11 its low.
        a.alu_rr(Alu::Xor, W32, R11, R11);
        a.alu_rr(Alu::Xor, W32, R8, R8);
        a.bind(top);
        a.cmp_rr(W64, R9, Rsi);
        a.jcc(Cond::Ae, end);
        a.mov_rr(W64, Rdi, Rcx);
        a.alu_rr(Alu::Add, W64, Rdi, R9);
        a.load_u8(Rdi, Mem::Base(Rdi, 0));
        a.alu_ri(Alu::Sub, W32, Rdi, b'0' as i32);
        a.cmp_ri(W32, Rdi, 9);
        a.jcc(Cond::A, end);
        // The magnitude · 10, plus the digit.
        a.mov_ri(W32, Rax, 10);
        a.mul(W64, R8);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::Ne, none);
        a.mov_rr(W64, R8, Rax);
        a.mov_ri(W32, Rax, 10);
        a.mul(W64, R11);
        a.mov_rr(W64, R11, Rax);
        a.alu_rr(Alu::Add, W64, R8, Rdx);
        a.jcc(Cond::B, none);
        a.alu_rr(Alu::Add, W64, R11, Rdi);
        a.alu_ri(Alu::Adc, W64, R8, 0);
        a.jcc(Cond::B, none);
        // Beyond 2^127: no 128-bit number.
        a.mov_ri64(Rax, i64::MIN);
        a.cmp_rr(W64, R8, Rax);
        a.jcc(Cond::B, next);
        a.jcc(Cond::A, none);
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::Ne, none);
        a.bind(next);
        a.alu_ri(Alu::Add, W64, R9, 1);
        a.jmp(top);
        a.bind(end);
        a.cmp_rr(W64, R9, R10);
        a.jcc(Cond::E, none);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::Ne, negative);
        // Positive: 2^127 itself doesn't fit.
        a.test_rr(W64, R8, R8);
        a.jcc(Cond::S, none);
        a.jmp(store);
        a.bind(negative);
        Self::negate(a, R11, R8);
        a.bind(store);
        a.pop(Rdi);
        a.store(W64, Mem::Base(Rdi, 0), R11);
        a.store(W64, Mem::Base(Rdi, 8), R8);
        a.mov_ri(W32, Rax, 1);
        a.ret();
        a.bind(none);
        a.pop(Rdi);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.ret();
    }
}
