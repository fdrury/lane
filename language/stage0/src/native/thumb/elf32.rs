//! The ELF32 executable writer for the Cortex-M target: a static,
//! little-endian ARM executable (`EM_ARM`, EABI version 5) that a debug
//! probe or an emulator loads as it is.
//!
//! Two loadable segments: flash (the vector table, code and read-only
//! data, read and execute) and RAM (`.data`, whose bytes are stored in
//! flash after the read-only data and copied by the reset handler, then
//! `.bss`, zeroed by it). The stack is the rest of RAM, above `.bss`, and
//! takes no bytes in the file. Section headers and a symbol table name
//! each routine, so `arm-none-eabi-objdump`, `llvm-objdump` and GDB show
//! the code by name. Compared: GNU ld and LLD place the same sections from
//! a linker script (`MEMORY { FLASH ..., RAM ... }`); cortex-m-rt ships
//! that script as `link.x` with `memory.x` from the board; Lane writes the
//! file itself from the chip's target file (`layout.rs`), so there is no
//! script to drift from it.

/// One stretch of the image.
pub struct Image<'a> {
    /// Flash: where its first byte (the vector table) is.
    pub flash_base: u32,
    /// The vector table, code and read-only data, in that order.
    pub flash: &'a [u8],
    /// Where in `flash` the code starts and the read-only data starts.
    pub code_at: u32,
    pub rodata_at: u32,
    /// RAM: `.data` first, then `.bss`.
    pub ram_base: u32,
    pub data: &'a [u8],
    pub bss: u32,
    /// The entry point (the reset handler), with its Thumb bit.
    pub entry: u32,
    /// Each routine: its name, its address with the Thumb bit, its size.
    pub symbols: &'a [(String, u32, u32)],
}

const SHT_PROGBITS: u32 = 1;
const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_NOBITS: u32 = 8;
const SHF_WRITE: u32 = 1;
const SHF_ALLOC: u32 = 2;
const SHF_EXECINSTR: u32 = 4;

