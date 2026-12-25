//! A PDB for `lane build --debug-info` on Windows (LN-1587, LN-1610).
//!
//! Windows debuggers (Visual Studio, WinDbg, VS Code's C/C++ debugger)
//! read CodeView debug information from a PDB beside the executable, not
//! DWARF. `write` describes the same `dwarf::Unit` the DWARF writer does,
//! as a PDB 7.0 file: a multi-stream file (MSF 7.0) of 4 KiB blocks whose
//! streams are, by number:
//!
//! - 0, the old directory (empty); 1, the PDB info stream (version,
//!   signature, age, GUID, and the named streams: `/names`); 2, TPI, the
//!   types; 3, DBI, the modules, section contributions, section map,
//!   source files and the optional debug header; 4, IPI, the ids;
//! - then `/names` (the string table the line information names files
//!   in), the module's symbols and lines, the section headers, the TPI and
//!   IPI hash streams, the global and public symbols' hash tables, and
//!   the symbol records they index.
//!
//! The program is one module, as it is one compile unit in DWARF: one
//! compilation of the whole program, where a routine of one file may be
//! compiled in the middle of another's code, and debuggers find a
//! `file:line` through every module's file list, so one module loses
//! nothing. Lines are C13 (`DEBUG_S_FILECHKSMS`, `DEBUG_S_LINES`), one
//! block of lines per stretch of a routine's code.
//!
//! The layout follows Microsoft's published `microsoft-pdb` sources and
//! LLVM's PDB reader and writer, which read each other's files.
//! `pdb_tests.rs` reads what this writes with code that shares none of
//! it. Nothing here depends on the clock: the GUID and the signature are
//! the caller's, from a hash of the build's bytes.

use std::collections::HashMap;

use super::dwarf;

const BLOCK: usize = 4096;
const MSF_MAGIC: &[u8; 32] = b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0";

// Stream numbers.
const STREAM_INFO: usize = 1;
const STREAM_TPI: usize = 2;
const STREAM_DBI: usize = 3;
const STREAM_IPI: usize = 4;
const STREAM_NAMES: usize = 5;
const STREAM_MODULE: usize = 6;
const STREAM_SECTIONS: usize = 7;
const STREAM_TPI_HASH: usize = 8;
const STREAM_IPI_HASH: usize = 9;
const STREAM_GSI: usize = 10;
const STREAM_PSI: usize = 11;
const STREAM_SYMBOLS: usize = 12;
const STREAMS: usize = 13;

/// What the PDB describes, beyond the debug model: the executable's
/// sections and the sources.
pub struct Input<'a> {
    pub unit: &'a dwarf::Unit,
    /// The address the image is linked at.
    pub image_base: u64,
    /// The executable's section headers, as `pe::section_table` reads them.
    pub sections: Vec<[u8; 40]>,
    /// Each source file's text (empty: not known), numbered as `unit.files`.
    pub sources: Vec<String>,
    /// The module's name: the main source file.
    pub module: String,
    /// The PDB's file name, which the module's build information names.
    pub pdb_name: String,
}

/// The PDB, with its GUID and signature zero, and where they are in it,
/// for the caller to fill in from a hash of both files.
pub struct Written {
    pub bytes: Vec<u8>,
    pub guid_at: usize,
    pub signature_at: usize,
}

// ----- little-endian writing ----------------------------------------------------------

