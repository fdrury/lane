//! A minimal PE32+ writer: Windows x86-64 console executables.
//!
//! The image has up to four sections, each present only when non-empty
//! (`.text` always is):
//! - `.text`: machine code (read, execute);
//! - `.rdata`: read-only data, then the import tables (read);
//! - `.data`: initialised static memory (read, write);
//! - `.bss`: zero-initialised static memory (read, write, no file bytes).
//!
//! With `--debug-info`, sections follow them that move none of their bytes
//! or addresses: the DWARF sections (`=embedded`), or `.dbgdir`, naming the
//! PDB, then `.pdata` and `.xdata`, the code's unwind information
//! (`unwind.rs`).
//!
//! Code reaches data and imports only through RIP-relative operands, so
//! the image needs no base relocations and can be loaded anywhere (ASLR).
//! The import address table lives in `.rdata` and is named by data
//! directory 12, so the loader can fill it and then keep it read-only.
//!
//! The output is deterministic: the time stamp is zero and nothing depends
//! on the host.

use super::unwind::Unwind;
use super::x86::{Assembled, Symbol};

const IMAGE_BASE: u64 = 0x1_4000_0000;
const SECTION_ALIGN: u32 = 0x1000;
const FILE_ALIGN: u32 = 0x200;
const DOS_HEADER_SIZE: u32 = 0x40;
const PE_OFFSET: u32 = 0x80;
const OPTIONAL_HEADER_SIZE: u32 = 240;
const SECTION_HEADER_SIZE: u32 = 40;

const SCN_CNT_CODE: u32 = 0x0000_0020;
const SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
const SCN_CNT_UNINITIALIZED_DATA: u32 = 0x0000_0080;
const SCN_MEM_DISCARDABLE: u32 = 0x0200_0000;
const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const SCN_MEM_READ: u32 = 0x4000_0000;
const SCN_MEM_WRITE: u32 = 0x8000_0000;

/// Real-mode program printing the customary message and exiting, placed
/// between the DOS header and the PE signature.
const DOS_STUB: &[u8] = b"\x0E\x1F\xBA\x0E\x00\xB4\x09\xCD\x21\xB8\x01\x4C\xCD\x21\
This program cannot be run in DOS mode.\r\r\n$";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Rdata(u32),
    Data(u32),
    Bss(u32),
    /// The import address table slot of function `function` of DLL `dll`.
    Import {
        dll: usize,
        function: usize,
    },
}

struct Dll {
    name: String,
    functions: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PeError {
    /// The stack commit is larger than the reserve.
    StackCommitExceedsReserve,
    /// The entry point is outside the code.
    EntryOutsideCode,
    /// A relocation names a symbol this image did not hand out.
    UnknownSymbol(Symbol),
    /// The image would exceed the 32-bit address space PE32+ RVAs allow.
    TooLarge,
}

impl std::fmt::Display for PeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PeError::StackCommitExceedsReserve => write!(f, "stack commit exceeds reserve"),
            PeError::EntryOutsideCode => write!(f, "entry point outside the code"),
            PeError::UnknownSymbol(s) => write!(f, "unknown symbol {}", s.0),
            PeError::TooLarge => write!(f, "image too large"),
        }
    }
}

/// One section of the output image.
struct Section<'a> {
    name: [u8; 8],
    characteristics: u32,
    rva: u32,
    virtual_size: u32,
    /// File contents; `None` for zero-initialised memory.
    bytes: Option<&'a [u8]>,
}

/// Static data, imports, and settings of one executable.
pub struct Image {
    rdata: Vec<u8>,
    data: Vec<u8>,
    bss_size: u32,
    /// An offset or a size passed 4 GiB: the image can't be written
    /// (`PeError::TooLarge`), which `write` reports instead of wrapping.
    too_large: bool,
    symbols: Vec<Place>,
    dlls: Vec<Dll>,
    stack_reserve: u64,
    stack_commit: u64,
}

impl Default for Image {
    fn default() -> Image {
        Image::new()
    }
}

fn align_up(v: u32, a: u32) -> u32 {
    v.div_ceil(a) * a
}