fn u16le(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn u32le(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn pad_to(out: &mut Vec<u8>, align: usize) {
    while out.len() % align != 0 {
        out.push(0);
    }
}

/// Where `.data`'s bytes are kept in flash: after the read-only data,
/// 4-byte aligned.
pub fn data_load_address(flash_base: u32, flash_len: usize) -> u32 {
    flash_base + (flash_len as u32).div_ceil(4) * 4
}

pub fn write(img: &Image) -> Vec<u8> {
    const EHDR: usize = 52;
    const PHDR: usize = 32;
    let phnum = 2;
    let mut out = vec![0u8; EHDR + PHDR * phnum];
    pad_to(&mut out, 16);
    let flash_off = out.len();
    out.extend_from_slice(img.flash);
    pad_to(&mut out, 4);
    let data_off = out.len();
    out.extend_from_slice(img.data);
    pad_to(&mut out, 4);
    let data_lma = data_load_address(img.flash_base, img.flash.len());

    // Symbols: a null one, then each routine (STT_FUNC, global).
    let mut strtab = vec![0u8];
    let mut symtab = vec![0u8; 16];
    for (name, addr, size) in img.symbols {
        let at = strtab.len() as u32;
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);
        u32le(&mut symtab, at);
        u32le(&mut symtab, *addr);
        u32le(&mut symtab, *size);
        symtab.push(0x12); // STB_GLOBAL, STT_FUNC
        symtab.push(0);
        u16le(&mut symtab, 1); // .text
    }
    let symtab_off = out.len();
    out.extend_from_slice(&symtab);
    let strtab_off = out.len();
    out.extend_from_slice(&strtab);
    let names = [
        "",
        ".text",
        ".rodata",
        ".data",
        ".bss",
        ".symtab",
        ".strtab",
        ".shstrtab",
    ];
    let mut shstr = Vec::new();
    let mut name_at = Vec::new();
    for n in names {
        name_at.push(shstr.len() as u32);
        shstr.extend_from_slice(n.as_bytes());
        shstr.push(0);
    }
    let shstr_off = out.len();
    out.extend_from_slice(&shstr);
    pad_to(&mut out, 4);
    let shoff = out.len();
    // (name, type, flags, addr, offset, size, link, info, align, entsize)
    let text_len = img.rodata_at;
    let ro_len = img.flash.len() as u32 - img.rodata_at;
    let sections: [(u32, u32, u32, u32, u32, u32, u32, u32, u32, u32); 8] = [
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
        (
            name_at[1],
            SHT_PROGBITS,
            SHF_ALLOC | SHF_EXECINSTR,
            img.flash_base,
            flash_off as u32,
            text_len,
            0,
            0,
            4,
            0,
        ),
        (
            name_at[2],
            SHT_PROGBITS,
            SHF_ALLOC,
            img.flash_base + img.rodata_at,
            (flash_off as u32) + img.rodata_at,
            ro_len,
            0,
            0,
            1,
            0,
        ),
        (
            name_at[3],
            SHT_PROGBITS,
            SHF_ALLOC | SHF_WRITE,
            img.ram_base,
            data_off as u32,
            img.data.len() as u32,
            0,
            0,
            8,
            0,
        ),
        (
            name_at[4],
            SHT_NOBITS,
            SHF_ALLOC | SHF_WRITE,
            img.ram_base + img.data.len() as u32,
            data_off as u32 + img.data.len() as u32,
            img.bss,
            0,
            0,
            8,
            0,
        ),
        (
            name_at[5],
            SHT_SYMTAB,
            0,
            0,
            symtab_off as u32,
            symtab.len() as u32,
            6,
            1,
            4,
            16,
        ),
        (
            name_at[6],
            SHT_STRTAB,
            0,
            0,
            strtab_off as u32,
            strtab.len() as u32,
            0,
            0,
            1,
            0,
        ),
        (
            name_at[7],
            SHT_STRTAB,
            0,
            0,
            shstr_off as u32,
            shstr.len() as u32,
            0,
            0,
            1,
            0,
        ),
    ];
    for s in sections {
        for v in [s.0, s.1, s.2, s.3, s.4, s.5, s.6, s.7, s.8, s.9] {
            u32le(&mut out, v);
        }
    }

    // The ELF header.
    let mut h = Vec::new();
    h.extend_from_slice(&[0x7F, b'E', b'L', b'F', 1, 1, 1, 0]);
    h.extend_from_slice(&[0; 8]);
    u16le(&mut h, 2); // ET_EXEC
    u16le(&mut h, 40); // EM_ARM
    u32le(&mut h, 1);
    u32le(&mut h, img.entry);
    u32le(&mut h, EHDR as u32);
    u32le(&mut h, shoff as u32);
    u32le(&mut h, 0x0500_0400); // EABI 5, hard-float ABI
    u16le(&mut h, EHDR as u16);
    u16le(&mut h, PHDR as u16);
    u16le(&mut h, phnum as u16);
    u16le(&mut h, 40);
    u16le(&mut h, sections.len() as u16);
    u16le(&mut h, 7);
    // Program headers: flash (R+X), then RAM (R+W) loaded from flash.
    let flash_total = img.flash.len() as u32;
    let ph = |off: u32, vaddr: u32, paddr: u32, filesz: u32, memsz: u32, flags: u32| {
        let mut p = Vec::new();
        for v in [1, off, vaddr, paddr, filesz, memsz, flags, 4] {
            u32le(&mut p, v);
        }
        p
    };
    h.extend(ph(
        flash_off as u32,
        img.flash_base,
        img.flash_base,
        flash_total,
        flash_total,
        5,
    ));
    h.extend(ph(
        data_off as u32,
        img.ram_base,
        data_lma,
        img.data.len() as u32,
        img.data.len() as u32 + img.bss,
        6,
    ));
    out[..h.len()].copy_from_slice(&h);
    out
}
