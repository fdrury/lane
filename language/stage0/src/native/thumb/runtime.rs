//! The run-time support routines of the Cortex-M target, written with the
//! encoder like the generated code: the reset handler, the output buffer
//! and its semihosting channel, number printing, 64-bit division and
//! checked multiplication (the Cortex-M4 has 32-bit `udiv` and `umull`
//! only), the stop that reports a failed run-time check, and the exit.
//!
//! **Convention.** Generated code calls these with `bl`. Arguments and
//! results are in r0 to r3 (a 64-bit value in a pair, low word first, as
//! AAPCS passes it); each routine may change r0 to r3 and r12 and keeps
//! r4 to r11, except `fail` and `exit`, which never return.
//!
//! **Semihosting (debug only).** Output, errors and the exit status go
//! through ARM semihosting: `bkpt 0xab` with an operation in r0 and its
//! argument block in r1, answered by the debugger (OpenOCD, pyOCD, a
//! J-Link, QEMU) or by the emulator the tests use (`tools/run_thumb.py`).
//! Without a debugger attached, `bkpt` on a Cortex-M escalates to a hard
//! fault, so a program that writes output is a debug build by nature; a
//! device in the field reports through its own registers (LN-2003).
//! The one `bkpt 0xab` is the routine `lane_semihost`, so a debugger or
//! emulator can watch one address. Compared: newlib's `rdimon` and
//! Rust's `cortex-m-semihosting` make the same calls; GNAT's bare-metal
//! runtimes write to a UART instead; Zig leaves it to the program.

use super::asm::*;
use super::data::Data;

/// The output buffer's size: small, since RAM is.
pub const BUFFER: u32 = 256;

/// Offsets in the runtime's state block (`.bss`).
const COUNT: i64 = 0;
const HANDLE: i64 = 4;
const STDOUT: i64 = 8;
const STDERR: i64 = 12;
const BLOCK: i64 = 16;
/// Where output goes instead of the buffer, when not 0: a kernel text
/// buffer (its length word, a spare word, then its bytes, at most
/// [`REDIRECT_CAP`]), which the kernel writes out in its own order.
pub const REDIRECT: i64 = 28;
pub const REDIRECT_CAP: u32 = 2040;
/// The handle output goes to, and standard error's.
pub const HANDLE_AT: i64 = HANDLE;
pub const STDERR_HANDLE: i64 = STDERR;
const BUF: i64 = 32;

const SYS_OPEN: u16 = 0x01;
const SYS_WRITE: u16 = 0x05;
const SYS_EXIT_EXTENDED: u16 = 0x20;

/// Tags of a failure record (`encode_record`).
const TAG_TEXT: u8 = 0;
const TAG_DECIMAL: u8 = 1;
const TAG_HEX: u8 = 2;
const TAG_POSITION: u8 = 4;
/// A fixed-point value: argument 0, at the delta in the block argument
/// 1's low word points to (`out_fixed`).
const TAG_FIXED: u8 = 5;
const TAG_END: u8 = 0xFF;

/// The routines, by label, and the runtime's static memory.
pub struct Rt {
    pub semihost: Label,
    pub flush: Label,
    pub out_bytes: Label,
    pub out_i64: Label,
    pub out_hex: Label,
    pub out_f32: Label,
    pub out_fixed: Label,
    pub f32_whole: Label,
    pub convert64: Label,
    pub product64: Label,
    pub udivmod64: Label,
    pub sdivmod64: Label,
    pub mul64: Label,
    pub copy: Label,
    pub memeq: Label,
    pub fail: Label,
    pub exit: Label,
    pub fault: Label,
    pub state: u32,
    /// Argument 2 of a failure record, a double word the stub stores
    /// before the call (`\u{1}d2\u{1}`).
    pub arg2: u32,
    pub true_text: u32,
    pub false_text: u32,
}

/// Encode a rendered diagnostic as a failure record: its text, with
/// placeholders `\u{1}d0\u{1}` (argument 0 in decimal), `\u{1}x1\u{1}`
/// (argument 1 in hex) and `\u{1}p0\u{1}` (argument 0 as a position from
/// `first`). Text is in pieces of at most 65,535 bytes, each a tag and a
/// 16-bit length (read a byte at a time: nothing in a record is
/// aligned). Arguments 0 and 1 arrive in r2:r3 and r4:r5.
pub fn encode_record(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, part) in text.split('\u{1}').enumerate() {
        if i % 2 == 0 {
            for chunk in part.as_bytes().chunks(0xFFFF) {
                out.push(TAG_TEXT);
                out.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
                out.extend_from_slice(chunk);
            }
        } else {
            let (kind, k) = part.split_at(1);
            out.push(match kind {
                "d" => TAG_DECIMAL,
                "x" => TAG_HEX,
                "f" => TAG_FIXED,
                _ => TAG_POSITION,
            });
            out.push(k.parse::<u8>().unwrap_or(0));
        }
    }
    out.push(TAG_END);
    out
}

/// `lo:hi = -(lo:hi)`; r12 is changed.
pub fn negate64(a: &mut Asm, lo: Reg, hi: Reg) {
    a.alu_imm(Alu::Rsb, true, lo, lo, 0);
    a.movw(R12, 0);
    a.alu(Alu::Sbc, false, hi, R12, hi);
}

/// r8..r11, a 128-bit number, negated (r3 is used).
fn negate128(a: &mut Asm) {
    a.alu_imm(Alu::Rsb, true, R8, R8, 0);
    a.movw(R3, 0);
    a.alu(Alu::Sbc, true, R9, R3, R9);
    a.alu(Alu::Sbc, true, R10, R3, R10);
    a.alu(Alu::Sbc, false, R11, R3, R11);
}

impl Rt {
    pub fn emit(a: &mut Asm, d: &mut Data) -> Rt {
        let state = d.bss(BUF as u32 + BUFFER, 8);
        let true_text = d.string(b"true");
        let false_text = d.string(b"false");
        let arg2 = d.bss(8, 8);
        let mut rt = Rt {
            semihost: a.new_label(),
            flush: a.new_label(),
            out_bytes: a.new_label(),
            out_i64: a.new_label(),
            out_hex: a.new_label(),
            out_f32: a.new_label(),
            out_fixed: a.new_label(),
            f32_whole: a.new_label(),
            convert64: a.new_label(),
            product64: a.new_label(),
            udivmod64: a.new_label(),
            sdivmod64: a.new_label(),
            mul64: a.new_label(),
            copy: a.new_label(),
            memeq: a.new_label(),
            fail: a.new_label(),
            exit: a.new_label(),
            fault: a.new_label(),
            state,
            arg2,
            true_text,
            false_text,
        };
        rt.emit_all(a, d);
        rt
    }

