//! The Thumb-2 encoder (ARMv7-M): the forms the Cortex-M back end
//! writes, and nothing else. Almost every instruction is the 32-bit
//! form, so each has one encoding and its operands are never limited to
//! the low registers; the few 16-bit forms are those with no 32-bit one
//! worth having (`bx`, `bkpt`, `it`, `nop`, `mov` between registers).
//!
//! Branches go to labels and are fixed when the code is finished. An
//! address (of code or data) is a `movw`/`movt` pair, patched when the
//! writer has placed every section: no literal pools, so data never sits
//! in the middle of code and a disassembler reads every byte as code.
//! Compared: GCC and Clang load constants from literal pools after each
//! function; Rust and Zig use LLVM's, the same. Lane keeps the
//! `movw`/`movt` pair (8 bytes, two cycles on a Cortex-M4), which a
//! reviewer reads in place.

use std::collections::HashMap;

/// A core register, `r0` to `r15`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Reg(pub u8);

pub const R0: Reg = Reg(0);
pub const R1: Reg = Reg(1);
pub const R2: Reg = Reg(2);
pub const R3: Reg = Reg(3);
pub const R4: Reg = Reg(4);
pub const R5: Reg = Reg(5);
pub const R6: Reg = Reg(6);
pub const R7: Reg = Reg(7);
pub const R8: Reg = Reg(8);
pub const R9: Reg = Reg(9);
pub const R10: Reg = Reg(10);
pub const R11: Reg = Reg(11);
pub const R12: Reg = Reg(12);
pub const SP: Reg = Reg(13);
pub const LR: Reg = Reg(14);
pub const PC: Reg = Reg(15);

/// A condition, by its encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cond {
    Eq = 0,
    Ne = 1,
    Cs = 2,
    Cc = 3,
    Mi = 4,
    Pl = 5,
    Vs = 6,
    Vc = 7,
    Hi = 8,
    Ls = 9,
    Ge = 10,
    Lt = 11,
    Gt = 12,
    Le = 13,
}

impl Cond {
    pub fn invert(self) -> Cond {
        use Cond::*;
        match self {
            Eq => Ne,
            Ne => Eq,
            Cs => Cc,
            Cc => Cs,
            Mi => Pl,
            Pl => Mi,
            Vs => Vc,
            Vc => Vs,
            Hi => Ls,
            Ls => Hi,
            Ge => Lt,
            Lt => Ge,
            Gt => Le,
            Le => Gt,
        }
    }
}

/// A data-processing operation of the register and immediate forms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alu {
    And = 0,
    Bic = 1,
    Orr = 2,
    Orn = 3,
    Eor = 4,
    Add = 8,
    Adc = 10,
    Sbc = 11,
    Sub = 13,
    Rsb = 14,
}

/// A single-precision VFP operation of three registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vop {
    Add,
    Sub,
    Mul,
    Div,
}

/// A shift applied to the second register operand, or a shift by
/// register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    Lsl = 0,
    Lsr = 1,
    Asr = 2,
    Ror = 3,
}

/// The width and signedness of a load or store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// 8 bits, zero extended when loaded.
    B,
    /// 8 bits, sign extended when loaded.
    Sb,
    /// 16 bits, zero extended.
    H,
    /// 16 bits, sign extended.
    Sh,
    /// 32 bits.
    W,
}

impl Size {
    /// The first halfword of the 12-bit immediate form (T3) of a load or
    /// store, without the base register.
    fn imm12(self, load: bool) -> u16 {
        match (self, load) {
            (Size::B, false) | (Size::Sb, false) => 0xF880,
            (Size::H, false) | (Size::Sh, false) => 0xF8A0,
            (Size::W, false) => 0xF8C0,
            (Size::B, true) => 0xF890,
            (Size::H, true) => 0xF8B0,
            (Size::W, true) => 0xF8D0,
            (Size::Sb, true) => 0xF990,
            (Size::Sh, true) => 0xF9B0,
        }
    }