fn u16le(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn u32le(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn cstr(b: &mut Vec<u8>, s: &str) {
    b.extend_from_slice(s.as_bytes());
    b.push(0);
}

fn pad4(b: &mut Vec<u8>) {
    while !b.len().is_multiple_of(4) {
        b.push(0);
    }
}

// ----- hashes ---------------------------------------------------------------------------

/// The PDB's string hash, version 1 (`microsoft-pdb`'s `LHashPbCb`, LLVM's
/// `hashStringV1`): the named streams, `/names` and the symbol tables use
/// it.
pub fn hash_v1(s: &[u8]) -> u32 {
    let mut h = 0u32;
    let words = s.len() / 4;
    for k in 0..words {
        h ^= u32::from_le_bytes([s[4 * k], s[4 * k + 1], s[4 * k + 2], s[4 * k + 3]]);
    }
    let mut rest = &s[4 * words..];
    if rest.len() >= 2 {
        h ^= u16::from_le_bytes([rest[0], rest[1]]) as u32;
        rest = &rest[2..];
    }
    if let Some(&b) = rest.first() {
        h ^= b as u32;
    }
    h |= 0x2020_2020;
    h ^= h >> 11;
    h ^ (h >> 16)
}

/// The CRC-32 a type record's hash is when no name gives it (LLVM's
/// `hashBufferV8`): reflected polynomial 0xEDB88320, starting at 0, no
/// final inversion.
fn hash_v8(b: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &byte in b {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    crc
}

// ----- the string table (`/names`) ------------------------------------------------------------

/// A string table as `/names` and the DBI's edit-and-continue names keep
/// them: each string once, by its offset.
#[derive(Default)]
struct Names {
    bytes: Vec<u8>,
    at: HashMap<String, u32>,
}

impl Names {
    fn new() -> Names {
        Names {
            bytes: vec![0],
            at: HashMap::new(),
        }
    }

    fn add(&mut self, s: &str) -> u32 {
        if let Some(&o) = self.at.get(s) {
            return o;
        }
        let o = self.bytes.len() as u32;
        cstr(&mut self.bytes, s);
        self.at.insert(s.to_string(), o);
        o
    }

    /// Signature, hash version 1, the strings, then a hash table of their
    /// offsets (open addressing from `hash_v1 % buckets`) and their count.
    fn serialize(&self) -> Vec<u8> {
        let mut strings = self.bytes.clone();
        pad4(&mut strings);
        let mut ids: Vec<(&String, u32)> = self.at.iter().map(|(s, &o)| (s, o)).collect();
        ids.sort_by_key(|&(_, o)| o);
        let count = buckets_for(ids.len());
        let mut buckets = vec![0u32; count];
        for (s, o) in &ids {
            let mut k = hash_v1(s.as_bytes()) as usize % count;
            while buckets[k] != 0 {
                k = (k + 1) % count;
            }
            buckets[k] = *o;
        }
        let mut b = Vec::new();
        u32le(&mut b, 0xEFFE_EFFE);
        u32le(&mut b, 1);
        u32le(&mut b, strings.len() as u32);
        b.extend_from_slice(&strings);
        u32le(&mut b, count as u32);
        for k in buckets {
            u32le(&mut b, k);
        }
        u32le(&mut b, ids.len() as u32);
        b
    }
}

/// The bucket count `microsoft-pdb` gives a string table of `n` strings
/// (as LLVM's writer does): about twice as many, and never full.
fn buckets_for(n: usize) -> usize {
    const TABLE: &[(usize, usize)] = &[
        (1, 2),
        (2, 4),
        (4, 7),
        (6, 11),
        (9, 17),
        (13, 26),
        (20, 40),
        (31, 61),
        (46, 92),
        (70, 139),
        (105, 209),
        (157, 314),
        (236, 472),
        (355, 709),
        (532, 1064),
        (799, 1597),
        (1198, 2396),
        (1798, 3595),
        (2697, 5393),
        (4045, 8090),
        (6068, 12136),
        (9103, 18205),
        (13654, 27308),
        (20482, 40963),
        (30723, 61445),
    ];
    TABLE
        .iter()
        .find(|&&(strings, _)| strings >= n)
        .map_or(2 * n + 1, |&(_, b)| b)
}

// ----- the multi-stream file ------------------------------------------------------------------

/// Whether block `k` belongs to the free block maps: blocks 1 and 2 of
/// every 4096.
fn is_fpm(k: usize) -> bool {
    matches!(k % BLOCK, 1 | 2)
}

/// The MSF 7.0 file holding `streams`: the superblock (block 0), the two
/// free block maps (blocks 1 and 2, and again every 4096 blocks), each
/// stream's blocks in order, the stream directory (the stream count, each
/// stream's size, each stream's blocks) and the block that lists the
/// directory's blocks.
fn msf(streams: &[Vec<u8>]) -> (Vec<u8>, Vec<Vec<u32>>) {
    let mut blocks: Vec<Vec<u8>> = vec![Vec::new(), Vec::new(), Vec::new()];
    let place = |bytes: &[u8], blocks: &mut Vec<Vec<u8>>| -> Vec<u32> {
        let mut at = Vec::new();
        for chunk in bytes.chunks(BLOCK) {
            while is_fpm(blocks.len()) {
                blocks.push(Vec::new());
            }
            at.push(blocks.len() as u32);
            blocks.push(chunk.to_vec());
        }
        at
    };
    let lists: Vec<Vec<u32>> = streams.iter().map(|s| place(s, &mut blocks)).collect();
    let mut dir = Vec::new();
    u32le(&mut dir, streams.len() as u32);
    for s in streams {
        u32le(&mut dir, s.len() as u32);
    }
    for list in &lists {
        for &k in list {
            u32le(&mut dir, k);
        }
    }
    let dir_blocks = place(&dir, &mut blocks);
    let mut map = Vec::new();
    for k in dir_blocks {
        u32le(&mut map, k);
    }
    let map_at = place(&map, &mut blocks)[0];
    let count = blocks.len();
    let mut sb = MSF_MAGIC.to_vec();
    u32le(&mut sb, BLOCK as u32);
    u32le(&mut sb, 1); // the free block map in use
    u32le(&mut sb, count as u32);
    u32le(&mut sb, dir.len() as u32);
    u32le(&mut sb, 0);
    u32le(&mut sb, map_at);
    blocks[0] = sb;
    // The free block map: a bit per block, set when the block is free.
    // Every block up to the last is used; the rest of the map is free.
    let mut fpm = vec![0xffu8; count.div_ceil(8 * BLOCK) * BLOCK];
    for k in 0..count {
        fpm[k / 8] &= !(1 << (k % 8));
    }
    for (n, chunk) in fpm.chunks(BLOCK).enumerate() {
        blocks[n * BLOCK + 1] = chunk.to_vec();
        blocks[n * BLOCK + 2] = chunk.to_vec();
    }
    let mut out = Vec::with_capacity(count * BLOCK);
    for b in blocks {
        out.extend_from_slice(&b);
        out.resize(out.len().div_ceil(BLOCK) * BLOCK, 0);
    }
    (out, lists)
}

// ----- the PDB info stream ------------------------------------------------------------

const PDB_VERSION_VC70: u32 = 20000404;
const PDB_FEATURE_VC140: u32 = 20140508;

/// Version, signature, age, GUID; the named streams (a string buffer and
/// a hash table from each name's offset to its stream); and the feature
/// that says there is an IPI stream. The GUID is zero here.
fn info_stream(named: &[(&str, usize)]) -> (Vec<u8>, usize, usize) {
    let mut b = Vec::new();
    u32le(&mut b, PDB_VERSION_VC70);
    let signature_at = b.len();
    u32le(&mut b, 0); // signature, filled in with the GUID
    u32le(&mut b, 1); // age
    let guid_at = b.len();
    b.extend_from_slice(&[0; 16]);
    let mut buffer = Vec::new();
    let mut entries = Vec::new();
    for &(name, stream) in named {
        entries.push((name, buffer.len() as u32, stream as u32));
        cstr(&mut buffer, name);
    }
    u32le(&mut b, buffer.len() as u32);
    b.extend_from_slice(&buffer);
    // The hash table: its size and capacity, the present and deleted bit
    // vectors (a word count, then the words), then each present bucket's
    // key and value. A name's bucket is from the low 16 bits of its hash.
    let capacity = (named.len() * 2).max(8);
    let mut buckets: Vec<Option<(u32, u32)>> = vec![None; capacity];
    for (name, offset, stream) in entries {
        let mut k = (hash_v1(name.as_bytes()) & 0xffff) as usize % capacity;
        while buckets[k].is_some() {
            k = (k + 1) % capacity;
        }
        buckets[k] = Some((offset, stream));
    }
    u32le(&mut b, named.len() as u32);
    u32le(&mut b, capacity as u32);
    let last = buckets
        .iter()
        .rposition(|x| x.is_some())
        .map_or(0, |k| k + 1);
    let words = last.div_ceil(32);
    u32le(&mut b, words as u32);
    for w in 0..words {
        let mut word = 0u32;
        for bit in 0..32 {
            if buckets.get(w * 32 + bit).is_some_and(|x| x.is_some()) {
                word |= 1 << bit;
            }
        }
        u32le(&mut b, word);
    }
    u32le(&mut b, 0); // no deleted buckets
    for (offset, stream) in buckets.into_iter().flatten() {
        u32le(&mut b, offset);
        u32le(&mut b, stream);
    }
    u32le(&mut b, PDB_FEATURE_VC140);
    (b, guid_at, signature_at)
}

// ----- type streams (TPI and IPI) -----------------------------------------------------------

const TPI_VERSION_V80: u32 = 20040203;
const TPI_HASH_BUCKETS: u32 = 0x3ffff;
const FIRST_TYPE: u32 = 0x1000;

/// Type records (TPI) or id records (IPI): each record its length, its
/// kind and its fields, padded to 4 bytes; numbered from 0x1000.
#[derive(Default)]
struct TypeStream {
    records: Vec<Vec<u8>>,
    hashes: Vec<u32>,
}

impl TypeStream {
    /// The stream (header, then records) and its hash stream (each
    /// record's hash, then an index of every record's offset by 8 KiB).
    fn serialize(&self, hash_stream: usize) -> (Vec<u8>, Vec<u8>) {
        let bytes: usize = self.records.iter().map(Vec::len).sum();
        let mut hash = Vec::new();
        for h in &self.hashes {
            u32le(&mut hash, *h);
        }
        let offsets_at = hash.len();
        let (mut at, mut next) = (0usize, 0usize);
        for (k, r) in self.records.iter().enumerate() {
            if at >= next {
                u32le(&mut hash, FIRST_TYPE + k as u32);
                u32le(&mut hash, at as u32);
                next = at + 8192;
            }
            at += r.len();
        }
        let offsets_len = hash.len() - offsets_at;
        let mut b = Vec::new();
        u32le(&mut b, TPI_VERSION_V80);
        u32le(&mut b, 56); // header size
        u32le(&mut b, FIRST_TYPE);
        u32le(&mut b, FIRST_TYPE + self.records.len() as u32);
        u32le(&mut b, bytes as u32);
        u16le(&mut b, hash_stream as u16);
        u16le(&mut b, 0xffff); // no auxiliary hash stream
        u32le(&mut b, 4); // hash key size
        u32le(&mut b, TPI_HASH_BUCKETS);
        u32le(&mut b, 0); // hash values: offset, length
        u32le(&mut b, offsets_at as u32);
        u32le(&mut b, offsets_at as u32); // index offsets: offset, length
        u32le(&mut b, offsets_len as u32);
        u32le(&mut b, hash.len() as u32); // hash adjusters: none
        u32le(&mut b, 0);
        for r in &self.records {
            b.extend_from_slice(r);
        }
        (b, hash)
    }
}

// ----- symbols ------------------------------------------------------------------------

const S_OBJNAME: u16 = 0x1101;
const S_COMPILE3: u16 = 0x113c;
const S_BUILDINFO: u16 = 0x114c;

/// A symbol record: its length, its kind and its fields, padded to 4
/// bytes with zeros.
fn symbol(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    let total = (4 + body.len()).div_ceil(4) * 4;
    u16le(&mut b, (total - 2) as u16);
    u16le(&mut b, kind);
    b.extend_from_slice(body);
    b.resize(total, 0);
    b
}

/// The global (`S_PROCREF`, `S_GDATA32`, `S_UDT`) or public (`S_PUB32`)
/// symbols, as records in the symbol record stream and the hash table
/// that finds them by name: a header, a hash record per symbol (its
/// offset in the record stream, plus 1, and a reference count), a bitmap
/// of the 4096 buckets in use, and each used bucket's first record (as
/// an offset into 12-byte records, `microsoft-pdb`'s 32-bit layout).
fn gsi_hash(names: &[(&str, u32)]) -> Vec<u8> {
    const IPHR_HASH: usize = 4096;
    let mut buckets: Vec<Vec<(&str, u32)>> = vec![Vec::new(); IPHR_HASH];
    for &(name, offset) in names {
        buckets[hash_v1(name.as_bytes()) as usize % IPHR_HASH].push((name, offset));
    }
    // Within a bucket, shorter names first, then case-blind order.
    for b in &mut buckets {
        b.sort_by(|x, y| {
            (x.0.len(), x.0.to_ascii_lowercase(), x.1).cmp(&(
                y.0.len(),
                y.0.to_ascii_lowercase(),
                y.1,
            ))
        });
    }
    let mut records = Vec::new();
    let mut bitmap = vec![0u32; (IPHR_HASH + 32) / 32];
    let mut starts = Vec::new();
    let mut n = 0u32;
    for (k, b) in buckets.iter().enumerate() {
        if b.is_empty() {
            continue;
        }
        bitmap[k / 32] |= 1 << (k % 32);
        starts.push(n * 12);
        for &(_, offset) in b {
            u32le(&mut records, offset + 1);
            u32le(&mut records, 1);
            n += 1;
        }
    }
    let mut out = Vec::new();
    u32le(&mut out, 0xffff_ffff);
    u32le(&mut out, 0xeffe_0000 + 19990810);
    u32le(&mut out, records.len() as u32);
    if records.is_empty() {
        // With no records, readers read no bitmap.
        u32le(&mut out, 0);
        return out;
    }
    u32le(&mut out, (bitmap.len() * 4 + starts.len() * 4) as u32);
    out.extend_from_slice(&records);
    for w in bitmap {
        u32le(&mut out, w);
    }
    for s in starts {
        u32le(&mut out, s);
    }
    out
}

const S_LDATA32: u16 = 0x110c;
const S_GDATA32: u16 = 0x110d;
const S_PUB32: u16 = 0x110e;
const S_GPROC32: u16 = 0x1110;
const S_LOCAL: u16 = 0x113e;
const S_DEFRANGE_REGISTER: u16 = 0x1141;
const S_DEFRANGE_FRAMEPOINTER_REL: u16 = 0x1142;
const S_FRAMEPROC: u16 = 0x1012;
const S_PROCREF: u16 = 0x1125;
const S_BLOCK32: u16 = 0x1103;
const S_SEPCODE: u16 = 0x1132;
const S_END: u16 = 0x0006;

/// CodeView's x64 register numbers (`CV_AMD64_*`), by DWARF number.
fn cv_register(dwarf: u8) -> u16 {
    match dwarf {
        0 => 328,                  // rax
        1 => 331,                  // rdx
        2 => 330,                  // rcx
        3 => 329,                  // rbx
        4 => 332,                  // rsi
        5 => 333,                  // rdi
        6 => 334,                  // rbp
        7 => 335,                  // rsp
        r => 336 + (r as u16 - 8), // r8 to r15
    }
}

/// The records of the global and public symbol streams.
#[derive(Default)]
struct Globals {
    /// The symbol record stream.
    records: Vec<u8>,
    /// Each global's name and record offset.
    globals: Vec<(String, u32)>,
    /// Each public's name, record offset, section and offset.
    publics: Vec<(String, u32, u16, u32)>,
}

impl Globals {
    fn global(&mut self, name: &str, record: Vec<u8>) {
        self.globals
            .push((name.to_string(), self.records.len() as u32));
        self.records.extend(record);
    }

    /// `S_PUB32`: a routine (`code`) or a value, by its address.
    fn public(&mut self, name: &str, (sect, offset): (u16, u32), code: bool) {
        let mut b = Vec::new();
        u32le(&mut b, if code { 0b11 } else { 0 }); // code, function
        u32le(&mut b, offset);
        u16le(&mut b, sect);
        cstr(&mut b, name);
        self.publics
            .push((name.to_string(), self.records.len() as u32, sect, offset));
        self.records.extend(symbol(S_PUB32, &b));
    }

    /// The record stream, the global symbols' hash table, and the public
    /// symbols' stream: its header, its hash table, and the address map
    /// (each public's record, in address order).
    fn serialize(self) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let globals: Vec<(&str, u32)> =
            self.globals.iter().map(|(n, o)| (n.as_str(), *o)).collect();
        let gsi = gsi_hash(&globals);
        let publics: Vec<(&str, u32)> = self.publics.iter().map(|p| (p.0.as_str(), p.1)).collect();
        let table = gsi_hash(&publics);
        let mut by_address: Vec<&(String, u32, u16, u32)> = self.publics.iter().collect();
        by_address.sort_by(|a, b| (a.2, a.3, &a.0).cmp(&(b.2, b.3, &b.0)));
        let mut psi = Vec::new();
        u32le(&mut psi, table.len() as u32); // the hash table's size
        u32le(&mut psi, 4 * by_address.len() as u32); // the address map's
        u32le(&mut psi, 0); // thunks: count, size
        u32le(&mut psi, 0);
        u16le(&mut psi, 0); // thunk table: section, padding, offset
        u16le(&mut psi, 0);
        u32le(&mut psi, 0);
        u32le(&mut psi, 0); // sections
        psi.extend_from_slice(&table);
        for p in by_address {
            u32le(&mut psi, p.1);
        }
        (self.records, gsi, psi)
    }
}

/// A routine's symbols in the module stream: `S_GPROC32` with its first
/// stretch of code, its frame (`S_FRAMEPROC`), its parameters and locals
/// where the code keeps them (`variable`), its scopes (`scope`,
/// `outside`), an
/// `S_SEPCODE` for each further stretch
/// (after a routine compiled in the middle of it), and `S_END`; a
/// reference to it among the globals (`S_PROCREF`), and a public symbol
/// at each stretch (decided, LN-1627 (b)): LLVM's tools ignore
/// `S_SEPCODE` and name an address by the public before it, which would
/// otherwise be the routine compiled in the middle.
fn routine(
    w: &Writer,
    r: &dwarf::Routine,
    syms: &mut Vec<u8>,
    types: &mut Types,
    globals: &mut Globals,
) {
    let unit = w.input.unit;
    let Some(&(lo, hi)) = r.ranges.first() else {
        return;
    };
    let (sect, off) = w.sect_off(unit.code_base + lo);
    let proc_at = syms.len();
    let (start, end) = match &r.frame {
        // Debugging starts once the frame is set up and the home registers
        // saved, and ends at the last return.
        Some(f) => (
            f.saved.clamp(lo, hi) - lo,
            f.epilogues
                .iter()
                .map(|&(_, ret)| ret)
                .filter(|&ret| ret > lo && ret <= hi)
                .max()
                .unwrap_or(hi)
                - 1
                - lo,
        ),
        None => (0, hi - lo - 1),
    };
    let mut b = Vec::new();
    u32le(&mut b, 0); // parent
    u32le(&mut b, 0); // end, once known
    u32le(&mut b, 0); // next
    u32le(&mut b, (hi - lo) as u32);
    u32le(&mut b, start as u32);
    u32le(&mut b, end as u32);
    let params: Vec<&dwarf::Variable> = r.vars.iter().filter(|v| v.param).collect();
    u32le(&mut b, types.procedure(unit, &params, r.result));
    u32le(&mut b, off);
    u16le(&mut b, sect);
    b.push(if r.frame.is_some() { 0x01 } else { 0 }); // a frame pointer
    cstr(&mut b, &r.name);
    syms.extend(symbol(S_GPROC32, &b));
    if let Some(f) = &r.frame {
        let mut b = Vec::new();
        u32le(&mut b, f.size as u32); // the frame's bytes
        u32le(&mut b, 0); // padding
        u32le(&mut b, 0); // offset to the padding
        u32le(&mut b, 0); // callee-saved registers' bytes (in the frame)
        u32le(&mut b, 0); // the exception handler: offset, section
        u16le(&mut b, 0);
        // Locals and parameters are addressed from rbp (encoded 2).
        u32le(&mut b, (2 << 14) | (2 << 16));
        syms.extend(symbol(S_FRAMEPROC, &b));
    }
    let framed = r.frame.as_ref().map(|f| f.framed);
    for v in &r.vars {
        syms.extend(variable(w, v, types, Some(&r.ranges), framed));
    }
    for sc in &r.scopes {
        scope(w, sc, syms, types, proc_at, (lo, hi), framed);
    }
    for sc in &r.scopes {
        outside(w, sc, syms, types, (lo, hi), framed);
    }
    let mut sepcodes = Vec::new();
    let mut later = Vec::new();
    for &(lo2, hi2) in &r.ranges[1..] {
        let (s2, o2) = w.sect_off(unit.code_base + lo2);
        later.push((s2, o2));
        let at = syms.len();
        let mut b = Vec::new();
        u32le(&mut b, proc_at as u32); // parent
        u32le(&mut b, 0); // end, once known
        u32le(&mut b, (hi2 - lo2) as u32);
        u32le(&mut b, 0); // flags
        u32le(&mut b, o2);
        u32le(&mut b, off);
        u16le(&mut b, s2);
        u16le(&mut b, sect);
        syms.extend(symbol(S_SEPCODE, &b));
        let end = syms.len();
        syms.extend(symbol(S_END, &[]));
        sepcodes.push((at, end));
    }
    let end_at = syms.len();
    syms.extend(symbol(S_END, &[]));
    // Each scope's end: the field after its parent's.
    syms[proc_at + 8..proc_at + 12].copy_from_slice(&(end_at as u32).to_le_bytes());
    for (at, end) in sepcodes {
        syms[at + 8..at + 12].copy_from_slice(&(end as u32).to_le_bytes());
    }
    let mut b = Vec::new();
    u32le(&mut b, 0); // checksum of the name: none
    u32le(&mut b, proc_at as u32);
    u16le(&mut b, 1); // the module, from 1
    cstr(&mut b, &r.name);
    globals.global(&r.name, symbol(S_PROCREF, &b));
    globals.public(&r.name, (sect, off), true);
    for place in later {
        globals.public(&r.name, place, true);
    }
}

/// A lexical scope (LN-1615): each stretch of its code inside `within`
/// (the routine's first stretch, or the stretch of the block around it)
/// is an `S_BLOCK32` holding its locals over that stretch and the blocks
/// of the scopes inside it there, closed by `S_END`. CodeView's block is
/// one stretch of code, and a Lane scope is often several (its block's
/// code, and the failure path of each check made there, at the routine's
/// end), so such a scope is a block per stretch, each with the same
/// locals, as C's sibling blocks each declare their own (LN-1713): a
/// debugger then lists a local only where it is in scope, a static one
/// (`S_LDATA32`, which has no ranges) too. `parent` is the record of the
/// scope around it.
fn scope(
    w: &Writer,
    sc: &dwarf::Scope,
    syms: &mut Vec<u8>,
    types: &mut Types,
    parent: usize,
    within: (u64, u64),
    framed: Option<u64>,
) {
    for &(a, b) in &sc.ranges {
        if !(within.0 <= a && b <= within.1 && a < b) {
            continue;
        }
        let (sect, off) = w.sect_off(w.input.unit.code_base + a);
        let me = syms.len();
        let mut body = Vec::new();
        u32le(&mut body, parent as u32);
        u32le(&mut body, 0); // end, once known
        u32le(&mut body, (b - a) as u32);
        u32le(&mut body, off);
        u16le(&mut body, sect);
        body.push(0); // no name
        syms.extend(symbol(S_BLOCK32, &body));
        for v in &sc.vars {
            syms.extend(variable(w, v, types, Some(&[(a, b)]), framed));
        }
        for inner in &sc.scopes {
            scope(w, inner, syms, types, me, (a, b), framed);
        }
        let end = syms.len();
        syms.extend(symbol(S_END, &[]));
        syms[me + 8..me + 12].copy_from_slice(&(end as u32).to_le_bytes());
    }
}

/// The locals of `sc` and the scopes inside it over the stretches of
/// their code outside the routine's first stretch `(lo, hi)` (after a
/// routine compiled in the middle of it), where no block can be: in the
/// routine's scope, each over those stretches only, as Clang writes the
/// locals of a block it can't describe in one range.
fn outside(
    w: &Writer,
    sc: &dwarf::Scope,
    syms: &mut Vec<u8>,
    types: &mut Types,
    (lo, hi): (u64, u64),
    framed: Option<u64>,
) {
    let out: Vec<(u64, u64)> = sc
        .ranges
        .iter()
        .copied()
        .filter(|&(a, b)| a < b && !(lo <= a && b <= hi))
        .collect();
    if !out.is_empty() {
        for v in &sc.vars {
            syms.extend(variable(w, v, types, Some(&out), framed));
        }
    }
    for inner in &sc.scopes {
        outside(w, inner, syms, types, (lo, hi), framed);
    }
}

/// A variable's symbols where its value is: in a routine, `S_LOCAL`
/// (which says whether it is a parameter) and, for each stretch of its
/// scope's code (`ranges`), where it is there: a frame slot from rbp
/// (`S_DEFRANGE_FRAMEPOINTER_REL`, rbp being the frame pointer
/// `S_FRAMEPROC` names) or a register (`S_DEFRANGE_REGISTER`), as Clang
/// writes them; static memory is `S_LDATA32` in a routine, `S_GDATA32`
/// among the globals. A value passed by address is described as a
/// pointer to it, where the address is. A parameter the prologue loads
/// into a register is in its argument word from where rbp is set
/// (`framed`) up to the load.
fn variable(
    w: &Writer,
    v: &dwarf::Variable,
    types: &mut Types,
    ranges: Option<&[(u64, u64)]>,
    framed: Option<u64>,
) -> Vec<u8> {
    let (place, ty) = match (&v.stored, &v.place) {
        (Some((ty, p)), _) => (p, types.of(w.input.unit, *ty)),
        (None, dwarf::Place::Via(p)) => (&**p, types.pointer_to(w.input.unit, v.ty)),
        (None, p) => (p, types.of(w.input.unit, v.ty)),
    };
    let mut b = Vec::new();
    if let dwarf::Place::Static(a) = place {
        let (sect, off) = w.sect_off(*a);
        u32le(&mut b, ty);
        u32le(&mut b, off);
        u16le(&mut b, sect);
        cstr(&mut b, &v.name);
        return symbol(
            if ranges.is_some() {
                S_LDATA32
            } else {
                S_GDATA32
            },
            &b,
        );
    }
    let Some(ranges) = ranges else {
        return Vec::new();
    };
    u32le(&mut b, ty);
    u16le(&mut b, v.param as u16); // flags: a parameter
    cstr(&mut b, &v.name);
    let mut out = symbol(S_LOCAL, &b);
    // Where it is over each stretch: at first in its argument word, for a
    // parameter loaded into a register.
    let mut pieces: Vec<(u64, u64, &dwarf::Place)> = Vec::new();
    for &(lo, hi) in ranges {
        match (&v.entry, framed) {
            (Some((until, before)), Some(framed)) => {
                pieces.push((lo.max(framed), hi.min(*until), before));
                pieces.push((lo.max(*until), hi, place));
            }
            (Some((until, _)), None) => pieces.push((lo.max(*until), hi, place)),
            (None, _) => pieces.push((lo, hi, place)),
        }
    }
    for (lo, hi, place) in pieces {
        let mut at = lo;
        while at < hi {
            // A range's length is 16 bits.
            let len = (hi - at).min(0xf000);
            let (sect, off) = w.sect_off(w.input.unit.code_base + at);
            let mut b = Vec::new();
            let kind = match place {
                dwarf::Place::Frame(o) => {
                    u32le(&mut b, *o as i32 as u32);
                    S_DEFRANGE_FRAMEPOINTER_REL
                }
                dwarf::Place::Reg(r) => {
                    u16le(&mut b, cv_register(*r));
                    u16le(&mut b, 0); // it has a name
                    S_DEFRANGE_REGISTER
                }
                // An address at an address: not written by the code
                // generator.
                _ => return Vec::new(),
            };
            u32le(&mut b, off);
            u16le(&mut b, sect);
            u16le(&mut b, len as u16);
            out.extend(symbol(kind, &b));
            at += len;
        }
    }
    out
}

/// A module-level value: `S_GDATA32` among the globals, and a public.
fn global(w: &Writer, g: &dwarf::Variable, types: &mut Types, globals: &mut Globals) {
    let record = variable(w, g, types, None, None);
    if record.is_empty() {
        return;
    }
    if let dwarf::Place::Static(a) = g.place {
        globals.public(&g.name, w.sect_off(a), false);
    }
    globals.global(&g.name, record);
}

// ----- types ----------------------------------------------------------------------------

// Simple types: no record, an index below 0x1000.
const T_VOID: u32 = 0x0003;
const T_BOOL08: u32 = 0x0030;
const T_REAL32: u32 = 0x0040;
const T_REAL64: u32 = 0x0041;
const T_RCHAR: u32 = 0x0070;
const T_UQUAD: u32 = 0x0023;

const LF_POINTER: u16 = 0x1002;
const LF_PROCEDURE: u16 = 0x1008;
const LF_ARGLIST: u16 = 0x1201;
const LF_FIELDLIST: u16 = 0x1203;
const LF_INDEX: u16 = 0x1404;
const LF_ENUMERATE: u16 = 0x1502;
const LF_ARRAY: u16 = 0x1503;
const LF_STRUCTURE: u16 = 0x1505;
const LF_UNION: u16 = 0x1506;
const LF_ENUM: u16 = 0x1507;
const LF_MEMBER: u16 = 0x150d;
const S_UDT: u16 = 0x1108;

/// A whole number of `size` bytes: `T_INT1` to `T_INT16`, or unsigned.
fn int_type(size: u64, signed: bool) -> u32 {
    let base = match size {
        1 => 0x68,
        2 => 0x72,
        4 => 0x74,
        16 => 0x78,
        _ => 0x76,
    };
    if signed {
        base
    } else {
        base + 1
    }
}

/// A numeric leaf: the value itself below 0x8000, else a kind and the
/// value at its size.
fn numeric(b: &mut Vec<u8>, v: u64) {
    if v < 0x8000 {
        u16le(b, v as u16);
    } else if v <= 0xffff {
        u16le(b, 0x8002);
        u16le(b, v as u16);
    } else if v <= 0xffff_ffff {
        u16le(b, 0x8004);
        u32le(b, v as u32);
    } else {
        u16le(b, 0x800a);
        b.extend_from_slice(&v.to_le_bytes());
    }
}

/// Pad a type record's fields (or a field list's member) to 4 bytes with
/// `LF_PAD` bytes, each saying how many are left.
fn pad_leaf(b: &mut Vec<u8>, from: usize) {
    while !(b.len() - from).is_multiple_of(4) {
        let left = 4 - (b.len() - from) % 4;
        b.push(0xf0 + left as u8);
    }
}

/// A fixed-point delta, written for a name: `0.05` is `0_05`.
fn delta_name(scale: dwarf::Scale) -> String {
    let (num, den): (u128, u128) = match scale {
        dwarf::Scale::Binary(k) if k < 0 => (1, 1 << (-k).min(100)),
        dwarf::Scale::Binary(k) => (1 << k.min(100), 1),
        dwarf::Scale::Decimal(k) if k < 0 => (1, 10u128.pow((-k).min(30) as u32)),
        dwarf::Scale::Decimal(k) => (10u128.pow(k.min(30) as u32), 1),
        dwarf::Scale::Ratio(n, d) => (n as u128, d.max(1) as u128),
    };
    let whole = num / den;
    let mut rest = num % den;
    // A terminating decimal when the denominator is made of 2s and 5s.
    let mut d = den;
    while d % 2 == 0 {
        d /= 2;
    }
    while d % 5 == 0 {
        d /= 5;
    }
    if d != 1 {
        return format!("{num}_over_{den}");
    }
    let mut out = whole.to_string();
    if rest > 0 {
        out.push('_');
        while rest > 0 {
            rest *= 10;
            out.push(char::from(b'0' + (rest / den) as u8));
            rest %= den;
        }
    }
    out
}

/// The type records (TPI) for the debug model's types, each written once,
/// and the names `S_UDT` gives them among the globals.
#[derive(Default)]
struct Types {
    stream: TypeStream,
    records: HashMap<Vec<u8>, u32>,
    memo: HashMap<dwarf::TypeId, u32>,
    udts: Vec<(String, u32)>,
}

impl Types {
    /// The index of the record of `kind` with `fields`, written once.
    fn add(&mut self, kind: u16, fields: &[u8]) -> u32 {
        let mut r = Vec::new();
        u16le(&mut r, 0);
        u16le(&mut r, kind);
        r.extend_from_slice(fields);
        pad_leaf(&mut r, 0);
        let len = (r.len() - 2) as u16;
        r[..2].copy_from_slice(&len.to_le_bytes());
        if let Some(&k) = self.records.get(&r) {
            return k;
        }
        // A named structure or enumeration hashes by its name (no forward
        // references, no unique names); every other record by its bytes.
        let hash = match kind {
            LF_STRUCTURE => hash_v1(name_of(&r, 4 + 16)),
            LF_UNION => hash_v1(name_of(&r, 4 + 8)),
            LF_ENUM => hash_v1(name_of(&r, 4 + 12)),
            _ => hash_v8(&r),
        } % TPI_HASH_BUCKETS;
        let k = FIRST_TYPE + self.stream.records.len() as u32;
        self.stream.hashes.push(hash);
        self.stream.records.push(r.clone());
        self.records.insert(r, k);
        k
    }

    /// The name `S_UDT` gives `ty`, once.
    fn udt(&mut self, name: &str, ty: u32) {
        if !self.udts.iter().any(|(n, _)| n == name) {
            self.udts.push((name.to_string(), ty));
        }
    }

    /// The bytes a value of `ty` takes.
    fn size(unit: &dwarf::Unit, ty: dwarf::TypeId) -> u64 {
        match &unit.types[ty] {
            dwarf::Type::Base { size, .. }
            | dwarf::Type::Fixed { size, .. }
            | dwarf::Type::Struct { size, .. }
            | dwarf::Type::Enum { size, .. }
            | dwarf::Type::Variant { size, .. } => *size,
            dwarf::Type::Array { element, dims, .. } => {
                let n: u64 = dims
                    .iter()
                    .map(|d| match d {
                        dwarf::Bound::Count(n) => *n,
                        dwarf::Bound::Word(_) => 0,
                    })
                    .product();
                n * Types::size(unit, *element)
            }
        }
    }

    /// An array of `element` in `dims` (counts known), innermost first.
    fn array(&mut self, unit: &dwarf::Unit, element: dwarf::TypeId, dims: &[u64]) -> u32 {
        let mut ty = self.of(unit, element);
        let mut size = Types::size(unit, element);
        for &n in dims.iter().rev() {
            size *= n;
            let mut b = Vec::new();
            u32le(&mut b, ty);
            u32le(&mut b, T_UQUAD);
            numeric(&mut b, size);
            b.push(0); // no name
            ty = self.add(LF_ARRAY, &b);
        }
        ty
    }

    /// A field list of `members` (each an `LF_MEMBER` or `LF_ENUMERATE`
    /// with its padding), continued through `LF_INDEX` where one record
    /// would be too long.
    fn field_list(&mut self, members: Vec<Vec<u8>>) -> u32 {
        let mut groups: Vec<Vec<u8>> = vec![Vec::new()];
        for m in members {
            if groups.last().is_some_and(|g| g.len() + m.len() > 0xf000) {
                groups.push(Vec::new());
            }
            if let Some(g) = groups.last_mut() {
                g.extend(m);
            }
        }
        let mut next: Option<u32> = None;
        for mut g in groups.into_iter().rev() {
            if let Some(k) = next {
                u16le(&mut g, LF_INDEX);
                u16le(&mut g, 0);
                u32le(&mut g, k);
            }
            next = Some(self.add(LF_FIELDLIST, &g));
        }
        next.unwrap_or(0)
    }

    /// A structure of `members` (name, type, offset).
    fn structure(&mut self, name: &str, size: u64, members: &[(String, u32, u64)]) -> u32 {
        let list = self.members(members);
        let mut b = Vec::new();
        u16le(&mut b, members.len().min(0xffff) as u16);
        u16le(&mut b, 0); // properties: none
        u32le(&mut b, list);
        u32le(&mut b, 0); // derived from
        u32le(&mut b, 0); // vtable shape
        numeric(&mut b, size);
        cstr(&mut b, name);
        let k = self.add(LF_STRUCTURE, &b);
        self.udt(name, k);
        k
    }

    /// A union of `members` (name, type, offset).
    fn union(&mut self, name: &str, size: u64, members: &[(String, u32, u64)]) -> u32 {
        let list = self.members(members);
        let mut b = Vec::new();
        u16le(&mut b, members.len().min(0xffff) as u16);
        u16le(&mut b, 0); // properties: none
        u32le(&mut b, list);
        numeric(&mut b, size);
        cstr(&mut b, name);
        let k = self.add(LF_UNION, &b);
        self.udt(name, k);
        k
    }

    /// The field list of `members` (name, type, offset).
    fn members(&mut self, members: &[(String, u32, u64)]) -> u32 {
        let fields = members
            .iter()
            .map(|(n, ty, offset)| {
                let mut m = Vec::new();
                u16le(&mut m, LF_MEMBER);
                u16le(&mut m, 3); // public
                u32le(&mut m, *ty);
                numeric(&mut m, *offset);
                cstr(&mut m, n);
                pad_leaf(&mut m, 0);
                m
            })
            .collect();
        self.field_list(fields)
    }

    /// The CodeView type of the model's type `ty`.
    fn of(&mut self, unit: &dwarf::Unit, ty: dwarf::TypeId) -> u32 {
        if let Some(&k) = self.memo.get(&ty) {
            return k;
        }
        let k = match &unit.types[ty] {
            // A number, flag or character is a simple type; a unit's name
            // is a typedef of it (`S_UDT`), since every value's name ends
            // in its unit already, and a structure around each number
            // would show every value as `{value=150}`.
            dwarf::Type::Base {
                name,
                encoding,
                size,
            } => {
                let simple = match *encoding {
                    dwarf::DW_ATE_FLOAT if *size == 4 => T_REAL32,
                    dwarf::DW_ATE_FLOAT => T_REAL64,
                    dwarf::DW_ATE_BOOLEAN => T_BOOL08,
                    dwarf::DW_ATE_UNSIGNED_CHAR => T_RCHAR,
                    dwarf::DW_ATE_UNSIGNED => int_type(*size, false),
                    _ => int_type(*size, true),
                };
                self.udt(name, simple);
                simple
            }
            // CodeView has no fixed point (LN-1625): the stored whole
            // number, in a structure whose name says the delta.
            dwarf::Type::Fixed {
                signed,
                size,
                scale,
                ..
            } => {
                let stored = int_type(*size, *signed);
                let name = format!("fixed_delta_{}", delta_name(*scale));
                self.structure(&name, *size, &[("stored".into(), stored, 0)])
            }
            dwarf::Type::Struct {
                name,
                size,
                members,
            } => {
                let fields: Vec<(String, u32, u64)> = members
                    .iter()
                    .map(|m| (m.name.clone(), self.of(unit, m.ty), m.offset))
                    .collect();
                self.structure(name, *size, &fields)
            }
            // Steps of its own (a block or a column, R84) CodeView can't
            // say (LN-1714): its elements as if laid out row after row.
            dwarf::Type::Array { element, dims, .. } => {
                let counts: Option<Vec<u64>> = dims
                    .iter()
                    .map(|d| match d {
                        dwarf::Bound::Count(n) => Some(*n),
                        dwarf::Bound::Word(_) => None,
                    })
                    .collect();
                match counts {
                    Some(counts) => self.array(unit, *element, &counts),
                    // A length known only when running (a parameter's): no
                    // elements here; `pointer_to` points at the first.
                    None => self.array(unit, *element, &[0]),
                }
            }
            dwarf::Type::Enum {
                name,
                size,
                members,
            } => {
                let fields = members
                    .iter()
                    .enumerate()
                    .map(|(k, n)| {
                        let mut m = Vec::new();
                        u16le(&mut m, LF_ENUMERATE);
                        u16le(&mut m, 3); // public
                        numeric(&mut m, k as u64);
                        cstr(&mut m, n);
                        pad_leaf(&mut m, 0);
                        m
                    })
                    .collect();
                let list = self.field_list(fields);
                let mut b = Vec::new();
                u16le(&mut b, members.len().min(0xffff) as u16);
                u16le(&mut b, 0); // properties: none
                u32le(&mut b, int_type(*size, true));
                u32le(&mut b, list);
                cstr(&mut b, name);
                let k = self.add(LF_ENUM, &b);
                self.udt(name, k);
                k
            }
            // CodeView has no variant (LN-1703): a union of the member
            // that says which, and a structure per variant holding its
            // shape, each at offset 0, as Rust writes an enum for Windows
            // (whose natvis files then show the variant in use alone).
            dwarf::Type::Variant {
                name,
                size,
                discr,
                variants,
            } => {
                let mut fields = vec![(discr.name.clone(), self.of(unit, discr.ty), discr.offset)];
                for (_, m) in variants {
                    fields.push((m.name.clone(), self.of(unit, m.ty), m.offset));
                }
                self.union(name, *size, &fields)
            }
        };
        self.memo.insert(ty, k);
        k
    }

    /// A pointer to a value of `ty`: a value passed by address. An array
    /// whose length is known only when running is pointed at its first
    /// element (or row), whose type is known.
    fn pointer_to(&mut self, unit: &dwarf::Unit, ty: dwarf::TypeId) -> u32 {
        let referent = match &unit.types[ty] {
            dwarf::Type::Array { element, dims, .. }
                if dims.iter().any(|d| matches!(d, dwarf::Bound::Word(_))) =>
            {
                let last = dims
                    .iter()
                    .rposition(|d| matches!(d, dwarf::Bound::Word(_)))
                    .unwrap_or(0);
                let inner: Option<Vec<u64>> = dims[last + 1..]
                    .iter()
                    .map(|d| match d {
                        dwarf::Bound::Count(n) => Some(*n),
                        dwarf::Bound::Word(_) => None,
                    })
                    .collect();
                self.array(unit, *element, &inner.unwrap_or_default())
            }
            _ => self.of(unit, ty),
        };
        // A pointer to a simple type is a simple type itself: its mode
        // (6, a 64-bit near pointer) above the type, as Microsoft's
        // compilers write it.
        if referent < FIRST_TYPE {
            return referent | 0x600;
        }
        let mut b = Vec::new();
        u32le(&mut b, referent);
        u32le(&mut b, 0x0c | (8 << 13)); // a 64-bit pointer, 8 bytes
        self.add(LF_POINTER, &b)
    }

    /// The type of a routine with `params` and `result`: `LF_PROCEDURE` of
    /// its result's type (`void`: none, or none a debugger can read,
    /// LN-1623) and an argument list.
    fn procedure(
        &mut self,
        unit: &dwarf::Unit,
        params: &[&dwarf::Variable],
        result: Option<dwarf::TypeId>,
    ) -> u32 {
        let args: Vec<u32> = params
            .iter()
            .map(|v| match v.place {
                dwarf::Place::Via(_) => self.pointer_to(unit, v.ty),
                _ => self.of(unit, v.ty),
            })
            .collect();
        let mut b = Vec::new();
        u32le(&mut b, args.len() as u32);
        for a in &args {
            u32le(&mut b, *a);
        }
        let list = self.add(LF_ARGLIST, &b);
        let result = result.map_or(T_VOID, |t| self.of(unit, t));
        let mut b = Vec::new();
        u32le(&mut b, result);
        b.push(0); // calling convention: near C
        b.push(0); // attributes
        u16le(&mut b, args.len() as u16);
        u32le(&mut b, list);
        self.add(LF_PROCEDURE, &b)
    }
}

/// The name in a type record from `at`.
fn name_of(r: &[u8], at: usize) -> &[u8] {
    // Skip the numeric leaf (the size) of a structure; an enumeration's
    // name follows its fixed fields.
    let mut k = at;
    if matches!(u16::from_le_bytes([r[2], r[3]]), LF_STRUCTURE | LF_UNION) {
        let v = u16::from_le_bytes([r[k], r[k + 1]]);
        k += 2 + match v {
            0x8002 => 2,
            0x8004 => 4,
            0x800a => 8,
            _ => 0,
        };
    }
    let end = r[k..]
        .iter()
        .position(|&c| c == 0)
        .map_or(r.len(), |n| k + n);
    &r[k..end]
}

// ----- C13 line information -------------------------------------------------------------------

const DEBUG_S_LINES: u32 = 0xf2;
const DEBUG_S_FILECHKSMS: u32 = 0xf4;
const CHECKSUM_SHA256: u8 = 3;
/// The line number Microsoft's tools give code no source line is for:
/// debuggers step over it.
const HIDDEN_LINE: u32 = 0xf00f00;

fn subsection(out: &mut Vec<u8>, kind: u32, body: &[u8]) {
    u32le(out, kind);
    u32le(out, body.len() as u32);
    out.extend_from_slice(body);
    pad4(out);
}

// ----- the writer ------------------------------------------------------------------------------

/// A section header's fields: name, virtual size, RVA, characteristics.
fn section_fields(h: &[u8; 40]) -> (String, u32, u32, u32) {
    let w = |o: usize| u32::from_le_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]);
    let name = String::from_utf8_lossy(&h[..8])
        .trim_end_matches('\0')
        .to_string();
    (name, w(8), w(12), w(36))
}

