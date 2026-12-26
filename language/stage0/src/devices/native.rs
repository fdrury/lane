//! Native code for a register access (LN-561, proposal 4.3): one load or
//! one store of exactly the register's width at the address in the
//! target file, never split, never widened, never merged with another
//! access, and never moved past another device access.
//!
//! Only the instruction selection is built. The native back end has no
//! bare-metal target yet (`native/target.rs` knows Windows and Linux on
//! x86-64, both hosted, where a program can't reach device memory), and
//! it refuses tasks (L0701), so no program reaches these routines yet
//! (LN-1879). They are written for x86-64, the one instruction set the
//! back end has, so the selection rules are tested now and carry over to
//! the bare-metal target when it comes.
//!
//! Why this is enough to be volatile on x86-64: the back end emits
//! every access as written, with no pass that removes, merges or reorders
//! loads and stores, and a device's memory is mapped uncached, where the
//! processor itself keeps every access, in order, at its width. A target
//! with weaker ordering (Arm's device memory types) adds its barriers
//! here (LN-564).
//!
//! C with CMSIS gets the same from `volatile` and trusts the compiler to
//! keep the width; Rust's `read_volatile` and Zig's `volatile` pointers
//! promise the width for a primitive type. Ada's `Volatile_Full_Access`
//! is the closest: the whole object, at its size, every time. Lane gives
//! the programmer no pointer at all, so the width comes from the target
//! file and nothing else.

use crate::native::x86::{Asm, Mem, Reg, Width};

/// The register that holds a register's address for one access. It is
/// a scratch register in both calling conventions the back end uses.
const ADDRESS: Reg = Reg::R11;

/// Load the register of `bytes` bytes at `address` into `dst`, zero
/// extended: `movzx` for 1 and 2 bytes, a 32-bit `mov` (which zeroes the
/// upper half) for 4, a 64-bit `mov` for 8.
pub fn read(asm: &mut Asm, address: u64, bytes: u32, dst: Reg) {
    let at = locate(asm, address);
    match bytes {
        1 => asm.load_u8(dst, at),
        2 => asm.load_u16(dst, at),
        4 => asm.load(Width::W32, dst, at),
        8 => asm.load(Width::W64, dst, at),
        _ => unreachable!("a register is 1, 2, 4 or 8 bytes (L1261)"),
    }
}

/// Store the low `bytes` bytes of `src` to the register at `address`.
pub fn write(asm: &mut Asm, address: u64, bytes: u32, src: Reg) {
    let at = locate(asm, address);
    match bytes {
        1 => asm.store8(at, src),
        2 => asm.store16(at, src),
        4 => asm.store(Width::W32, at, src),
        8 => asm.store(Width::W64, at, src),
        _ => unreachable!("a register is 1, 2, 4 or 8 bytes (L1261)"),
    }
}

/// Put `address` in the address register: the 5-byte zero-extending
/// `mov r32, imm32` when it fits in 32 bits (every Cortex-M peripheral
/// does), else the 10-byte `movabs`.
fn locate(asm: &mut Asm, address: u64) -> Mem {
    match u32::try_from(address) {
        Ok(low) => asm.mov_ri(Width::W32, ADDRESS, low as i32),
        Err(_) => asm.mov_ri64(ADDRESS, address as i64),
    }
    Mem::Base(ADDRESS, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::disasm::decode;

    /// The instructions of `emit`, as the disassembler shows them.
    fn shown(emit: impl FnOnce(&mut Asm)) -> (Vec<u8>, Vec<String>) {
        let mut asm = Asm::new();
        emit(&mut asm);
        let code = asm.finish().unwrap().code;
        let mut at = 0;
        let mut text = Vec::new();
        while at < code.len() {
            let insn = decode(&code, at, 0).expect("an instruction the back end emits");
            text.push(insn.text);
            at += insn.len;
        }
        (code, text)
    }

    #[test]
    fn a_read_is_one_load_of_the_register_width() {
        let cases: [(u32, &[u8], &str); 4] = [
            (1, &[0x41, 0x0F, 0xB6, 0x03], "movzx eax, byte [r11]"),
            (2, &[0x41, 0x0F, 0xB7, 0x03], "movzx eax, word [r11]"),
            (4, &[0x41, 0x8B, 0x03], "mov eax, dword [r11]"),
            (8, &[0x49, 0x8B, 0x03], "mov rax, qword [r11]"),
        ];
        for (bytes, load, text) in cases {
            let (code, insns) = shown(|a| read(a, 0x4000_0004, bytes, Reg::Rax));
            // mov r11d, 0x40000004
            let mut want = vec![0x41, 0xBB, 0x04, 0x00, 0x00, 0x40];
            want.extend_from_slice(load);
            assert_eq!(code, want, "{bytes} bytes: {insns:?}");
            assert_eq!(insns.len(), 2, "{insns:?}");
            assert_eq!(insns[1], text);
        }
    }

    #[test]
    fn a_write_is_one_store_of_the_register_width() {
        let cases: [(u32, &[u8], &str); 4] = [
            (1, &[0x41, 0x88, 0x0B], "mov byte [r11], cl"),
            (2, &[0x66, 0x41, 0x89, 0x0B], "mov word [r11], cx"),
            (4, &[0x41, 0x89, 0x0B], "mov dword [r11], ecx"),
            (8, &[0x49, 0x89, 0x0B], "mov qword [r11], rcx"),
        ];
        for (bytes, store, text) in cases {
            let (code, insns) = shown(|a| write(a, 0x4000_0418, bytes, Reg::Rcx));
            let mut want = vec![0x41, 0xBB, 0x18, 0x04, 0x00, 0x40];
            want.extend_from_slice(store);
            assert_eq!(code, want, "{bytes} bytes: {insns:?}");
            assert_eq!(insns[1], text);
        }
    }

    /// A byte store from a register numbered 4 to 7 needs a REX prefix,
    /// or it would store `ah` and the others instead.
    #[test]
    fn a_byte_store_from_sil_is_sil() {
        let (code, insns) = shown(|a| write(a, 0x10, 1, Reg::Rsi));
        assert_eq!(&code[6..], &[0x41, 0x88, 0x33], "{insns:?}");
        assert_eq!(insns[1], "mov byte [r11], sil");
    }

    #[test]
    fn an_address_past_four_gibibytes_takes_movabs() {
        let (code, insns) = shown(|a| read(a, 0x1_2345_6780, 4, Reg::Rdx));
        assert_eq!(
            &code[..10],
            &[0x49, 0xBB, 0x80, 0x67, 0x45, 0x23, 0x01, 0x00, 0x00, 0x00],
            "{insns:?}"
        );
        assert_eq!(insns.len(), 2, "{insns:?}");
        assert_eq!(insns[1], "mov edx, dword [r11]");
    }

    /// The top of the 32-bit space stays the short form: the immediate is
    /// zero extended, not sign extended.
    #[test]
    fn the_top_of_the_low_four_gibibytes_is_short() {
        let (code, _) = shown(|a| write(a, 0xE000_E010, 4, Reg::Rax));
        assert_eq!(&code[..6], &[0x41, 0xBB, 0x10, 0xE0, 0x00, 0xE0]);
    }
}