    /// The first halfword of the register-offset and 8-bit immediate forms
    /// (T2, T4).
    fn other(self, load: bool) -> u16 {
        self.imm12(load) - 0x80
    }

    pub fn bytes(self) -> u32 {
        match self {
            Size::B | Size::Sb => 1,
            Size::H | Size::Sh => 2,
            Size::W => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Label(pub u32);

/// What a fix-up patches, once the label or address is known.
#[derive(Clone, Copy, Debug)]
enum Fix {
    /// `b.w` (T4), `bl`, or `b<cond>.w` (T3) to a label.
    Branch(Label, Option<Cond>, bool),
    /// A `movw`/`movt` pair loading a label's address (with the Thumb
    /// bit).
    CodeAddress(Label),
    /// A `movw`/`movt` pair loading an address the writer gives: a symbol
    /// and an addend.
    DataAddress(u32, i64),
    /// A `movw`/`movt` pair whose 32-bit value is given later
    /// ([`Asm::patch_imm32`]).
    Later,
}

/// The encoder: code as halfwords, labels and fix-ups.
#[derive(Default)]
pub struct Asm {
    pub code: Vec<u8>,
    labels: Vec<Option<u32>>,
    fixes: Vec<(u32, Fix)>,
    /// Names for labels, kept for the symbol table and listings.
    pub names: HashMap<u32, String>,
}

/// A finished stretch of code: its bytes, the offset of each label, and
/// what is left for the writer to patch (data addresses), by offset.
pub struct Finished {
    pub code: Vec<u8>,
    pub labels: Vec<u32>,
    pub data_fixes: Vec<(u32, u32, i64)>,
    pub code_fixes: Vec<(u32, u32)>,
    pub names: Vec<(u32, String)>,
}

impl Finished {
    pub fn label(&self, l: Label) -> u32 {
        self.labels[l.0 as usize]
    }
}

fn hw(code: &mut Vec<u8>, h: u16) {
    code.extend_from_slice(&h.to_le_bytes());
}

/// The two halfwords of a `movw` (or `movt`, with `top`) of `imm16` into
/// `rd`.
fn mov16(rd: Reg, imm16: u16, top: bool) -> (u16, u16) {
    let imm = imm16 as u32;
    let i = (imm >> 11) & 1;
    let imm4 = (imm >> 12) & 0xF;
    let imm3 = (imm >> 8) & 7;
    let imm8 = imm & 0xFF;
    let base = if top { 0xF2C0 } else { 0xF240 };
    (
        (base | (i << 10) | imm4) as u16,
        ((imm3 << 12) | ((rd.0 as u32) << 8) | imm8) as u16,
    )
}

/// Patch the `movw`/`movt` pair at `at` to load `value`.
pub fn patch_pair(code: &mut [u8], at: usize, value: u32) {
    let rd = Reg(code[at + 3] & 0xF);
    let (a, b) = mov16(rd, value as u16, false);
    let (c, d) = mov16(rd, (value >> 16) as u16, true);
    for (k, h) in [a, b, c, d].into_iter().enumerate() {
        code[at + 2 * k..at + 2 * k + 2].copy_from_slice(&h.to_le_bytes());
    }
}

impl Asm {
    pub fn new() -> Asm {
        Asm::default()
    }

    pub fn offset(&self) -> u32 {
        self.code.len() as u32
    }

    pub fn new_label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() as u32 - 1)
    }

    pub fn bind(&mut self, l: Label) {
        debug_assert!(self.labels[l.0 as usize].is_none(), "label bound twice");
        self.labels[l.0 as usize] = Some(self.offset());
    }

    pub fn is_bound(&self, l: Label) -> bool {
        self.labels[l.0 as usize].is_some()
    }

    pub fn name_label(&mut self, l: Label, name: &str) {
        self.names.insert(l.0, name.to_string());
    }

    fn h(&mut self, h: u16) {
        hw(&mut self.code, h);
    }

    fn w(&mut self, a: u16, b: u16) {
        self.h(a);
        self.h(b);
    }

    /// Pad with `nop` to a multiple of 4 bytes.
    pub fn align4(&mut self) {
        if self.code.len() % 4 != 0 {
            self.nop();
        }
    }

    pub fn nop(&mut self) {
        self.h(0xBF00);
    }

    pub fn bkpt(&mut self, imm: u8) {
        self.h(0xBE00 | imm as u16);
    }

    /// `cpsid i`: mask interrupts.
    pub fn cpsid_i(&mut self) {
        self.h(0xB672);
    }

    /// `cpsie i`: unmask interrupts.
    pub fn cpsie_i(&mut self) {
        self.h(0xB662);
    }

    pub fn wfi(&mut self) {
        self.h(0xBF30);
    }

    /// `dsb sy`: every memory access before completes before any after.
    pub fn dsb(&mut self) {
        self.w(0xF3BF, 0x8F4F);
    }

    pub fn bx(&mut self, rm: Reg) {
        self.h(0x4700 | ((rm.0 as u16) << 3));
    }

    pub fn blx(&mut self, rm: Reg) {
        self.h(0x4780 | ((rm.0 as u16) << 3));
    }

    /// `mov rd, rm` (the 16-bit form, any registers, flags unchanged).
    pub fn mov(&mut self, rd: Reg, rm: Reg) {
        let d = rd.0 as u16;
        self.h(0x4600 | ((d >> 3) << 7) | ((rm.0 as u16) << 3) | (d & 7));
    }

    /// `movw rd, #imm16`.
    pub fn movw(&mut self, rd: Reg, imm16: u16) {
        let (a, b) = mov16(rd, imm16, false);
        self.w(a, b);
    }

    /// `movt rd, #imm16`.
    pub fn movt(&mut self, rd: Reg, imm16: u16) {
        let (a, b) = mov16(rd, imm16, true);
        self.w(a, b);
    }

    /// `rd = imm32`: `movw`, and `movt` when the top half isn't zero.
    pub fn mov32(&mut self, rd: Reg, imm: u32) {
        self.movw(rd, imm as u16);
        if imm >> 16 != 0 {
            self.movt(rd, (imm >> 16) as u16);
        }
    }

    /// A `movw`/`movt` pair always (patchable): `rd = imm32`.
    pub fn mov32_pair(&mut self, rd: Reg, imm: u32) {
        self.movw(rd, imm as u16);
        self.movt(rd, (imm >> 16) as u16);
    }

    /// `rd` = the address of `label` with its Thumb bit, for `blx` and the
    /// vector table.
    pub fn code_address(&mut self, rd: Reg, label: Label) {
        self.fixes.push((self.offset(), Fix::CodeAddress(label)));
        self.mov32_pair(rd, 0);
    }

    /// `rd` = the address of data `symbol` plus `addend`, given by the
    /// writer.
    pub fn data_address(&mut self, rd: Reg, symbol: u32, addend: i64) {
        self.fixes
            .push((self.offset(), Fix::DataAddress(symbol, addend)));
        self.mov32_pair(rd, 0);
    }

    /// A `movw`/`movt` pair whose value is given later, at the offset
    /// returned.
    pub fn imm32_later(&mut self, rd: Reg) -> u32 {
        let at = self.offset();
        self.fixes.push((at, Fix::Later));
        self.mov32_pair(rd, 0);
        at
    }

    pub fn patch_imm32(&mut self, at: u32, value: u32) {
        patch_pair(&mut self.code, at as usize, value);
    }

    /// A data-processing operation on registers: `rd = rn op (rm shifted)`,
    /// setting the flags with `s`.
    pub fn alu_shifted(&mut self, op: Alu, s: bool, rd: Reg, rn: Reg, rm: Reg, sh: Shift, amt: u8) {
        let imm3 = ((amt >> 2) & 7) as u16;
        let imm2 = (amt & 3) as u16;
        self.w(
            0xEA00 | ((op as u16) << 5) | ((s as u16) << 4) | rn.0 as u16,
            (imm3 << 12) | ((rd.0 as u16) << 8) | (imm2 << 6) | ((sh as u16) << 4) | rm.0 as u16,
        );
    }

    /// `rd = rn op rm`, setting the flags with `s`.
    pub fn alu(&mut self, op: Alu, s: bool, rd: Reg, rn: Reg, rm: Reg) {
        self.alu_shifted(op, s, rd, rn, rm, Shift::Lsl, 0);
    }

    /// `rd = rn op #imm8` (0 to 255), setting the flags with `s`.
    pub fn alu_imm(&mut self, op: Alu, s: bool, rd: Reg, rn: Reg, imm8: u8) {
        self.w(
            0xF000 | ((op as u16) << 5) | ((s as u16) << 4) | rn.0 as u16,
            ((rd.0 as u16) << 8) | imm8 as u16,
        );
    }

    /// `mvn rd, rm`.
    pub fn mvn(&mut self, rd: Reg, rm: Reg) {
        self.alu(Alu::Orn, false, rd, PC, rm);
    }

    /// `rd = rm shifted by #amt` (`lsl`, `lsr`, `asr`, `ror` immediate);
    /// `amt` 1 to 31.
    pub fn shift_imm(&mut self, sh: Shift, s: bool, rd: Reg, rm: Reg, amt: u8) {
        self.alu_shifted(Alu::Orr, s, rd, PC, rm, sh, amt);
    }

    /// `rd = rn shifted by rm` (the bottom byte of rm).
    pub fn shift_reg(&mut self, sh: Shift, s: bool, rd: Reg, rn: Reg, rm: Reg) {
        self.w(
            0xFA00 | ((sh as u16) << 5) | ((s as u16) << 4) | rn.0 as u16,
            0xF000 | ((rd.0 as u16) << 8) | rm.0 as u16,
        );
    }

    /// `cmp rn, rm`.
    pub fn cmp(&mut self, rn: Reg, rm: Reg) {
        self.alu(Alu::Sub, true, PC, rn, rm);
    }

    /// `cmp rn, #imm8`.
    pub fn cmp_imm(&mut self, rn: Reg, imm8: u8) {
        self.alu_imm(Alu::Sub, true, PC, rn, imm8);
    }

    /// `cmn rn, #imm8`: compare with `-imm8`.
    pub fn cmn_imm(&mut self, rn: Reg, imm8: u8) {
        self.alu_imm(Alu::Add, true, PC, rn, imm8);
    }

    /// `tst rn, rm`.
    pub fn tst(&mut self, rn: Reg, rm: Reg) {
        self.alu(Alu::And, true, PC, rn, rm);
    }

    /// `addw rd, rn, #imm12` (0 to 4095, flags unchanged; `rn` may be sp).
    pub fn addw(&mut self, rd: Reg, rn: Reg, imm12: u16) {
        let i = (imm12 >> 11) & 1;
        let imm3 = (imm12 >> 8) & 7;
        self.w(
            0xF200 | (i << 10) | rn.0 as u16,
            (imm3 << 12) | ((rd.0 as u16) << 8) | (imm12 & 0xFF),
        );
    }

    /// `subw rd, rn, #imm12`.
    pub fn subw(&mut self, rd: Reg, rn: Reg, imm12: u16) {
        let i = (imm12 >> 11) & 1;
        let imm3 = (imm12 >> 8) & 7;
        self.w(
            0xF2A0 | (i << 10) | rn.0 as u16,
            (imm3 << 12) | ((rd.0 as u16) << 8) | (imm12 & 0xFF),
        );
    }

    /// `rd = rn + imm` for any 32-bit `imm`, through `r12` when it doesn't
    /// fit 12 bits (so `rd` and `rn` are not r12 then).
    pub fn add_const(&mut self, rd: Reg, rn: Reg, imm: i64) {
        if (0..4096).contains(&imm) {
            if imm != 0 || rd != rn {
                self.addw(rd, rn, imm as u16);
            }
        } else if (-4095..0).contains(&imm) {
            self.subw(rd, rn, (-imm) as u16);
        } else {
            self.mov32(R12, imm as u32);
            self.alu(Alu::Add, false, rd, rn, R12);
        }
    }

    pub fn mul(&mut self, rd: Reg, rn: Reg, rm: Reg) {
        self.w(
            0xFB00 | rn.0 as u16,
            0xF000 | ((rd.0 as u16) << 8) | rm.0 as u16,
        );
    }

    /// `mla rd, rn, rm, ra`: `rd = ra + rn * rm`.
    pub fn mla(&mut self, rd: Reg, rn: Reg, rm: Reg, ra: Reg) {
        self.w(
            0xFB00 | rn.0 as u16,
            ((ra.0 as u16) << 12) | ((rd.0 as u16) << 8) | rm.0 as u16,
        );
    }

    /// `umull lo, hi, rn, rm`.
    pub fn umull(&mut self, lo: Reg, hi: Reg, rn: Reg, rm: Reg) {
        self.w(
            0xFBA0 | rn.0 as u16,
            ((lo.0 as u16) << 12) | ((hi.0 as u16) << 8) | rm.0 as u16,
        );
    }

    /// `umlal lo, hi, rn, rm`: `hi:lo += rn * rm`.
    pub fn umlal(&mut self, lo: Reg, hi: Reg, rn: Reg, rm: Reg) {
        self.w(
            0xFBE0 | rn.0 as u16,
            ((lo.0 as u16) << 12) | ((hi.0 as u16) << 8) | rm.0 as u16,
        );
    }

    pub fn udiv(&mut self, rd: Reg, rn: Reg, rm: Reg) {
        self.w(
            0xFBB0 | rn.0 as u16,
            0xF0F0 | ((rd.0 as u16) << 8) | rm.0 as u16,
        );
    }

    /// A load or store with a 12-bit offset (0 to 4095).
    fn mem_imm12(&mut self, load: bool, size: Size, rt: Reg, rn: Reg, off: u16) {
        debug_assert!(off < 4096);
        self.w(size.imm12(load) | rn.0 as u16, ((rt.0 as u16) << 12) | off);
    }

    /// A load or store with an offset of -255 to -1.
    fn mem_neg(&mut self, load: bool, size: Size, rt: Reg, rn: Reg, off: u16) {
        self.w(
            size.other(load) | rn.0 as u16,
            ((rt.0 as u16) << 12) | 0xC00 | off,
        );
    }

    /// `rt` loaded from (or stored to) `[rn, #off]` for any offset:
    /// through `r12` when it is beyond the immediate forms.
    pub fn mem(&mut self, load: bool, size: Size, rt: Reg, rn: Reg, off: i64) {
        if (0..4096).contains(&off) {
            self.mem_imm12(load, size, rt, rn, off as u16);
        } else if (-255..0).contains(&off) {
            self.mem_neg(load, size, rt, rn, (-off) as u16);
        } else {
            debug_assert!(rt != R12 && rn != R12);
            self.mov32(R12, off as u32);
            self.mem_reg(load, size, rt, rn, R12, 0);
        }
    }

    /// `rt` loaded from (or stored to) `[rn, rm, lsl #sh]`, `sh` 0 to 3.
    pub fn mem_reg(&mut self, load: bool, size: Size, rt: Reg, rn: Reg, rm: Reg, sh: u8) {
        self.w(
            size.other(load) | rn.0 as u16,
            ((rt.0 as u16) << 12) | ((sh as u16) << 4) | rm.0 as u16,
        );
    }

    pub fn ldr(&mut self, rt: Reg, rn: Reg, off: i64) {
        self.mem(true, Size::W, rt, rn, off);
    }

    pub fn str(&mut self, rt: Reg, rn: Reg, off: i64) {
        self.mem(false, Size::W, rt, rn, off);
    }

    /// `push {regs}` (the 32-bit form; not sp or pc).
    pub fn push(&mut self, regs: &[Reg]) {
        let mut list = 0u16;
        for r in regs {
            list |= 1 << r.0;
        }
        self.w(0xE92D, list);
    }

    /// `pop {regs}` (may include pc, which returns).
    pub fn pop(&mut self, regs: &[Reg]) {
        let mut list = 0u16;
        for r in regs {
            list |= 1 << r.0;
        }
        self.w(0xE8BD, list);
    }

    /// `it<cond>`: the next instruction runs only if `cond` holds.
    pub fn it(&mut self, cond: Cond) {
        self.h(0xBF00 | ((cond as u16) << 4) | 0x8);
    }

    /// `ite<cond>`: the next instruction if `cond` holds, the one after if
    /// it doesn't.
    pub fn ite(&mut self, cond: Cond) {
        let c = cond as u16;
        // The mask's top bit is the second instruction's condition's low
        // bit inverted: then.
        let mask = (((c & 1) ^ 1) << 3) | 0x4;
        self.h(0xBF00 | (c << 4) | mask);
    }

    /// `b.w label`.
    pub fn b(&mut self, l: Label) {
        self.fixes
            .push((self.offset(), Fix::Branch(l, None, false)));
        self.w(0xF000, 0x9000);
    }

    /// `b<cond>.w label` (within 1 MiB).
    pub fn bcond(&mut self, c: Cond, l: Label) {
        self.fixes
            .push((self.offset(), Fix::Branch(l, Some(c), false)));
        self.w(0xF000, 0x8000);
    }

    /// `bl label`.
    pub fn bl(&mut self, l: Label) {
        self.fixes.push((self.offset(), Fix::Branch(l, None, true)));
        self.w(0xF000, 0xD000);
    }

    /// The code and its fix-ups. Every branch's label must be bound.
    // ----- FPv4-SP (single precision only) -----

    /// A 32-bit VFP instruction from its word, high half first.
    fn vfp(&mut self, word: u32) {
        self.w((word >> 16) as u16, word as u16);
    }

    /// The fields of single-precision register `s`, as `(Vx, X)`: the top
    /// four bits and the low bit.
    fn sreg(s: u8) -> (u32, u32) {
        (u32::from(s >> 1), u32::from(s & 1))
    }

    /// `vmov s, rt`.
    pub fn vmov_to_s(&mut self, s: u8, rt: Reg) {
        let (vn, n) = Self::sreg(s);
        self.vfp(0xEE00_0A10 | vn << 16 | u32::from(rt.0) << 12 | n << 7);
    }

    /// `vmov rt, s`.
    pub fn vmov_from_s(&mut self, rt: Reg, s: u8) {
        let (vn, n) = Self::sreg(s);
        self.vfp(0xEE10_0A10 | vn << 16 | u32::from(rt.0) << 12 | n << 7);
    }

    /// A three-register single-precision operation: `vadd.f32`,
    /// `vsub.f32`, `vmul.f32` or `vdiv.f32` `sd, sn, sm`.
    pub fn vop(&mut self, op: Vop, d: u8, n: u8, m: u8) {
        let (vd, dd) = Self::sreg(d);
        let (vn, nn) = Self::sreg(n);
        let (vm, mm) = Self::sreg(m);
        let base = match op {
            Vop::Add => 0xEE30_0A00,
            Vop::Sub => 0xEE30_0A40,
            Vop::Mul => 0xEE20_0A00,
            Vop::Div => 0xEE80_0A00,
        };
        self.vfp(base | dd << 22 | vn << 16 | vd << 12 | nn << 7 | mm << 5 | vm);
    }

    /// `vcmp.f32 sd, sm`.
    pub fn vcmp(&mut self, d: u8, m: u8) {
        let (vd, dd) = Self::sreg(d);
        let (vm, mm) = Self::sreg(m);
        self.vfp(0xEEB4_0A40 | dd << 22 | vd << 12 | mm << 5 | vm);
    }

    /// `vsqrt.f32 sd, sm`.
    pub fn vsqrt(&mut self, d: u8, m: u8) {
        let (vd, dd) = Self::sreg(d);
        let (vm, mm) = Self::sreg(m);
        self.vfp(0xEEB1_0AC0 | dd << 22 | vd << 12 | mm << 5 | vm);
    }

    /// `vmrs APSR_nzcv, fpscr`: the comparison's flags to the core.
    pub fn vmrs_flags(&mut self) {
        self.vfp(0xEEF1_FA10);
    }

    pub fn finish(mut self) -> Result<Finished, String> {
        // A label nothing refers to may stay unbound (a routine no one
        // calls, which isn't compiled); one referred to must be bound.
        let bound = self.labels.clone();
        let at_label = |l: Label| -> Result<u32, String> {
            bound[l.0 as usize].ok_or(format!("label {} never bound", l.0))
        };
        let mut data_fixes = Vec::new();
        let mut code_fixes = Vec::new();
        for (at, fix) in std::mem::take(&mut self.fixes) {
            match fix {
                Fix::Branch(l, cond, link) => {
                    let to = at_label(l)? as i64;
                    let off = to - (at as i64 + 4);
                    let (a, b) = encode_branch(off, cond, link)
                        .ok_or(format!("branch at {at:#x} to {to:#x} is too far"))?;
                    let at = at as usize;
                    self.code[at..at + 2].copy_from_slice(&a.to_le_bytes());
                    self.code[at + 2..at + 4].copy_from_slice(&b.to_le_bytes());
                }
                Fix::CodeAddress(l) => code_fixes.push((at, at_label(l)?)),
                Fix::DataAddress(s, add) => data_fixes.push((at, s, add)),
                Fix::Later => {}
            }
        }
        let mut names: Vec<(u32, String)> = self
            .names
            .into_iter()
            .filter_map(|(l, n)| bound[l as usize].map(|a| (a, n)))
            .collect();
        let labels: Vec<u32> = bound.iter().map(|l| l.unwrap_or(0)).collect();
        names.sort();
        Ok(Finished {
            code: self.code,
            labels,
            data_fixes,
            code_fixes,
            names,
        })
    }
}

/// The two halfwords of a branch `off` bytes from the instruction's
/// address plus 4: `b.w` or `bl` (T4, within 16 MiB), or `b<cond>.w` (T3,
/// within 1 MiB).
pub fn encode_branch(off: i64, cond: Option<Cond>, link: bool) -> Option<(u16, u16)> {
    if off % 2 != 0 {
        return None;
    }
    match cond {
        None => {
            if !(-(1 << 24)..(1 << 24)).contains(&off) {
                return None;
            }
            let v = (off as u32) >> 1;
            let imm11 = v & 0x7FF;
            let imm10 = (v >> 11) & 0x3FF;
            let i2 = (v >> 21) & 1;
            let i1 = (v >> 22) & 1;
            let s = (v >> 23) & 1;
            let j1 = (!(i1 ^ s)) & 1;
            let j2 = (!(i2 ^ s)) & 1;
            let a = 0xF000 | (s << 10) | imm10;
            let b = if link { 0xD000 } else { 0x9000 } | (j1 << 13) | (j2 << 11) | imm11;
            Some((a as u16, b as u16))
        }
        Some(c) => {
            if !(-(1 << 20)..(1 << 20)).contains(&off) {
                return None;
            }
            let v = (off as u32) >> 1;
            let imm11 = v & 0x7FF;
            let imm6 = (v >> 11) & 0x3F;
            let j1 = (v >> 17) & 1;
            let j2 = (v >> 18) & 1;
            let s = (v >> 19) & 1;
            let a = 0xF000 | (s << 10) | ((c as u32) << 6) | imm6;
            let b = 0x8000 | (j1 << 13) | (j2 << 11) | imm11;
            Some((a as u16, b as u16))
        }
    }
}
