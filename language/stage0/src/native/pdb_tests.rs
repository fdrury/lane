//! `lane build --debug-info` on Windows (LN-1587, LN-1610): the PDB beside
//! the executable, read back by a reader written apart from `pdb.rs` and
//! sharing none of its code, and the executable's promise: the image's
//! own sections are the bytes they are without debug information, and
//! the headers differ only in the fields that name the PDB.
//!
//! The reader follows the MSF 7.0 container from its superblock through
//! the stream directory, reads the PDB info stream's named streams, the
//! DBI stream's module, contributions and files, and the module's C13
//! line information.

use std::collections::HashMap;

use super::codegen::{DebugPlace, Output};
use super::dwarf_tests::{all_builds_placed, build_placed, PROGRAMS, VALUES_OUTPUT};
use super::target::Target;

// ----- reading ---------------------------------------------------------------------------

fn le16(b: &[u8], at: usize) -> u32 {
    u16::from_le_bytes([b[at], b[at + 1]]) as u32
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn zstr(b: &[u8], at: usize) -> String {
    let n = b[at..]
        .iter()
        .position(|&c| c == 0)
        .expect("a terminated string");
    String::from_utf8(b[at..at + n].to_vec()).unwrap()
}

/// A PDB's streams, read through its stream directory.
struct Msf {
    streams: Vec<Vec<u8>>,
    blocks: usize,
}

fn read_msf(f: &[u8]) -> Msf {
    assert_eq!(&f[..32], b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0");
    let block = le32(f, 32) as usize;
    assert_eq!(block, 4096);
    let fpm = le32(f, 36);
    assert!(fpm == 1 || fpm == 2);
    let count = le32(f, 40) as usize;
    assert_eq!(f.len(), count * block, "the file is its blocks");
    let dir_len = le32(f, 44) as usize;
    let map = le32(f, 52) as usize;
    assert!(map > 0 && map < count);
    let get = |k: usize| -> &[u8] {
        assert!(k < count && k % block != 1 && k % block != 2, "block {k}");
        &f[k * block..(k + 1) * block]
    };
    let mut dir = Vec::new();
    for n in 0..dir_len.div_ceil(block) {
        dir.extend_from_slice(get(le32(get(map), 4 * n) as usize));
    }
    dir.truncate(dir_len);
    let n = le32(&dir, 0) as usize;
    let sizes: Vec<usize> = (0..n).map(|k| le32(&dir, 4 + 4 * k) as usize).collect();
    let mut at = 4 + 4 * n;
    let mut streams = Vec::new();
    let mut used = vec![false; count];
    for size in sizes {
        let mut s = Vec::new();
        for _ in 0..size.div_ceil(block) {
            let k = le32(&dir, at) as usize;
            at += 4;
            assert!(!used[k], "block {k} is in two streams");
            used[k] = true;
            s.extend_from_slice(get(k));
        }
        s.truncate(size);
        streams.push(s);
    }
    assert_eq!(at, dir_len, "the directory lists every block");
    // The free block map marks every block as used.
    let fpm_block = &f[fpm as usize * block..];
    for k in 0..count {
        assert_eq!(fpm_block[k / 8] >> (k % 8) & 1, 0, "block {k} is free");
    }
    Msf {
        streams,
        blocks: count,
    }
}

/// The PDB's string hash, version 1, written from Microsoft's
/// description: the string's little-endian words xored, then a half
/// word and a byte, then folded.
fn string_hash(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut h: u32 = 0;
    let mut k = 0;
    while k + 4 <= b.len() {
        h ^= le32(b, k);
        k += 4;
    }
    if b.len() - k >= 2 {
        h ^= le16(b, k);
        k += 2;
    }
    if k < b.len() {
        h ^= b[k] as u32;
    }
    h |= 0x20202020;
    h ^= h >> 11;
    h ^= h >> 16;
    h
}

/// The info stream: (signature, age, GUID, the named streams).
fn read_info(s: &[u8]) -> (u32, u32, [u8; 16], HashMap<String, usize>) {
    assert_eq!(le32(s, 0), 20000404);
    let guid: [u8; 16] = s[12..28].try_into().unwrap();
    let buf_len = le32(s, 28) as usize;
    let buf = &s[32..32 + buf_len];
    let mut at = 32 + buf_len;
    let (size, capacity) = (le32(s, at) as usize, le32(s, at + 4) as usize);
    at += 8;
    let words = le32(s, at) as usize;
    let present: Vec<u32> = (0..words).map(|w| le32(s, at + 4 + 4 * w)).collect();
    at += 4 + 4 * words;
    let deleted = le32(s, at) as usize;
    at += 4 + 4 * deleted;
    let mut named = HashMap::new();
    let mut slots = Vec::new();
    for k in 0..capacity {
        if present.get(k / 32).is_some_and(|w| w >> (k % 32) & 1 == 1) {
            let (key, value) = (le32(s, at) as usize, le32(s, at + 4) as usize);
            at += 8;
            let name = zstr(buf, key);
            slots.push((k, name.clone()));
            named.insert(name, value);
        }
    }
    assert_eq!(named.len(), size);
    // Each name is found from its bucket, the low 16 bits of its hash.
    for (k, name) in slots {
        let home = (string_hash(&name) & 0xffff) as usize % capacity;
        let mut probe = home;
        while probe != k {
            assert!(
                present
                    .get(probe / 32)
                    .is_some_and(|w| w >> (probe % 32) & 1 == 1),
                "`{name}` is not reachable from bucket {home}"
            );
            probe = (probe + 1) % capacity;
        }
    }
    // The features: an IPI stream (VC140).
    let mut features = Vec::new();
    while at + 4 <= s.len() {
        features.push(le32(s, at));
        at += 4;
    }
    assert_eq!(at, s.len());
    assert!(features.contains(&20140508), "{features:?}");
    (le32(s, 4), le32(s, 8), guid, named)
}

/// `/names`: the strings by offset, each found through the hash table.
fn read_names(s: &[u8]) -> HashMap<u32, String> {
    assert_eq!((le32(s, 0), le32(s, 4)), (0xEFFEEFFE, 1));
    let len = le32(s, 8) as usize;
    let strings = &s[12..12 + len];
    let mut at = 12 + len;
    let buckets = le32(s, at) as usize;
    let ids: Vec<u32> = (0..buckets).map(|k| le32(s, at + 4 + 4 * k)).collect();
    at += 4 + 4 * buckets;
    let count = le32(s, at) as usize;
    assert_eq!(at + 4, s.len());
    let mut out = HashMap::new();
    for &id in ids.iter().filter(|&&id| id != 0) {
        let text = zstr(strings, id as usize);
        let home = string_hash(&text) as usize % buckets;
        let mut k = home;
        while ids[k] != id {
            assert_ne!(ids[k], 0, "`{text}` is not reachable from its bucket");
            k = (k + 1) % buckets;
        }
        out.insert(id, text);
    }
    assert_eq!(out.len(), count);
    out
}

/// The DBI stream's parts: the module (its stream, symbol and C13 byte
/// counts, names), the section contributions, the files, the optional
/// debug streams.
struct Dbi {
    age: u32,
    gsi: usize,
    psi: usize,
    symbols: usize,
    module_stream: usize,
    sym_bytes: usize,
    c13_bytes: usize,
    module_name: String,
    contributions: Vec<(u32, u32, u32)>,
    files: Vec<String>,
    section_headers: usize,
}

fn read_dbi(s: &[u8]) -> Dbi {
    assert_eq!((le32(s, 0), le32(s, 4)), (0xffff_ffff, 19990903));
    let sizes: Vec<usize> = (0..7).map(|k| le32(s, 24 + 4 * k) as usize).collect();
    let (modi, sc, map, fi, ts, _, dbg) = (
        sizes[0], sizes[1], sizes[2], sizes[3], sizes[4], sizes[5], sizes[6],
    );
    let ec = le32(s, 52) as usize;
    assert_eq!(le16(s, 58), 0x8664);
    let mut at = 64;
    // One module.
    let m = &s[at..at + modi];
    let module_stream = le16(m, 34) as usize;
    let sym_bytes = le32(m, 36) as usize;
    assert_eq!(le32(m, 40), 0, "no C11 lines");
    let c13_bytes = le32(m, 44) as usize;
    let module_name = zstr(m, 64);
    let obj = zstr(m, 64 + module_name.len() + 1);
    assert_eq!(obj, module_name);
    assert_eq!((64 + 2 * (module_name.len() + 1)).div_ceil(4) * 4, modi);
    at += modi;
    let c = &s[at..at + sc];
    assert_eq!(le32(c, 0), 0xeffe_0000 + 19970605);
    let contributions = (0..(sc - 4) / 28)
        .map(|k| {
            let e = 4 + 28 * k;
            assert_eq!(le16(c, e + 16), 0, "module 0");
            (le16(c, e), le32(c, e + 4), le32(c, e + 8))
        })
        .collect();
    at += sc;
    let n = le16(s, at) as usize;
    assert_eq!(map, 4 + 20 * n);
    at += map;
    let f = &s[at..at + fi];
    assert_eq!(le16(f, 0), 1);
    let nfiles = le16(f, 6) as usize;
    let names = 8 + 4 * nfiles;
    let files = (0..nfiles)
        .map(|k| zstr(f, names + le32(f, 8 + 4 * k) as usize))
        .collect();
    at += fi + ts;
    // The edit-and-continue names: a string table.
    read_names(&s[at..at + ec]);
    at += ec;
    assert_eq!(dbg, 22);
    let section_headers = le16(s, at + 10) as usize;
    at += dbg;
    assert_eq!(at, s.len(), "the DBI stream is its parts");
    Dbi {
        age: le32(s, 8),
        gsi: le16(s, 12) as usize,
        psi: le16(s, 16) as usize,
        symbols: le16(s, 20) as usize,
        module_stream,
        sym_bytes,
        c13_bytes,
        module_name,
        contributions,
        files,
        section_headers,
    }
}

/// One line entry: its address (section, offset), line and statement flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line {
    section: u32,
    offset: u32,
    file: u32,
    line: u32,
    stmt: bool,
}

/// A `DEBUG_S_LINES` subsection: its range (section, offset, size) and
/// its lines.
type Lines = (u32, u32, u32, Vec<Line>);

/// A module's C13 line information: each `DEBUG_S_LINES` subsection,
/// with the file each block names (an offset into `/names`, through
/// `DEBUG_S_FILECHKSMS`), and the files.
fn read_lines(c13: &[u8]) -> (Vec<Lines>, Vec<u32>) {
    let mut checks: HashMap<u32, u32> = HashMap::new();
    let mut files = Vec::new();
    let mut subs = Vec::new();
    let mut raw = Vec::new();
    let mut at = 0;
    while at < c13.len() {
        let (kind, len) = (le32(c13, at), le32(c13, at + 4) as usize);
        let body = &c13[at + 8..at + 8 + len];
        match kind {
            0xf4 => {
                let mut k = 0;
                while k < body.len() {
                    checks.insert(k as u32, le32(body, k));
                    files.push(le32(body, k));
                    let n = body[k + 4] as usize;
                    if n > 0 {
                        assert_eq!(body[k + 5], 3, "SHA-256");
                    }
                    k = (k + 6 + n).div_ceil(4) * 4;
                }
            }
            0xf2 => raw.push(body.to_vec()),
            other => panic!("subsection {other:#x}"),
        }
        at = (at + 8 + len).div_ceil(4) * 4;
    }
    for body in raw {
        let (offset, section) = (le32(&body, 0), le16(&body, 4));
        let (flags, size) = (le16(&body, 6), le32(&body, 8));
        assert_eq!(flags, 0, "no columns");
        let mut lines = Vec::new();
        let mut k = 12;
        while k < body.len() {
            let file = checks[&le32(&body, k)];
            let n = le32(&body, k + 4) as usize;
            assert_eq!(le32(&body, k + 8) as usize, 12 + 8 * n);
            for e in 0..n {
                let (o, word) = (le32(&body, k + 12 + 8 * e), le32(&body, k + 16 + 8 * e));
                assert!(o < size);
                lines.push(Line {
                    section,
                    offset: offset + o,
                    file,
                    line: word & 0xff_ffff,
                    stmt: word >> 31 == 1,
                });
            }
            k += 12 + 8 * n;
        }
        subs.push((section, offset, size, lines));
    }
    (subs, files)
}

// ----- the executable's headers -----------------------------------------------------------

/// A section: name, RVA, virtual size, file offset, file size, flags.
type Sect = (String, u32, u32, u32, u32, u32);

fn pe_sections(exe: &[u8]) -> Vec<Sect> {
    let pe = le32(exe, 0x3c) as usize;
    let table = pe + 24 + le16(exe, pe + 20) as usize;
    (0..le16(exe, pe + 6) as usize)
        .map(|k| {
            let h = table + 40 * k;
            let name: String = exe[h..h + 8]
                .iter()
                .take_while(|&&c| c != 0)
                .map(|&c| c as char)
                .collect();
            (
                name,
                le32(exe, h + 12),
                le32(exe, h + 8),
                le32(exe, h + 20),
                le32(exe, h + 16),
                le32(exe, h + 36),
            )
        })
        .collect()
}

/// The CodeView record the debug directory names: (GUID, age, PDB name).
fn codeview(exe: &[u8]) -> ([u8; 16], u32, String) {
    let pe = le32(exe, 0x3c) as usize;
    let dirs = pe + 24 + 112;
    let (rva, size) = (le32(exe, dirs + 6 * 8), le32(exe, dirs + 6 * 8 + 4));
    assert_eq!(size, 28, "one debug directory entry");
    let s = pe_sections(exe)
        .into_iter()
        .find(|s| rva >= s.1 && rva < s.1 + s.2)
        .expect("the debug directory is in a section");
    let d = (s.3 + rva - s.1) as usize;
    assert_eq!(le32(exe, d + 12), 2, "IMAGE_DEBUG_TYPE_CODEVIEW");
    let (len, record_rva, record) = (
        le32(exe, d + 16) as usize,
        le32(exe, d + 20),
        le32(exe, d + 24) as usize,
    );
    assert_eq!(record as u32, s.3 + record_rva - s.1);
    assert_eq!(&exe[record..record + 4], b"RSDS");
    let name = zstr(exe, record + 24);
    assert_eq!(len, 24 + name.len() + 1);
    (
        exe[record + 4..record + 20].try_into().unwrap(),
        le32(exe, record + 20),
        name,
    )
}

// ----- the tests ----------------------------------------------------------------------------

fn separate(name: &str) -> DebugPlace {
    DebugPlace::Separate {
        name: format!("{name}.pdb"),
    }
}

fn windows_builds() -> Vec<(String, Output, Output)> {
    all_builds_placed(Target::WindowsX64, separate)
}

/// `--debug-info` on Windows changes no byte of the image's own
/// sections, nor their addresses; the executable gains three sections
/// after them: `.dbgdir`, holding the debug directory entry and the
/// CodeView record that name the PDB, then `.pdata` and `.xdata`, the
/// unwind information (LN-1628); and its headers differ in these fields
/// only: the number of sections, SizeOfInitializedData, SizeOfImage,
/// SizeOfHeaders (when the section table outgrows them, which moves every
/// section 512 bytes on in the file, never in memory), data directories
/// 3 and 6, and the new sections' headers.
#[test]
fn the_executable_changes_only_where_it_names_the_pdb() {
    for (name, plain, split) in windows_builds() {
        let (p, d) = (&plain.exe, &split.exe);
        let (ps, ds) = (pe_sections(p), pe_sections(d));
        assert_eq!(ds.len(), ps.len() + 3, "{name}");
        let grown = ds[0].3 - ps[0].3;
        assert!(
            grown == 0 || grown == 0x200,
            "{name}: headers grew {grown:#x}"
        );
        for (a, b) in ps.iter().zip(&ds) {
            assert_eq!(
                (&a.0, a.1, a.2, a.4, a.5),
                (&b.0, b.1, b.2, b.4, b.5),
                "{name}"
            );
            if a.4 > 0 {
                assert_eq!(b.3, a.3 + grown);
                let (x, y, n) = (a.3 as usize, b.3 as usize, a.4 as usize);
                assert!(p[x..x + n] == d[y..y + n], "{name}: {} differs", a.0);
            }
        }
        let last = ps.last().unwrap();
        let image_end = (last.1 + last.2).div_ceil(0x1000) * 0x1000;
        let extra = &ds[ps.len()..];
        assert_eq!(
            (&extra[0].0[..], extra[0].1, extra[0].4, extra[0].5),
            (".dbgdir", image_end, 0x200, 0x4000_0040),
            "{name}"
        );
        let page = |n: u32| n.div_ceil(0x1000) * 0x1000;
        assert_eq!(
            (&extra[1].0[..], extra[1].1, extra[1].5),
            (".pdata", image_end + 0x1000, 0x4000_0040),
            "{name}"
        );
        assert_eq!(
            (&extra[2].0[..], extra[2].1, extra[2].5),
            (".xdata", extra[1].1 + page(extra[1].2), 0x4000_0040),
            "{name}"
        );
        let last = &extra[2];
        assert_eq!(
            d.len(),
            (last.3 + last.4) as usize,
            "{name}: nothing after it"
        );
        // The headers: the same but for the fields named above.
        let pe = le32(p, 0x3c) as usize;
        let opt = pe + 24;
        let mut x = p[..opt + 240].to_vec();
        let mut y = d[..opt + 240].to_vec();
        for v in [&mut x, &mut y] {
            v[pe + 6..pe + 8].fill(0); // NumberOfSections
            v[opt + 8..opt + 12].fill(0); // SizeOfInitializedData
            v[opt + 56..opt + 64].fill(0); // SizeOfImage, SizeOfHeaders
            v[opt + 112 + 24..opt + 112 + 32].fill(0); // the exception table
            v[opt + 112 + 48..opt + 112 + 56].fill(0); // the debug directory
        }
        assert!(x == y, "{name}: another header field changed");
        assert_eq!(
            le32(d, opt + 8),
            le32(p, opt + 8) + 0x200 + extra[1].4 + extra[2].4
        );
        assert_eq!(
            le32(d, opt + 56),
            le32(p, opt + 56) + 0x1000 + page(extra[1].2) + page(extra[2].2)
        );
        assert_eq!(
            (le32(d, opt + 112 + 24), le32(d, opt + 112 + 28)),
            (extra[1].1, extra[1].2),
            "{name}: the exception table is .pdata"
        );
        assert_eq!(le32(d, opt + 60), le32(p, opt + 60) + grown);
        // Between the section table and the first section: zeros.
        let table_end = opt + 240 + 40 * ds.len();
        assert!(d[table_end..ds[0].3 as usize].iter().all(|&b| b == 0));
        // The record names the PDB by its file name alone.
        let (_, age, pdb) = codeview(d);
        assert_eq!(age, 1);
        assert!(!pdb.contains(['/', '\\']), "{pdb}");
        assert!(split.debug_file.is_some() && plain.debug_file.is_none());
    }
}

/// The PDB is the executable's: its GUID and age are the CodeView
/// record's, its streams are read through the directory with every block
/// used once, `/names` is the named stream it says, and the DBI stream's
/// module has the program's code and its source files.
#[test]
fn the_pdb_is_the_executables() {
    for (name, _, split) in windows_builds() {
        let pdb = split.debug_file.as_ref().unwrap();
        let msf = read_msf(pdb);
        assert!(msf.blocks >= 13);
        let (signature, age, guid, named) = read_info(&msf.streams[1]);
        let (exe_guid, exe_age, _) = codeview(&split.exe);
        assert_eq!((guid, age), (exe_guid, exe_age), "{name}");
        assert_ne!(guid, [0; 16]);
        assert_ne!(signature, 0);
        let names = read_names(&msf.streams[named["/names"]]);
        let dbi = read_dbi(&msf.streams[3]);
        assert_eq!(dbi.age, age);
        for s in [
            dbi.gsi,
            dbi.psi,
            dbi.symbols,
            dbi.module_stream,
            dbi.section_headers,
        ] {
            assert!(s < msf.streams.len());
        }
        // The module's code is the whole of `.text`.
        let sections = pe_sections(&split.exe);
        assert_eq!(dbi.contributions[0], (1, 0, sections[0].2), "{name}");
        // The section headers stream is the executable's section table.
        let pe = le32(&split.exe, 0x3c) as usize;
        let table = pe + 24 + 240;
        assert!(
            msf.streams[dbi.section_headers][..] == split.exe[table..table + 40 * sections.len()]
        );
        // Every source file, by the name the line information gives.
        let m = &msf.streams[dbi.module_stream];
        assert_eq!(le32(m, 0), 4, "C13 symbols");
        assert_eq!(m.len(), dbi.sym_bytes + dbi.c13_bytes + 4);
        assert_eq!(le32(m, m.len() - 4), 0, "no global references");
        let (_, files) = read_lines(&m[dbi.sym_bytes..dbi.sym_bytes + dbi.c13_bytes]);
        let file_names: Vec<&String> = files.iter().map(|f| &names[f]).collect();
        assert_eq!(file_names, dbi.files.iter().collect::<Vec<_>>(), "{name}");
        assert!(dbi.module_name.ends_with(".lane"), "{}", dbi.module_name);
    }
}

/// Through the PDB's line tables, each statement's code starts with a
/// statement line of its line, every line is inside its routine's code,
/// and no line is outside the code.
#[test]
fn every_statement_start_maps_to_its_line_through_the_pdb() {
    for (name, _, split) in windows_builds() {
        let pdb = split.debug_file.as_ref().unwrap();
        let msf = read_msf(pdb);
        let dbi = read_dbi(&msf.streams[3]);
        let m = &msf.streams[dbi.module_stream];
        let (subs, _) = read_lines(&m[dbi.sym_bytes..dbi.sym_bytes + dbi.c13_bytes]);
        let text = pe_sections(&split.exe)[0].clone();
        let mut by_offset: HashMap<u32, Line> = HashMap::new();
        for (section, start, size, lines) in &subs {
            assert_eq!(*section, 1, "{name}: lines are in .text");
            assert!(start + size <= text.2, "{name}");
            let mut last = None;
            for l in lines {
                assert!(l.offset >= *start && l.offset < start + size);
                assert!(
                    last.is_none_or(|o| o < l.offset),
                    "{name}: one line per address"
                );
                last = Some(l.offset);
                by_offset.insert(l.offset, *l);
            }
        }
        let stubs: Vec<usize> = split.listing.trace.stubs.iter().map(|s| s.0).collect();
        let mut starts = 0;
        for &(at, span) in &split.statements {
            if stubs.contains(&at) {
                continue;
            }
            let Some(l) = by_offset.get(&(at as u32)) else {
                continue; // a statement with no code of its own here
            };
            assert!(
                l.stmt,
                "{name}: the statement at line {} isn't one",
                span.line
            );
            let lines: Vec<u32> = split
                .statements
                .iter()
                .filter(|s| s.0 == at)
                .map(|s| s.1.line)
                .collect();
            assert!(
                lines.contains(&l.line),
                "{name}: {at:#x} has line {}",
                l.line
            );
            starts += 1;
        }
        assert!(starts > 5, "{name}: {starts} statement lines");
    }
}

/// A build is the same bytes each time, the executable and the PDB, and
/// another program has another GUID: it comes from a hash of the build,
/// never the clock.
#[test]
fn the_pdb_and_the_executable_are_deterministic() {
    let (_, a) = build_placed(&PROGRAMS[0], Target::WindowsX64, separate("values"));
    let (_, b) = build_placed(&PROGRAMS[0], Target::WindowsX64, separate("values"));
    assert!(a.exe == b.exe && a.debug_file == b.debug_file);
    let (_, c) = build_placed(&PROGRAMS[1], Target::WindowsX64, separate("fails"));
    assert_ne!(codeview(&a.exe).0, codeview(&c.exe).0);
}

/// The executable naming its PDB runs as the one without debug
/// information does.
#[cfg(windows)]
#[test]
fn a_program_with_a_pdb_runs_the_same() {
    let dir = std::env::temp_dir().join(format!("lane-pdb-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (_, split) = build_placed(&PROGRAMS[0], Target::WindowsX64, separate("values"));
    let exe = dir.join("values.exe");
    std::fs::write(&exe, &split.exe).unwrap();
    std::fs::write(dir.join("values.pdb"), split.debug_file.unwrap()).unwrap();
    let out = std::process::Command::new(&exe).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), VALUES_OUTPUT);
    assert_eq!(out.status.code(), Some(0));
    let _ = std::fs::remove_dir_all(&dir);
}

// ----- symbols ---------------------------------------------------------------------------

/// Symbol records: (offset, kind, fields). Each record's length makes
/// the next start on a 4-byte boundary.
fn read_records(b: &[u8], from: usize) -> Vec<(usize, u32, Vec<u8>)> {
    let mut out = Vec::new();
    let mut at = from;
    while at < b.len() {
        let len = le16(b, at) as usize;
        assert_eq!((len + 2) % 4, 0, "record at {at} is aligned");
        out.push((at, le16(b, at + 2), b[at + 4..at + 2 + len].to_vec()));
        at += 2 + len;
    }
    assert_eq!(at, b.len());
    out
}

/// A record's name: the string at `at` in its fields.
fn name_at(fields: &[u8], at: usize) -> String {
    zstr(fields, at)
}

/// The names a GSI hash table finds: each hash record's symbol, checked
/// to be in the bucket of its name's hash.
fn hashed_names(table: &[u8], records: &[u8]) -> Vec<String> {
    assert_eq!(
        (le32(table, 0), le32(table, 4)),
        (0xffff_ffff, 0xeffe_0000 + 19990810)
    );
    let (hr, buckets_len) = (le32(table, 8) as usize, le32(table, 12) as usize);
    if hr == 0 {
        return Vec::new();
    }
    let hrs: Vec<u32> = (0..hr / 8).map(|k| le32(table, 16 + 8 * k)).collect();
    let bitmap_at = 16 + hr;
    let words = (4096 + 32) / 32;
    let starts_at = bitmap_at + 4 * words;
    assert_eq!(table.len(), 16 + hr + buckets_len);
    let mut starts = Vec::new();
    for bucket in 0..=4096usize {
        if le32(table, bitmap_at + 4 * (bucket / 32)) >> (bucket % 32) & 1 == 1 {
            starts.push((
                bucket,
                le32(table, starts_at + 4 * starts.len()) as usize / 12,
            ));
        }
    }
    assert_eq!(starts_at + 4 * starts.len(), table.len());
    let mut names = Vec::new();
    for (k, &(bucket, first)) in starts.iter().enumerate() {
        let last = starts.get(k + 1).map_or(hrs.len(), |s| s.1);
        for &off in &hrs[first..last] {
            let at = off as usize - 1;
            let kind = le16(records, at + 2);
            let fields = &records[at + 4..at + 2 + le16(records, at) as usize];
            let name = match kind {
                0x1125 => name_at(fields, 10),          // S_PROCREF
                0x110d | 0x110c => name_at(fields, 10), // S_GDATA32, S_LDATA32
                0x110e => name_at(fields, 10),          // S_PUB32
                0x1108 => name_at(fields, 4),           // S_UDT
                other => panic!("symbol {other:#x} in a hash table"),
            };
            assert_eq!(string_hash(&name) as usize % 4096, bucket, "`{name}`");
            names.push(name);
        }
    }
    names
}

/// Each routine has its `S_GPROC32`, at its code with its code's length,
/// framed by `S_FRAMEPROC` (a Lane routine) and closed by its `S_END`;
/// a routine compiled in two or more stretches has an `S_SEPCODE` for
/// each further one; each parameter and local is a symbol of its place;
/// the globals find each routine (`S_PROCREF`) and module-level value
/// (`S_GDATA32`) by name, and the publics find each routine by name and
/// list them in address order.
#[test]
fn routines_and_values_are_symbols() {
    let (_, split) = build_placed(&PROGRAMS[0], Target::WindowsX64, separate("values"));
    let pdb = split.debug_file.as_ref().unwrap();
    let msf = read_msf(pdb);
    let dbi = read_dbi(&msf.streams[3]);
    let m = &msf.streams[dbi.module_stream];
    let records = read_records(&m[..dbi.sym_bytes], 4);
    // Scopes nest and each names its end.
    let mut open: Vec<usize> = Vec::new();
    let mut procs: HashMap<String, (usize, u32, u32, u32)> = HashMap::new();
    let mut vars: HashMap<String, Vec<(u32, String)>> = HashMap::new();
    let mut sepcodes: HashMap<String, Vec<(u32, u32)>> = HashMap::new();
    let mut current = String::new();
    let mut blocks = 0;
    for (at, kind, f) in &records {
        match kind {
            0x1110 => {
                assert!(open.is_empty(), "procedures are not nested");
                let end = le32(f, 4) as usize;
                assert_eq!(records.iter().find(|r| r.0 == end).unwrap().1, 0x0006);
                let (size, off, sect) = (le32(f, 12), le32(f, 28), le16(f, 32));
                assert_eq!(sect, 1);
                current = name_at(f, 35);
                procs.insert(current.clone(), (*at, off, size, f[34] as u32));
                open.push(*at);
            }
            0x1132 => {
                assert_eq!(le32(f, 0) as usize, *open.last().unwrap(), "its parent");
                sepcodes
                    .entry(current.clone())
                    .or_default()
                    .push((le32(f, 16), le32(f, 8)));
                open.push(*at);
            }
            // A lexical block (LN-1615): inside its parent's code.
            0x1103 => {
                assert_eq!(le32(f, 0) as usize, *open.last().unwrap(), "its parent");
                let end = le32(f, 4) as usize;
                assert_eq!(records.iter().find(|r| r.0 == end).unwrap().1, 0x0006);
                let (len, off) = (le32(f, 8), le32(f, 12));
                let (_, start, size, _) = procs[&current];
                assert!(start <= off && off + len <= start + size, "{current}");
                blocks += 1;
                open.push(*at);
            }
            0x0006 => {
                open.pop().expect("an S_END closes a scope");
            }
            0x1012 => assert_eq!(le32(f, 22) >> 14 & 0xf, 0b1010, "rbp for both"),
            // S_LOCAL, then where it is: S_DEFRANGE_REGISTER or
            // S_DEFRANGE_FRAMEPOINTER_REL, over the routine's code.
            0x113e => vars
                .entry(current.clone())
                .or_default()
                .push((0x113e, name_at(f, 6))),
            0x1141 | 0x1142 => {
                // Over a stretch of the routine's code.
                let (start, len) = (le32(f, 4), le16(f, 10));
                let (proc_at, off, size, _) = procs[&current];
                let inside = |(o, n): (u32, u32)| start >= o && start + len <= o + n;
                let stretches = records
                    .iter()
                    .filter(|r| r.1 == 0x1132 && le32(&r.2, 0) as usize == proc_at)
                    .map(|r| (le32(&r.2, 16), le32(&r.2, 8)));
                assert!(
                    inside((off, size)) || stretches.into_iter().any(inside),
                    "{current}: a range outside its code"
                );
                let last = vars.get_mut(&current).unwrap().last_mut().unwrap();
                last.0 = *kind;
            }
            0x110c => vars
                .entry(current.clone())
                .or_default()
                .push((0x110c, name_at(f, 10))),
            0x1101 | 0x113c | 0x114c => {}
            other => panic!("symbol {other:#x}"),
        }
    }
    assert!(open.is_empty());
    assert!(blocks > 0, "no S_BLOCK32");
    // Each Lane routine where the listing names it.
    for (at, name) in &split.listing.names {
        let Some(&(_, off, size, flags)) = procs.get(name) else {
            continue;
        };
        assert_eq!(off as usize, *at, "{name}");
        assert!(size > 0);
        let lane = name.contains("__") || name == "main" || name == "initialization";
        assert_eq!(flags, lane as u32, "{name}: a frame pointer");
    }
    for f in [
        "twice__metres_i",
        "total__count_i",
        "main",
        "initialization",
        "fail",
    ] {
        assert!(procs.contains_key(f), "{f}: {:?}", procs.keys());
    }
    // main is in three stretches: two routines are compiled in it.
    assert_eq!(sepcodes["main"].len(), 2, "{sepcodes:?}");
    // Parameters and locals, by where the code keeps them.
    let kinds = |f: &str| -> Vec<(u32, String)> { vars[f].clone() };
    assert!(kinds("twice__metres_i")
        .iter()
        .any(|v| v.1 == "distance__metres_i"));
    assert!(kinds("total__count_i").contains(&(0x1142, "counts__count_i".into())));
    assert!(kinds("twice__metres_i").contains(&(0x1141, "distance__metres_i".into())));
    let main = kinds("main");
    for v in [
        "distance__metres_i",
        "sample__probe",
        "greeting__text",
        "far__metres_i",
    ] {
        assert!(main.iter().any(|x| x.1 == v), "{v}: {main:?}");
    }
    // The main procedure's locals are static memory (LN-1125).
    assert!(main.contains(&(0x110c, "sample__probe".into())));
    // The globals and publics, found by their hashes.
    let syms = &msf.streams[dbi.symbols];
    let globals = hashed_names(&msf.streams[dbi.gsi], syms);
    for n in ["main", "twice__metres_i", "fail", "LIMIT__COUNT_I"] {
        assert!(globals.iter().any(|g| g == n), "{n}: {globals:?}");
    }
    let psi = &msf.streams[dbi.psi];
    let (hash_len, map_len) = (le32(psi, 0) as usize, le32(psi, 4) as usize);
    let publics = hashed_names(&psi[28..28 + hash_len], syms);
    assert_eq!(publics.len(), map_len / 4);
    assert_eq!(psi.len(), 28 + hash_len + map_len);
    let mut last = (0, 0);
    for k in 0..map_len / 4 {
        let at = le32(psi, 28 + hash_len + 4 * k) as usize;
        assert_eq!(le16(syms, at + 2), 0x110e);
        let place = (le16(syms, at + 12), le32(syms, at + 8));
        assert!(place >= last, "the address map is in address order");
        last = place;
    }
    for n in ["main", "total__count_i", "start"] {
        assert!(publics.iter().any(|p| p == n), "{n}");
    }
    // Each of main's later stretches has a public named main too (LN-1627
    // (b)), so a reader that names an address by the public before it, as
    // LLVM's do, names main there and not the routine compiled before.
    let by_address: Vec<((u32, u32), String)> = (0..map_len / 4)
        .map(|k| {
            let at = le32(psi, 28 + hash_len + 4 * k) as usize;
            (
                (le16(syms, at + 12), le32(syms, at + 8)),
                zstr(syms, at + 14),
            )
        })
        .collect();
    assert_eq!(publics.iter().filter(|p| *p == "main").count(), 3);
    for &(start, len) in &sepcodes["main"] {
        for inside in [start, start + len / 2, start + len - 1] {
            let before = by_address
                .iter()
                .rev()
                .find(|(place, _)| *place <= (1, inside))
                .unwrap();
            assert_eq!(before.1, "main", "{inside:#x}: {by_address:?}");
        }
    }
}

/// A scope whose code is several stretches (its block's code and the
/// failure paths of the checks made there, at the routine's end) is an
/// `S_BLOCK32` per stretch, each with the scope's locals over that
/// stretch only, as C's sibling blocks each declare their own (LN-1713):
/// each block lies inside the block around it, and each local's ranges
/// inside its block. In `views`, `total__count_i`'s loop over rows has a
/// check whose failure path is at the end, so its item, `row__count_i`,
/// and the scope inside it are in two blocks.
#[test]
fn a_scope_in_several_stretches_is_a_block_per_stretch() {
    for p in PROGRAMS {
        let (_, split) = build_placed(p, Target::WindowsX64, separate(p.name));
        let msf = read_msf(split.debug_file.as_ref().unwrap());
        let dbi = read_dbi(&msf.streams[3]);
        let m = &msf.streams[dbi.module_stream];
        // The open scopes: (record, code start, code end, is a block).
        let mut open: Vec<(usize, u32, u32, bool)> = Vec::new();
        let mut routine = String::new();
        let mut in_blocks: HashMap<(String, String), usize> = HashMap::new();
        for (at, kind, f) in read_records(&m[..dbi.sym_bytes], 4) {
            match kind {
                0x1110 => {
                    routine = name_at(&f, 35);
                    open.push((at, le32(&f, 28), le32(&f, 28) + le32(&f, 12), false));
                }
                0x1132 => open.push((at, 0, 0, false)),
                0x1103 => {
                    let (len, off) = (le32(&f, 8), le32(&f, 12));
                    let &(parent, lo, hi, _) = open.last().unwrap();
                    assert_eq!(le32(&f, 0) as usize, parent);
                    assert!(lo <= off && off + len <= hi, "{}: {routine}", p.name);
                    open.push((at, off, off + len, true));
                }
                0x0006 => {
                    open.pop();
                }
                0x113e | 0x110c => {
                    let name = name_at(&f, if kind == 0x113e { 6 } else { 10 });
                    if open.last().unwrap().3 {
                        *in_blocks.entry((routine.clone(), name)).or_default() += 1;
                    }
                }
                0x1141 | 0x1142 => {
                    let &(_, lo, hi, block) = open.last().unwrap();
                    let (start, len) = (le32(&f, 4), le16(&f, 10));
                    if block {
                        assert!(lo <= start && start + len <= hi, "{}: {routine}", p.name);
                    }
                }
                _ => {}
            }
        }
        if p.name == "views" {
            for v in ["row__count_i", "cell__count_i"] {
                let n = in_blocks[&("total__count_i".to_string(), v.to_string())];
                assert_eq!(n, 2, "{v}: {in_blocks:?}");
            }
            let n = in_blocks[&("total__count_i".to_string(), "sum__count_i".to_string())];
            assert_eq!(n, 1);
        }
    }
}

// ----- types ------------------------------------------------------------------------------

/// TPI: each record's kind and fields, by index from 0x1000; the hash
/// stream's values are each record's hash, and its index offsets point
/// at records.
fn read_tpi(s: &[u8], streams: &[Vec<u8>]) -> Vec<(u32, Vec<u8>)> {
    assert_eq!((le32(s, 0), le32(s, 4), le32(s, 8)), (20040203, 56, 0x1000));
    let end = le32(s, 12) as usize;
    assert_eq!(le32(s, 16) as usize, s.len() - 56);
    let mut records = Vec::new();
    let mut starts = Vec::new();
    let mut at = 56;
    while at < s.len() {
        let len = le16(s, at) as usize;
        assert_eq!((len + 2) % 4, 0, "record at {at} is aligned");
        starts.push(at - 56);
        let kind = le16(s, at + 2);
        records.push((
            kind,
            s[at + 4..at + 2 + len].to_vec(),
            s[at..at + 2 + len].to_vec(),
        ));
        at += 2 + len;
    }
    assert_eq!(end - 0x1000, records.len());
    let hash = &streams[le16(s, 20) as usize];
    assert_eq!(le32(s, 24), 4);
    let buckets = le32(s, 28);
    assert_eq!(buckets, 0x3ffff);
    let (hv_at, hv_len) = (le32(s, 32) as usize, le32(s, 36) as usize);
    assert_eq!(hv_len, 4 * records.len());
    for (k, (kind, fields, whole)) in records.iter().enumerate() {
        let expected = match kind {
            0x1505 => string_hash(&zstr(fields, 16 + leaf_len(fields, 16))),
            0x1506 => string_hash(&zstr(fields, 8 + leaf_len(fields, 8))),
            0x1507 => string_hash(&zstr(fields, 12)),
            _ => crc_from_zero(whole),
        } % buckets;
        assert_eq!(
            le32(hash, hv_at + 4 * k),
            expected,
            "record {:#x}",
            0x1000 + k
        );
    }
    let (io_at, io_len) = (le32(s, 40) as usize, le32(s, 44) as usize);
    if !records.is_empty() {
        assert!(io_len >= 8);
        assert_eq!((le32(hash, io_at), le32(hash, io_at + 4)), (0x1000, 0));
    }
    for e in 0..io_len / 8 {
        let (ti, off) = (le32(hash, io_at + 8 * e), le32(hash, io_at + 8 * e + 4));
        assert_eq!(starts[(ti - 0x1000) as usize], off as usize);
    }
    records.into_iter().map(|(k, f, _)| (k, f)).collect()
}

/// CRC-32 (reflected 0xEDB88320) from zero with no final inversion: a
/// type record's hash when no name gives it.
fn crc_from_zero(b: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (k, t) in table.iter_mut().enumerate() {
        let mut c = k as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb88320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    b.iter().fold(0u32, |c, &x| {
        table[((c ^ x as u32) & 0xff) as usize] ^ (c >> 8)
    })
}

/// A numeric leaf's length in bytes, and its value.
fn leaf_len(b: &[u8], at: usize) -> usize {
    match le16(b, at) {
        0x8002 => 4,
        0x8004 => 6,
        0x800a => 10,
        v => {
            assert!(v < 0x8000, "leaf {v:#x}");
            2
        }
    }
}

fn leaf(b: &[u8], at: usize) -> u64 {
    match le16(b, at) {
        0x8002 => le16(b, at + 2) as u64,
        0x8004 => le32(b, at + 2) as u64,
        0x800a => u64::from_le_bytes(b[at + 2..at + 10].try_into().unwrap()),
        v => v as u64,
    }
}

/// A type, written out: simple types by their C names, records by their
/// structure.
fn describe(types: &[(u32, Vec<u8>)], ti: u32) -> String {
    let simple = |t: u32| -> String {
        let base = match t & 0xff {
            0x03 => "void",
            0x30 => "bool",
            0x40 => "float",
            0x41 => "double",
            0x68 => "int8",
            0x69 => "uint8",
            0x70 => "char",
            0x74 => "int",
            0x76 => "int64",
            0x77 => "uint64",
            0x78 => "int128",
            other => panic!("simple type {other:#x}"),
        };
        match t >> 8 {
            0 => base.to_string(),
            6 => format!("{base}*"),
            m => panic!("mode {m}"),
        }
    };
    if ti < 0x1000 {
        return simple(ti);
    }
    let (kind, f) = &types[(ti - 0x1000) as usize];
    let fields = |list: u32| -> Vec<String> {
        let (k, l) = &types[(list - 0x1000) as usize];
        assert_eq!(*k, 0x1203);
        let mut out = Vec::new();
        let mut at = 0;
        while at < l.len() {
            match le16(l, at) {
                0x150d => {
                    let ty = le32(l, at + 4);
                    let off = leaf(l, at + 8);
                    let name_at = at + 8 + leaf_len(l, at + 8);
                    let name = zstr(l, name_at);
                    out.push(format!("{name}:{}@{off}", describe(types, ty)));
                    at = name_at + name.len() + 1;
                }
                0x1502 => {
                    let v = leaf(l, at + 4);
                    let name_at = at + 4 + leaf_len(l, at + 4);
                    let name = zstr(l, name_at);
                    out.push(format!("{name}={v}"));
                    at = name_at + name.len() + 1;
                }
                k => panic!("member {k:#x}"),
            }
            while at < l.len() && l[at] > 0xf0 {
                at += 1; // LF_PAD
            }
        }
        out
    };
    match kind {
        0x1505 => {
            let size = leaf(f, 16);
            let name = zstr(f, 16 + leaf_len(f, 16));
            let members = fields(le32(f, 4));
            assert_eq!(le16(f, 0) as usize, members.len());
            format!("struct {name}[{size}]{{{}}}", members.join(","))
        }
        0x1506 => {
            let size = leaf(f, 8);
            let name = zstr(f, 8 + leaf_len(f, 8));
            let members = fields(le32(f, 4));
            assert_eq!(le16(f, 0) as usize, members.len());
            format!("union {name}[{size}]{{{}}}", members.join(","))
        }
        0x1507 => {
            let name = zstr(f, 12);
            format!(
                "enum {name}:{}{{{}}}",
                describe(types, le32(f, 4)),
                fields(le32(f, 8)).join(",")
            )
        }
        0x1503 => {
            assert_eq!(le32(f, 4), 0x23, "indexed by unsigned 64-bit");
            format!("{}[{}]", describe(types, le32(f, 0)), leaf(f, 8))
        }
        0x1002 => format!("{}*", describe(types, le32(f, 0))),
        0x1008 => {
            let (_, args) = &types[(le32(f, 8) - 0x1000) as usize];
            let args: Vec<String> = (0..le32(args, 0) as usize)
                .map(|k| describe(types, le32(args, 4 + 4 * k)))
                .collect();
            format!("{}({})", describe(types, le32(f, 0)), args.join(","))
        }
        k => panic!("type record {k:#x}"),
    }
}

/// The types of the values, as the code lays them out: whole numbers as
/// 64-bit integers, fixed point as its stored whole number in a
/// structure named by its delta, records as structures of their fields,
/// arrays by their bytes, choices as enumerations, text as its length and
/// characters, nullable values as their value and a flag; a value passed
/// by address as a pointer; each routine's type has its parameters; and
/// the units and structures are named among the globals (`S_UDT`).
#[test]
fn values_have_their_types() {
    let (_, split) = build_placed(&PROGRAMS[0], Target::WindowsX64, separate("values"));
    let msf = read_msf(split.debug_file.as_ref().unwrap());
    let types = read_tpi(&msf.streams[2], &msf.streams);
    let dbi = read_dbi(&msf.streams[3]);
    let m = &msf.streams[dbi.module_stream];
    let mut of: HashMap<(String, String), String> = HashMap::new();
    let mut routine = String::new();
    for (_, kind, f) in read_records(&m[..dbi.sym_bytes], 4) {
        match kind {
            0x1110 => {
                routine = name_at(&f, 35);
                of.insert(
                    (routine.clone(), String::new()),
                    describe(&types, le32(&f, 24)),
                );
            }
            0x113e => {
                let param = if le16(&f, 4) & 1 == 1 { "param " } else { "" };
                of.insert(
                    (routine.clone(), name_at(&f, 6)),
                    format!("{param}{}", describe(&types, le32(&f, 0))),
                );
            }
            0x110c => {
                of.insert(
                    (routine.clone(), name_at(&f, 10)),
                    describe(&types, le32(&f, 0)),
                );
            }
            _ => {}
        }
    }
    let t = |r: &str, v: &str| of[&(r.to_string(), v.to_string())].clone();
    // Each routine's type gives its result's (LN-1623).
    assert_eq!(t("twice__metres_i", ""), "int64(int64)");
    assert_eq!(t("twice__metres_i", "distance__metres_i"), "param int64");
    assert_eq!(t("twice__metres_i", "doubled__metres_i"), "int64");
    assert_eq!(t("total__count_i", ""), "int64(int64*)");
    assert_eq!(t("main", ""), "void()");
    assert_eq!(t("total__count_i", "counts__count_i"), "param int64*");
    assert_eq!(
        t("main", "level__metres_q"),
        "struct fixed_delta_0_05[8]{stored:int64@0}"
    );
    assert_eq!(
        t("main", "fine__metres_q"),
        "struct fixed_delta_0_01[8]{stored:int64@0}"
    );
    assert_eq!(
        t("main", "coarse__metres_q"),
        "struct fixed_delta_0_25[8]{stored:int64@0}"
    );
    assert_eq!(
        t("main", "sample__probe"),
        "struct probe[16]{level__metres_q:struct fixed_delta_0_05[8]{stored:int64@0}@0,at__seconds_i:int64@8}"
    );
    assert_eq!(t("main", "counts__count_i"), "int64[24]");
    assert_eq!(
        t("main", "hue__colour"),
        "enum colour:int{RED__COLOUR=0,GREEN__COLOUR=1,BLUE__COLOUR=2}"
    );
    assert_eq!(
        t("main", "greeting__text"),
        "struct text[16][24]{length:int64@0,characters:char[16]@8}"
    );
    assert_eq!(
        t("main", "maybe__count_i_n"),
        "struct count_i_n[16]{value:int64@0,present:bool@8}"
    );
    assert_eq!(t("main", "ready__flag"), "bool");
    // The names among the globals: units, structures, choices.
    let syms = &msf.streams[dbi.symbols];
    let globals = hashed_names(&msf.streams[dbi.gsi], syms);
    for n in ["metres_i", "probe", "colour", "fixed_delta_0_05", "flag"] {
        assert!(globals.iter().any(|g| g == n), "{n}: {globals:?}");
    }
}

/// The module's build information (LN-1735): an `S_BUILDINFO` after
/// `S_COMPILE3` names an `LF_BUILDINFO` in IPI, whose five arguments are
/// `LF_STRING_ID`s: the build's folder, the tool, the main source file,
/// the PDB and the command line (none), as clang-cl writes them; LLDB
/// names the compile unit by the folder and the file.
#[test]
fn the_module_names_its_build() {
    let (_, split) = build_placed(&PROGRAMS[0], Target::WindowsX64, separate("values"));
    let msf = read_msf(split.debug_file.as_ref().unwrap());
    let ipi = read_tpi(&msf.streams[4], &msf.streams);
    let dbi = read_dbi(&msf.streams[3]);
    let m = &msf.streams[dbi.module_stream];
    let records = read_records(&m[..dbi.sym_bytes], 4);
    let kinds: Vec<u32> = records.iter().take(3).map(|r| r.1).collect();
    assert_eq!(kinds, [0x1101, 0x113c, 0x114c]);
    let id = le32(&records[2].2, 0);
    let (kind, info) = &ipi[(id - 0x1000) as usize];
    assert_eq!(*kind, 0x1603);
    assert_eq!(le16(info, 0), 5);
    let args: Vec<String> = (0..5)
        .map(|k| {
            let (kind, s) = &ipi[(le32(info, 2 + 4 * k) - 0x1000) as usize];
            assert_eq!((*kind, le32(s, 0)), (0x1605, 0), "an LF_STRING_ID");
            zstr(s, 4)
        })
        .collect();
    let folder = "/lane/build".to_string(); // the tests' build folder
    let file = std::path::Path::new(&folder).join("values.lane");
    assert_eq!(
        args,
        [
            folder.clone(),
            "lane".to_string(),
            file.display().to_string(),
            "values.pdb".to_string(),
            String::new()
        ]
    );
}

/// An outcome (LN-1703): CodeView has no variant, so a union of its
/// member and a structure per member holding that member's payloads
/// only, each at offset 0 with its payloads where they are in the record
/// it is lowered to, as Rust writes an enum for Windows; it is named
/// among the globals.
#[test]
fn an_outcome_is_a_union_of_its_members() {
    let (_, split) = build_placed(&PROGRAMS[3], Target::WindowsX64, separate("outcomes"));
    let msf = read_msf(split.debug_file.as_ref().unwrap());
    let types = read_tpi(&msf.streams[2], &msf.streams);
    let dbi = read_dbi(&msf.streams[3]);
    let m = &msf.streams[dbi.module_stream];
    let mut of: HashMap<String, String> = HashMap::new();
    for (_, kind, f) in read_records(&m[..dbi.sym_bytes], 4) {
        match kind {
            0x113e => {
                of.insert(name_at(&f, 6), describe(&types, le32(&f, 0)));
            }
            0x110c => {
                of.insert(name_at(&f, 10), describe(&types, le32(&f, 0)));
            }
            _ => {}
        }
    }
    let probe = "union probe_read[32]{\
member:enum probe_read member:int{LEVEL__PROBE_READ=0,PAIR__PROBE_READ=1,MISSING__PROBE_READ=2}@0,\
LEVEL__PROBE_READ:struct LEVEL__PROBE_READ[32]{level__metres_q:struct fixed_delta_0_05[8]{stored:int64@0}@8}@0,\
PAIR__PROBE_READ:struct PAIR__PROBE_READ[32]{low__count_i:int64@16,high__count_i:int64@24}@0,\
MISSING__PROBE_READ:struct MISSING__PROBE_READ[32]{}@0}";
    assert_eq!(of["span__probe_read"], probe);
    assert_eq!(of["depth__probe_read"], probe);
    assert_eq!(of["read__probe_read"], format!("{probe}*"));
    let syms = &msf.streams[dbi.symbols];
    let globals = hashed_names(&msf.streams[dbi.gsi], syms);
    assert!(globals.iter().any(|g| g == "probe_read"), "{globals:?}");
}
