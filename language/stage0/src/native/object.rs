//! Relocatable object files for a library C calls (R54, LN-023): an ELF64
//! object (`.o`) for Linux and a COFF object (`.obj`) for Windows, which
//! the system's own linker joins to a C program.
//!
//! Both hold the same four parts as an executable (`elf.rs`, `pe.rs`):
//! the code, the read-only data, the data, and the zeroed data, each a
//! section of its own. Code reaches the data only through RIP-relative
//! operands (each a [`Reloc`] of the encoder), so each becomes a 32-bit
//! PC-relative relocation against the section's own symbol: ELF's
//! `R_X86_64_PC32` with its addend in the entry, COFF's
//! `IMAGE_REL_AMD64_REL32` with its addend in the code. On Windows an
//! import slot (`call [rip + slot]`) becomes a reference to the import
//! library's `__imp_` symbol (`__imp_WriteFile`), which `kernel32.lib`
//! gives; a Linux library calls the kernel itself and imports nothing.
//! Calls between routines are already resolved: the code is one section.
//!
//! The only global symbols are the library's entry points (each exported
//! routine's C wrapper and the initialization), so nothing else of Lane's
//! can clash with a name of the C program. The ELF object marks its stack
//! as not executable (`.note.GNU-stack`). The output is deterministic: no
//! time stamps.

use super::pe::{Image, StaticPlace};
use super::x86::Assembled;

/// One global symbol: its name and where its code starts and ends.
pub struct Export {
    pub name: String,
    pub at: usize,
    pub size: usize,
}