struct Writer<'a> {
    input: &'a Input<'a>,
    /// Each section's (RVA, virtual size), numbered from 1.
    sections: Vec<(u32, u32)>,
}

impl Writer<'_> {
    /// The section (from 1) and offset of the address `va`.
    fn sect_off(&self, va: u64) -> (u16, u32) {
        let rva = va.wrapping_sub(self.input.image_base) as u32;
        for (k, &(at, size)) in self.sections.iter().enumerate() {
            if rva >= at && rva < at + size.max(1) {
                return (k as u16 + 1, rva - at);
            }
        }
        (0, rva)
    }
}

/// The PDB describing `input`.
pub fn write(input: &Input) -> Written {
    let unit = input.unit;
    let w = Writer {
        input,
        sections: input
            .sections
            .iter()
            .map(|h| {
                let (_, size, rva, _) = section_fields(h);
                (rva, size)
            })
            .collect(),
    };
    let mut names = Names::new();
    let file_names: Vec<u32> = unit.files.iter().map(|f| names.add(f)).collect();

    // The module stream: its signature, its symbols, then its lines.
    let mut syms = Vec::new();
    u32le(&mut syms, 4); // CV_SIGNATURE_C13
    let mut body = Vec::new();
    u32le(&mut body, 0);
    cstr(&mut body, &input.module);
    syms.extend(symbol(S_OBJNAME, &body));
    syms.extend(symbol(S_COMPILE3, &compile3(&unit.producer)));
    let mut ids = Types::default();
    let info = build_info(input, &mut ids);
    syms.extend(symbol(S_BUILDINFO, &info.to_le_bytes()));
    let mut types = Types::default();
    let mut globals = Globals::default();
    for r in &unit.routines {
        routine(&w, r, &mut syms, &mut types, &mut globals);
    }
    for g in &unit.globals {
        global(&w, g, &mut types, &mut globals);
    }
    for (name, ty) in types.udts.clone() {
        let mut b = Vec::new();
        u32le(&mut b, ty);
        cstr(&mut b, &name);
        globals.global(&name, symbol(S_UDT, &b));
    }

    // Lines: the files with their checksums, then each stretch of code.
    let mut checksums = Vec::new();
    let mut file_at = Vec::new();
    for (k, &name) in file_names.iter().enumerate() {
        file_at.push(checksums.len() as u32);
        u32le(&mut checksums, name);
        match input.sources.get(k).filter(|s| !s.is_empty()) {
            Some(text) => {
                let mut h = crate::sha256::Sha256::new();
                h.update(text.as_bytes());
                checksums.push(32);
                checksums.push(CHECKSUM_SHA256);
                checksums.extend_from_slice(&h.digest());
            }
            None => checksums.extend_from_slice(&[0, 0]),
        }
        pad4(&mut checksums);
    }
    let mut lines = Vec::new();
    subsection(&mut lines, DEBUG_S_FILECHKSMS, &checksums);
    for seq in &unit.sequences {
        if let Some(body) = lines_of(&w, seq, &file_at) {
            subsection(&mut lines, DEBUG_S_LINES, &body);
        }
    }
    let sym_bytes = syms.len();
    let mut module = syms;
    module.extend_from_slice(&lines);
    u32le(&mut module, 0); // no global references

    // Types and ids.
    let tpi = types.stream;
    let ipi = ids.stream;
    let (tpi_bytes, tpi_hash) = tpi.serialize(STREAM_TPI_HASH);
    let (ipi_bytes, ipi_hash) = ipi.serialize(STREAM_IPI_HASH);

    // The global and public symbols, in one record stream.
    let (symbols, gsi, psi) = globals.serialize();

    let dbi = dbi_stream(&w, sym_bytes, lines.len(), &unit.files);
    let mut sections = Vec::new();
    for h in &input.sections {
        sections.extend_from_slice(h);
    }
    let (info, guid_at, signature_at) = info_stream(&[("/names", STREAM_NAMES)]);

    let mut streams = vec![Vec::new(); STREAMS];
    streams[STREAM_INFO] = info;
    streams[STREAM_TPI] = tpi_bytes;
    streams[STREAM_DBI] = dbi;
    streams[STREAM_IPI] = ipi_bytes;
    streams[STREAM_NAMES] = names.serialize();
    streams[STREAM_MODULE] = module;
    streams[STREAM_SECTIONS] = sections;
    streams[STREAM_TPI_HASH] = tpi_hash;
    streams[STREAM_IPI_HASH] = ipi_hash;
    streams[STREAM_GSI] = gsi;
    streams[STREAM_PSI] = psi;
    streams[STREAM_SYMBOLS] = symbols;
    let (bytes, blocks) = msf(&streams);
    let info_block = blocks[STREAM_INFO][0] as usize;
    Written {
        bytes,
        guid_at: info_block * BLOCK + guid_at,
        signature_at: info_block * BLOCK + signature_at,
    }
}