fn pad_to(buf: &mut Vec<u8>, align: usize) {
    while !buf.len().is_multiple_of(align) {
        buf.push(0);
    }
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

/// The import tables, built for a known base RVA.
struct Imports {
    bytes: Vec<u8>,
    iat_rva: u32,
    iat_size: u32,
    directory_rva: u32,
    directory_size: u32,
    /// `slots[dll][function]` is the RVA of that IAT entry.
    slots: Vec<Vec<u32>>,
}

impl Image {
    /// An empty image with a 1 MiB stack, fully committed.
    pub fn new() -> Image {
        Image {
            rdata: Vec::new(),
            data: Vec::new(),
            bss_size: 0,
            too_large: false,
            symbols: Vec::new(),
            dlls: Vec::new(),
            stack_reserve: 0x10_0000,
            stack_commit: 0x10_0000,
        }
    }

    /// Set the main thread's stack. Lane knows the exact stack depth (no
    /// recursion), so `commit` may equal `reserve`: the whole stack is then
    /// committed up front and no stack probes are needed.
    pub fn set_stack(&mut self, reserve: u64, commit: u64) {
        self.stack_reserve = reserve;
        self.stack_commit = commit;
    }

    fn symbol(&mut self, place: Place) -> Symbol {
        self.symbols.push(place);
        Symbol(self.fit(self.symbols.len() - 1))
    }

    /// `n` as a 32-bit offset; past 4 GiB the image is too large (reported
    /// by `write`).
    fn fit(&mut self, n: usize) -> u32 {
        u32::try_from(n).unwrap_or_else(|_| {
            self.too_large = true;
            u32::MAX
        })
    }

    /// `PeError::TooLarge` if an offset passed 4 GiB while building.
    pub fn check_size(&self) -> Result<(), PeError> {
        if self.too_large {
            Err(PeError::TooLarge)
        } else {
            Ok(())
        }
    }

    /// Add read-only bytes, aligned to `align` (a power of two).
    pub fn rdata(&mut self, bytes: &[u8], align: usize) -> Symbol {
        pad_to(&mut self.rdata, align);
        let at = self.fit(self.rdata.len());
        self.rdata.extend_from_slice(bytes);
        self.symbol(Place::Rdata(at))
    }

    /// Add initialised writable bytes, aligned to `align`.
    pub fn data(&mut self, bytes: &[u8], align: usize) -> Symbol {
        pad_to(&mut self.data, align);
        let at = self.fit(self.data.len());
        self.data.extend_from_slice(bytes);
        self.symbol(Place::Data(at))
    }

    /// Reserve `size` zeroed writable bytes, aligned to `align`.
    pub fn bss(&mut self, size: u32, align: u32) -> Symbol {
        let end = u64::from(self.bss_size)
            .div_ceil(u64::from(align))
            .checked_mul(u64::from(align))
            .map(|at| (at, at + u64::from(size)));
        match end.filter(|&(_, end)| end <= u64::from(u32::MAX)) {
            Some((at, end)) => {
                self.bss_size = end as u32;
                self.symbol(Place::Bss(at as u32))
            }
            None => {
                self.too_large = true;
                self.symbol(Place::Bss(u32::MAX))
            }
        }
    }

    /// The import slot of `dll!function`, for `call [rip + slot]`. Asking
    /// twice for the same function returns the same slot.
    pub fn import(&mut self, dll: &str, function: &str) -> Symbol {
        let d = match self
            .dlls
            .iter()
            .position(|x| x.name.eq_ignore_ascii_case(dll))
        {
            Some(d) => d,
            None => {
                self.dlls.push(Dll {
                    name: dll.to_string(),
                    functions: Vec::new(),
                });
                self.dlls.len() - 1
            }
        };
        let f = match self.dlls[d].functions.iter().position(|x| x == function) {
            Some(f) => f,
            None => {
                self.dlls[d].functions.push(function.to_string());
                self.dlls[d].functions.len() - 1
            }
        };
        let place = Place::Import {
            dll: d,
            function: f,
        };
        if let Some(i) = self.symbols.iter().position(|p| *p == place) {
            return Symbol(i as u32);
        }
        self.symbol(place)
    }

    /// Lay out the import tables starting at `base` (8-aligned):
    /// IAT (all DLLs, contiguous), import directory, lookup tables,
    /// hint/name entries, DLL names.
    fn build_imports(&self, base: u32) -> Imports {
        let mut slots = Vec::new();
        let mut iat_size = 0u32;
        for d in &self.dlls {
            let mut s = Vec::new();
            for _ in &d.functions {
                s.push(base + iat_size);
                iat_size += 8;
            }
            iat_size += 8; // null terminator
            slots.push(s);
        }
        let directory_off = iat_size;
        let directory_size = (self.dlls.len() as u32 + 1) * 20;
        let ilt_off = align_up(directory_off + directory_size, 8);
        let ilt_size = iat_size;
        let mut names_off = ilt_off + ilt_size;

        // Hint/name entries: hint 0 (the loader then searches by name).
        let mut hint_names = Vec::new();
        let mut hint_rvas = Vec::new();
        for d in &self.dlls {
            let mut r = Vec::new();
            for f in &d.functions {
                r.push(base + names_off + hint_names.len() as u32);
                put16(&mut hint_names, 0);
                hint_names.extend_from_slice(f.as_bytes());
                hint_names.push(0);
                pad_to(&mut hint_names, 2);
            }
            hint_rvas.push(r);
        }
        names_off += hint_names.len() as u32;
        let mut dll_names = Vec::new();
        let mut dll_name_rvas = Vec::new();
        for d in &self.dlls {
            dll_name_rvas.push(base + names_off + dll_names.len() as u32);
            dll_names.extend_from_slice(d.name.as_bytes());
            dll_names.push(0);
        }

        // The lookup table and the IAT start out identical.
        let mut thunks = Vec::new();
        for r in &hint_rvas {
            for &rva in r {
                put64(&mut thunks, rva as u64);
            }
            put64(&mut thunks, 0);
        }

        let mut bytes = thunks.clone();
        let mut thunk_off = 0u32;
        for (i, d) in self.dlls.iter().enumerate() {
            put32(&mut bytes, base + ilt_off + thunk_off); // OriginalFirstThunk
            put32(&mut bytes, 0); // TimeDateStamp
            put32(&mut bytes, 0); // ForwarderChain
            put32(&mut bytes, dll_name_rvas[i]); // Name
            put32(&mut bytes, base + thunk_off); // FirstThunk (IAT)
            thunk_off += (d.functions.len() as u32 + 1) * 8;
        }
        bytes.extend_from_slice(&[0; 20]);
        pad_to(&mut bytes, 8);
        bytes.extend_from_slice(&thunks);
        bytes.extend_from_slice(&hint_names);
        bytes.extend_from_slice(&dll_names);

        Imports {
            bytes,
            iat_rva: base,
            iat_size,
            directory_rva: base + directory_off,
            directory_size,
            slots,
        }
    }

    /// Link `code` with this image's data and imports into an .exe whose
    /// entry point is at offset `entry` of the code.
    pub fn write(&self, code: &Assembled, entry: usize) -> Result<Vec<u8>, PeError> {
        self.write_with_debug(code, entry, &[], None)
    }

    /// The address each part of the image is loaded at (before the loader
    /// moves it, ASLR): what `write` lays out for code of `code_len` bytes.
    pub fn addresses(&self, code_len: usize) -> Result<Addresses, PeError> {
        let text = SECTION_ALIGN as u64;
        let (rdata, data, bss, size) = self.rvas(code_len as u64);
        if size > u32::MAX as u64 {
            return Err(PeError::TooLarge);
        }
        Ok(Addresses {
            text: IMAGE_BASE + text,
            rdata: IMAGE_BASE + rdata,
            data: IMAGE_BASE + data,
            bss: IMAGE_BASE + bss,
        })
    }

    /// The RVAs of `.rdata`, `.data` and `.bss`, and the image's size, for
    /// code of `code_len` bytes (in u64: checked by `write`).
    fn rvas(&self, code_len: u64) -> (u64, u64, u64, u64) {
        let text_rva = SECTION_ALIGN as u64;
        let span = |len: u64| len.div_ceil(SECTION_ALIGN as u64) * SECTION_ALIGN as u64;
        let import_off = (self.rdata.len() as u64).div_ceil(8) * 8;
        let import_len = if self.dlls.is_empty() {
            0
        } else {
            self.build_imports(0).bytes.len() as u64
        };
        let has_rdata = !self.rdata.is_empty() || !self.dlls.is_empty();
        let rdata_len = if has_rdata {
            import_off + import_len
        } else {
            0
        };
        let rdata_rva = text_rva + span(code_len);
        let data_rva = rdata_rva + span(rdata_len);
        let bss_rva = data_rva + span(self.data.len() as u64);
        (
            rdata_rva,
            data_rva,
            bss_rva,
            bss_rva + span(self.bss_size as u64),
        )
    }

    /// `write`, with debug sections (`--debug-info`): each (name, bytes)
    /// becomes a section after the image's own, named through the COFF
    /// string table as MinGW names its DWARF sections (`/4`), read-only
    /// and discardable. The image's own sections keep their bytes, their
    /// addresses and their place in the file: with no debug sections and
    /// no `unwind` the output is `write`'s. With `unwind` (LN-1633), the
    /// code's unwind information follows them, `.pdata` and `.xdata`, as
    /// for `write_with_codeview`.
    pub fn write_with_debug(
        &self,
        code: &Assembled,
        entry: usize,
        debug: &[(&str, Vec<u8>)],
        unwind: Option<&Unwind>,
    ) -> Result<Vec<u8>, PeError> {
        self.write_image(code, entry, debug, None, unwind)
            .map(|(exe, _)| exe)
    }

    /// `write`, naming the PDB `pdb` (`--debug-info`, LN-1610): a section
    /// `.dbgdir` after the image's own holds a debug directory entry
    /// (data directory 6) and its CodeView record (`RSDS`, the PDB's
    /// GUID, age 1, and `pdb`, a file name with no folder). The image's
    /// own sections keep their bytes, their addresses and their place in
    /// the file (but when the headers grow, as for `write_with_debug`).
    /// With `unwind` (LN-1628), the code's unwind information follows in
    /// two sections more, `.pdata` (data directory 3, the exception table)
    /// and `.xdata`, so that a debugger on Windows can walk the stack.
    /// Returns the executable, with the GUID zero, and the GUID's offset
    /// in it, for the caller to fill in once it is known.
    pub fn write_with_codeview(
        &self,
        code: &Assembled,
        entry: usize,
        pdb: &str,
        unwind: Option<&Unwind>,
    ) -> Result<(Vec<u8>, usize), PeError> {
        self.write_image(code, entry, &[], Some(pdb), unwind)
            .map(|(exe, at)| (exe, at.unwrap_or(0)))
    }

    fn write_image(
        &self,
        code: &Assembled,
        entry: usize,
        debug: &[(&str, Vec<u8>)],
        codeview: Option<&str>,
        unwind: Option<&Unwind>,
    ) -> Result<(Vec<u8>, Option<usize>), PeError> {
        self.check_size()?;
        if self.stack_commit > self.stack_reserve {
            return Err(PeError::StackCommitExceedsReserve);
        }
        if entry >= code.code.len() {
            return Err(PeError::EntryOutsideCode);
        }
        // Layout arithmetic is done in u64 and checked once, so no
        // intermediate step can wrap.
        let text_rva = SECTION_ALIGN as u64;
        let span = |len: u64| len.div_ceil(SECTION_ALIGN as u64) * SECTION_ALIGN as u64;
        let code_len = code.code.len() as u64;
        let data_len = self.data.len() as u64;
        let bss_len = self.bss_size as u64;
        // The import tables' size does not depend on where they go, so
        // measure them first.
        let import_off = (self.rdata.len() as u64).div_ceil(8) * 8;
        let import_len = if self.dlls.is_empty() {
            0
        } else {
            self.build_imports(0).bytes.len() as u64
        };
        let has_rdata = !self.rdata.is_empty() || !self.dlls.is_empty();
        let rdata_len = if has_rdata {
            import_off + import_len
        } else {
            0
        };
        let rdata_rva = text_rva + span(code_len);
        let data_rva = rdata_rva + span(rdata_len);
        let bss_rva = data_rva + span(data_len);
        let mut image_size = bss_rva + span(bss_len);
        debug_assert_eq!(
            (rdata_rva, data_rva, bss_rva, image_size),
            self.rvas(code_len)
        );
        // Debug sections follow the image's own, in addresses as in the
        // file: the loader maps them too (PE has no section it skips), so
        // they come last, where they move nothing.
        let mut debug_rvas = Vec::new();
        for (_, bytes) in debug {
            debug_rvas.push(image_size);
            image_size += span(bytes.len() as u64).max(SECTION_ALIGN as u64);
        }
        // The debug directory and the CodeView record that name the PDB.
        let dbgdir = codeview.map(|pdb| {
            let rva = image_size as u32;
            image_size += SECTION_ALIGN as u64;
            let mut b = Vec::new();
            put32(&mut b, 0); // Characteristics
            put32(&mut b, 0); // TimeDateStamp: none, as the file header's
            put16(&mut b, 0); // MajorVersion
            put16(&mut b, 0); // MinorVersion
            put32(&mut b, IMAGE_DEBUG_TYPE_CODEVIEW);
            put32(&mut b, (CODEVIEW_RECORD + pdb.len() + 1) as u32); // SizeOfData
            put32(&mut b, rva + DEBUG_DIRECTORY_SIZE); // AddressOfRawData
            put32(&mut b, 0); // PointerToRawData, once the file is laid out
            b.extend_from_slice(b"RSDS");
            b.extend_from_slice(&[0; 16]); // the GUID, filled in by the caller
            put32(&mut b, 1); // Age
            b.extend_from_slice(pdb.as_bytes());
            b.push(0);
            (rva, b)
        });
        // The unwind information: `.pdata`, then the `.xdata` it points
        // into, each on pages of its own.
        let unwind_rvas = unwind.map(|u| {
            let (pdata_len, xdata_len) = u.sizes();
            let pdata = image_size;
            image_size += span(pdata_len as u64).max(SECTION_ALIGN as u64);
            let xdata = image_size;
            image_size += span(xdata_len as u64).max(SECTION_ALIGN as u64);
            (pdata, xdata)
        });
        // Every RVA and size below is at most image_size.
        if image_size > u32::MAX as u64 {
            return Err(PeError::TooLarge);
        }
        let (text_rva, rdata_rva, data_rva, bss_rva, image_size) = (
            text_rva as u32,
            rdata_rva as u32,
            data_rva as u32,
            bss_rva as u32,
            image_size as u32,
        );
        let import_off = import_off as u32;
        let unwind_tables = match (unwind, unwind_rvas) {
            (Some(u), Some((pdata, xdata))) => {
                let (p, x) = u.tables(text_rva, xdata as u32);
                Some((pdata as u32, p, xdata as u32, x))
            }
            _ => None,
        };

        let imports = if self.dlls.is_empty() {
            None
        } else {
            Some(self.build_imports(rdata_rva + import_off))
        };
        let mut rdata = self.rdata.clone();
        if let Some(im) = &imports {
            rdata.resize(import_off as usize, 0);
            rdata.extend_from_slice(&im.bytes);
        }

        // Patch RIP-relative references to symbols.
        let mut text = code.code.clone();
        for r in &code.relocs {
            let place = *self
                .symbols
                .get(r.symbol.0 as usize)
                .ok_or(PeError::UnknownSymbol(r.symbol))?;
            let target = match place {
                Place::Rdata(o) => rdata_rva + o,
                Place::Data(o) => data_rva + o,
                Place::Bss(o) => bss_rva + o,
                Place::Import { dll, function } => match &imports {
                    Some(im) => im.slots[dll][function],
                    None => return Err(PeError::UnknownSymbol(r.symbol)),
                },
            };
            let from = text_rva as i64 + r.next_ip as i64;
            let disp = target as i64 + r.addend as i64 - from;
            let disp = i32::try_from(disp).map_err(|_| PeError::TooLarge)?;
            text[r.at..r.at + 4].copy_from_slice(&disp.to_le_bytes());
        }

        let mut sections = vec![Section {
            name: *b".text\0\0\0",
            characteristics: SCN_CNT_CODE | SCN_MEM_EXECUTE | SCN_MEM_READ,
            rva: text_rva,
            virtual_size: code_len as u32,
            bytes: Some(&text),
        }];
        if has_rdata {
            sections.push(Section {
                name: *b".rdata\0\0",
                characteristics: SCN_CNT_INITIALIZED_DATA | SCN_MEM_READ,
                rva: rdata_rva,
                virtual_size: rdata.len() as u32,
                bytes: Some(&rdata),
            });
        }
        if data_len > 0 {
            sections.push(Section {
                name: *b".data\0\0\0",
                characteristics: SCN_CNT_INITIALIZED_DATA | SCN_MEM_READ | SCN_MEM_WRITE,
                rva: data_rva,
                virtual_size: data_len as u32,
                bytes: Some(&self.data),
            });
        }
        if bss_len > 0 {
            sections.push(Section {
                name: *b".bss\0\0\0\0",
                characteristics: SCN_CNT_UNINITIALIZED_DATA | SCN_MEM_READ | SCN_MEM_WRITE,
                rva: bss_rva,
                virtual_size: self.bss_size,
                bytes: None,
            });
        }

        // Long names go to the string table after the debug sections, as
        // `/offset` (offsets count its 4-byte size).
        let mut strings = Vec::new();
        for ((name, bytes), rva) in debug.iter().zip(&debug_rvas) {
            let mut short = [0u8; 8];
            if name.len() <= 8 {
                short[..name.len()].copy_from_slice(name.as_bytes());
            } else {
                let at = format!("/{}", 4 + strings.len());
                short[..at.len()].copy_from_slice(at.as_bytes());
                strings.extend_from_slice(name.as_bytes());
                strings.push(0);
            }
            sections.push(Section {
                name: short,
                characteristics: SCN_CNT_INITIALIZED_DATA | SCN_MEM_DISCARDABLE | SCN_MEM_READ,
                rva: *rva as u32,
                virtual_size: bytes.len() as u32,
                bytes: Some(bytes.as_slice()),
            });
        }
        let dbgdir_index = sections.len();
        if let Some((rva, bytes)) = &dbgdir {
            sections.push(Section {
                name: *b".dbgdir\0",
                characteristics: SCN_CNT_INITIALIZED_DATA | SCN_MEM_READ,
                rva: *rva,
                virtual_size: bytes.len() as u32,
                bytes: Some(bytes.as_slice()),
            });
        }
        if let Some((pdata_rva, pdata, xdata_rva, xdata)) = &unwind_tables {
            for (name, rva, bytes) in [
                (*b".pdata\0\0", pdata_rva, pdata),
                (*b".xdata\0\0", xdata_rva, xdata),
            ] {
                sections.push(Section {
                    name,
                    characteristics: SCN_CNT_INITIALIZED_DATA | SCN_MEM_READ,
                    rva: *rva,
                    virtual_size: bytes.len() as u32,
                    bytes: Some(bytes.as_slice()),
                });
            }
        }
        // The debug sections' headers may need the headers to grow, which
        // moves the image's sections in the file, never in memory.
        let headers_end =
            PE_OFFSET + 4 + 20 + OPTIONAL_HEADER_SIZE + SECTION_HEADER_SIZE * sections.len() as u32;
        let headers_size = align_up(headers_end, FILE_ALIGN);
        let own = sections.len()
            - debug.len()
            - dbgdir.is_some() as usize
            - 2 * unwind_tables.is_some() as usize;

        // File placement.
        let mut file_pos = headers_size;
        let mut raw = Vec::new(); // (pointer, size) per section
        let (mut size_code, mut size_init, mut size_uninit) = (0u32, 0u32, 0u32);
        for (k, s) in sections.iter().enumerate() {
            match s.bytes {
                Some(bytes) => {
                    let size = align_up(bytes.len() as u32, FILE_ALIGN);
                    raw.push((file_pos, size));
                    file_pos += size;
                    if s.characteristics & SCN_CNT_CODE != 0 {
                        size_code += size;
                    } else if k < own || s.characteristics & SCN_MEM_DISCARDABLE == 0 {
                        size_init += size;
                    }
                }
                None => {
                    raw.push((0, 0));
                    size_uninit += align_up(s.virtual_size, FILE_ALIGN);
                }
            }
        }

        let mut out = Vec::with_capacity(file_pos as usize);

        // DOS header: only e_magic and e_lfanew matter to Windows; the
        // rest are the customary values for the stub.
        put16(&mut out, 0x5A4D); // "MZ"
        put16(&mut out, 0x90); // bytes on last page
        put16(&mut out, 3); // pages in file
        put16(&mut out, 0); // relocations
        put16(&mut out, 4); // header size in paragraphs
        put16(&mut out, 0); // minimum extra paragraphs
        put16(&mut out, 0xFFFF); // maximum extra paragraphs
        put16(&mut out, 0); // initial SS
        put16(&mut out, 0xB8); // initial SP
        put16(&mut out, 0); // checksum
        put16(&mut out, 0); // initial IP
        put16(&mut out, 0); // initial CS
        put16(&mut out, 0x40); // relocation table offset
        put16(&mut out, 0); // overlay
        out.resize(0x3C, 0);
        put32(&mut out, PE_OFFSET);
        debug_assert_eq!(out.len() as u32, DOS_HEADER_SIZE);
        out.extend_from_slice(DOS_STUB);
        out.resize(PE_OFFSET as usize, 0);

        // PE signature and COFF file header.
        out.extend_from_slice(b"PE\0\0");
        put16(&mut out, 0x8664); // Machine: AMD64
        put16(&mut out, sections.len() as u16);
        put32(&mut out, 0); // TimeDateStamp: zero for reproducible output
                            // PointerToSymbolTable: no symbols, but the string table that
                            // follows them holds the debug sections' names.
        put32(&mut out, if strings.is_empty() { 0 } else { file_pos });
        put32(&mut out, 0); // NumberOfSymbols
        put16(&mut out, OPTIONAL_HEADER_SIZE as u16);
        put16(&mut out, 0x0022); // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE

        // Optional header (PE32+).
        let optional_start = out.len();
        put16(&mut out, 0x20B); // Magic: PE32+
        out.push(0); // MajorLinkerVersion
        out.push(1); // MinorLinkerVersion
        put32(&mut out, size_code);
        put32(&mut out, size_init);
        put32(&mut out, size_uninit);
        put32(&mut out, text_rva + entry as u32); // AddressOfEntryPoint
        put32(&mut out, text_rva); // BaseOfCode
        put64(&mut out, IMAGE_BASE);
        put32(&mut out, SECTION_ALIGN);
        put32(&mut out, FILE_ALIGN);
        put16(&mut out, 6); // MajorOperatingSystemVersion
        put16(&mut out, 0);
        put16(&mut out, 0); // MajorImageVersion
        put16(&mut out, 0);
        put16(&mut out, 6); // MajorSubsystemVersion (Vista and later)
        put16(&mut out, 0);
        put32(&mut out, 0); // Win32VersionValue
        put32(&mut out, image_size);
        put32(&mut out, headers_size);
        put32(&mut out, 0); // CheckSum (not required for executables)
        put16(&mut out, 3); // Subsystem: Windows console
                            // HIGH_ENTROPY_VA | DYNAMIC_BASE | NX_COMPAT | TERMINAL_SERVER_AWARE
        put16(&mut out, 0x0020 | 0x0040 | 0x0100 | 0x8000);
        put64(&mut out, self.stack_reserve);
        put64(&mut out, self.stack_commit);
        put64(&mut out, 0x10_0000); // SizeOfHeapReserve
        put64(&mut out, 0x1000); // SizeOfHeapCommit
        put32(&mut out, 0); // LoaderFlags
        put32(&mut out, 16); // NumberOfRvaAndSizes
        for i in 0..16 {
            let (rva, size) = match (&imports, i) {
                (Some(im), 1) => (im.directory_rva, im.directory_size),
                (Some(im), 12) => (im.iat_rva, im.iat_size),
                (_, 3) => match &unwind_tables {
                    Some((rva, pdata, ..)) => (*rva, pdata.len() as u32),
                    None => (0, 0),
                },
                (_, 6) => match &dbgdir {
                    Some((rva, _)) => (*rva, DEBUG_DIRECTORY_SIZE),
                    None => (0, 0),
                },
                _ => (0, 0),
            };
            put32(&mut out, rva);
            put32(&mut out, size);
        }
        debug_assert_eq!(out.len() - optional_start, OPTIONAL_HEADER_SIZE as usize);

        // Section headers.
        for (s, (pointer, size)) in sections.iter().zip(&raw) {
            out.extend_from_slice(&s.name);
            put32(&mut out, s.virtual_size);
            put32(&mut out, s.rva); // VirtualAddress
            put32(&mut out, *size); // SizeOfRawData
            put32(&mut out, *pointer); // PointerToRawData
            put32(&mut out, 0); // PointerToRelocations
            put32(&mut out, 0); // PointerToLinenumbers
            put16(&mut out, 0); // NumberOfRelocations
            put16(&mut out, 0); // NumberOfLinenumbers
            put32(&mut out, s.characteristics);
        }
        debug_assert_eq!(out.len() as u32, headers_end);
        out.resize(headers_size as usize, 0);

        // Section contents.
        for (s, (pointer, size)) in sections.iter().zip(&raw) {
            if let Some(bytes) = s.bytes {
                debug_assert_eq!(out.len() as u32, *pointer);
                out.extend_from_slice(bytes);
                out.resize((*pointer + *size) as usize, 0);
            }
        }
        if !strings.is_empty() {
            put32(&mut out, 4 + strings.len() as u32);
            out.extend_from_slice(&strings);
        }
        // The CodeView record's place in the file, in the debug directory
        // entry, and the GUID's, for the caller.
        let guid = dbgdir.as_ref().map(|_| {
            let (pointer, _) = raw[dbgdir_index];
            let at = (pointer + 24) as usize;
            let record = pointer + DEBUG_DIRECTORY_SIZE;
            out[at..at + 4].copy_from_slice(&record.to_le_bytes());
            (record + 4) as usize
        });
        Ok((out, guid))
    }
}

const IMAGE_DEBUG_TYPE_CODEVIEW: u32 = 2;
const DEBUG_DIRECTORY_SIZE: u32 = 28;
/// `RSDS`, the GUID and the age, before the file name.
const CODEVIEW_RECORD: usize = 24;

/// The section table of the executable `exe` that this writer wrote: each
/// section header's 40 bytes, as a PDB keeps them.
pub fn section_table(exe: &[u8]) -> Vec<[u8; 40]> {
    let at = |o: usize| u32::from_le_bytes([exe[o], exe[o + 1], exe[o + 2], exe[o + 3]]) as usize;
    let pe = at(0x3C);
    let count = u16::from_le_bytes([exe[pe + 6], exe[pe + 7]]) as usize;
    let table = pe + 24 + OPTIONAL_HEADER_SIZE as usize;
    (0..count)
        .map(|k| {
            let mut h = [0u8; 40];
            h.copy_from_slice(&exe[table + 40 * k..table + 40 * k + 40]);
            h
        })
        .collect()
}

/// The address the image asks to be loaded at (ASLR moves it).
pub const IMAGE_BASE_ADDRESS: u64 = IMAGE_BASE;

/// Where each part of an image is loaded, before ASLR moves it: the
/// addresses its debug information gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Addresses {
    pub text: u64,
    pub rdata: u64,
    pub data: u64,
    pub bss: u64,
}