fn put16(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn put32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn put64(b: &mut Vec<u8>, v: u64) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn pad_to(b: &mut Vec<u8>, align: usize) {
    while !b.len().is_multiple_of(align) {
        b.push(0);
    }
}

/// The part each symbol of the image is in, and its offset there: 1 the
/// read-only data, 2 the data, 3 the zeroed data (0 is the code).
fn place(img: &Image, r: &super::x86::Reloc) -> Result<(usize, i64), String> {
    match img.static_place(r.symbol) {
        Some(StaticPlace::Rdata(o)) => Ok((1, o as i64)),
        Some(StaticPlace::Data(o)) => Ok((2, o as i64)),
        Some(StaticPlace::Bss(o)) => Ok((3, o as i64)),
        None => Err(format!("symbol {} is not static data", r.symbol.0)),
    }
}

// ----- ELF64 -------------------------------------------------------------

const SHT_PROGBITS: u32 = 1;
const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_RELA: u32 = 4;
const SHT_NOBITS: u32 = 8;
const SHF_WRITE: u64 = 1;
const SHF_ALLOC: u64 = 2;
const SHF_EXECINSTR: u64 = 4;
const SHF_INFO_LINK: u64 = 0x40;
const R_X86_64_PC32: u64 = 2;

/// An ELF64 relocatable object for x86-64 Linux: `.text`, `.rodata`,
/// `.data`, `.bss`, the relocations of `.text`, the symbols, and an empty
/// `.note.GNU-stack`.
pub fn elf(img: &Image, code: &Assembled, exports: &[Export]) -> Result<Vec<u8>, String> {
    if img.has_imports() {
        return Err("a Linux object imports nothing".into());
    }
    img.check_size().map_err(|e| e.to_string())?;
    // Symbols: null, the four sections' (local), then the exports.
    let mut strtab = vec![0u8];
    let mut symtab = vec![0u8; 24];
    for shndx in 1..=4u16 {
        put32(&mut symtab, 0);
        symtab.push(3); // STB_LOCAL, STT_SECTION
        symtab.push(0);
        put16(&mut symtab, shndx);
        put64(&mut symtab, 0);
        put64(&mut symtab, 0);
    }
    let first_global = 5u32;
    for e in exports {
        let name = strtab.len() as u32;
        strtab.extend_from_slice(e.name.as_bytes());
        strtab.push(0);
        put32(&mut symtab, name);
        symtab.push((1 << 4) | 2); // STB_GLOBAL, STT_FUNC
        symtab.push(0); // STV_DEFAULT
        put16(&mut symtab, 1);
        put64(&mut symtab, e.at as u64);
        put64(&mut symtab, e.size as u64);
    }
    let mut rela = Vec::new();
    for r in &code.relocs {
        let (part, offset) = place(img, r)?;
        let addend = offset + r.addend as i64 - (r.next_ip - r.at) as i64;
        put64(&mut rela, r.at as u64);
        put64(&mut rela, ((part as u64 + 1) << 32) | R_X86_64_PC32);
        put64(&mut rela, addend as u64);
    }
    let names = [
        "",
        ".text",
        ".rodata",
        ".data",
        ".bss",
        ".rela.text",
        ".symtab",
        ".strtab",
        ".shstrtab",
        ".note.GNU-stack",
    ];
    let mut shstrtab = Vec::new();
    let mut name_at = Vec::new();
    for n in names {
        name_at.push(shstrtab.len() as u32);
        shstrtab.extend_from_slice(n.as_bytes());
        shstrtab.push(0);
    }
    // (type, flags, bytes or size, link, info, align, entsize)
    struct S<'a> {
        kind: u32,
        flags: u64,
        bytes: Option<&'a [u8]>,
        size: u64,
        link: u32,
        info: u32,
        align: u64,
        entsize: u64,
    }
    let s = |kind, flags, bytes: &'static [u8], align| S {
        kind,
        flags,
        bytes: Some(bytes),
        size: 0,
        link: 0,
        info: 0,
        align,
        entsize: 0,
    };
    let sections = [
        S {
            bytes: Some(&code.code),
            ..s(SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, &[], 16)
        },
        S {
            bytes: Some(img.rdata_bytes()),
            ..s(SHT_PROGBITS, SHF_ALLOC, &[], 16)
        },
        S {
            bytes: Some(img.data_bytes()),
            ..s(SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, &[], 16)
        },
        S {
            kind: SHT_NOBITS,
            bytes: None,
            size: img.bss_size() as u64,
            ..s(SHT_NOBITS, SHF_ALLOC | SHF_WRITE, &[], 16)
        },
        S {
            bytes: Some(&rela),
            link: 6,
            info: 1,
            entsize: 24,
            ..s(SHT_RELA, SHF_INFO_LINK, &[], 8)
        },
        S {
            bytes: Some(&symtab),
            link: 7,
            info: first_global,
            entsize: 24,
            ..s(SHT_SYMTAB, 0, &[], 8)
        },
        S {
            bytes: Some(&strtab),
            ..s(SHT_STRTAB, 0, &[], 1)
        },
        S {
            bytes: Some(&shstrtab),
            ..s(SHT_STRTAB, 0, &[], 1)
        },
        s(SHT_PROGBITS, 0, &[], 1),
    ];
    let mut out = Vec::new();
    out.extend_from_slice(b"\x7fELF");
    out.push(2); // ELFCLASS64
    out.push(1); // little-endian
    out.push(1); // EV_CURRENT
    out.push(0); // System V ABI
    out.extend_from_slice(&[0; 8]);
    put16(&mut out, 1); // ET_REL
    put16(&mut out, 62); // EM_X86_64
    put32(&mut out, 1);
    put64(&mut out, 0); // entry
    put64(&mut out, 0); // program headers
    let shoff_at = out.len();
    put64(&mut out, 0); // section headers, patched below
    put32(&mut out, 0); // flags
    put16(&mut out, 64);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, 64);
    put16(&mut out, names.len() as u16);
    put16(&mut out, 8); // .shstrtab
    let mut offsets = Vec::new();
    for sec in &sections {
        pad_to(&mut out, sec.align.max(1) as usize);
        offsets.push(out.len() as u64);
        if let Some(b) = sec.bytes {
            out.extend_from_slice(b);
        }
    }
    pad_to(&mut out, 8);
    let shoff = out.len() as u64;
    out[shoff_at..shoff_at + 8].copy_from_slice(&shoff.to_le_bytes());
    out.extend_from_slice(&[0; 64]);
    for (k, sec) in sections.iter().enumerate() {
        put32(&mut out, name_at[k + 1]);
        put32(&mut out, sec.kind);
        put64(&mut out, sec.flags);
        put64(&mut out, 0);
        put64(&mut out, offsets[k]);
        put64(&mut out, sec.bytes.map_or(sec.size, |b| b.len() as u64));
        put32(&mut out, sec.link);
        put32(&mut out, sec.info);
        put64(&mut out, sec.align);
        put64(&mut out, sec.entsize);
    }
    Ok(out)
}