const LF_BUILDINFO: u16 = 0x1603;
const LF_STRING_ID: u16 = 0x1605;

/// The module's build information (LN-1735), as MSVC and clang-cl write
/// it: an `LF_BUILDINFO` in IPI naming, each by an `LF_STRING_ID`, the
/// folder the build ran in, the tool, the source file, the PDB and the
/// command line (none here, as clang-cl writes with
/// `-gno-codeview-command-line`). LLDB takes a module's source file from
/// it. Returns the `LF_BUILDINFO`'s id, which `S_BUILDINFO` names.
fn build_info(input: &Input, ids: &mut Types) -> u32 {
    let unit = input.unit;
    let mut string_id = |text: &str| {
        let mut b = Vec::new();
        u32le(&mut b, 0); // no substring list
        cstr(&mut b, text);
        ids.add(LF_STRING_ID, &b)
    };
    let args = [
        string_id(&unit.comp_dir),
        string_id("lane"),
        string_id(&unit.name),
        string_id(&input.pdb_name),
        string_id(""),
    ];
    let mut b = Vec::new();
    u16le(&mut b, args.len() as u16);
    for a in args {
        u32le(&mut b, a);
    }
    ids.add(LF_BUILDINFO, &b)
}

/// `S_COMPILE3`: C (whose names and types a debugger shows plainly, as
/// for DWARF's C99), x64, the producer.
fn compile3(producer: &str) -> Vec<u8> {
    let mut b = Vec::new();
    u32le(&mut b, 0); // flags: language C, nothing else
    u16le(&mut b, 0xd0); // machine: x64
    for v in [0u16, 0, 1, 0, 0, 0, 1, 0] {
        u16le(&mut b, v); // front and back end versions
    }
    cstr(&mut b, producer);
    b
}

