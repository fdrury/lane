//! A minimal ELF64 writer: static Linux x86-64 executables.
//!
//! The executable has no interpreter (no dynamic loader), no libc, and no
//! section headers: the kernel needs only the ELF header and the program
//! headers. With debug information, section headers describe the loaded
//! parts (`.text`, `.rodata`, `.data`, `.bss`) and the unloaded sections,
//! which follow every loaded byte in the file, from a page boundary: the
//! DWARF sections (`--debug-info=embedded`), or `.gnu_debuglink`, naming
//! the `.debug` file `write_debug_file` writes (`--debug-info`). It is
//! position independent (`ET_DYN`), because code reaches its data only
//! through RIP-relative operands, so it needs no relocations and the
//! kernel can load it anywhere (ASLR).
//!
//! File layout, each part starting on a page boundary at the same offset
//! as its address (so every segment's offset and address agree modulo the
//! page size, as the kernel requires):
//! - the ELF header and the program headers (not loaded);
//! - the code: read and execute;
//! - the read-only data: read;
//! - the initialized data, then the zeroed data, which takes memory but
//!   no file bytes: read and write.
//!
//! The stack is not the kernel's: the runtime switches to a stack in the
//! zeroed data, sized from the call graph (Lane has no recursion), so a
//! program never depends on `ulimit -s`. The output is deterministic.

use super::pe::{Addresses, Image, PeError, StaticPlace};
use super::x86::Assembled;

const PAGE: u64 = 0x1000;
const EHDR_SIZE: u64 = 64;
const PHDR_SIZE: u64 = 56;

const PT_LOAD: u32 = 1;
const PT_GNU_STACK: u32 = 0x6474_e551;
const PF_X: u32 = 1;
const PF_W: u32 = 2;
const PF_R: u32 = 4;