    fn emit_all(&mut self, a: &mut Asm, d: &mut Data) {
        // lane_semihost(r0 = operation, r1 = block) -> r0.
        a.bind(self.semihost);
        a.name_label(self.semihost, "lane_semihost");
        a.bkpt(0xAB);
        a.bx(LR);

        // flush(): write the buffer to the current handle.
        a.bind(self.flush);
        a.name_label(self.flush, "lane_flush");
        let done = a.new_label();
        a.push(&[R4, LR]);
        a.data_address(R4, self.state, 0);
        a.ldr(R0, R4, COUNT);
        a.cmp_imm(R0, 0);
        a.bcond(Cond::Eq, done);
        a.ldr(R1, R4, HANDLE);
        a.str(R1, R4, BLOCK);
        a.addw(R1, R4, BUF as u16);
        a.str(R1, R4, BLOCK + 4);
        a.str(R0, R4, BLOCK + 8);
        a.movw(R0, 0);
        a.str(R0, R4, COUNT);
        a.movw(R0, SYS_WRITE);
        a.addw(R1, R4, BLOCK as u16);
        a.bl(self.semihost);
        a.bind(done);
        a.pop(&[R4, PC]);

        // out_bytes(r0 = pointer, r1 = length).
        a.bind(self.out_bytes);
        a.name_label(self.out_bytes, "lane_out_bytes");
        let (top, room, done) = (a.new_label(), a.new_label(), a.new_label());
        a.push(&[R4, R5, R6, LR]);
        a.mov(R5, R0);
        a.mov(R6, R1);
        a.data_address(R4, self.state, 0);
        // Redirected to a kernel buffer: appended there, what doesn't
        // fit dropped.
        let (direct, more, full) = (a.new_label(), a.new_label(), a.new_label());
        a.ldr(R2, R4, REDIRECT);
        a.cmp_imm(R2, 0);
        a.bcond(Cond::Eq, direct);
        a.bind(more);
        a.cmp_imm(R6, 0);
        a.bcond(Cond::Eq, full);
        a.ldr(R3, R2, 0);
        a.mov32(R12, REDIRECT_CAP);
        a.cmp(R3, R12);
        a.bcond(Cond::Cs, full);
        a.mem(true, Size::B, R12, R5, 0);
        a.alu(Alu::Add, false, R0, R2, R3);
        a.mem(false, Size::B, R12, R0, 8);
        a.addw(R3, R3, 1);
        a.str(R3, R2, 0);
        a.addw(R5, R5, 1);
        a.subw(R6, R6, 1);
        a.b(more);
        a.bind(full);
        a.pop(&[R4, R5, R6, PC]);
        a.bind(direct);
        a.bind(top);
        a.cmp_imm(R6, 0);
        a.bcond(Cond::Eq, done);
        a.ldr(R2, R4, COUNT);
        a.movw(R3, BUFFER as u16);
        a.cmp(R2, R3);
        a.bcond(Cond::Cc, room);
        a.bl(self.flush);
        a.movw(R2, 0);
        a.bind(room);
        a.mem(true, Size::B, R3, R5, 0);
        a.addw(R5, R5, 1);
        a.addw(R12, R4, BUF as u16);
        a.mem_reg(false, Size::B, R3, R12, R2, 0);
        a.addw(R2, R2, 1);
        a.str(R2, R4, COUNT);
        a.subw(R6, R6, 1);
        a.b(top);
        a.bind(done);
        a.pop(&[R4, R5, R6, PC]);

        self.emit_out_i64(a);
        self.emit_out_hex(a);
        self.emit_out_fixed(a);
        self.emit_out_f32(a, d);
        self.emit_f32_whole(a);
        self.emit_convert64(a);
        self.emit_udivmod64(a);
        self.emit_sdivmod64(a);
        self.emit_mul64(a);

        // copy(r0 = destination, r1 = source, r2 = bytes): words while
        // all three are multiples of 4, then bytes.
        // memeq(r0, r1, r2 = bytes) -> r0 = 1 when the bytes are the
        // same, else 0: a byte at a time (only r0 to r3 and r12 change).
        a.bind(self.memeq);
        a.name_label(self.memeq, "lane_memeq");
        let (eq_top, eq_yes, eq_no) = (a.new_label(), a.new_label(), a.new_label());
        a.bind(eq_top);
        a.cmp_imm(R2, 0);
        a.bcond(Cond::Eq, eq_yes);
        a.mem(true, Size::B, R3, R0, 0);
        a.mem(true, Size::B, R12, R1, 0);
        a.cmp(R3, R12);
        a.bcond(Cond::Ne, eq_no);
        a.addw(R0, R0, 1);
        a.addw(R1, R1, 1);
        a.subw(R2, R2, 1);
        a.b(eq_top);
        a.bind(eq_yes);
        a.movw(R0, 1);
        a.bx(LR);
        a.bind(eq_no);
        a.movw(R0, 0);
        a.bx(LR);

        a.bind(self.copy);
        a.name_label(self.copy, "lane_copy");
        let (bytes, words, done) = (a.new_label(), a.new_label(), a.new_label());
        a.alu(Alu::Orr, false, R3, R0, R1);
        a.alu(Alu::Orr, false, R3, R3, R2);
        a.alu_imm(Alu::And, true, R3, R3, 3);
        a.bcond(Cond::Ne, bytes);
        a.bind(words);
        a.cmp_imm(R2, 0);
        a.bcond(Cond::Eq, done);
        a.ldr(R3, R1, 0);
        a.str(R3, R0, 0);
        a.addw(R0, R0, 4);
        a.addw(R1, R1, 4);
        a.subw(R2, R2, 4);
        a.b(words);
        a.bind(bytes);
        a.cmp_imm(R2, 0);
        a.bcond(Cond::Eq, done);
        a.mem(true, Size::B, R3, R1, 0);
        a.mem(false, Size::B, R3, R0, 0);
        a.addw(R0, R0, 1);
        a.addw(R1, R1, 1);
        a.subw(R2, R2, 1);
        a.b(bytes);
        a.bind(done);
        a.bx(LR);

        self.emit_exit(a);
        self.emit_fail(a, d);
    }