/// Where a symbol of an [`Image`] is, for the ELF writer (`elf.rs`), which
/// lays out the same static data in its own format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticPlace {
    Rdata(u32),
    Data(u32),
    Bss(u32),
}

impl Image {
    pub fn rdata_bytes(&self) -> &[u8] {
        &self.rdata
    }

    pub fn data_bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn bss_size(&self) -> u32 {
        self.bss_size
    }

    /// Whether anything was imported from a DLL (never on Linux).
    pub fn has_imports(&self) -> bool {
        !self.dlls.is_empty()
    }

    /// Where `symbol` is; `None` for an import slot or a symbol this image
    /// did not hand out.
    pub fn static_place(&self, symbol: Symbol) -> Option<StaticPlace> {
        match self.symbols.get(symbol.0 as usize)? {
            Place::Rdata(o) => Some(StaticPlace::Rdata(*o)),
            Place::Data(o) => Some(StaticPlace::Data(*o)),
            Place::Bss(o) => Some(StaticPlace::Bss(*o)),
            Place::Import { .. } => None,
        }
    }

    /// The function an import slot names (`GetStdHandle`), for an object
    /// file, where the slot is the linker's `__imp_GetStdHandle`
    /// (`object.rs`); `None` for any other symbol.
    pub fn import_name(&self, symbol: Symbol) -> Option<&str> {
        match self.symbols.get(symbol.0 as usize)? {
            Place::Import { dll, function } => Some(&self.dlls[*dll].functions[*function]),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::x86::{Asm, Mem, Reg, Width};

    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([b[at], b[at + 1]])
    }

    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    fn u64_at(b: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
    }

    /// Map an RVA to a file offset using the section table.
    fn file_offset(exe: &[u8], rva: u32) -> usize {
        let pe = u32_at(exe, 0x3C) as usize;
        let count = u16_at(exe, pe + 6) as usize;
        let table = pe + 24 + u16_at(exe, pe + 20) as usize;
        for i in 0..count {
            let h = table + i * 40;
            let (vsize, va, raw) = (u32_at(exe, h + 8), u32_at(exe, h + 12), u32_at(exe, h + 20));
            if rva >= va && rva < va + vsize {
                return (raw + rva - va) as usize;
            }
        }
        panic!("rva {rva:#x} not in any section");
    }

    fn c_string(b: &[u8], at: usize) -> String {
        let end = b[at..].iter().position(|&c| c == 0).unwrap();
        String::from_utf8(b[at..at + end].to_vec()).unwrap()
    }

    #[test]
    fn headers_sections_and_imports() {
        let mut img = Image::new();
        img.set_stack(0x8000, 0x8000);
        let message = img.rdata(b"hi", 1);
        let counter = img.data(&7u64.to_le_bytes(), 8);
        let scratch = img.bss(64, 16);
        let exit = img.import("kernel32.dll", "ExitProcess");
        let get = img.import("kernel32.dll", "GetStdHandle");
        assert_eq!(img.import("KERNEL32.dll", "ExitProcess"), exit);

        let mut a = Asm::new();
        a.nop();
        let entry = a.offset();
        a.lea(Reg::Rcx, Mem::Symbol(message, 0));
        a.load(Width::W64, Reg::Rax, Mem::Symbol(counter, 0));
        a.store(Width::W64, Mem::Symbol(scratch, 8), Reg::Rax);
        a.call_mem(Mem::Symbol(get, 0));
        a.call_mem(Mem::Symbol(exit, 0));
        let code = a.finish().unwrap();
        let exe = img.write(&code, entry).unwrap();

        assert_eq!(&exe[0..2], b"MZ");
        let pe = u32_at(&exe, 0x3C) as usize;
        assert_eq!(&exe[pe..pe + 4], b"PE\0\0");
        assert_eq!(u16_at(&exe, pe + 4), 0x8664);
        assert_eq!(u16_at(&exe, pe + 6), 4); // .text .rdata .data .bss
        let opt = pe + 24;
        assert_eq!(u16_at(&exe, opt), 0x20B);
        assert_eq!(u32_at(&exe, opt + 16), 0x1001); // entry after the nop
        assert_eq!(u32_at(&exe, opt + 32), SECTION_ALIGN);
        assert_eq!(u32_at(&exe, opt + 36), FILE_ALIGN);
        assert_eq!(u32_at(&exe, opt + 56), 0x5000); // SizeOfImage
        assert_eq!(u32_at(&exe, opt + 60) % FILE_ALIGN, 0);
        assert_eq!(u16_at(&exe, opt + 68), 3); // console
        assert_eq!(u64_at(&exe, opt + 72), 0x8000);
        assert_eq!(u64_at(&exe, opt + 80), 0x8000);
        assert_eq!(exe.len() % FILE_ALIGN as usize, 0);

        // Walk the import directory back to the function names.
        let dirs = opt + 112;
        let import_rva = u32_at(&exe, dirs + 8);
        let iat_rva = u32_at(&exe, dirs + 12 * 8);
        assert_eq!(u32_at(&exe, dirs + 12 * 8 + 4), 24); // two slots + null
        let d = file_offset(&exe, import_rva);
        assert_eq!(
            c_string(&exe, file_offset(&exe, u32_at(&exe, d + 12))),
            "kernel32.dll"
        );
        assert_eq!(u32_at(&exe, d + 16), iat_rva);
        assert_eq!(&exe[d + 20..d + 40], &[0; 20]); // terminator
        let ilt = file_offset(&exe, u32_at(&exe, d));
        let names: Vec<String> = (0..2)
            .map(|i| {
                let hint_name = u64_at(&exe, ilt + i * 8) as u32;
                c_string(&exe, file_offset(&exe, hint_name) + 2)
            })
            .collect();
        assert_eq!(names, ["ExitProcess", "GetStdHandle"]);
        assert_eq!(u64_at(&exe, ilt + 16), 0);

        // The RIP-relative calls reach the IAT slots.
        let text = file_offset(&exe, 0x1000);
        let rip_target = |insn_end: usize| {
            let disp = u32_at(&exe, text + insn_end - 4) as i32;
            (0x1000 + insn_end as i64 + disp as i64) as u32
        };
        // nop(1) lea(7) load(7) store(7) call(6) call(6)
        assert_eq!(rip_target(1 + 7), 0x2000); // message: start of .rdata
        assert_eq!(rip_target(1 + 7 + 7), 0x3000); // counter: start of .data
        assert_eq!(rip_target(1 + 7 + 7 + 7), 0x4008); // scratch + 8 in .bss
        assert_eq!(rip_target(1 + 7 + 7 + 7 + 6), iat_rva + 8);
        assert_eq!(rip_target(1 + 7 + 7 + 7 + 6 + 6), iat_rva);
    }

    #[test]
    fn rejects_bad_settings() {
        let mut a = Asm::new();
        a.ret();
        let code = a.finish().unwrap();
        let mut img = Image::new();
        img.set_stack(0x1000, 0x2000);
        assert_eq!(
            img.write(&code, 0).unwrap_err(),
            PeError::StackCommitExceedsReserve
        );
        let img = Image::new();
        assert_eq!(img.write(&code, 1).unwrap_err(), PeError::EntryOutsideCode);
    }

    /// LN-356: zeroed data past 4 GiB is an error from both writers, not
    /// an offset that wraps (or a panic, with overflow checks on).
    #[test]
    fn an_image_past_4_gib_is_an_error() {
        let mut a = Asm::new();
        a.ret();
        let code = a.finish().unwrap();
        let mut img = Image::new();
        img.bss(u32::MAX - 16, 16);
        img.bss(64, 16);
        assert_eq!(img.write(&code, 0).unwrap_err(), PeError::TooLarge);
        assert_eq!(
            super::super::elf::write(&img, &code, 0).unwrap_err(),
            PeError::TooLarge
        );
    }
}