fn page_up(v: u64) -> u64 {
    v.div_ceil(PAGE) * PAGE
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

/// One program header.
struct Segment {
    kind: u32,
    flags: u32,
    offset: u64,
    address: u64,
    file_size: u64,
    memory_size: u64,
    align: u64,
}

const SHT_PROGBITS: u32 = 1;
const SHT_STRTAB: u32 = 3;
const SHT_NOBITS: u32 = 8;
const SHF_WRITE: u64 = 1;
const SHF_ALLOC: u64 = 2;
const SHF_EXECINSTR: u64 = 4;
const SHDR_SIZE: u64 = 64;

/// Where the code, the read-only data, the data and the zeroed data go,
/// and where the zeroed data ends, for code of `code_len` bytes; checked
/// once against the reach of a 32-bit RIP-relative displacement.
fn layout(img: &Image, code_len: usize) -> Result<(u64, u64, u64, u64, u64), PeError> {
    let text_at = PAGE;
    let rdata_at = page_up(text_at + code_len as u64);
    let data_at = page_up(rdata_at + img.rdata_bytes().len() as u64);
    let bss_at = page_up(data_at + img.data_bytes().len() as u64);
    let end = bss_at + img.bss_size() as u64;
    if end > i32::MAX as u64 {
        return Err(PeError::TooLarge);
    }
    Ok((text_at, rdata_at, data_at, bss_at, end))
}

/// The address each part is loaded at, relative to where the kernel puts
/// the executable (`ET_DYN`): what its debug information gives.
pub fn addresses(img: &Image, code_len: usize) -> Result<Addresses, PeError> {
    let (text, rdata, data, bss, _) = layout(img, code_len)?;
    Ok(Addresses {
        text,
        rdata,
        data,
        bss,
    })
}

/// Link `code` with `img`'s static data into an ELF executable whose
/// entry point is at offset `entry` of the code. `img` must import
/// nothing: a Linux program makes system calls itself.
#[cfg(test)]
pub fn write(img: &Image, code: &Assembled, entry: usize) -> Result<Vec<u8>, PeError> {
    write_with_debug(img, code, entry, &[])
}

/// The loaded parts' addresses and the program headers that load them.
struct Loaded {
    text_at: u64,
    rdata_at: u64,
    data_at: u64,
    bss_at: u64,
    segments: Vec<Segment>,
}

fn loaded(img: &Image, code_len: usize) -> Result<Loaded, PeError> {
    let rdata = img.rdata_bytes();
    let data = img.data_bytes();
    let bss = img.bss_size() as u64;
    let (text_at, rdata_at, data_at, bss_at, end) = layout(img, code_len)?;
    let mut segments = vec![Segment {
        kind: PT_LOAD,
        flags: PF_R | PF_X,
        offset: text_at,
        address: text_at,
        file_size: code_len as u64,
        memory_size: code_len as u64,
        align: PAGE,
    }];
    if !rdata.is_empty() {
        segments.push(Segment {
            kind: PT_LOAD,
            flags: PF_R,
            offset: rdata_at,
            address: rdata_at,
            file_size: rdata.len() as u64,
            memory_size: rdata.len() as u64,
            align: PAGE,
        });
    }
    if !data.is_empty() || bss > 0 {
        // One writable segment: the data from the file, then zeroes up to
        // the end of the zeroed data (the kernel fills them).
        segments.push(Segment {
            kind: PT_LOAD,
            flags: PF_R | PF_W,
            offset: data_at,
            address: data_at,
            file_size: data.len() as u64,
            memory_size: end - data_at,
            align: PAGE,
        });
    }
    // The kernel's stack is not executable either.
    segments.push(Segment {
        kind: PT_GNU_STACK,
        flags: PF_R | PF_W,
        offset: 0,
        address: 0,
        file_size: 0,
        memory_size: 0,
        align: 16,
    });
    debug_assert!(EHDR_SIZE + PHDR_SIZE * segments.len() as u64 <= PAGE);
    Ok(Loaded {
        text_at,
        rdata_at,
        data_at,
        bss_at,
        segments,
    })
}

/// The ELF header and the program headers, with no section headers yet.
fn headers(out: &mut Vec<u8>, entry: u64, segments: &[Segment]) {
    out.extend_from_slice(b"\x7fELF");
    out.push(2); // ELFCLASS64
    out.push(1); // ELFDATA2LSB
    out.push(1); // EV_CURRENT
    out.push(0); // ELFOSABI_SYSV
    out.resize(16, 0);
    put16(out, 3); // ET_DYN: position independent
    put16(out, 62); // EM_X86_64
    put32(out, 1); // EV_CURRENT
    put64(out, entry);
    put64(out, EHDR_SIZE); // program headers follow
    put64(out, 0); // no section headers
    put32(out, 0); // flags
    put16(out, EHDR_SIZE as u16);
    put16(out, PHDR_SIZE as u16);
    put16(out, segments.len() as u16);
    put16(out, 64); // section header size
    put16(out, 0); // no sections
    put16(out, 0); // no section name table
    for s in segments {
        put32(out, s.kind);
        put32(out, s.flags);
        put64(out, s.offset);
        put64(out, s.address);
        put64(out, s.address); // physical address: unused
        put64(out, s.file_size);
        put64(out, s.memory_size);
        put64(out, s.align);
    }
}

/// One section header: (name, type, flags, address, offset, size,
/// alignment).
type Shdr = (u32, u32, u64, u64, u64, u64, u64);

/// The section names and headers being gathered: the null section first.
struct Shdrs {
    names: Vec<u8>,
    headers: Vec<Shdr>,
}

impl Shdrs {
    fn new() -> Shdrs {
        Shdrs {
            names: vec![0],
            headers: vec![(0, 0, 0, 0, 0, 0, 0)],
        }
    }

    fn add(&mut self, name: &str, kind: u32, flags: u64, rest: (u64, u64, u64, u64)) {
        let at = self.names.len() as u32;
        self.names.extend_from_slice(name.as_bytes());
        self.names.push(0);
        let (address, offset, size, align) = rest;
        self.headers
            .push((at, kind, flags, address, offset, size, align));
    }

    /// The loaded parts, where they are: in the executable with their
    /// bytes at the same offsets as their addresses; in a separate debug
    /// file (`nobits`) as headers only, at the same addresses, as
    /// `objcopy --only-keep-debug` leaves them, so a debugger maps the
    /// file's sections onto the executable's.
    fn loaded(&mut self, img: &Image, code_len: usize, at: &Loaded, nobits: Option<u64>) {
        let (rdata, data, bss) = (
            img.rdata_bytes().len() as u64,
            img.data_bytes().len() as u64,
            img.bss_size() as u64,
        );
        let kind = |k: u32| if nobits.is_some() { SHT_NOBITS } else { k };
        let offset = |o: u64| nobits.unwrap_or(o);
        self.add(
            ".text",
            kind(SHT_PROGBITS),
            SHF_ALLOC | SHF_EXECINSTR,
            (at.text_at, offset(at.text_at), code_len as u64, 16),
        );
        if rdata > 0 {
            self.add(
                ".rodata",
                kind(SHT_PROGBITS),
                SHF_ALLOC,
                (at.rdata_at, offset(at.rdata_at), rdata, 8),
            );
        }
        if data > 0 {
            self.add(
                ".data",
                kind(SHT_PROGBITS),
                SHF_ALLOC | SHF_WRITE,
                (at.data_at, offset(at.data_at), data, 8),
            );
        }
        if bss > 0 {
            self.add(
                ".bss",
                SHT_NOBITS,
                SHF_ALLOC | SHF_WRITE,
                (at.bss_at, offset(at.bss_at), bss, 16),
            );
        }
    }

    /// Each (name, bytes) as a section that is not loaded, appended to
    /// `out`.
    fn unloaded(&mut self, out: &mut Vec<u8>, sections: &[(&str, Vec<u8>)]) {
        for (section, bytes) in sections {
            // `.gnu_debuglink` ends in a 4-byte CRC, aligned.
            let align = if *section == GNU_DEBUGLINK { 4 } else { 1 };
            out.resize(out.len().div_ceil(align) * align, 0);
            let at = out.len() as u64;
            self.add(
                section,
                SHT_PROGBITS,
                0,
                (0, at, bytes.len() as u64, align as u64),
            );
            out.extend_from_slice(bytes);
        }
    }

    /// The section name table, then the section headers, at the end of
    /// `out`; the ELF header's three section-header fields (e_shoff,
    /// e_shnum, e_shstrndx) say where.
    fn finish(mut self, out: &mut Vec<u8>) {
        let at = self.names.len() as u32;
        self.names.extend_from_slice(b".shstrtab\0");
        self.headers.push((
            at,
            SHT_STRTAB,
            0,
            0,
            out.len() as u64,
            self.names.len() as u64,
            1,
        ));
        out.extend_from_slice(&self.names);
        out.resize(out.len().div_ceil(8) * 8, 0);
        let shoff = out.len() as u64;
        for &(name, kind, flags, address, offset, size, align) in &self.headers {
            put32(out, name);
            put32(out, kind);
            put64(out, flags);
            put64(out, address);
            put64(out, offset);
            put64(out, size);
            put32(out, 0); // link
            put32(out, 0); // info
            put64(out, align);
            put64(out, 0); // entry size
        }
        out[40..48].copy_from_slice(&shoff.to_le_bytes());
        out[60..62].copy_from_slice(&(self.headers.len() as u16).to_le_bytes());
        out[62..64].copy_from_slice(&((self.headers.len() - 1) as u16).to_le_bytes());
        debug_assert_eq!(
            SHDR_SIZE as usize * self.headers.len(),
            out.len() - shoff as usize
        );
    }
}

/// The section that names a separate debug file (`--debug-info`, LN-1610).
pub const GNU_DEBUGLINK: &str = ".gnu_debuglink";

/// `.gnu_debuglink`'s contents: the debug file's name (no folder, so the
/// pair can be moved together), padded to 4 bytes, then the CRC-32 of the
/// file, which gdb checks before it reads it.
pub fn debuglink(name: &str, file: &[u8]) -> Vec<u8> {
    let mut b = name.as_bytes().to_vec();
    b.push(0);
    b.resize(b.len().div_ceil(4) * 4, 0);
    put32(&mut b, crc32(file));
    b
}

/// The CRC-32 of IEEE 802.3 (zlib's, reflected, polynomial 0xEDB88320),
/// which `.gnu_debuglink` carries.
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, slot) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    let mut crc = !0u32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