// ----- COFF --------------------------------------------------------------

const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_REL_AMD64_REL32: u16 = 4;
const IMAGE_SYM_CLASS_EXTERNAL: u8 = 2;
const IMAGE_SYM_CLASS_STATIC: u8 = 3;
const IMAGE_SYM_DTYPE_FUNCTION: u16 = 0x20;
/// Code, aligned to 16, executable and readable.
const TEXT: u32 = 0x6050_0020;
/// Initialized data, aligned to 16, readable.
const RDATA: u32 = 0x4050_0040;
/// Initialized data, aligned to 16, readable and writable.
const DATA: u32 = 0xC050_0040;
/// Zeroed data, aligned to 16, readable and writable.
const BSS: u32 = 0xC050_0080;

/// A COFF object for x86-64 Windows: `.text`, `.rdata`, `.data` and
/// `.bss`, the relocations of `.text`, and the symbols: each section's,
/// the `__imp_` slot of each kernel32 function the code calls, and the
/// exports.
pub fn coff(img: &Image, code: &Assembled, exports: &[Export]) -> Result<Vec<u8>, String> {
    img.check_size().map_err(|e| e.to_string())?;
    let mut text = code.code.clone();
    let mut strings: Vec<u8> = Vec::new();
    let mut symbols: Vec<u8> = Vec::new();
    let mut count = 0u32;
    let name_field = |name: &str, strings: &mut Vec<u8>| -> [u8; 8] {
        let mut f = [0u8; 8];
        if name.len() <= 8 {
            f[..name.len()].copy_from_slice(name.as_bytes());
        } else {
            let at = 4 + strings.len() as u32;
            strings.extend_from_slice(name.as_bytes());
            strings.push(0);
            f[4..].copy_from_slice(&at.to_le_bytes());
        }
        f
    };
    // Each section's symbol (2 entries each: the symbol and its aux
    // record), numbered 0, 2, 4, 6. The aux records' relocation counts
    // are filled in once known.
    let section_names = [".text", ".rdata", ".data", ".bss"];
    let mut aux_at = Vec::new();
    for (k, n) in section_names.iter().enumerate() {
        symbols.extend_from_slice(&name_field(n, &mut strings));
        put32(&mut symbols, 0);
        put16(&mut symbols, k as u16 + 1);
        put16(&mut symbols, 0);
        symbols.push(IMAGE_SYM_CLASS_STATIC);
        symbols.push(1);
        aux_at.push(symbols.len());
        symbols.extend_from_slice(&[0; 18]);
        count += 2;
    }
    // The relocations, and an external symbol for each import slot.
    let mut imports: Vec<(String, u32)> = Vec::new();
    let mut relocs = Vec::new();
    for r in &code.relocs {
        let (symbol, offset) = match img.import_name(r.symbol) {
            Some(f) => {
                let name = format!("__imp_{f}");
                let index = match imports.iter().find(|(n, _)| *n == name) {
                    Some((_, i)) => *i,
                    None => {
                        let i = count;
                        symbols.extend_from_slice(&name_field(&name, &mut strings));
                        put32(&mut symbols, 0);
                        put16(&mut symbols, 0); // undefined
                        put16(&mut symbols, 0);
                        symbols.push(IMAGE_SYM_CLASS_EXTERNAL);
                        symbols.push(0);
                        count += 1;
                        imports.push((name, i));
                        i
                    }
                };
                (index, 0i64)
            }
            None => {
                let (part, offset) = place(img, r)?;
                (2 * part as u32, offset)
            }
        };
        let addend = offset + r.addend as i64 - (r.next_ip - r.at - 4) as i64;
        let addend = i32::try_from(addend).map_err(|_| "an offset past 2 GiB".to_string())?;
        text[r.at..r.at + 4].copy_from_slice(&addend.to_le_bytes());
        put32(&mut relocs, r.at as u32);
        put32(&mut relocs, symbol);
        put16(&mut relocs, IMAGE_REL_AMD64_REL32);
    }
    let reloc_count = code.relocs.len();
    if reloc_count > 0xFFFF {
        return Err("more than 65,535 relocations".into());
    }
    for e in exports {
        symbols.extend_from_slice(&name_field(&e.name, &mut strings));
        put32(&mut symbols, e.at as u32);
        put16(&mut symbols, 1);
        put16(&mut symbols, IMAGE_SYM_DTYPE_FUNCTION);
        symbols.push(IMAGE_SYM_CLASS_EXTERNAL);
        symbols.push(0);
        count += 1;
    }
    let rdata = img.rdata_bytes();
    let data = img.data_bytes();
    let bss = img.bss_size();
    // Lay out: header, section table, then each section's bytes, the
    // relocations, the symbols, the string table.
    let header = 20 + 40 * 4;
    let text_at = header;
    let relocs_at = text_at + text.len();
    let rdata_at = relocs_at + relocs.len();
    let data_at = rdata_at + rdata.len();
    let symbols_at = data_at + data.len();
    // The aux records: section length, relocation count, line numbers 0,
    // checksum 0, section number 0 (not a COMDAT), selection 0.
    let lengths = [
        text.len() as u32,
        rdata.len() as u32,
        data.len() as u32,
        bss,
    ];
    for (k, at) in aux_at.iter().enumerate() {
        let mut aux = Vec::new();
        put32(&mut aux, lengths[k]);
        put16(&mut aux, if k == 0 { reloc_count as u16 } else { 0 });
        aux.resize(18, 0);
        symbols[*at..*at + 18].copy_from_slice(&aux);
    }
    let mut out = Vec::new();
    put16(&mut out, IMAGE_FILE_MACHINE_AMD64);
    put16(&mut out, 4);
    put32(&mut out, 0); // no time stamp: the output is deterministic
    put32(&mut out, symbols_at as u32);
    put32(&mut out, count);
    put16(&mut out, 0);
    put16(&mut out, 0);
    let section =
        |out: &mut Vec<u8>, name: &str, size: u32, at: usize, rel: (usize, usize), ch: u32| {
            let mut n = [0u8; 8];
            n[..name.len()].copy_from_slice(name.as_bytes());
            out.extend_from_slice(&n);
            put32(out, 0);
            put32(out, 0);
            put32(out, size);
            put32(out, if at == 0 { 0 } else { at as u32 });
            put32(out, rel.0 as u32);
            put32(out, 0);
            put16(out, rel.1 as u16);
            put16(out, 0);
            put32(out, ch);
        };
    section(
        &mut out,
        ".text",
        text.len() as u32,
        text_at,
        (if reloc_count > 0 { relocs_at } else { 0 }, reloc_count),
        TEXT,
    );
    let present = |len: usize, at: usize| if len == 0 { 0 } else { at };
    section(
        &mut out,
        ".rdata",
        rdata.len() as u32,
        present(rdata.len(), rdata_at),
        (0, 0),
        RDATA,
    );
    section(
        &mut out,
        ".data",
        data.len() as u32,
        present(data.len(), data_at),
        (0, 0),
        DATA,
    );
    section(&mut out, ".bss", bss, 0, (0, 0), BSS);
    debug_assert_eq!(out.len(), header);
    out.extend_from_slice(&text);
    out.extend_from_slice(&relocs);
    out.extend_from_slice(rdata);
    out.extend_from_slice(data);
    out.extend_from_slice(&symbols);
    put32(&mut out, 4 + strings.len() as u32);
    out.extend_from_slice(&strings);
    Ok(out)
}