/// `DEBUG_S_LINES` for one stretch of a routine's code: its place and
/// length, then a block of lines per run of rows of one file. A row is a
/// statement where the DWARF row is one; of several rows at an address
/// (a statement over several lines, LN-1596), the last, whose line the
/// address has; line 0 (code of no line) is hidden.
fn lines_of(w: &Writer, seq: &dwarf::Sequence, file_at: &[u32]) -> Option<Vec<u8>> {
    let unit = w.input.unit;
    let first = seq.rows.first()?;
    let (sect, start) = w.sect_off(unit.code_base + first.offset);
    let mut rows: Vec<dwarf::Row> = Vec::new();
    for r in &seq.rows {
        match rows.last_mut() {
            Some(last) if last.offset == r.offset => *last = *r,
            _ => rows.push(*r),
        }
    }
    let mut b = Vec::new();
    u32le(&mut b, start);
    u16le(&mut b, sect);
    u16le(&mut b, 0); // no columns
    u32le(&mut b, (seq.end - first.offset) as u32);
    let mut k = 0;
    while k < rows.len() {
        let file = rows[k].file;
        let run = rows[k..].iter().take_while(|r| r.file == file).count();
        let at = file_at
            .get(file.saturating_sub(1) as usize)
            .copied()
            .unwrap_or(0);
        u32le(&mut b, at);
        u32le(&mut b, run as u32);
        u32le(&mut b, 12 + 8 * run as u32);
        for r in &rows[k..k + run] {
            u32le(&mut b, (r.offset - first.offset) as u32);
            let line = if r.line == 0 { HIDDEN_LINE } else { r.line };
            u32le(&mut b, (line & 0xff_ffff) | ((r.is_stmt as u32) << 31));
        }
        k += run;
    }
    Some(b)
}