    /// out_i64(r0:r1): the number in decimal, `-` only if negative. The
    /// magnitude is divided by 10 in three steps of 32, 16 and 16 bits,
    /// each one `udiv`, since a remainder below 10 shifted up 16 bits and
    /// joined to the next 16 bits still fits 32.
    fn emit_out_i64(&self, a: &mut Asm) {
        a.bind(self.out_i64);
        a.name_label(self.out_i64, "lane_out_i64");
        let (positive, digit, unsigned) = (a.new_label(), a.new_label(), a.new_label());
        a.push(&[R4, R5, R6, R7, R8, LR]);
        a.subw(SP, SP, 24);
        a.mov(R4, R0);
        a.mov(R5, R1);
        a.movw(R8, 0);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Ge, positive);
        a.movw(R8, 1);
        negate64(a, R4, R5);
        a.bind(positive);
        a.addw(R6, SP, 24);
        a.bind(digit);
        a.movw(R3, 10);
        a.udiv(R0, R5, R3);
        a.mul(R1, R0, R3);
        a.alu(Alu::Sub, false, R7, R5, R1);
        a.mov(R5, R0);
        a.shift_imm(Shift::Lsr, false, R1, R4, 16);
        a.alu_shifted(Alu::Orr, false, R1, R1, R7, Shift::Lsl, 16);
        a.udiv(R0, R1, R3);
        a.mul(R2, R0, R3);
        a.alu(Alu::Sub, false, R7, R1, R2);
        a.mov(R12, R0);
        a.shift_imm(Shift::Lsl, false, R1, R4, 16);
        a.shift_imm(Shift::Lsr, false, R1, R1, 16);
        a.alu_shifted(Alu::Orr, false, R1, R1, R7, Shift::Lsl, 16);
        a.udiv(R0, R1, R3);
        a.mul(R2, R0, R3);
        a.alu(Alu::Sub, false, R7, R1, R2);
        a.alu_shifted(Alu::Orr, false, R4, R0, R12, Shift::Lsl, 16);
        a.alu_imm(Alu::Add, false, R7, R7, b'0');
        a.subw(R6, R6, 1);
        a.mem(false, Size::B, R7, R6, 0);
        a.alu(Alu::Orr, true, R0, R4, R5);
        a.bcond(Cond::Ne, digit);
        a.cmp_imm(R8, 0);
        a.bcond(Cond::Eq, unsigned);
        a.movw(R7, b'-' as u16);
        a.subw(R6, R6, 1);
        a.mem(false, Size::B, R7, R6, 0);
        a.bind(unsigned);
        a.mov(R0, R6);
        a.addw(R1, SP, 24);
        a.alu(Alu::Sub, false, R1, R1, R6);
        a.bl(self.out_bytes);
        a.addw(SP, SP, 24);
        a.pop(&[R4, R5, R6, R7, R8, PC]);
    }

    /// out_fixed(r0:r1 = k, r2 = a block {den u64, places u32}): the
    /// fixed-point value k / den as its exact decimal, as `fixed::show`:
    /// the sign, the magnitude's whole part, then each place in turn (the
    /// remainder times 10, divided by den). den is 2 to 2^59.
    fn emit_out_fixed(&self, a: &mut Asm) {
        a.bind(self.out_fixed);
        a.name_label(self.out_fixed, "lane_out_fixed");
        let (positive, top, done) = (a.new_label(), a.new_label(), a.new_label());
        a.push(&[R4, R5, R6, R7, R8, LR]);
        a.subw(SP, SP, 72);
        a.mov(R8, R2);
        a.mov(R4, R0);
        a.mov(R5, R1);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Ge, positive);
        negate64(a, R4, R5);
        a.movw(R0, b'-' as u16);
        a.mem(false, Size::B, R0, SP, 0);
        a.mov(R0, SP);
        a.movw(R1, 1);
        a.bl(self.out_bytes);
        a.bind(positive);
        a.mov(R0, R4);
        a.mov(R1, R5);
        a.ldr(R2, R8, 0);
        a.ldr(R3, R8, 4);
        a.bl(self.udivmod64);
        a.mov(R4, R2);
        a.mov(R5, R3);
        a.bl(self.out_i64);
        a.ldr(R6, R8, 8);
        a.cmp_imm(R6, 0);
        a.bcond(Cond::Eq, done);
        a.movw(R0, b'.' as u16);
        a.mem(false, Size::B, R0, SP, 0);
        a.addw(R7, SP, 1);
        a.bind(top);
        a.movw(R3, 10);
        a.umull(R0, R1, R4, R3);
        a.mla(R1, R5, R3, R1);
        a.ldr(R2, R8, 0);
        a.ldr(R3, R8, 4);
        a.bl(self.udivmod64);
        a.mov(R4, R2);
        a.mov(R5, R3);
        a.alu_imm(Alu::Add, false, R0, R0, b'0');
        a.mem(false, Size::B, R0, R7, 0);
        a.addw(R7, R7, 1);
        a.alu_imm(Alu::Sub, true, R6, R6, 1);
        a.bcond(Cond::Ne, top);
        a.mov(R0, SP);
        a.ldr(R1, R8, 8);
        a.addw(R1, R1, 1);
        a.bl(self.out_bytes);
        a.bind(done);
        a.addw(SP, SP, 72);
        a.pop(&[R4, R5, R6, R7, R8, PC]);
    }

    /// out_hex(r0:r1, r2 = digits): `0x` and that many hex digits, in
    /// lower case.
    fn emit_out_hex(&self, a: &mut Asm) {
        a.bind(self.out_hex);
        a.name_label(self.out_hex, "lane_out_hex");
        let (top, decimal, store) = (a.new_label(), a.new_label(), a.new_label());
        a.push(&[R4, R5, R6, R7, R8, LR]);
        a.subw(SP, SP, 24);
        a.mov(R4, R0);
        a.mov(R5, R1);
        a.mov(R7, R2);
        a.addw(R6, SP, 24);
        a.bind(top);
        a.alu_imm(Alu::And, false, R0, R4, 15);
        a.cmp_imm(R0, 10);
        a.bcond(Cond::Lt, decimal);
        a.alu_imm(Alu::Add, false, R0, R0, b'a' - 10);
        a.b(store);
        a.bind(decimal);
        a.alu_imm(Alu::Add, false, R0, R0, b'0');
        a.bind(store);
        a.subw(R6, R6, 1);
        a.mem(false, Size::B, R0, R6, 0);
        a.shift_imm(Shift::Lsr, false, R4, R4, 4);
        a.alu_shifted(Alu::Orr, false, R4, R4, R5, Shift::Lsl, 28);
        a.shift_imm(Shift::Lsr, false, R5, R5, 4);
        a.alu_imm(Alu::Sub, true, R7, R7, 1);
        a.bcond(Cond::Ne, top);
        a.movw(R0, b'x' as u16);
        a.subw(R6, R6, 1);
        a.mem(false, Size::B, R0, R6, 0);
        a.movw(R0, b'0' as u16);
        a.subw(R6, R6, 1);
        a.mem(false, Size::B, R0, R6, 0);
        a.mov(R0, R6);
        a.addw(R1, SP, 24);
        a.alu(Alu::Sub, false, R1, R1, R6);
        a.bl(self.out_bytes);
        a.addw(SP, SP, 24);
        a.pop(&[R4, R5, R6, R7, R8, PC]);
    }

    /// out_f32(r0 = a binary32's bits): its exact value in decimal, as
    /// `floats::show` writes it (LN-253): `-` when negative, at least one
    /// digit after the point, no trailing zeros, and `0.0` for either
    /// zero. The value is m × 2^e with m below 2^24: a whole number
    /// (e at least 0) is up to 128 bits, held in four words and divided
    /// by 10 for each digit; otherwise the whole part is m >> -e, and the
    /// fraction, as words with the point above the top one, is
    /// multiplied by 10 for each digit, the digit being what carries out.
    fn emit_out_f32(&self, a: &mut Asm, d: &mut Data) {
        let point_zero = d.string(b".0");
        let zero_text = d.string(b"0.0");
        a.bind(self.out_f32);
        a.name_label(self.out_f32, "lane_out_f32");
        let l = |a: &mut Asm| a.new_label();
        let (subnormal, have, zero, positive, fraction, done) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        let (idiv, small, placed, fdigit, fword) = (l(a), l(a), l(a), l(a), l(a));
        // Frame: five words of limbs at sp, the digits of a whole number
        // backwards from sp + 64, a byte to write at sp + 68.
        a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        a.subw(SP, SP, 72);
        a.mov(R4, R0);
        // r5 = the exponent field, r6 = the fraction field.
        a.shift_imm(Shift::Lsr, false, R5, R4, 23);
        a.alu_imm(Alu::And, false, R5, R5, 0xFF);
        a.shift_imm(Shift::Lsl, false, R6, R4, 9);
        a.shift_imm(Shift::Lsr, false, R6, R6, 9);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Eq, subnormal);
        a.mov32(R12, 0x0080_0000);
        a.alu(Alu::Orr, false, R6, R6, R12);
        a.alu_imm(Alu::Sub, false, R5, R5, 150);
        a.b(have);
        a.bind(subnormal);
        a.mov32(R5, (-149i32) as u32);
        a.bind(have);
        a.cmp_imm(R6, 0);
        a.bcond(Cond::Eq, zero);
        // The limbs, zeroed.
        a.movw(R0, 0);
        for k in 0..5 {
            a.str(R0, SP, 4 * k);
        }
        a.cmp_imm(R4, 0);
        a.bcond(Cond::Ge, positive);
        a.movw(R0, b'-' as u16);
        a.mem(false, Size::B, R0, SP, 68);
        a.addw(R0, SP, 68);
        a.movw(R1, 1);
        a.bl(self.out_bytes);
        a.bind(positive);
        a.movw(R3, 10);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Lt, fraction);

        // A whole number: m << e, e from 0 to 104, at word e / 32, bit
        // e mod 32 (the high part in the next word).
        a.shift_imm(Shift::Lsr, false, R7, R5, 5);
        a.alu_imm(Alu::And, false, R8, R5, 31);
        a.shift_reg(Shift::Lsl, false, R0, R6, R8);
        a.movw(R12, 32);
        a.alu(Alu::Sub, false, R12, R12, R8);
        a.shift_reg(Shift::Lsr, false, R1, R6, R12);
        a.shift_imm(Shift::Lsl, false, R7, R7, 2);
        a.alu(Alu::Add, false, R7, R7, SP);
        a.str(R0, R7, 0);
        a.str(R1, R7, 4);
        a.addw(R9, SP, 64);
        a.bind(idiv);
        // Divide the four words by 10, from the top; r10 the remainder.
        a.movw(R10, 0);
        for k in (0..4).rev() {
            let off = 4 * k;
            a.ldr(R11, SP, off);
            a.shift_imm(Shift::Lsr, false, R1, R11, 16);
            a.alu_shifted(Alu::Orr, false, R1, R1, R10, Shift::Lsl, 16);
            a.udiv(R2, R1, R3);
            a.mul(R12, R2, R3);
            a.alu(Alu::Sub, false, R10, R1, R12);
            a.shift_imm(Shift::Lsl, false, R1, R11, 16);
            a.shift_imm(Shift::Lsr, false, R1, R1, 16);
            a.alu_shifted(Alu::Orr, false, R1, R1, R10, Shift::Lsl, 16);
            a.udiv(R0, R1, R3);
            a.mul(R12, R0, R3);
            a.alu(Alu::Sub, false, R10, R1, R12);
            a.alu_shifted(Alu::Orr, false, R0, R0, R2, Shift::Lsl, 16);
            a.str(R0, SP, off);
        }
        a.alu_imm(Alu::Add, false, R10, R10, b'0');
        a.subw(R9, R9, 1);
        a.mem(false, Size::B, R10, R9, 0);
        a.ldr(R0, SP, 0);
        for k in 1..4 {
            a.ldr(R1, SP, 4 * k);
            a.alu(Alu::Orr, false, R0, R0, R1);
        }
        a.cmp_imm(R0, 0);
        a.bcond(Cond::Ne, idiv);
        a.mov(R0, R9);
        a.addw(R1, SP, 64);
        a.alu(Alu::Sub, false, R1, R1, R9);
        a.bl(self.out_bytes);
        a.data_address(R0, point_zero, 0);
        a.movw(R1, 2);
        a.bl(self.out_bytes);
        a.b(done);

        // A fraction: k = -e, from 1 to 149.
        a.bind(fraction);
        a.alu_imm(Alu::Rsb, false, R5, R5, 0);
        // The whole part, m >> k (0 when k is 32 or more).
        a.shift_reg(Shift::Lsr, false, R0, R6, R5);
        a.movw(R1, 0);
        a.bl(self.out_i64);
        a.movw(R0, b'.' as u16);
        a.mem(false, Size::B, R0, SP, 68);
        a.addw(R0, SP, 68);
        a.movw(R1, 1);
        a.bl(self.out_bytes);
        // r7 = n, the words: (k + 31) / 32; r8 = s = 32n - k.
        a.addw(R7, R5, 31);
        a.shift_imm(Shift::Lsr, false, R7, R7, 5);
        a.shift_imm(Shift::Lsl, false, R8, R7, 5);
        a.alu(Alu::Sub, false, R8, R8, R5);
        // r6 = f = m mod 2^k: m itself when k is 24 or more.
        a.cmp_imm(R5, 24);
        a.bcond(Cond::Ge, small);
        a.movw(R12, 32);
        a.alu(Alu::Sub, false, R12, R12, R5);
        a.shift_reg(Shift::Lsl, false, R6, R6, R12);
        a.shift_reg(Shift::Lsr, false, R6, R6, R12);
        a.bind(small);
        // limb 0 = f << s, limb 1 = f >> (32 - s).
        a.shift_reg(Shift::Lsl, false, R0, R6, R8);
        a.movw(R12, 32);
        a.alu(Alu::Sub, false, R12, R12, R8);
        a.shift_reg(Shift::Lsr, false, R1, R6, R12);
        a.str(R0, SP, 0);
        a.str(R1, SP, 4);
        a.b(placed);
        a.bind(fdigit);
        a.bind(placed);
        // Times 10, from the lowest word; r10 the carry (r3 = 10 again:
        // the output routines change it).
        a.movw(R3, 10);
        a.movw(R10, 0);
        a.movw(R11, 0);
        a.bind(fword);
        a.mem_reg(true, Size::W, R0, SP, R11, 2);
        a.umull(R0, R1, R0, R3);
        a.alu(Alu::Add, true, R0, R0, R10);
        a.alu_imm(Alu::Adc, false, R10, R1, 0);
        a.mem_reg(false, Size::W, R0, SP, R11, 2);
        a.addw(R11, R11, 1);
        a.cmp(R11, R7);
        a.bcond(Cond::Lt, fword);
        a.alu_imm(Alu::Add, false, R10, R10, b'0');
        a.mem(false, Size::B, R10, SP, 68);
        a.addw(R0, SP, 68);
        a.movw(R1, 1);
        a.bl(self.out_bytes);
        a.ldr(R0, SP, 0);
        for k in 1..5 {
            a.ldr(R1, SP, 4 * k);
            a.alu(Alu::Orr, false, R0, R0, R1);
        }
        a.cmp_imm(R0, 0);
        a.bcond(Cond::Ne, fdigit);
        a.b(done);

        a.bind(zero);
        a.data_address(R0, zero_text, 0);
        a.movw(R1, 3);
        a.bl(self.out_bytes);
        a.bind(done);
        a.addw(SP, SP, 72);
        a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);
    }

    /// f32_whole(r0 = a binary32's bits, r2 = the rounding: 0 toward
    /// zero, 1 toward negative, 2 toward positive, 3 away from zero, 4
    /// nearest even) -> r0:r1 the whole number, r3 = 1 when it doesn't
    /// fit 64 bits (`floats::to_whole`). The value is m × 2^e: with e at
    /// least 0 it is whole (m << e, which fits below e = 40, and exactly
    /// -2^63 at e = 40); otherwise q = m >> -e, and the bits shifted out,
    /// against a half, choose whether the magnitude goes up by one.
    fn emit_f32_whole(&self, a: &mut Asm) {
        a.bind(self.f32_whole);
        a.name_label(self.f32_whole, "lane_f32_whole");
        let l = |a: &mut Asm| a.new_label();
        let (subnormal, have, frac, big, overflow, sign, done) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        let (compared, decided, not_away, not_neg, not_pos, positive) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        a.push(&[R4, R5, R6, R7, R8, LR]);
        a.shift_imm(Shift::Lsr, false, R4, R0, 31);
        a.shift_imm(Shift::Lsr, false, R5, R0, 23);
        a.alu_imm(Alu::And, false, R5, R5, 0xFF);
        a.shift_imm(Shift::Lsl, false, R6, R0, 9);
        a.shift_imm(Shift::Lsr, false, R6, R6, 9);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Eq, subnormal);
        a.mov32(R12, 0x0080_0000);
        a.alu(Alu::Orr, false, R6, R6, R12);
        a.alu_imm(Alu::Sub, false, R5, R5, 150);
        a.b(have);
        a.bind(subnormal);
        a.mov32(R5, (-149i32) as u32);
        a.bind(have);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Lt, frac);
        // Whole: e from 0 to 39 fits; m << e as a register pair.
        a.cmp_imm(R5, 40);
        a.bcond(Cond::Ge, big);
        a.shift_reg(Shift::Lsl, false, R0, R6, R5);
        a.movw(R12, 32);
        a.alu(Alu::Sub, false, R12, R12, R5);
        a.shift_reg(Shift::Lsr, false, R1, R6, R12);
        a.alu_imm(Alu::Sub, false, R12, R5, 32);
        a.shift_reg(Shift::Lsl, false, R12, R6, R12);
        a.alu(Alu::Orr, false, R1, R1, R12);
        a.b(sign);
        a.bind(big);
        // Only -2^63 is in range: e = 40, m = 2^23, negative.
        a.bcond(Cond::Ne, overflow);
        a.mov32(R12, 0x0080_0000);
        a.cmp(R6, R12);
        a.bcond(Cond::Ne, overflow);
        a.cmp_imm(R4, 0);
        a.bcond(Cond::Eq, overflow);
        a.movw(R0, 0);
        a.mov32(R1, 0x8000_0000);
        a.movw(R3, 0);
        a.b(done);
        a.bind(overflow);
        a.movw(R0, 0);
        a.movw(R1, 0);
        a.movw(R3, 1);
        a.b(done);

        // A fraction: k = -e from 1 to 149; r7 = q, r8 = the bits out.
        a.bind(frac);
        a.alu_imm(Alu::Rsb, false, R5, R5, 0);
        a.shift_reg(Shift::Lsr, false, R7, R6, R5);
        a.shift_reg(Shift::Lsl, false, R12, R7, R5);
        a.alu(Alu::Sub, false, R8, R6, R12);
        // r12: -1 below a half, 0 at it, 1 above. From k = 25 on, a half
        // (2^(k-1)) is above every m.
        a.mov32(R12, u32::MAX);
        a.cmp_imm(R5, 25);
        a.bcond(Cond::Ge, compared);
        a.alu_imm(Alu::Sub, false, R1, R5, 1);
        a.movw(R0, 1);
        a.shift_reg(Shift::Lsl, false, R0, R0, R1);
        a.cmp(R8, R0);
        a.bcond(Cond::Cc, compared);
        a.movw(R12, 0);
        a.bcond(Cond::Eq, compared);
        a.movw(R12, 1);
        a.bind(compared);
        // r0 = 1 when the magnitude goes up.
        a.movw(R0, 0);
        a.cmp_imm(R2, 3);
        a.bcond(Cond::Ne, not_away);
        a.cmp_imm(R8, 0);
        a.it(Cond::Ne);
        a.movw(R0, 1);
        a.b(decided);
        a.bind(not_away);
        a.cmp_imm(R2, 1);
        a.bcond(Cond::Ne, not_neg);
        a.cmp_imm(R8, 0);
        a.bcond(Cond::Eq, decided);
        a.cmp_imm(R4, 0);
        a.it(Cond::Ne);
        a.movw(R0, 1);
        a.b(decided);
        a.bind(not_neg);
        a.cmp_imm(R2, 2);
        a.bcond(Cond::Ne, not_pos);
        a.cmp_imm(R8, 0);
        a.bcond(Cond::Eq, decided);
        a.cmp_imm(R4, 0);
        a.it(Cond::Eq);
        a.movw(R0, 1);
        a.b(decided);
        a.bind(not_pos);
        a.cmp_imm(R2, 4);
        a.bcond(Cond::Ne, decided);
        a.cmp_imm(R12, 1);
        a.it(Cond::Eq);
        a.movw(R0, 1);
        a.cmp_imm(R12, 0);
        a.bcond(Cond::Ne, decided);
        a.alu_imm(Alu::And, false, R0, R7, 1);
        a.bind(decided);
        a.alu(Alu::Add, false, R0, R7, R0);
        a.movw(R1, 0);
        a.bind(sign);
        a.cmp_imm(R4, 0);
        a.bcond(Cond::Eq, positive);
        negate64(a, R0, R1);
        a.bind(positive);
        a.movw(R3, 0);
        a.bind(done);
        a.pop(&[R4, R5, R6, R7, R8, PC]);
    }

    /// convert64(r0:r1 = x, r2 = a block of num, add and den (double
    /// words) and the rounding (a word: 0 toward zero, 1 toward negative,
    /// 2 toward positive, 3 away from zero, 4 nearest even)) -> r0:r1 =
    /// `(x * num + add) / den` rounded once, r3 = 1 when it doesn't fit
    /// 64 bits (`semantics::convert`). The product and the sum are exact
    /// in 128 bits; the quotient of their magnitude by `den` (positive,
    /// below 2^63) comes a bit at a time, and the remainder against
    /// `den` less it chooses whether the magnitude goes up by one.
    fn emit_convert64(&self, a: &mut Asm) {
        let l = |a: &mut Asm| a.new_label();
        let (x_pos, n_pos, sum_pos, top, smaller, decided, positive, done) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        let (not_away, not_neg, not_pos, up, fits) = (l(a), l(a), l(a), l(a), l(a));
        let (mul, a_pos, b_pos) = (l(a), l(a), l(a));
        // product64(r0:r1 = a, r2:r3 = b, r12 = the block, its num 1 or
        // -1): `(a * b * num + add) / den` the same way (LN-1746,
        // `semantics::product_convert`): |a| * |b| is below 2^126.
        a.bind(self.product64);
        a.name_label(self.product64, "lane_product64");
        a.push(&[R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        a.mov(R4, R0);
        a.mov(R5, R1);
        a.mov(R6, R2);
        a.mov(R7, R3);
        a.mov(R2, R12);
        a.ldr(R3, R2, 4);
        a.alu(Alu::Eor, false, R3, R3, R5);
        a.alu(Alu::Eor, false, R3, R3, R7);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Ge, a_pos);
        negate64(a, R4, R5);
        a.bind(a_pos);
        a.cmp_imm(R7, 0);
        a.bcond(Cond::Ge, b_pos);
        negate64(a, R6, R7);
        a.bind(b_pos);
        a.b(mul);
        a.bind(self.convert64);
        a.name_label(self.convert64, "lane_convert64");
        a.push(&[R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        // r3: the product's sign; r4:r5 = |x|, r6:r7 = |num|.
        a.ldr(R6, R2, 0);
        a.ldr(R7, R2, 4);
        a.alu(Alu::Eor, false, R3, R1, R7);
        a.mov(R4, R0);
        a.mov(R5, R1);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Ge, x_pos);
        negate64(a, R4, R5);
        a.bind(x_pos);
        a.cmp_imm(R7, 0);
        a.bcond(Cond::Ge, n_pos);
        negate64(a, R6, R7);
        a.bind(n_pos);
        // r8..r11 = |x| * |num|, below 2^126.
        a.bind(mul);
        a.umull(R8, R9, R4, R6);
        a.movw(R10, 0);
        a.umlal(R9, R10, R4, R7);
        a.movw(R11, 0);
        a.umlal(R9, R11, R5, R6);
        a.alu(Alu::Add, true, R10, R10, R11);
        a.movw(R11, 0);
        a.alu_imm(Alu::Adc, false, R11, R11, 0);
        a.umlal(R10, R11, R5, R7);
        // Signed: negated when the signs differ (a zero stays zero).
        a.cmp_imm(R3, 0);
        a.bcond(Cond::Ge, sum_pos);
        negate128(a);
        a.bind(sum_pos);
        // Plus `add`, its sign extended.
        a.ldr(R0, R2, 8);
        a.ldr(R1, R2, 12);
        a.shift_imm(Shift::Asr, false, R3, R1, 31);
        a.alu(Alu::Add, true, R8, R8, R0);
        a.alu(Alu::Adc, true, R9, R9, R1);
        a.alu(Alu::Adc, true, R10, R10, R3);
        a.alu(Alu::Adc, false, R11, R11, R3);
        // r12 = 1 when the sum is negative; r8..r11 its magnitude.
        a.shift_imm(Shift::Lsr, false, R12, R11, 31);
        a.cmp_imm(R12, 0);
        a.bcond(Cond::Eq, positive);
        negate128(a);
        a.bind(positive);
        // Divided by den (r6:r7): the quotient replaces the magnitude, a
        // bit at a time from the top, and r0:r1 is the remainder.
        a.ldr(R6, R2, 16);
        a.ldr(R7, R2, 20);
        a.movw(R0, 0);
        a.movw(R1, 0);
        a.movw(R3, 128);
        a.bind(top);
        a.alu(Alu::Add, true, R8, R8, R8);
        a.alu(Alu::Adc, true, R9, R9, R9);
        a.alu(Alu::Adc, true, R10, R10, R10);
        a.alu(Alu::Adc, true, R11, R11, R11);
        a.alu(Alu::Adc, true, R0, R0, R0);
        a.alu(Alu::Adc, false, R1, R1, R1);
        a.alu(Alu::Sub, true, R4, R0, R6);
        a.alu(Alu::Sbc, true, R5, R1, R7);
        a.bcond(Cond::Cc, smaller);
        a.mov(R0, R4);
        a.mov(R1, R5);
        a.alu_imm(Alu::Orr, false, R8, R8, 1);
        a.bind(smaller);
        a.alu_imm(Alu::Sub, true, R3, R3, 1);
        a.bcond(Cond::Ne, top);
        // r3 = 1 when the magnitude goes up: a remainder, and the mode.
        a.movw(R3, 0);
        a.alu(Alu::Orr, true, R4, R0, R1);
        a.bcond(Cond::Eq, decided);
        a.ldr(R5, R2, 24);
        a.cmp_imm(R5, 3);
        a.bcond(Cond::Ne, not_away);
        a.movw(R3, 1);
        a.b(decided);
        a.bind(not_away);
        a.cmp_imm(R5, 1);
        a.bcond(Cond::Ne, not_neg);
        a.mov(R3, R12);
        a.b(decided);
        a.bind(not_neg);
        a.cmp_imm(R5, 2);
        a.bcond(Cond::Ne, not_pos);
        a.alu_imm(Alu::Eor, false, R3, R12, 1);
        a.b(decided);
        a.bind(not_pos);
        a.cmp_imm(R5, 4);
        a.bcond(Cond::Ne, decided);
        // Nearest, ties to even: the remainder against den less it.
        a.alu(Alu::Sub, true, R4, R6, R0);
        a.alu(Alu::Sbc, false, R5, R7, R1);
        // (den - r) - r: below zero goes up, zero is a tie.
        a.alu(Alu::Sub, true, R4, R4, R0);
        a.alu(Alu::Sbc, true, R5, R5, R1);
        a.bcond(Cond::Lt, up);
        a.alu(Alu::Orr, true, R4, R4, R5);
        a.bcond(Cond::Ne, decided);
        a.alu_imm(Alu::And, false, R3, R8, 1);
        a.b(decided);
        a.bind(up);
        a.movw(R3, 1);
        a.bind(decided);
        a.alu(Alu::Add, true, R8, R8, R3);
        a.alu_imm(Alu::Adc, true, R9, R9, 0);
        a.alu_imm(Alu::Adc, true, R10, R10, 0);
        a.alu_imm(Alu::Adc, false, R11, R11, 0);
        // It fits 64 bits: below 2^63, or exactly 2^63 when negative.
        let (over, neg) = (l(a), l(a));
        a.alu(Alu::Orr, true, R4, R10, R11);
        a.bcond(Cond::Ne, over);
        a.mov(R0, R8);
        a.mov(R1, R9);
        a.cmp_imm(R12, 0);
        a.bcond(Cond::Ne, neg);
        a.cmp_imm(R1, 0);
        a.bcond(Cond::Lt, over);
        a.b(fits);
        a.bind(neg);
        negate64(a, R0, R1);
        // -q fits when it is negative, or q is zero.
        a.cmp_imm(R1, 0);
        a.bcond(Cond::Lt, fits);
        a.alu(Alu::Orr, true, R4, R0, R1);
        a.bcond(Cond::Eq, fits);
        a.bind(over);
        a.movw(R0, 0);
        a.movw(R1, 0);
        a.movw(R3, 1);
        a.b(done);
        a.bind(fits);
        a.movw(R3, 0);
        a.bind(done);
        a.pop(&[R4, R5, R6, R7, R8, R9, R10, R11, PC]);
    }

    /// udivmod64(r0:r1 = n, r2:r3 = d, d not 0) -> r0:r1 = n / d, r2:r3 =
    /// n mod d, unsigned: one `udiv` when both fit 32 bits, else 64 steps
    /// of shift and subtract.
    fn emit_udivmod64(&self, a: &mut Asm) {
        a.bind(self.udivmod64);
        a.name_label(self.udivmod64, "lane_udivmod64");
        let (long, top, skip) = (a.new_label(), a.new_label(), a.new_label());
        a.alu(Alu::Orr, true, R12, R1, R3);
        a.bcond(Cond::Ne, long);
        a.udiv(R12, R0, R2);
        a.mul(R3, R12, R2);
        a.alu(Alu::Sub, false, R2, R0, R3);
        a.mov(R0, R12);
        a.movw(R1, 0);
        a.movw(R3, 0);
        a.bx(LR);
        a.bind(long);
        a.push(&[R4, R5, R6, R7, R8, LR]);
        a.movw(R4, 0);
        a.movw(R5, 0);
        a.movw(R6, 64);
        a.bind(top);
        a.shift_imm(Shift::Lsl, false, R5, R5, 1);
        a.alu_shifted(Alu::Orr, false, R5, R5, R4, Shift::Lsr, 31);
        a.shift_imm(Shift::Lsl, false, R4, R4, 1);
        a.alu_shifted(Alu::Orr, false, R4, R4, R1, Shift::Lsr, 31);
        a.shift_imm(Shift::Lsl, false, R1, R1, 1);
        a.alu_shifted(Alu::Orr, false, R1, R1, R0, Shift::Lsr, 31);
        a.shift_imm(Shift::Lsl, false, R0, R0, 1);
        a.alu(Alu::Sub, true, R7, R4, R2);
        a.alu(Alu::Sbc, true, R8, R5, R3);
        a.bcond(Cond::Cc, skip);
        a.mov(R4, R7);
        a.mov(R5, R8);
        a.alu_imm(Alu::Orr, false, R0, R0, 1);
        a.bind(skip);
        a.alu_imm(Alu::Sub, true, R6, R6, 1);
        a.bcond(Cond::Ne, top);
        a.mov(R2, R4);
        a.mov(R3, R5);
        a.pop(&[R4, R5, R6, R7, R8, PC]);
    }

    /// sdivmod64(r0:r1 = n, r2:r3 = d, d not 0, not `MIN / -1`) -> r0:r1
    /// = n / d rounded toward zero, r2:r3 = the remainder, with n's sign.
    fn emit_sdivmod64(&self, a: &mut Asm) {
        a.bind(self.sdivmod64);
        a.name_label(self.sdivmod64, "lane_sdivmod64");
        let (l1, l2, l3, l4) = (a.new_label(), a.new_label(), a.new_label(), a.new_label());
        a.push(&[R4, R5, R6, LR]);
        a.mov(R4, R1);
        a.alu(Alu::Eor, false, R5, R1, R3);
        a.cmp_imm(R1, 0);
        a.bcond(Cond::Ge, l1);
        negate64(a, R0, R1);
        a.bind(l1);
        a.cmp_imm(R3, 0);
        a.bcond(Cond::Ge, l2);
        negate64(a, R2, R3);
        a.bind(l2);
        a.bl(self.udivmod64);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Ge, l3);
        negate64(a, R0, R1);
        a.bind(l3);
        a.cmp_imm(R4, 0);
        a.bcond(Cond::Ge, l4);
        negate64(a, R2, R3);
        a.bind(l4);
        a.pop(&[R4, R5, R6, PC]);
    }

    /// mul64(r0:r1, r2:r3) -> r0:r1 = the product, r2 = 1 if it doesn't
    /// fit 64 bits (signed), else 0: the magnitudes' product from at most
    /// three `umull`s, checked as it is built.
    fn emit_mul64(&self, a: &mut Asm) {
        a.bind(self.mul64);
        a.name_label(self.mul64, "lane_mul64");
        let l = |a: &mut Asm| a.new_label();
        let (p1, p2, small, cross, negative, ok, overflow) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        a.push(&[R4, R5, R6, R7, R8, LR]);
        a.alu(Alu::Eor, false, R8, R1, R3);
        a.cmp_imm(R1, 0);
        a.bcond(Cond::Ge, p1);
        negate64(a, R0, R1);
        a.bind(p1);
        a.cmp_imm(R3, 0);
        a.bcond(Cond::Ge, p2);
        negate64(a, R2, R3);
        a.bind(p2);
        a.cmp_imm(R1, 0);
        a.bcond(Cond::Eq, small);
        a.cmp_imm(R3, 0);
        a.bcond(Cond::Ne, overflow);
        a.umull(R4, R5, R1, R2);
        a.b(cross);
        a.bind(small);
        a.umull(R4, R5, R0, R3);
        a.bind(cross);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Ne, overflow);
        a.umull(R6, R7, R0, R2);
        a.alu(Alu::Add, true, R7, R7, R4);
        a.bcond(Cond::Cs, overflow);
        a.cmp_imm(R8, 0);
        a.bcond(Cond::Lt, negative);
        a.cmp_imm(R7, 0);
        a.bcond(Cond::Lt, overflow);
        a.mov(R0, R6);
        a.mov(R1, R7);
        a.b(ok);
        a.bind(negative);
        a.alu_imm(Alu::Rsb, true, R0, R6, 0);
        a.movw(R12, 0);
        a.alu(Alu::Sbc, false, R1, R12, R7);
        a.alu(Alu::Orr, true, R2, R6, R7);
        a.bcond(Cond::Eq, ok);
        a.cmp_imm(R1, 0);
        a.bcond(Cond::Ge, overflow);
        a.bind(ok);
        a.movw(R2, 0);
        a.pop(&[R4, R5, R6, R7, R8, PC]);
        a.bind(overflow);
        a.movw(R2, 1);
        a.pop(&[R4, R5, R6, R7, R8, PC]);
    }

    /// exit(r0 = status): flush the output, report the status, and stop:
    /// interrupts masked, the core waiting for one that never comes.
    fn emit_exit(&self, a: &mut Asm) {
        a.bind(self.exit);
        a.name_label(self.exit, "lane_exit");
        let halt = a.new_label();
        a.mov(R4, R0);
        a.bl(self.flush);
        a.data_address(R1, self.state, BLOCK);
        a.mov32(R2, 0x2_0026);
        a.str(R2, R1, 0);
        a.str(R4, R1, 4);
        a.movw(R0, SYS_EXIT_EXTENDED);
        a.bl(self.semihost);
        a.cpsid_i();
        a.bind(halt);
        a.wfi();
        a.b(halt);
    }

    /// fail(r0 = record, r2:r3 = argument 0, r4:r5 = argument 1): flush
    /// the output, write the record to standard error, and exit with 70
    /// (`diag::exit::CHECK_FAILED`), as `lane run` does.
    fn emit_fail(&self, a: &mut Asm, d: &mut Data) {
        let first = d.string(b"first");
        let plus = d.string(b" + ");
        let minus = d.string(b" - ");
        let fault_text = d.string(b"error: the processor stopped with a fault\n");
        a.bind(self.fail);
        a.name_label(self.fail, "lane_fail");
        let l = |a: &mut Asm| a.new_label();
        let (top, not_text, not_decimal, not_hex, second, pick, end) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        let (pos_zero, pos_negative) = (l(a), l(a));
        a.mov(R6, R0);
        a.mov(R8, R2);
        a.mov(R9, R3);
        a.mov(R10, R4);
        a.mov(R11, R5);
        a.bl(self.flush);
        a.data_address(R7, self.state, 0);
        a.ldr(R0, R7, STDERR);
        a.str(R0, R7, HANDLE);
        a.bind(top);
        a.mem(true, Size::B, R0, R6, 0);
        a.addw(R6, R6, 1);
        a.cmp_imm(R0, TAG_TEXT);
        a.bcond(Cond::Ne, not_text);
        a.mem(true, Size::B, R1, R6, 0);
        a.mem(true, Size::B, R2, R6, 1);
        a.alu_shifted(Alu::Orr, false, R1, R1, R2, Shift::Lsl, 8);
        a.addw(R6, R6, 2);
        a.mov(R0, R6);
        a.alu(Alu::Add, false, R6, R6, R1);
        a.bl(self.out_bytes);
        a.b(top);
        a.bind(not_text);
        a.cmp_imm(R0, TAG_END);
        a.bcond(Cond::Eq, end);
        // An argument: r4 = the tag, r0:r1 = the argument it names.
        a.mov(R4, R0);
        a.mem(true, Size::B, R1, R6, 0);
        a.addw(R6, R6, 1);
        a.cmp_imm(R1, 0);
        a.bcond(Cond::Ne, second);
        a.mov(R0, R8);
        a.mov(R1, R9);
        a.b(pick);
        a.bind(second);
        let third = a.new_label();
        a.cmp_imm(R1, 2);
        a.bcond(Cond::Ne, third);
        a.data_address(R0, self.arg2, 0);
        a.ldr(R1, R0, 4);
        a.ldr(R0, R0, 0);
        a.b(pick);
        a.bind(third);
        a.mov(R0, R10);
        a.mov(R1, R11);
        a.bind(pick);
        a.cmp_imm(R4, TAG_DECIMAL);
        a.bcond(Cond::Ne, not_decimal);
        a.bl(self.out_i64);
        a.b(top);
        a.bind(not_decimal);
        a.cmp_imm(R4, TAG_HEX);
        a.bcond(Cond::Ne, not_hex);
        a.movw(R2, 16);
        a.bl(self.out_hex);
        a.b(top);
        a.bind(not_hex);
        let not_fixed = a.new_label();
        a.cmp_imm(R4, TAG_FIXED);
        a.bcond(Cond::Ne, not_fixed);
        a.mov(R2, R10);
        a.bl(self.out_fixed);
        a.b(top);
        a.bind(not_fixed);
        // A position from `first`: `first`, `first + 4`, `first - 1`.
        a.mov(R4, R0);
        a.mov(R5, R1);
        a.data_address(R0, first, 0);
        a.movw(R1, 5);
        a.bl(self.out_bytes);
        a.alu(Alu::Orr, true, R0, R4, R5);
        a.bcond(Cond::Eq, pos_zero);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Lt, pos_negative);
        a.data_address(R0, plus, 0);
        a.movw(R1, 3);
        a.bl(self.out_bytes);
        a.mov(R0, R4);
        a.mov(R1, R5);
        a.bl(self.out_i64);
        a.b(top);
        a.bind(pos_negative);
        a.data_address(R0, minus, 0);
        a.movw(R1, 3);
        a.bl(self.out_bytes);
        a.mov(R0, R4);
        a.mov(R1, R5);
        negate64(a, R0, R1);
        a.bl(self.out_i64);
        a.b(top);
        a.bind(pos_zero);
        a.b(top);
        a.bind(end);
        a.movw(R0, crate::diag::exit::CHECK_FAILED as u16);
        a.b(self.exit);

        // A processor fault (a bus error, an undefined instruction): the
        // same stop, with no source position to give.
        a.bind(self.fault);
        a.name_label(self.fault, "lane_fault");
        a.data_address(R6, self.state, 0);
        a.ldr(R0, R6, STDERR);
        a.str(R0, R6, HANDLE);
        a.data_address(R0, fault_text, 0);
        a.movw(R1, 42);
        a.bl(self.out_bytes);
        a.movw(R0, crate::diag::exit::CHECK_FAILED as u16);
        a.b(self.exit);
    }

    /// The reset handler: copy `.data` from flash, zero `.bss`, turn the
    /// FPU on when the program uses it, open the semihosting handles, run
    /// the module-level initialisation, then the main procedure, then
    /// exit with its status. Returns the label and the offsets of the
    /// three `movw`/`movt` pairs the writer fills in: `.data`'s load
    /// address, its address and its size, `.bss`'s address and size.
    pub fn emit_reset(
        &self,
        a: &mut Asm,
        d: &mut Data,
        init: Label,
        main: Label,
        exit_codes: Option<&[u8]>,
        fpu: bool,
    ) -> (Label, [u32; 5]) {
        let tt = d.string(b":tt\0");
        let codes = exit_codes.map(|c| d.rodata(c, 1));
        let reset = a.new_label();
        a.bind(reset);
        a.name_label(reset, "lane_reset");
        let (copy, copied, zero, zeroed) =
            (a.new_label(), a.new_label(), a.new_label(), a.new_label());
        let lma = a.imm32_later(R0);
        let vma = a.imm32_later(R1);
        let len = a.imm32_later(R2);
        a.bind(copy);
        a.cmp_imm(R2, 0);
        a.bcond(Cond::Eq, copied);
        a.ldr(R3, R0, 0);
        a.str(R3, R1, 0);
        a.addw(R0, R0, 4);
        a.addw(R1, R1, 4);
        a.subw(R2, R2, 4);
        a.b(copy);
        a.bind(copied);
        let bss = a.imm32_later(R1);
        let bss_len = a.imm32_later(R2);
        a.movw(R3, 0);
        a.bind(zero);
        a.cmp_imm(R2, 0);
        a.bcond(Cond::Eq, zeroed);
        a.str(R3, R1, 0);
        a.addw(R1, R1, 4);
        a.subw(R2, R2, 4);
        a.b(zero);
        a.bind(zeroed);
        if fpu {
            // CPACR: full access to coprocessors 10 and 11 (the FPU).
            a.mov32(R0, 0xE000_ED88);
            a.ldr(R1, R0, 0);
            a.mov32(R2, 0xF << 20);
            a.alu(Alu::Orr, false, R1, R1, R2);
            a.str(R1, R0, 0);
            a.dsb();
            // isb
            a.code.extend_from_slice(&[0xBF, 0xF3, 0x6F, 0x8F]);
        }
        a.data_address(R4, self.state, 0);
        for (mode, at) in [(4u16, STDOUT), (8, STDERR)] {
            a.data_address(R0, tt, 0);
            a.str(R0, R4, BLOCK);
            a.movw(R0, mode);
            a.str(R0, R4, BLOCK + 4);
            a.movw(R0, 3);
            a.str(R0, R4, BLOCK + 8);
            a.movw(R0, SYS_OPEN);
            a.addw(R1, R4, BLOCK as u16);
            a.bl(self.semihost);
            a.str(R0, R4, at);
        }
        a.ldr(R0, R4, STDOUT);
        a.str(R0, R4, HANDLE);
        a.bl(init);
        a.bl(main);
        match codes {
            Some(table) => {
                a.data_address(R1, table, 0);
                a.mem_reg(true, Size::B, R0, R1, R0, 0);
            }
            None => a.movw(R0, 0),
        }
        a.b(self.exit);
        (reset, [lma, vma, len, bss, bss_len])
    }
}
