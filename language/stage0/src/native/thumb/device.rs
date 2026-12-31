//! A register access on the Cortex-M4 (LN-561, proposal 4.3): one load
//! or one store of exactly the register's width at the address in the
//! chip's target file: `ldrb`, `ldrh` or `ldr`, `strb`, `strh` or `str`,
//! never split, widened, merged or moved past another access.
//!
//! The address goes into r12 with `movw` and `movt` (the two halves,
//! no literal pool), then one access with no offset. The Cortex-M4's
//! peripheral and system regions are device memory, where the processor
//! keeps every access, in order, at its width, so the instruction is
//! enough; barriers for ordering against normal memory are LN-564.
//!
//! An 8-byte register can't be one access on a 32-bit bus (`ldrd` is two
//! loads), so it is refused (L1300, LN-2006), as is an address past
//! 32 bits.
//!
//! A device is a task step's parameter, so a program reaches this
//! through Oven on SysTick (`gen/kernel.rs`, LN-2005): `read_device` and
//! `write_device` in a job, and a test program's scenario writing as the
//! device. The selection is tested on its bytes against Capstone, as the
//! x86-64 one is, and in the emulator against the VM.

use super::asm::*;

/// The register that holds the address for one access.
const ADDRESS: Reg = R12;

/// Why an access can't be built, in the words of L1300.
pub fn refusal(address: u64, bytes: u32) -> Option<String> {
    if u32::try_from(address).is_err() {
        return Some(format!("a register at {address:#x}, past 32 bits"));
    }
    match bytes {
        1 | 2 | 4 => None,
        _ => Some(format!("a register of {bytes} bytes as one access")),
    }
}

fn size(bytes: u32) -> Size {
    match bytes {
        1 => Size::B,
        2 => Size::H,
        _ => Size::W,
    }
}

/// Load the register of `bytes` bytes at `address` into `dst`, zero
/// extended. `refusal` must have said yes.
pub fn read(a: &mut Asm, address: u64, bytes: u32, dst: Reg) {
    debug_assert!(refusal(address, bytes).is_none());
    a.mov32(ADDRESS, address as u32);
    a.mem(true, size(bytes), dst, ADDRESS, 0);
}

/// Store the low `bytes` bytes of `src` to the register at `address`.
pub fn write(a: &mut Asm, address: u64, bytes: u32, src: Reg) {
    debug_assert!(refusal(address, bytes).is_none());
    a.mov32(ADDRESS, address as u32);
    a.mem(false, size(bytes), src, ADDRESS, 0);
}
