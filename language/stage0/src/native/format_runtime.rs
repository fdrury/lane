//! Runtime routines for named formats in holes (LN-484): the steps of
//! `crate::formats`, which the VM runs, written with the encoder. A
//! value's raw text comes from `fmt_i64`, `fmt_f64` (`runtime.rs`), or the
//! two routines here for another base or a converted whole number; then
//! `apply` lays it out from the format's 16 bytes (`formats::Spec::bytes`):
//! rounds the decimal digits by the named method, fills with zeros,
//! groups, signs, and pads. No floating-point instruction and no library
//! is involved, so the text is the same on every target and the VM's.
//!
//! They are emitted only when a program uses a format, so other programs
//! stay as they were, and follow the runtime's convention (`runtime.rs`):
//! arguments in rcx, rdx, r8, r9; any register may change but rsp, rbp,
//! and r12 to r15, which hold generated code's locals and are saved.
//! Each is a leaf.

use super::pe::Image;
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Shift, Symbol, Width};

use Reg::*;
use Width::*;

/// Room for a whole number's raw text: a sign, 39 whole digits (a
/// 128-bit quotient), the point, 19 places and a sticky digit.
pub(super) const RAW: i32 = 128;
/// Room for the kept digits: a carry, 310 whole digits and 1074 places.
const WORK: i32 = 1536;
/// Room for a formatted value written out: 310 whole digits and 103
/// groups, the point, 1074 places and 358 groups, and a sign; or a width
/// of at most 1000 (`bakery.rs`) around a shorter one.
pub(super) const OUT: i32 = 2304;

/// Labels of the format routines, and their buffers once a program uses
/// them.
pub struct FormatRuntime {
    /// `radix(rcx = value, rdx = end of buffer, r8 = base) -> rax = first
    /// character`: `formats::radix`, written backwards.
    pub radix: Label,
    /// `ratio(rcx = value, rdx = record of num, add, den, places (8 bytes
    /// each), r8 = destination) -> rax = one past the last character`:
    /// `formats::raw_ratio`.
    pub ratio: Label,
    /// `apply(rcx = raw text, rdx = its end, r8 = the 16 bytes of a
    /// `Spec`, r9 = destination) -> rax = one past the last character`:
    /// `formats::apply`.
    pub apply: Label,
    /// (raw, work, out) buffers, made on first use.
    buffers: Option<(Symbol, Symbol, Symbol)>,
}

impl FormatRuntime {
    /// The labels; bound by [`FormatRuntime::emit`] if a program uses them.
    pub fn new(a: &mut Asm) -> FormatRuntime {
        FormatRuntime {
            radix: a.new_label(),
            ratio: a.new_label(),
            apply: a.new_label(),
            buffers: None,
        }
    }

    pub fn used(&self) -> bool {
        self.buffers.is_some()
    }

    /// The raw-text buffer (`RAW` bytes) and the output buffer (`OUT`),
    /// made on first use, which also marks the routines used.
    pub fn buffers(&mut self, img: &mut Image) -> (Symbol, Symbol) {
        let (raw, _, out) = *self.buffers.get_or_insert_with(|| {
            (
                img.bss(RAW as u32, 16),
                img.bss(WORK as u32, 16),
                img.bss(OUT as u32, 16),
            )
        });
        (raw, out)
    }

    pub fn name_labels(&self, a: &mut Asm) {
        for (label, name) in [
            (self.radix, "fmt_radix"),
            (self.ratio, "fmt_ratio"),
            (self.apply, "fmt_apply"),
        ] {
            a.name_label(label, name);
        }
    }

    /// Emit the routines (only if used).
    pub fn emit(&self, a: &mut Asm) {
        let Some((_, work, _)) = self.buffers else {
            return;
        };
        self.emit_radix(a);
        self.emit_ratio(a);
        self.emit_apply(a, work);
    }