/// `write`, with sections that are not loaded: the DWARF sections
/// (`--debug-info=embedded`), or `.gnu_debuglink` naming a separate debug
/// file (`--debug-info`). Each (name, bytes) is a section after every
/// loaded byte, from the page after it; section headers name them and the
/// loaded parts. With none, the output is `write`'s; with some, the bytes
/// before them are `write`'s too, but for the ELF header's three
/// section-header fields (which are not loaded).
pub fn write_with_debug(
    img: &Image,
    code: &Assembled,
    entry: usize,
    debug: &[(&str, Vec<u8>)],
) -> Result<Vec<u8>, PeError> {
    img.check_size()?;
    if entry >= code.code.len() {
        return Err(PeError::EntryOutsideCode);
    }
    let rdata = img.rdata_bytes();
    let data = img.data_bytes();
    let at = loaded(img, code.code.len())?;

    let mut text = code.code.clone();
    for r in &code.relocs {
        let target = match img.static_place(r.symbol) {
            Some(StaticPlace::Rdata(o)) => at.rdata_at + o as u64,
            Some(StaticPlace::Data(o)) => at.data_at + o as u64,
            Some(StaticPlace::Bss(o)) => at.bss_at + o as u64,
            None => return Err(PeError::UnknownSymbol(r.symbol)),
        };
        let from = at.text_at as i64 + r.next_ip as i64;
        let disp = target as i64 + r.addend as i64 - from;
        let disp = i32::try_from(disp).map_err(|_| PeError::TooLarge)?;
        text[r.at..r.at + 4].copy_from_slice(&disp.to_le_bytes());
    }

    let mut out = Vec::new();
    headers(&mut out, at.text_at + entry as u64, &at.segments);
    out.resize(at.text_at as usize, 0);
    out.extend_from_slice(&text);
    if !rdata.is_empty() {
        out.resize(at.rdata_at as usize, 0);
        out.extend_from_slice(rdata);
    }
    if !data.is_empty() {
        out.resize(at.data_at as usize, 0);
        out.extend_from_slice(data);
    }
    if debug.is_empty() {
        return Ok(out);
    }
    // The kernel maps whole pages: debug bytes start on the page after
    // the last loaded byte, so no mapped page holds any of them.
    out.resize(page_up(out.len() as u64) as usize, 0);
    let mut shdrs = Shdrs::new();
    shdrs.loaded(img, text.len(), &at, None);
    shdrs.unloaded(&mut out, debug);
    shdrs.finish(&mut out);
    Ok(out)
}