const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const IMAGE_SCN_MEM_READ: u32 = 0x4000_0000;
const IMAGE_SCN_MEM_WRITE: u32 = 0x8000_0000;

/// A section contribution: section (from 1), offset, size,
/// characteristics, module, and two CRCs (none).
fn contribution(b: &mut Vec<u8>, sect: u16, offset: u32, size: u32, chars: u32) {
    u16le(b, sect);
    u16le(b, 0);
    u32le(b, offset);
    u32le(b, size);
    u32le(b, chars);
    u16le(b, 0); // module 0
    u16le(b, 0);
    u32le(b, 0);
    u32le(b, 0);
}

/// The DBI stream: its header, then the module (its section contribution,
/// streams and names), the section contributions, the section map, the
/// source files, no type servers, the edit-and-continue names (none),
/// and the optional debug header (the section headers' stream).
fn dbi_stream(w: &Writer, sym_bytes: usize, c13_bytes: usize, files: &[String]) -> Vec<u8> {
    let input = w.input;
    let fields: Vec<(String, u32, u32, u32)> = input.sections.iter().map(section_fields).collect();
    // The module's contributions: every section but the linker's own,
    // `.dbgdir`, `.pdata` and `.xdata`.
    let mut contribs = Vec::new();
    for (k, (name, size, _, chars)) in fields.iter().enumerate() {
        if ![".dbgdir", ".pdata", ".xdata"].contains(&name.as_str()) {
            contribs.push((k as u16 + 1, *size, *chars));
        }
    }
    let mut modi = Vec::new();
    u32le(&mut modi, 0);
    let (s, size, chars) = contribs.first().copied().unwrap_or((1, 0, 0));
    contribution(&mut modi, s, 0, size, chars);
    u16le(&mut modi, 0); // flags
    u16le(&mut modi, STREAM_MODULE as u16);
    u32le(&mut modi, sym_bytes as u32);
    u32le(&mut modi, 0); // C11 lines
    u32le(&mut modi, c13_bytes as u32);
    u16le(&mut modi, files.len() as u16);
    u16le(&mut modi, 0);
    u32le(&mut modi, 0); // file name offsets: unused
    u32le(&mut modi, 0); // source file name: none
    u32le(&mut modi, 0); // PDB path: none
    cstr(&mut modi, &input.module);
    cstr(&mut modi, &input.module);
    pad4(&mut modi);

    let mut sc = Vec::new();
    u32le(&mut sc, 0xeffe_0000 + 19970605); // version 6.0
    for &(s, size, chars) in &contribs {
        contribution(&mut sc, s, 0, size, chars);
    }

    // The section map: each section, then one for absolute addresses.
    let mut map = Vec::new();
    let n = fields.len() as u16 + 1;
    u16le(&mut map, n);
    u16le(&mut map, n);
    for (k, (_, size, _, chars)) in fields.iter().enumerate() {
        let mut flags = 0x100 | 0x8; // a selector, 32-bit addresses
        if chars & IMAGE_SCN_MEM_READ != 0 {
            flags |= 1;
        }
        if chars & IMAGE_SCN_MEM_WRITE != 0 {
            flags |= 2;
        }
        if chars & IMAGE_SCN_MEM_EXECUTE != 0 {
            flags |= 4;
        }
        section_map_entry(&mut map, flags, k as u16 + 1, *size);
    }
    section_map_entry(&mut map, 0x200 | 0x8, n, u32::MAX);

    // The source files: one module, with all of them.
    let mut fi = Vec::new();
    u16le(&mut fi, 1);
    u16le(&mut fi, files.len() as u16);
    u16le(&mut fi, 0); // the module's first file
    u16le(&mut fi, files.len() as u16);
    let mut buffer = Vec::new();
    for f in files {
        u32le(&mut fi, buffer.len() as u32);
        cstr(&mut buffer, f);
    }
    fi.extend_from_slice(&buffer);
    pad4(&mut fi);

    let ec = Names::new().serialize();

    let mut dbg = Vec::new();
    for k in 0..11 {
        u16le(
            &mut dbg,
            if k == 5 {
                STREAM_SECTIONS as u16
            } else {
                0xffff
            },
        );
    }

    let mut b = Vec::new();
    u32le(&mut b, 0xffff_ffff); // version signature
    u32le(&mut b, 19990903); // version 7.0
    u32le(&mut b, 1); // age
    u16le(&mut b, STREAM_GSI as u16);
    u16le(&mut b, 0x8000 | (14 << 8)); // build number: new format, 14.0
    u16le(&mut b, STREAM_PSI as u16);
    u16le(&mut b, 0); // the PDB DLL's version
    u16le(&mut b, STREAM_SYMBOLS as u16);
    u16le(&mut b, 0);
    for size in [modi.len(), sc.len(), map.len(), fi.len(), 0] {
        u32le(&mut b, size as u32);
    }
    u32le(&mut b, 0); // MFC type server
    u32le(&mut b, dbg.len() as u32);
    u32le(&mut b, ec.len() as u32);
    u16le(&mut b, 0); // flags
    u16le(&mut b, 0x8664); // machine
    u32le(&mut b, 0);
    for part in [modi, sc, map, fi, ec, dbg] {
        b.extend_from_slice(&part);
    }
    b
}