    /// A whole number's digits in a base, from a non-positive copy (so
    /// i64::MIN needs no special case: remainders are -(base-1) to 0).
    fn emit_radix(&self, a: &mut Asm) {
        let (not_positive, digit, decimal, unsigned) =
            (a.new_label(), a.new_label(), a.new_label(), a.new_label());
        a.bind(self.radix);
        a.mov_rr(W64, R9, Rdx);
        a.mov_rr(W64, R10, Rcx);
        a.mov_rr(W64, Rax, Rcx);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Le, not_positive);
        a.neg(W64, Rax);
        a.bind(not_positive);
        a.bind(digit);
        a.cqo();
        a.idiv(W64, R8);
        a.neg(W64, Rdx);
        a.cmp_ri(W64, Rdx, 10);
        a.jcc(Cond::B, decimal);
        a.alu_ri(Alu::Add, W64, Rdx, (b'a' - b'0' - 10) as i32);
        a.bind(decimal);
        a.alu_ri(Alu::Add, W64, Rdx, b'0' as i32);
        a.alu_ri(Alu::Sub, W64, R9, 1);
        a.store8(Mem::Base(R9, 0), Rdx);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, digit);
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::Ns, unsigned);
        a.alu_ri(Alu::Sub, W64, R9, 1);
        a.mov_ri(W32, R11, b'-' as i32);
        a.store8(Mem::Base(R9, 0), R11);
        a.bind(unsigned);
        a.mov_rr(W64, Rax, R9);
        a.ret();
    }

    /// `(value * num + add) / den` in 128 bits: the sign, the quotient's
    /// digits (divided by 10 a 64-bit half at a time, into 48 bytes of
    /// stack), the point, `places + 1` digits, and a sticky `1`.
    fn emit_ratio(&self, a: &mut Asm) {
        let (positive, digit, fraction, exact) =
            (a.new_label(), a.new_label(), a.new_label(), a.new_label());
        a.bind(self.ratio);
        save(a);
        a.sub_rsp_imm32(0x38);
        a.mov_rr(W64, Rdi, R8);
        a.mov_rr(W64, R15, Rdx);
        // rdx:rax = value * num + add.
        a.mov_rr(W64, Rax, Rcx);
        a.load(W64, R11, Mem::Base(R15, 0));
        a.imul_wide(W64, R11);
        a.load(W64, R8, Mem::Base(R15, 8));
        a.mov_rr(W64, R9, R8);
        a.shift_ri(Shift::Sar, W64, R9, 63);
        a.alu_rr(Alu::Add, W64, Rax, R8);
        a.alu_rr(Alu::Adc, W64, Rdx, R9);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::Ns, positive);
        a.mov_ri(W32, Rcx, b'-' as i32);
        a.store8(Mem::Base(Rdi, 0), Rcx);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.not(W64, Rax);
        a.not(W64, Rdx);
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.alu_ri(Alu::Adc, W64, Rdx, 0);
        a.bind(positive);
        // r11:r10 = the quotient, r12 = the remainder.
        a.mov_rr(W64, R10, Rax);
        a.mov_rr(W64, R11, Rdx);
        a.load(W64, Rbx, Mem::Base(R15, 16));
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.mov_rr(W64, Rax, R11);
        a.div(W64, Rbx);
        a.mov_rr(W64, R11, Rax);
        a.mov_rr(W64, Rax, R10);
        a.div(W64, Rbx);
        a.mov_rr(W64, R10, Rax);
        a.mov_rr(W64, R12, Rdx);
        // The quotient's digits, from the last, at [rsp, rsp + 0x30).
        a.lea(R13, Mem::Base(Rsp, 0x30));
        a.mov_rr(W64, R14, R13);
        a.mov_ri(W32, Rcx, 10);
        a.bind(digit);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.mov_rr(W64, Rax, R11);
        a.div(W64, Rcx);
        a.mov_rr(W64, R11, Rax);
        a.mov_rr(W64, Rax, R10);
        a.div(W64, Rcx);
        a.mov_rr(W64, R10, Rax);
        a.alu_ri(Alu::Add, W32, Rdx, b'0' as i32);
        a.alu_ri(Alu::Sub, W64, R14, 1);
        a.store8(Mem::Base(R14, 0), Rdx);
        a.mov_rr(W64, Rax, R11);
        a.alu_rr(Alu::Or, W64, Rax, R10);
        a.jcc(Cond::Ne, digit);
        a.mov_rr(W64, Rsi, R14);
        a.mov_rr(W64, Rcx, R13);
        a.alu_rr(Alu::Sub, W64, Rcx, R14);
        a.rep_movsb();
        a.mov_ri(W32, Rcx, b'.' as i32);
        a.store8(Mem::Base(Rdi, 0), Rcx);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        // places + 1 digits: remainder * 10 / den.
        a.load(W64, R9, Mem::Base(R15, 24));
        a.alu_ri(Alu::Add, W64, R9, 1);
        a.mov_ri(W32, R8, 10);
        a.bind(fraction);
        a.mov_rr(W64, Rax, R12);
        a.imul_wide(W64, R8);
        a.div(W64, Rbx);
        a.mov_rr(W64, R12, Rdx);
        a.alu_ri(Alu::Add, W32, Rax, b'0' as i32);
        a.store8(Mem::Base(Rdi, 0), Rax);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.alu_ri(Alu::Sub, W64, R9, 1);
        a.jcc(Cond::Ne, fraction);
        a.test_rr(W64, R12, R12);
        a.jcc(Cond::E, exact);
        a.mov_ri(W32, Rcx, b'1' as i32);
        a.store8(Mem::Base(Rdi, 0), Rcx);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.bind(exact);
        a.mov_rr(W64, Rax, Rdi);
        a.add_rsp_imm32(0x38);
        restore(a);
        a.ret();
    }

    /// `formats::apply`. Registers: rsi the raw text, r15 its end, r8 the
    /// spec, rdi the destination, r14 whether negative, r11 to r10 the kept
    /// digits (in `work`, after a byte for a carry), r12 how many of them
    /// follow the point, r13 whether there is a point.
    fn emit_apply(&self, a: &mut Asm, work: Symbol) {
        let l = |a: &mut Asm| a.new_label();
        let (text, no_minus, copy_whole, whole_done, no_point) = (l(a), l(a), l(a), l(a), l(a));
        let (copy_rest, laid, places, no_point_k, keep, keep_zero, kept) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        let (rest, rest_done, have_beyond, away, toward_negative, toward_positive, up) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        a.bind(self.apply);
        save(a);
        a.mov_rr(W64, Rsi, Rcx);
        a.mov_rr(W64, R15, Rdx);
        a.mov_rr(W64, Rdi, R9);
        a.load_u8(Rax, Mem::Base(R8, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::Ne, text);
        // The sign.
        a.alu_rr(Alu::Xor, W32, R14, R14);
        a.load_u8(Rax, Mem::Base(Rsi, 0));
        a.cmp_ri(W32, Rax, b'-' as i32);
        a.jcc(Cond::Ne, no_minus);
        a.mov_ri(W32, R14, 1);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.bind(no_minus);
        // The whole digits.
        a.lea(R11, Mem::Symbol(work, 1));
        a.mov_rr(W64, R10, R11);
        a.bind(copy_whole);
        a.cmp_rr(W64, Rsi, R15);
        a.jcc(Cond::Ae, whole_done);
        a.load_u8(Rax, Mem::Base(Rsi, 0));
        a.cmp_ri(W32, Rax, b'.' as i32);
        a.jcc(Cond::E, whole_done);
        a.store8(Mem::Base(R10, 0), Rax);
        a.alu_ri(Alu::Add, W64, R10, 1);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.jmp(copy_whole);
        a.bind(whole_done);
        a.alu_rr(Alu::Xor, W32, R13, R13);
        a.cmp_rr(W64, Rsi, R15);
        a.jcc(Cond::Ae, no_point);
        a.mov_ri(W32, R13, 1);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.bind(no_point);
        a.mov_rr(W64, Rbx, R10);
        a.load_u8(Rcx, Mem::Base(R8, 1));
        a.cmp_ri(W32, Rcx, crate::formats::ALL_PLACES as i32);
        a.jcc(Cond::Ne, places);
        // Every place: the rest as it is.
        a.bind(copy_rest);
        let rest_copied = l(a);
        a.cmp_rr(W64, Rsi, R15);
        a.jcc(Cond::Ae, rest_copied);
        a.load_u8(Rax, Mem::Base(Rsi, 0));
        a.store8(Mem::Base(R10, 0), Rax);
        a.alu_ri(Alu::Add, W64, R10, 1);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.jmp(copy_rest);
        a.bind(rest_copied);
        a.mov_rr(W64, R12, R10);
        a.alu_rr(Alu::Sub, W64, R12, Rbx);
        a.jmp(laid);
        // `places` digits, then whether to round up.
        a.bind(places);
        a.mov_rr(W64, R12, Rcx);
        a.alu_rr(Alu::Xor, W32, R13, R13);
        a.test_rr(W32, Rcx, Rcx);
        a.jcc(Cond::E, no_point_k);
        a.mov_ri(W32, R13, 1);
        a.bind(no_point_k);
        a.mov_rr(W64, Rdx, Rcx);
        a.bind(keep);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::E, kept);
        a.mov_ri(W32, Rax, b'0' as i32);
        a.cmp_rr(W64, Rsi, R15);
        a.jcc(Cond::Ae, keep_zero);
        a.load_u8(Rax, Mem::Base(Rsi, 0));
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.bind(keep_zero);
        a.store8(Mem::Base(R10, 0), Rax);
        a.alu_ri(Alu::Add, W64, R10, 1);
        a.alu_ri(Alu::Sub, W64, Rdx, 1);
        a.jmp(keep);
        a.bind(kept);
        a.cmp_rr(W64, Rsi, R15);
        a.jcc(Cond::Ae, laid);
        // rcx = the next digit, r9 = whether any later one isn't 0.
        a.load_u8(Rcx, Mem::Base(Rsi, 0));
        a.alu_ri(Alu::Sub, W32, Rcx, b'0' as i32);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.alu_rr(Alu::Xor, W32, R9, R9);
        a.bind(rest);
        a.cmp_rr(W64, Rsi, R15);
        a.jcc(Cond::Ae, rest_done);
        a.load_u8(Rax, Mem::Base(Rsi, 0));
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.cmp_ri(W32, Rax, b'0' as i32);
        a.jcc(Cond::E, rest);
        a.mov_ri(W32, R9, 1);
        a.bind(rest_done);
        // rax = whether anything is cut that isn't 0.
        a.mov_rr(W64, Rax, R9);
        a.test_rr(W32, Rcx, Rcx);
        a.jcc(Cond::E, have_beyond);
        a.mov_ri(W32, Rax, 1);
        a.bind(have_beyond);
        a.load_u8(Rdx, Mem::Base(R8, 2));
        a.cmp_ri(W32, Rdx, 2);
        a.jcc(Cond::E, laid);
        a.cmp_ri(W32, Rdx, 3);
        a.jcc(Cond::E, away);
        a.cmp_ri(W32, Rdx, 0);
        a.jcc(Cond::E, toward_negative);
        a.cmp_ri(W32, Rdx, 1);
        a.jcc(Cond::E, toward_positive);
        // To nearest, ties to even: the last kept digit's character is
        // odd exactly when the digit is ('0' is even).
        a.cmp_ri(W32, Rcx, 5);
        a.jcc(Cond::A, up);
        a.jcc(Cond::B, laid);
        a.test_rr(W32, R9, R9);
        a.jcc(Cond::Ne, up);
        a.load_u8(Rax, Mem::Base(R10, -1));
        a.test_ri(W32, Rax, 1);
        a.jcc(Cond::Ne, up);
        a.jmp(laid);
        a.bind(away);
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::Ne, up);
        a.jmp(laid);
        a.bind(toward_negative);
        a.test_rr(W32, R14, R14);
        a.jcc(Cond::E, laid);
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::Ne, up);
        a.jmp(laid);
        a.bind(toward_positive);
        a.test_rr(W32, R14, R14);
        a.jcc(Cond::Ne, laid);
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::Ne, up);
        a.jmp(laid);
        // Add one to the last kept digit, carrying.
        let (carry, bump, carry_out) = (l(a), l(a), l(a));
        a.bind(up);
        a.mov_rr(W64, Rax, R10);
        a.bind(carry);
        a.alu_ri(Alu::Sub, W64, Rax, 1);
        a.cmp_rr(W64, Rax, R11);
        a.jcc(Cond::B, carry_out);
        a.load_u8(Rcx, Mem::Base(Rax, 0));
        a.cmp_ri(W32, Rcx, b'9' as i32);
        a.jcc(Cond::Ne, bump);
        a.mov_ri(W32, Rcx, b'0' as i32);
        a.store8(Mem::Base(Rax, 0), Rcx);
        a.jmp(carry);
        a.bind(bump);
        a.alu_ri(Alu::Add, W32, Rcx, 1);
        a.store8(Mem::Base(Rax, 0), Rcx);
        a.jmp(laid);
        a.bind(carry_out);
        a.alu_ri(Alu::Sub, W64, R11, 1);
        a.mov_ri(W32, Rcx, b'1' as i32);
        a.store8(Mem::Base(R11, 0), Rcx);

        // Laid out: a value that rounds to zero has no sign.
        let (zero_scan, all_zero, not_zero) = (l(a), l(a), l(a));
        a.bind(laid);
        a.mov_rr(W64, Rax, R11);
        a.bind(zero_scan);
        a.cmp_rr(W64, Rax, R10);
        a.jcc(Cond::Ae, all_zero);
        a.load_u8(Rcx, Mem::Base(Rax, 0));
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.cmp_ri(W32, Rcx, b'0' as i32);
        a.jcc(Cond::E, zero_scan);
        a.jmp(not_zero);
        a.bind(all_zero);
        a.alu_rr(Alu::Xor, W32, R14, R14);
        a.bind(not_zero);
        // rbx = whole digits kept, rdx = zeros to fill, r9 = whole digits
        // shown.
        let no_fill = l(a);
        a.mov_rr(W64, Rbx, R10);
        a.alu_rr(Alu::Sub, W64, Rbx, R11);
        a.alu_rr(Alu::Sub, W64, Rbx, R12);
        a.load_u16(Rdx, Mem::Base(R8, 6));
        a.alu_rr(Alu::Sub, W64, Rdx, Rbx);
        a.jcc(Cond::G, no_fill);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.bind(no_fill);
        a.mov_rr(W64, R9, Rbx);
        a.alu_rr(Alu::Add, W64, R9, Rdx);
        // r15 = the sign's character, or 0.
        let (no_negative, signed) = (l(a), l(a));
        a.alu_rr(Alu::Xor, W32, R15, R15);
        a.test_rr(W32, R14, R14);
        a.jcc(Cond::E, no_negative);
        a.mov_ri(W32, R15, b'-' as i32);
        a.jmp(signed);
        a.bind(no_negative);
        a.load_u8(Rax, Mem::Base(R8, 4));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, signed);
        a.mov_ri(W32, R15, b'+' as i32);
        a.bind(signed);
        // rsi = the length: sign, whole digits and groups, point, places
        // and groups.
        let (no_sign_len, no_whole_groups, no_point_len) = (l(a), l(a), l(a));
        a.alu_rr(Alu::Xor, W32, Rsi, Rsi);
        a.test_rr(W32, R15, R15);
        a.jcc(Cond::E, no_sign_len);
        a.mov_ri(W32, Rsi, 1);
        a.bind(no_sign_len);
        a.alu_rr(Alu::Add, W64, Rsi, R9);
        a.load_u8(Rcx, Mem::Base(R8, 3));
        a.test_rr(W32, Rcx, Rcx);
        a.jcc(Cond::E, no_whole_groups);
        a.cmp_ri(W64, R9, 4);
        a.jcc(Cond::Be, no_whole_groups);
        a.push(Rdx);
        a.mov_rr(W64, Rax, R9);
        a.alu_ri(Alu::Sub, W64, Rax, 1);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.div(W64, Rcx);
        a.alu_rr(Alu::Add, W64, Rsi, Rax);
        a.pop(Rdx);
        a.bind(no_whole_groups);
        a.test_rr(W32, R13, R13);
        a.jcc(Cond::E, no_point_len);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.alu_rr(Alu::Add, W64, Rsi, R12);
        // The places are grouped by threes with `_` only (byte 11).
        a.load_u8(Rcx, Mem::Base(R8, 11));
        a.cmp_ri(W32, Rcx, 3);
        a.jcc(Cond::Ne, no_point_len);
        a.cmp_ri(W64, R12, 4);
        a.jcc(Cond::Be, no_point_len);
        a.push(Rdx);
        a.mov_rr(W64, Rax, R12);
        a.alu_ri(Alu::Sub, W64, Rax, 1);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.div(W64, Rcx);
        a.alu_rr(Alu::Add, W64, Rsi, Rax);
        a.pop(Rdx);
        a.bind(no_point_len);
        // rsi = spaces to pad with; written first unless left-aligned.
        let (padded, no_lead) = (l(a), l(a));
        a.load_u16(Rcx, Mem::Base(R8, 8));
        a.mov_rr(W64, Rax, Rsi);
        a.alu_rr(Alu::Xor, W32, Rsi, Rsi);
        a.cmp_rr(W64, Rcx, Rax);
        a.jcc(Cond::Be, padded);
        a.mov_rr(W64, Rsi, Rcx);
        a.alu_rr(Alu::Sub, W64, Rsi, Rax);
        a.bind(padded);
        a.load_u8(Rax, Mem::Base(R8, 5));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::Ne, no_lead);
        a.mov_rr(W64, Rcx, Rsi);
        a.mov_ri(W32, Rax, b' ' as i32);
        a.rep_stos(1);
        a.alu_rr(Alu::Xor, W32, Rsi, Rsi);
        a.bind(no_lead);
        let no_sign = l(a);
        a.test_rr(W32, R15, R15);
        a.jcc(Cond::E, no_sign);
        a.store8(Mem::Base(Rdi, 0), R15);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.bind(no_sign);
        // The whole digits: rdx zeros, then the kept ones, with the
        // separator (byte 10, LN-961) before each group but the first. rcx = the group size (0: none),
        // r15 = digits left in this group.
        let (groups_off, groups_set, whole_loop, whole_end, no_sep, counted, put) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        a.load_u8(Rcx, Mem::Base(R8, 3));
        a.test_rr(W32, Rcx, Rcx);
        a.jcc(Cond::E, groups_set);
        a.cmp_ri(W64, R9, 4);
        a.jcc(Cond::Be, groups_off);
        a.push(Rdx);
        a.mov_rr(W64, Rax, R9);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.div(W64, Rcx);
        a.mov_rr(W64, R15, Rdx);
        a.pop(Rdx);
        a.test_rr(W64, R15, R15);
        a.jcc(Cond::Ne, groups_set);
        a.mov_rr(W64, R15, Rcx);
        a.jmp(groups_set);
        a.bind(groups_off);
        a.alu_rr(Alu::Xor, W32, Rcx, Rcx);
        a.bind(groups_set);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.bind(whole_loop);
        a.cmp_rr(W64, Rax, R9);
        a.jcc(Cond::Ae, whole_end);
        a.test_rr(W32, Rcx, Rcx);
        a.jcc(Cond::E, no_sep);
        a.test_rr(W64, R15, R15);
        a.jcc(Cond::Ne, counted);
        a.load_u8(Rbx, Mem::Base(R8, 10));
        a.store8(Mem::Base(Rdi, 0), Rbx);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.mov_rr(W64, R15, Rcx);
        a.bind(counted);
        a.alu_ri(Alu::Sub, W64, R15, 1);
        a.bind(no_sep);
        a.mov_ri(W32, Rbx, b'0' as i32);
        a.cmp_rr(W64, Rax, Rdx);
        a.jcc(Cond::B, put);
        a.mov_rr(W64, Rbx, R11);
        a.alu_rr(Alu::Add, W64, Rbx, Rax);
        a.alu_rr(Alu::Sub, W64, Rbx, Rdx);
        a.load_u8(Rbx, Mem::Base(Rbx, 0));
        a.bind(put);
        a.store8(Mem::Base(Rdi, 0), Rbx);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.jmp(whole_loop);
        a.bind(whole_end);
        // The point and the places, in threes from the point when grouped.
        let (
            fraction_end,
            fraction_off,
            fraction_set,
            fraction_loop,
            fraction_put,
            fraction_counted,
        ) = (l(a), l(a), l(a), l(a), l(a), l(a));
        a.test_rr(W32, R13, R13);
        a.jcc(Cond::E, fraction_end);
        a.mov_ri(W32, Rbx, b'.' as i32);
        a.store8(Mem::Base(Rdi, 0), Rbx);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.load_u8(Rcx, Mem::Base(R8, 11));
        a.cmp_ri(W32, Rcx, 3);
        a.jcc(Cond::Ne, fraction_off);
        a.cmp_ri(W64, R12, 4);
        a.jcc(Cond::Be, fraction_off);
        a.mov_ri(W32, R15, 3);
        a.jmp(fraction_set);
        a.bind(fraction_off);
        a.alu_rr(Alu::Xor, W32, Rcx, Rcx);
        a.bind(fraction_set);
        a.mov_rr(W64, Rax, R10);
        a.alu_rr(Alu::Sub, W64, Rax, R12);
        a.bind(fraction_loop);
        a.cmp_rr(W64, Rax, R10);
        a.jcc(Cond::Ae, fraction_end);
        a.test_rr(W32, Rcx, Rcx);
        a.jcc(Cond::E, fraction_put);
        a.test_rr(W64, R15, R15);
        a.jcc(Cond::Ne, fraction_counted);
        a.load_u8(Rbx, Mem::Base(R8, 10));
        a.store8(Mem::Base(Rdi, 0), Rbx);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.mov_ri(W32, R15, 3);
        a.bind(fraction_counted);
        a.alu_ri(Alu::Sub, W64, R15, 1);
        a.bind(fraction_put);
        a.load_u8(Rbx, Mem::Base(Rax, 0));
        a.store8(Mem::Base(Rdi, 0), Rbx);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.jmp(fraction_loop);
        a.bind(fraction_end);
        // Spaces after, when left-aligned (rsi is 0 otherwise).
        a.mov_rr(W64, Rcx, Rsi);
        a.mov_ri(W32, Rax, b' ' as i32);
        a.rep_stos(1);
        a.mov_rr(W64, Rax, Rdi);
        restore(a);
        a.ret();

        // A character or text: as it is, padded.
        let text_no_pad = l(a);
        let text_left = l(a);
        a.bind(text);
        a.mov_rr(W64, Rbx, R15);
        a.alu_rr(Alu::Sub, W64, Rbx, Rsi);
        a.load_u16(Rcx, Mem::Base(R8, 8));
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.cmp_rr(W64, Rcx, Rbx);
        a.jcc(Cond::Be, text_no_pad);
        a.mov_rr(W64, Rdx, Rcx);
        a.alu_rr(Alu::Sub, W64, Rdx, Rbx);
        a.bind(text_no_pad);
        a.load_u8(Rax, Mem::Base(R8, 5));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::Ne, text_left);
        a.mov_rr(W64, Rcx, Rdx);
        a.mov_ri(W32, Rax, b' ' as i32);
        a.rep_stos(1);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.bind(text_left);
        a.mov_rr(W64, Rcx, Rbx);
        a.rep_movsb();
        a.mov_rr(W64, Rcx, Rdx);
        a.mov_ri(W32, Rax, b' ' as i32);
        a.rep_stos(1);
        a.mov_rr(W64, Rax, Rdi);
        restore(a);
        a.ret();
    }
}

/// Save r12 to r15, which hold generated code's locals (`HOME_REGS`).
fn save(a: &mut Asm) {
    for r in [R12, R13, R14, R15] {
        a.push(r);
    }
}

fn restore(a: &mut Asm) {
    for r in [R15, R14, R13, R12] {
        a.pop(r);
    }
}