/// The separate debug file of `--debug-info` (LN-1610): an ELF file of
/// the same type, entry point and program headers as the executable (each
/// loadable segment with no file bytes, as `objcopy --only-keep-debug`
/// writes them), whose loaded sections are headers only (`SHT_NOBITS`) at
/// the executable's addresses, followed by the DWARF sections `debug`.
pub fn write_debug_file(
    img: &Image,
    code_len: usize,
    entry: usize,
    debug: &[(&str, Vec<u8>)],
) -> Result<Vec<u8>, PeError> {
    img.check_size()?;
    let mut at = loaded(img, code_len)?;
    for s in &mut at.segments {
        s.file_size = 0;
    }
    let mut out = Vec::new();
    headers(&mut out, at.text_at + entry as u64, &at.segments);
    let mut shdrs = Shdrs::new();
    shdrs.loaded(img, code_len, &at, Some(out.len() as u64));
    shdrs.unloaded(&mut out, debug);
    shdrs.finish(&mut out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::x86::{Asm, Mem, Reg, Width};

    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([b[at], b[at + 1]])
    }

    fn u64_at(b: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
    }

    /// A program that loads a byte of read-only data and stores it into
    /// the zeroed data, then exits; with its code.
    fn sample_code() -> (Vec<u8>, Assembled) {
        let mut img = Image::new();
        let r = img.rdata(b"x", 1);
        let z = img.bss(8, 8);
        let mut a = Asm::new();
        a.load_u8(Reg::Rax, Mem::Symbol(r, 0));
        a.store(Width::W64, Mem::Symbol(z, 0), Reg::Rax);
        a.mov_ri(Width::W32, Reg::Rax, 231);
        a.bytes(&[0x0f, 0x05]);
        let code = a.finish().unwrap();
        (write(&img, &code, 0).unwrap(), code)
    }

    fn sample() -> Vec<u8> {
        sample_code().0
    }

    #[test]
    fn headers_describe_the_segments() {
        let b = sample();
        assert_eq!(&b[..4], b"\x7fELF");
        assert_eq!(u16_at(&b, 16), 3);
        assert_eq!(u16_at(&b, 18), 62);
        assert_eq!(u64_at(&b, 24), PAGE); // entry
        let phnum = u16_at(&b, 56) as usize;
        assert_eq!(phnum, 4); // code, read-only data, zeroed data, stack
        for k in 0..phnum {
            let p = 64 + 56 * k;
            let (offset, address) = (u64_at(&b, p + 8), u64_at(&b, p + 16));
            assert_eq!(offset % PAGE, address % PAGE, "segment {k}");
        }
        // The zeroed data takes memory but no file bytes.
        let bss = 64 + 56 * 2;
        assert_eq!(u64_at(&b, bss + 32), 0);
        assert_eq!(u64_at(&b, bss + 40), 8);
    }

    #[test]
    fn references_are_rip_relative() {
        let (b, code) = sample_code();
        // The read-only data starts on the page after the code, and the
        // zeroed data on the page after that.
        for (r, target) in code.relocs.iter().zip([2 * PAGE, 3 * PAGE]) {
            let at = PAGE as usize + r.at;
            let disp = i32::from_le_bytes(b[at..at + 4].try_into().unwrap());
            let next_ip = PAGE as i64 + r.next_ip as i64;
            assert_eq!(next_ip + disp as i64, target as i64);
        }
    }

    #[test]
    fn output_is_deterministic() {
        assert_eq!(sample(), sample());
    }
}