fn section_map_entry(b: &mut Vec<u8>, flags: u16, frame: u16, size: u32) {
    u16le(b, flags);
    u16le(b, 0); // overlay
    u16le(b, 0); // group
    u16le(b, frame);
    u16le(b, 0xffff); // section name
    u16le(b, 0xffff); // class name
    u32le(b, 0); // offset
    u32le(b, size);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field list too long for one record (a choice of thousands of
    /// members) continues through `LF_INDEX` to a record before it.
    #[test]
    fn a_long_field_list_continues() {
        let mut t = Types::default();
        let members: Vec<Vec<u8>> = (0..4000)
            .map(|k| {
                let mut m = Vec::new();
                u16le(&mut m, LF_ENUMERATE);
                u16le(&mut m, 3);
                numeric(&mut m, k);
                cstr(&mut m, &format!("MEMBER_{k:05}__CHOICE"));
                pad_leaf(&mut m, 0);
                m
            })
            .collect();
        let total: usize = members.iter().map(Vec::len).sum();
        let head = t.field_list(members);
        let records = &t.stream.records;
        assert!(records.len() >= 2 && total > 0xff00);
        for r in records {
            assert!(r.len() <= 0xff00 && r.len() % 4 == 0);
        }
        // The head is last; it ends with LF_INDEX naming the one before.
        assert_eq!(head, FIRST_TYPE + records.len() as u32 - 1);
        let last = records.last().unwrap();
        let tail = &last[last.len() - 8..];
        assert_eq!(u16::from_le_bytes([tail[0], tail[1]]), LF_INDEX);
        assert_eq!(
            u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]),
            head - 1
        );
    }

    #[test]
    fn deltas_name_their_decimals() {
        assert_eq!(delta_name(dwarf::scale_of(20)), "0_05");
        assert_eq!(delta_name(dwarf::scale_of(100)), "0_01");
        assert_eq!(delta_name(dwarf::scale_of(4)), "0_25");
        assert_eq!(delta_name(dwarf::scale_of(256)), "0_00390625");
        assert_eq!(delta_name(dwarf::Scale::Ratio(1, 3)), "1_over_3");
    }
}
