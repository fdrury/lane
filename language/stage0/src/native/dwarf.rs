//! DWARF 4 debug information for `lane build --debug-info` (LN-1586).
//!
//! The code generator describes the program in the plain terms below
//! (`Unit`: the files, the line rows, the routines with their frames and
//! variables, the types), and `sections` encodes them as the sections gdb
//! and LLDB read: `.debug_abbrev`, `.debug_info`, `.debug_str`,
//! `.debug_line`, `.debug_ranges`, `.debug_aranges` and `.debug_frame`.
//! The executable writers (`pe.rs`, `elf.rs`) put them after every loaded
//! byte, so the code and data are the same with or without them.
//!
//! DWARF 4, not 5: gdb (from 7.5) and LLDB read all of version 4, for PE
//! as for ELF, while version 5's line tables, string offsets and address
//! tables are read only by newer releases of each. Everything here is in
//! DWARF 4: fixed-point types (`DW_ATE_signed_fixed` with
//! `DW_AT_binary_scale`, `DW_AT_decimal_scale` or `DW_AT_small`) are
//! DWARF 3. The 32-bit DWARF format, 8-byte addresses.
//!
//! `dwarf_tests.rs` decodes what this writes with code that shares none of
//! it, as `disasm.rs` checks the encoder.

use std::collections::HashMap;

// ----- the description -------------------------------------------------------

/// One compile unit: the whole program, as the executable is one.
#[derive(Debug, Default)]
pub struct Unit {
    pub producer: String,
    /// The main source file, and the folder the build ran in.
    pub name: String,
    pub comp_dir: String,
    /// Each source file's path, numbered as spans number them (the line
    /// table numbers them from 1).
    pub files: Vec<String>,
    /// The address of the code's first byte, and its length: every offset
    /// below is from that address.
    pub code_base: u64,
    pub code_len: u64,
    /// The line table: one sequence per stretch of Lane code.
    pub sequences: Vec<Sequence>,
    /// The types, each after the types it refers to.
    pub types: Vec<Type>,
    pub routines: Vec<Routine>,
    /// Module-level values.
    pub globals: Vec<Variable>,
}

/// A row of the line table: from `offset` on, the code is of this line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub offset: u64,
    /// From 1 (`DW_AT_decl_file` and the line table's numbering).
    pub file: u32,
    /// 0: no source line.
    pub line: u32,
    pub column: u32,
    /// The start of a statement: where a breakpoint on the line goes and a
    /// step stops.
    pub is_stmt: bool,
}

/// Rows over one stretch of code, which ends at `end`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sequence {
    pub rows: Vec<Row>,
    pub end: u64,
}

pub type TypeId = usize;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    /// A whole number, float, flag, character or bit pattern.
    Base {
        name: String,
        encoding: u8,
        size: u64,
    },
    /// A fixed-point number: its stored whole number times `scale`.
    Fixed {
        name: String,
        signed: bool,
        size: u64,
        scale: Scale,
    },
    Struct {
        name: String,
        size: u64,
        members: Vec<Member>,
    },
    /// Its dimensions, outermost first.
    Array { element: TypeId, dims: Vec<Bound> },
    /// A choice: its members, numbered from 0 in order.
    Enum {
        name: String,
        size: u64,
        members: Vec<String>,
    },
}

/// A fixed-point type's delta: 2^k, 10^k, or numerator / denominator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scale {
    Binary(i64),
    Decimal(i64),
    Ratio(u64, u64),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Member {
    pub name: String,
    pub ty: TypeId,
    pub offset: u64,
}

/// An array dimension's element count: known when compiling, or a DWARF
/// expression that computes it (a parameter's length, read from its slot).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Bound {
    Count(u64),
    Expr(Vec<u8>),
}

/// A named value and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub ty: TypeId,
    pub place: Place,
    pub file: u32,
    pub line: u32,
    pub param: bool,
    /// The same value described with no length known only when running,
    /// for formats that have no such lengths (the PDB): text whose
    /// characters in use are `ty`, as its whole stored form (its length
    /// word, then its characters to its capacity), where that starts.
    pub stored: Option<(TypeId, Place)>,
}

/// Where a value is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// `[rbp + offset]`: a frame slot (the frame base is rbp).
    Frame(i64),
    /// A register, by its DWARF number: the value is the register's.
    Reg(u8),
    /// A static address.
    Static(u64),
    /// At the address `Place` holds: a parameter passed by address.
    Via(Box<Place>),
}

impl Place {
    /// The DWARF location expression.
    pub fn expr(&self) -> Vec<u8> {
        match self {
            Place::Frame(o) => op_fbreg(*o),
            Place::Reg(r) => op_reg(*r),
            Place::Static(a) => op_addr(*a),
            Place::Via(p) => op_deref(p.expr()),
        }
    }
}

/// A routine: a Lane function or procedure, the initialization of the
/// module-level values, or a runtime routine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Routine {
    pub name: String,
    /// Where it is declared (file from 1); line 0 for compiler-made code.
    pub file: u32,
    pub line: u32,
    /// Its code, as offsets: more than one range when another routine was
    /// compiled in the middle of it (and is jumped over).
    pub ranges: Vec<(u64, u64)>,
    /// Its frame, for the call frame information; `None` for a runtime
    /// routine, which has none described.
    pub frame: Option<Frame>,
    /// The process's entry point, which nothing returned to: its return
    /// address is undefined, so a backtrace ends there.
    pub outermost: bool,
    /// A runtime routine whose stack is described: from each offset on,
    /// the CFA is rsp + n (none: not described).
    pub stack: Vec<(u64, u64)>,
    pub artificial: bool,
    pub vars: Vec<Variable>,
}

/// A Lane routine's frame (`stmts.rs`: `prologue`, `epilogue`): `push
/// rbp` ends at `pushed`, `mov rbp, rsp` at `framed`; the home registers
/// are saved at their `[rbp + offset]` by `saved`; each return's `pop rbp`
/// and `ret` end at the epilogue's two offsets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub pushed: u64,
    pub framed: u64,
    /// (DWARF register number, offset from rbp).
    pub saves: Vec<(u8, i64)>,
    pub saved: u64,
    pub epilogues: Vec<(u64, u64)>,
    /// The bytes `sub rsp` reserves below rbp (for the PDB's
    /// `S_FRAMEPROC`; DWARF's frame rules don't need it).
    pub size: u64,
}

// ----- DWARF constants ---------------------------------------------------------

const DW_TAG_ARRAY_TYPE: u64 = 0x01;
const DW_TAG_ENUMERATION_TYPE: u64 = 0x04;
const DW_TAG_FORMAL_PARAMETER: u64 = 0x05;
const DW_TAG_MEMBER: u64 = 0x0d;
const DW_TAG_COMPILE_UNIT: u64 = 0x11;
const DW_TAG_STRUCTURE_TYPE: u64 = 0x13;
const DW_TAG_SUBRANGE_TYPE: u64 = 0x21;
const DW_TAG_BASE_TYPE: u64 = 0x24;
const DW_TAG_CONSTANT: u64 = 0x27;
const DW_TAG_ENUMERATOR: u64 = 0x28;
const DW_TAG_SUBPROGRAM: u64 = 0x2e;
const DW_TAG_VARIABLE: u64 = 0x34;

const DW_AT_LOCATION: u64 = 0x02;
const DW_AT_NAME: u64 = 0x03;
const DW_AT_BYTE_SIZE: u64 = 0x0b;
const DW_AT_STMT_LIST: u64 = 0x10;
const DW_AT_LOW_PC: u64 = 0x11;
const DW_AT_HIGH_PC: u64 = 0x12;
const DW_AT_LANGUAGE: u64 = 0x13;
const DW_AT_COMP_DIR: u64 = 0x1b;
const DW_AT_CONST_VALUE: u64 = 0x1c;
const DW_AT_PRODUCER: u64 = 0x25;
const DW_AT_COUNT: u64 = 0x37;
const DW_AT_DATA_MEMBER_LOCATION: u64 = 0x38;
const DW_AT_DECL_FILE: u64 = 0x3a;
const DW_AT_DECL_LINE: u64 = 0x3b;
const DW_AT_ARTIFICIAL: u64 = 0x34;
const DW_AT_ENCODING: u64 = 0x3e;
const DW_AT_EXTERNAL: u64 = 0x3f;
const DW_AT_FRAME_BASE: u64 = 0x40;
const DW_AT_TYPE: u64 = 0x49;
const DW_AT_RANGES: u64 = 0x55;
const DW_AT_BINARY_SCALE: u64 = 0x5b;
const DW_AT_DECIMAL_SCALE: u64 = 0x5c;
const DW_AT_SMALL: u64 = 0x5d;
/// GNAT's numerator and denominator of a fixed-point `DW_AT_small` that is
/// no power of 2 or 10, which gdb reads.
const DW_AT_GNU_NUMERATOR: u64 = 0x2303;
const DW_AT_GNU_DENOMINATOR: u64 = 0x2304;

const DW_FORM_ADDR: u64 = 0x01;
const DW_FORM_DATA2: u64 = 0x05;
const DW_FORM_DATA8: u64 = 0x07;
const DW_FORM_DATA1: u64 = 0x0b;
const DW_FORM_SDATA: u64 = 0x0d;
const DW_FORM_STRP: u64 = 0x0e;
const DW_FORM_UDATA: u64 = 0x0f;
const DW_FORM_REF4: u64 = 0x13;
const DW_FORM_SEC_OFFSET: u64 = 0x17;
const DW_FORM_EXPRLOC: u64 = 0x18;
const DW_FORM_FLAG_PRESENT: u64 = 0x19;

pub const DW_ATE_BOOLEAN: u8 = 0x02;
pub const DW_ATE_FLOAT: u8 = 0x04;
pub const DW_ATE_SIGNED: u8 = 0x05;
pub const DW_ATE_UNSIGNED: u8 = 0x07;
pub const DW_ATE_UNSIGNED_CHAR: u8 = 0x08;
pub const DW_ATE_SIGNED_FIXED: u8 = 0x0d;
pub const DW_ATE_UNSIGNED_FIXED: u8 = 0x0e;

/// C99: Lane names are C identifiers, so gdb's and LLDB's C expressions
/// name them as written (`print distance__metres_i`), and C's printing
/// shows each type plainly. There is no DWARF language code for Lane.
const DW_LANG_C99: u16 = 0x000c;

const DW_OP_ADDR: u8 = 0x03;
const DW_OP_DEREF: u8 = 0x06;
const DW_OP_REG0: u8 = 0x50;
const DW_OP_BREG0: u8 = 0x70;
const DW_OP_FBREG: u8 = 0x91;

/// The DWARF numbers of the registers this back end names (rbp, rsp, the
/// return address, and the home registers r12 to r15).
pub const REG_RBP: u8 = 6;
pub const REG_RSP: u8 = 7;
const REG_RA: u8 = 16;

// ----- location expressions ------------------------------------------------------

/// `[frame base + offset]`: the frame base is rbp (`DW_AT_frame_base`).
pub fn op_fbreg(offset: i64) -> Vec<u8> {
    let mut e = vec![DW_OP_FBREG];
    sleb(&mut e, offset);
    e
}

/// The value of register `reg` plus `offset` (an address).
pub fn op_breg(reg: u8, offset: i64) -> Vec<u8> {
    let mut e = vec![DW_OP_BREG0 + reg];
    sleb(&mut e, offset);
    e
}

/// The value is in register `reg` (no address).
pub fn op_reg(reg: u8) -> Vec<u8> {
    vec![DW_OP_REG0 + reg]
}

/// A static address.
pub fn op_addr(address: u64) -> Vec<u8> {
    let mut e = vec![DW_OP_ADDR];
    e.extend_from_slice(&address.to_le_bytes());
    e
}

/// The address the location `e` holds: a pointer read from it.
pub fn op_deref(mut e: Vec<u8>) -> Vec<u8> {
    e.push(DW_OP_DEREF);
    e
}

// ----- encoding helpers ------------------------------------------------------------

fn uleb(b: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            b.push(byte);
            return;
        }
        b.push(byte | 0x80);
    }
}

fn sleb(b: &mut Vec<u8>, mut v: i64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && byte & 0x40 == 0) || (v == -1 && byte & 0x40 != 0);
        if done {
            b.push(byte);
            return;
        }
        b.push(byte | 0x80);
    }
}

fn u16le(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn u32le(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn u64le(b: &mut Vec<u8>, v: u64) {
    b.extend_from_slice(&v.to_le_bytes());
}

/// Patch the 4-byte length at `at` to count everything after it.
fn close_length(b: &mut [u8], at: usize) {
    let len = (b.len() - at - 4) as u32;
    b[at..at + 4].copy_from_slice(&len.to_le_bytes());
}

/// `.debug_str`: each string once.
#[derive(Default)]
struct Strings {
    bytes: Vec<u8>,
    at: HashMap<String, u32>,
}

impl Strings {
    fn add(&mut self, s: &str) -> u32 {
        if let Some(&o) = self.at.get(s) {
            return o;
        }
        let o = self.bytes.len() as u32;
        self.bytes.extend_from_slice(s.as_bytes());
        self.bytes.push(0);
        self.at.insert(s.to_string(), o);
        o
    }
}

// ----- abbreviations ---------------------------------------------------------------

/// One abbreviation: (code, tag, has children, attributes and forms).
type Abbrev = (u64, u64, bool, &'static [(u64, u64)]);

/// Every abbreviation `.debug_info` uses.
const ABBREVS: &[Abbrev] = &[
    (
        A_CU,
        DW_TAG_COMPILE_UNIT,
        true,
        &[
            (DW_AT_PRODUCER, DW_FORM_STRP),
            (DW_AT_LANGUAGE, DW_FORM_DATA2),
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_COMP_DIR, DW_FORM_STRP),
            (DW_AT_LOW_PC, DW_FORM_ADDR),
            (DW_AT_HIGH_PC, DW_FORM_DATA8),
            (DW_AT_STMT_LIST, DW_FORM_SEC_OFFSET),
        ],
    ),
    (
        A_BASE,
        DW_TAG_BASE_TYPE,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_ENCODING, DW_FORM_DATA1),
            (DW_AT_BYTE_SIZE, DW_FORM_UDATA),
        ],
    ),
    (
        A_FIXED_BINARY,
        DW_TAG_BASE_TYPE,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_ENCODING, DW_FORM_DATA1),
            (DW_AT_BYTE_SIZE, DW_FORM_UDATA),
            (DW_AT_BINARY_SCALE, DW_FORM_SDATA),
        ],
    ),
    (
        A_FIXED_DECIMAL,
        DW_TAG_BASE_TYPE,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_ENCODING, DW_FORM_DATA1),
            (DW_AT_BYTE_SIZE, DW_FORM_UDATA),
            (DW_AT_DECIMAL_SCALE, DW_FORM_SDATA),
        ],
    ),
    (
        A_SMALL,
        DW_TAG_CONSTANT,
        false,
        &[
            (DW_AT_GNU_NUMERATOR, DW_FORM_UDATA),
            (DW_AT_GNU_DENOMINATOR, DW_FORM_UDATA),
        ],
    ),
    (
        A_FIXED_SMALL,
        DW_TAG_BASE_TYPE,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_ENCODING, DW_FORM_DATA1),
            (DW_AT_BYTE_SIZE, DW_FORM_UDATA),
            (DW_AT_SMALL, DW_FORM_REF4),
        ],
    ),
    (
        A_STRUCT,
        DW_TAG_STRUCTURE_TYPE,
        true,
        &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_BYTE_SIZE, DW_FORM_UDATA)],
    ),
    (
        A_STRUCT_EMPTY,
        DW_TAG_STRUCTURE_TYPE,
        false,
        &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_BYTE_SIZE, DW_FORM_UDATA)],
    ),
    (
        A_MEMBER,
        DW_TAG_MEMBER,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_TYPE, DW_FORM_REF4),
            (DW_AT_DATA_MEMBER_LOCATION, DW_FORM_UDATA),
        ],
    ),
    (
        A_ARRAY,
        DW_TAG_ARRAY_TYPE,
        true,
        &[(DW_AT_TYPE, DW_FORM_REF4)],
    ),
    (
        A_SUBRANGE,
        DW_TAG_SUBRANGE_TYPE,
        false,
        &[(DW_AT_COUNT, DW_FORM_UDATA)],
    ),
    (
        A_SUBRANGE_EXPR,
        DW_TAG_SUBRANGE_TYPE,
        false,
        &[(DW_AT_COUNT, DW_FORM_EXPRLOC)],
    ),
    (
        A_ENUM,
        DW_TAG_ENUMERATION_TYPE,
        true,
        &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_BYTE_SIZE, DW_FORM_UDATA)],
    ),
    (
        A_ENUMERATOR,
        DW_TAG_ENUMERATOR,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_CONST_VALUE, DW_FORM_UDATA),
        ],
    ),
    (
        A_SUBPROGRAM,
        DW_TAG_SUBPROGRAM,
        true,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_DECL_FILE, DW_FORM_UDATA),
            (DW_AT_DECL_LINE, DW_FORM_UDATA),
            (DW_AT_LOW_PC, DW_FORM_ADDR),
            (DW_AT_HIGH_PC, DW_FORM_DATA8),
            (DW_AT_FRAME_BASE, DW_FORM_EXPRLOC),
            (DW_AT_EXTERNAL, DW_FORM_FLAG_PRESENT),
        ],
    ),
    (
        A_SUBPROGRAM_RANGES,
        DW_TAG_SUBPROGRAM,
        true,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_DECL_FILE, DW_FORM_UDATA),
            (DW_AT_DECL_LINE, DW_FORM_UDATA),
            (DW_AT_RANGES, DW_FORM_SEC_OFFSET),
            (DW_AT_FRAME_BASE, DW_FORM_EXPRLOC),
            (DW_AT_EXTERNAL, DW_FORM_FLAG_PRESENT),
        ],
    ),
    (
        A_SUBPROGRAM_RUNTIME,
        DW_TAG_SUBPROGRAM,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_LOW_PC, DW_FORM_ADDR),
            (DW_AT_HIGH_PC, DW_FORM_DATA8),
            (DW_AT_ARTIFICIAL, DW_FORM_FLAG_PRESENT),
        ],
    ),
    (
        A_PARAM,
        DW_TAG_FORMAL_PARAMETER,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_DECL_FILE, DW_FORM_UDATA),
            (DW_AT_DECL_LINE, DW_FORM_UDATA),
            (DW_AT_TYPE, DW_FORM_REF4),
            (DW_AT_LOCATION, DW_FORM_EXPRLOC),
        ],
    ),
    (
        A_VARIABLE,
        DW_TAG_VARIABLE,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_DECL_FILE, DW_FORM_UDATA),
            (DW_AT_DECL_LINE, DW_FORM_UDATA),
            (DW_AT_TYPE, DW_FORM_REF4),
            (DW_AT_LOCATION, DW_FORM_EXPRLOC),
        ],
    ),
    (
        A_GLOBAL,
        DW_TAG_VARIABLE,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_DECL_FILE, DW_FORM_UDATA),
            (DW_AT_DECL_LINE, DW_FORM_UDATA),
            (DW_AT_TYPE, DW_FORM_REF4),
            (DW_AT_LOCATION, DW_FORM_EXPRLOC),
            (DW_AT_EXTERNAL, DW_FORM_FLAG_PRESENT),
        ],
    ),
];

const A_CU: u64 = 1;
const A_BASE: u64 = 2;
const A_FIXED_BINARY: u64 = 3;
const A_FIXED_DECIMAL: u64 = 4;
const A_SMALL: u64 = 5;
const A_FIXED_SMALL: u64 = 6;
const A_STRUCT: u64 = 7;
const A_STRUCT_EMPTY: u64 = 8;
const A_MEMBER: u64 = 9;
const A_ARRAY: u64 = 10;
const A_SUBRANGE: u64 = 11;
const A_SUBRANGE_EXPR: u64 = 12;
const A_ENUM: u64 = 13;
const A_ENUMERATOR: u64 = 14;
const A_SUBPROGRAM: u64 = 15;
const A_SUBPROGRAM_RANGES: u64 = 16;
const A_SUBPROGRAM_RUNTIME: u64 = 17;
const A_PARAM: u64 = 18;
const A_VARIABLE: u64 = 19;
const A_GLOBAL: u64 = 20;

fn abbrev_section() -> Vec<u8> {
    let mut b = Vec::new();
    for &(code, tag, children, attrs) in ABBREVS {
        uleb(&mut b, code);
        uleb(&mut b, tag);
        b.push(children as u8);
        for &(at, form) in attrs {
            uleb(&mut b, at);
            uleb(&mut b, form);
        }
        b.extend_from_slice(&[0, 0]);
    }
    b.push(0);
    b
}

// ----- the sections ----------------------------------------------------------------

/// The debug sections describing `u`, by name, in the order they go into
/// the executable.
pub fn sections(u: &Unit) -> Vec<(&'static str, Vec<u8>)> {
    let mut strings = Strings::default();
    let (info, ranges) = info_section(u, &mut strings);
    let mut out = vec![
        (".debug_abbrev", abbrev_section()),
        (".debug_info", info),
        (".debug_line", line_section(u)),
    ];
    if !ranges.is_empty() {
        out.push((".debug_ranges", ranges));
    }
    out.push((".debug_aranges", aranges_section(u)));
    out.push((".debug_frame", frame_section(u)));
    out.push((".debug_str", strings.bytes));
    out
}

/// `.debug_info` (one compile unit) and the `.debug_ranges` its split
/// routines need.
fn info_section(u: &Unit, s: &mut Strings) -> (Vec<u8>, Vec<u8>) {
    let mut b = Vec::new();
    let mut ranges = Vec::new();
    u32le(&mut b, 0); // unit_length, patched
    u16le(&mut b, 4); // version
    u32le(&mut b, 0); // debug_abbrev_offset
    b.push(8); // address_size

    uleb(&mut b, A_CU);
    u32le(&mut b, s.add(&u.producer));
    u16le(&mut b, DW_LANG_C99);
    u32le(&mut b, s.add(&u.name));
    u32le(&mut b, s.add(&u.comp_dir));
    u64le(&mut b, u.code_base);
    u64le(&mut b, u.code_len);
    u32le(&mut b, 0); // stmt_list: the one line program

    // Types first, each after those it refers to: a reference is the
    // offset of a DIE already written.
    let mut type_at: Vec<u32> = Vec::with_capacity(u.types.len());
    fn refer(type_at: &[u32], id: TypeId) -> u32 {
        *type_at
            .get(id)
            .expect("a type refers only to types before it")
    }
    for t in &u.types {
        match t {
            Type::Base {
                name,
                encoding,
                size,
            } => {
                type_at.push(b.len() as u32);
                uleb(&mut b, A_BASE);
                u32le(&mut b, s.add(name));
                b.push(*encoding);
                uleb(&mut b, *size);
            }
            Type::Fixed {
                name,
                signed,
                size,
                scale,
            } => {
                let encoding = if *signed {
                    DW_ATE_SIGNED_FIXED
                } else {
                    DW_ATE_UNSIGNED_FIXED
                };
                let small = match scale {
                    Scale::Ratio(n, d) => {
                        let at = b.len() as u32;
                        uleb(&mut b, A_SMALL);
                        uleb(&mut b, *n);
                        uleb(&mut b, *d);
                        Some(at)
                    }
                    _ => None,
                };
                type_at.push(b.len() as u32);
                let code = match scale {
                    Scale::Binary(_) => A_FIXED_BINARY,
                    Scale::Decimal(_) => A_FIXED_DECIMAL,
                    Scale::Ratio(..) => A_FIXED_SMALL,
                };
                uleb(&mut b, code);
                u32le(&mut b, s.add(name));
                b.push(encoding);
                uleb(&mut b, *size);
                match scale {
                    Scale::Binary(k) | Scale::Decimal(k) => sleb(&mut b, *k),
                    Scale::Ratio(..) => u32le(&mut b, small.unwrap_or(0)),
                }
            }
            Type::Struct {
                name,
                size,
                members,
            } => {
                type_at.push(b.len() as u32);
                uleb(
                    &mut b,
                    if members.is_empty() {
                        A_STRUCT_EMPTY
                    } else {
                        A_STRUCT
                    },
                );
                u32le(&mut b, s.add(name));
                uleb(&mut b, *size);
                if !members.is_empty() {
                    for m in members {
                        uleb(&mut b, A_MEMBER);
                        u32le(&mut b, s.add(&m.name));
                        u32le(&mut b, refer(&type_at, m.ty));
                        uleb(&mut b, m.offset);
                    }
                    b.push(0);
                }
            }
            Type::Array { element, dims } => {
                let element = refer(&type_at, *element);
                type_at.push(b.len() as u32);
                uleb(&mut b, A_ARRAY);
                u32le(&mut b, element);
                for d in dims {
                    match d {
                        Bound::Count(n) => {
                            uleb(&mut b, A_SUBRANGE);
                            uleb(&mut b, *n);
                        }
                        Bound::Expr(e) => {
                            uleb(&mut b, A_SUBRANGE_EXPR);
                            uleb(&mut b, e.len() as u64);
                            b.extend_from_slice(e);
                        }
                    }
                }
                b.push(0);
            }
            Type::Enum {
                name,
                size,
                members,
            } => {
                type_at.push(b.len() as u32);
                uleb(&mut b, A_ENUM);
                u32le(&mut b, s.add(name));
                uleb(&mut b, *size);
                for (k, m) in members.iter().enumerate() {
                    uleb(&mut b, A_ENUMERATOR);
                    u32le(&mut b, s.add(m));
                    uleb(&mut b, k as u64);
                }
                b.push(0);
            }
        }
    }
    let ty = |id: TypeId| type_at[id];

    for g in &u.globals {
        uleb(&mut b, A_GLOBAL);
        u32le(&mut b, s.add(&g.name));
        uleb(&mut b, g.file as u64);
        uleb(&mut b, g.line as u64);
        u32le(&mut b, ty(g.ty));
        let location = g.place.expr();
        uleb(&mut b, location.len() as u64);
        b.extend_from_slice(&location);
    }

    for r in &u.routines {
        let Some(&(low, high)) = r.ranges.first() else {
            continue;
        };
        if r.frame.is_none() {
            uleb(&mut b, A_SUBPROGRAM_RUNTIME);
            u32le(&mut b, s.add(&r.name));
            u64le(&mut b, u.code_base + low);
            u64le(&mut b, high - low);
            continue;
        }
        if r.ranges.len() == 1 {
            uleb(&mut b, A_SUBPROGRAM);
            u32le(&mut b, s.add(&r.name));
            uleb(&mut b, r.file as u64);
            uleb(&mut b, r.line as u64);
            u64le(&mut b, u.code_base + low);
            u64le(&mut b, high - low);
        } else {
            uleb(&mut b, A_SUBPROGRAM_RANGES);
            u32le(&mut b, s.add(&r.name));
            uleb(&mut b, r.file as u64);
            uleb(&mut b, r.line as u64);
            u32le(&mut b, ranges.len() as u32);
            // Offsets from the compile unit's base address, `code_base`.
            for &(lo, hi) in &r.ranges {
                u64le(&mut ranges, lo);
                u64le(&mut ranges, hi);
            }
            u64le(&mut ranges, 0);
            u64le(&mut ranges, 0);
        }
        let fb = op_reg(REG_RBP);
        uleb(&mut b, fb.len() as u64);
        b.extend_from_slice(&fb);
        for v in &r.vars {
            uleb(&mut b, if v.param { A_PARAM } else { A_VARIABLE });
            u32le(&mut b, s.add(&v.name));
            uleb(&mut b, v.file as u64);
            uleb(&mut b, v.line as u64);
            u32le(&mut b, ty(v.ty));
            let location = v.place.expr();
            uleb(&mut b, location.len() as u64);
            b.extend_from_slice(&location);
        }
        b.push(0);
    }
    b.push(0); // the compile unit's children end
    close_length(&mut b, 0);
    (b, ranges)
}

const DW_LNS_COPY: u8 = 1;
const DW_LNS_ADVANCE_PC: u8 = 2;
const DW_LNS_ADVANCE_LINE: u8 = 3;
const DW_LNS_SET_FILE: u8 = 4;
const DW_LNS_SET_COLUMN: u8 = 5;
const DW_LNS_NEGATE_STMT: u8 = 6;
const DW_LNS_SET_PROLOGUE_END: u8 = 10;
const DW_LNE_END_SEQUENCE: u8 = 1;
const DW_LNE_SET_ADDRESS: u8 = 2;

/// `.debug_line`, version 4: the files, then each sequence's rows, each
/// written with the standard opcodes only (`advance_pc`, `advance_line`,
/// `copy`): larger than special opcodes, and plain to check.
///
/// A Lane routine's first statement row after its entry is also
/// `prologue_end`, as Clang marks it, so that a breakpoint on the routine
/// stops there. Without it LLDB works the end of the prologue out from
/// the rows: it keeps one row per address, and where it drops a row for
/// the next at the same address it marks the one it keeps `prologue_end`,
/// which the rows of no length on a statement's later lines (LN-1596)
/// make the first statement written over several lines (LN-1731).
fn line_section(u: &Unit) -> Vec<u8> {
    let entries: std::collections::HashSet<u64> = u
        .routines
        .iter()
        .filter(|r| r.frame.is_some())
        .filter_map(|r| r.ranges.first().map(|&(lo, _)| lo))
        .collect();
    let mut b = Vec::new();
    u32le(&mut b, 0); // unit_length, patched
    u16le(&mut b, 4); // version
    u32le(&mut b, 0); // header_length, patched
    let header_from = b.len();
    b.push(1); // minimum_instruction_length
    b.push(1); // maximum_operations_per_instruction
    b.push(1); // default_is_stmt
    b.push((-5i8) as u8); // line_base
    b.push(14); // line_range
    b.push(13); // opcode_base
    b.extend_from_slice(&[0, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1]);
    b.push(0); // include_directories: none but the compile unit's folder
    for f in &u.files {
        b.extend_from_slice(f.as_bytes());
        b.push(0);
        uleb(&mut b, 0); // directory: the compile unit's
        uleb(&mut b, 0); // modification time: unknown
        uleb(&mut b, 0); // length: unknown
    }
    b.push(0);
    let header_len = (b.len() - header_from) as u32;
    b[6..10].copy_from_slice(&header_len.to_le_bytes());
    for seq in &u.sequences {
        let Some(first) = seq.rows.first() else {
            continue;
        };
        b.push(0);
        uleb(&mut b, 9);
        b.push(DW_LNE_SET_ADDRESS);
        u64le(&mut b, u.code_base + first.offset);
        let (mut at, mut file, mut line, mut column, mut stmt) = (first.offset, 1, 1i64, 0, true);
        let mut in_prologue = entries.contains(&first.offset);
        for r in &seq.rows {
            if r.file != file {
                b.push(DW_LNS_SET_FILE);
                uleb(&mut b, r.file as u64);
                file = r.file;
            }
            if r.column != column {
                b.push(DW_LNS_SET_COLUMN);
                uleb(&mut b, r.column as u64);
                column = r.column;
            }
            if r.is_stmt != stmt {
                b.push(DW_LNS_NEGATE_STMT);
                stmt = r.is_stmt;
            }
            if r.line as i64 != line {
                b.push(DW_LNS_ADVANCE_LINE);
                sleb(&mut b, r.line as i64 - line);
                line = r.line as i64;
            }
            if r.offset != at {
                b.push(DW_LNS_ADVANCE_PC);
                uleb(&mut b, r.offset - at);
                at = r.offset;
            }
            if in_prologue && r.is_stmt && r.offset > first.offset {
                b.push(DW_LNS_SET_PROLOGUE_END);
                in_prologue = false;
            }
            b.push(DW_LNS_COPY);
        }
        if seq.end != at {
            b.push(DW_LNS_ADVANCE_PC);
            uleb(&mut b, seq.end - at);
        }
        b.extend_from_slice(&[0, 1, DW_LNE_END_SEQUENCE]);
    }
    close_length(&mut b, 0);
    b
}

/// `.debug_aranges`: the compile unit covers the whole code.
fn aranges_section(u: &Unit) -> Vec<u8> {
    let mut b = Vec::new();
    u32le(&mut b, 0); // unit_length, patched
    u16le(&mut b, 2); // version
    u32le(&mut b, 0); // debug_info_offset
    b.push(8); // address_size
    b.push(0); // segment_size
    b.resize(16, 0); // tuples start at a multiple of twice the address size
    u64le(&mut b, u.code_base);
    u64le(&mut b, u.code_len);
    u64le(&mut b, 0);
    u64le(&mut b, 0);
    close_length(&mut b, 0);
    b
}

const DW_CFA_ADVANCE_LOC: u8 = 0x40;
const DW_CFA_OFFSET: u8 = 0x80;
const DW_CFA_RESTORE: u8 = 0xc0;
const DW_CFA_ADVANCE_LOC1: u8 = 0x02;
const DW_CFA_ADVANCE_LOC2: u8 = 0x03;
const DW_CFA_ADVANCE_LOC4: u8 = 0x04;
const DW_CFA_UNDEFINED: u8 = 0x07;
const DW_CFA_REMEMBER_STATE: u8 = 0x0a;
const DW_CFA_RESTORE_STATE: u8 = 0x0b;
const DW_CFA_DEF_CFA: u8 = 0x0c;
const DW_CFA_DEF_CFA_REGISTER: u8 = 0x0d;
const DW_CFA_DEF_CFA_OFFSET: u8 = 0x0e;

/// Call frame instructions, with where they apply from.
struct Cfa {
    b: Vec<u8>,
    at: u64,
}

impl Cfa {
    fn to(&mut self, offset: u64) {
        let d = offset - self.at;
        if d == 0 {
        } else if d < 0x40 {
            self.b.push(DW_CFA_ADVANCE_LOC | d as u8);
        } else if d <= 0xff {
            self.b.push(DW_CFA_ADVANCE_LOC1);
            self.b.push(d as u8);
        } else if d <= 0xffff {
            self.b.push(DW_CFA_ADVANCE_LOC2);
            u16le(&mut self.b, d as u16);
        } else {
            self.b.push(DW_CFA_ADVANCE_LOC4);
            u32le(&mut self.b, d as u32);
        }
        self.at = offset;
    }

    fn def_cfa(&mut self, reg: u8, offset: u64) {
        self.b.push(DW_CFA_DEF_CFA);
        uleb(&mut self.b, reg as u64);
        uleb(&mut self.b, offset);
    }

    /// Register `reg` is saved at CFA - 8n.
    fn offset(&mut self, reg: u8, n: u64) {
        self.b.push(DW_CFA_OFFSET | reg);
        uleb(&mut self.b, n);
    }

    /// The home registers saved at `[rbp + offset]`, rbp being CFA - 16.
    fn saves(&mut self, saves: &[(u8, i64)]) {
        for &(reg, offset) in saves {
            self.offset(reg, ((16 - offset) / 8) as u64);
        }
    }
}

/// `.debug_frame`: one CIE (on entry the CFA is rsp + 8 and the return
/// address is at CFA - 8), and an FDE for each range of each Lane routine,
/// which keeps rbp as its frame pointer: CFA = rbp + 16 once `mov rbp,
/// rsp` has run, until each return's `pop rbp`. The entry point's FDE
/// says its return address is undefined: the outermost frame.
fn frame_section(u: &Unit) -> Vec<u8> {
    let mut b = Vec::new();
    u32le(&mut b, 0); // length, patched
    u32le(&mut b, 0xffff_ffff); // CIE_id
    b.push(1); // version
    b.push(0); // augmentation: ""
    uleb(&mut b, 1); // code_alignment_factor
    sleb(&mut b, -8); // data_alignment_factor
    b.push(REG_RA); // return_address_register
    let mut cie = Cfa {
        b: Vec::new(),
        at: 0,
    };
    cie.def_cfa(REG_RSP, 8);
    cie.offset(REG_RA, 1);
    b.extend_from_slice(&cie.b);
    while !b.len().is_multiple_of(8) {
        b.push(0); // DW_CFA_nop
    }
    close_length(&mut b, 0);

    for r in &u.routines {
        for (k, &(lo, hi)) in r.ranges.iter().enumerate() {
            let mut c = Cfa {
                b: Vec::new(),
                at: lo,
            };
            if r.outermost {
                c.b.push(DW_CFA_UNDEFINED);
                uleb(&mut c.b, REG_RA as u64);
            } else if !r.stack.is_empty() {
                let mut cfa = 8;
                for &(at, n) in &r.stack {
                    if n != cfa && at >= lo && at < hi {
                        c.to(at);
                        c.b.push(DW_CFA_DEF_CFA_OFFSET);
                        uleb(&mut c.b, n);
                        cfa = n;
                    }
                }
            } else if let Some(f) = &r.frame {
                if k == 0 {
                    c.to(f.pushed);
                    c.b.push(DW_CFA_DEF_CFA_OFFSET);
                    uleb(&mut c.b, 16);
                    c.offset(REG_RBP, 2);
                    c.to(f.framed);
                    c.b.push(DW_CFA_DEF_CFA_REGISTER);
                    uleb(&mut c.b, REG_RBP as u64);
                    if !f.saves.is_empty() {
                        c.to(f.saved);
                        c.saves(&f.saves);
                    }
                } else {
                    // A range after a routine compiled in the middle of
                    // this one: its frame is set up.
                    c.def_cfa(REG_RBP, 16);
                    c.offset(REG_RBP, 2);
                    c.saves(&f.saves);
                }
                for &(popped, returned) in &f.epilogues {
                    if popped <= lo || popped > hi {
                        continue;
                    }
                    c.to(popped);
                    c.b.push(DW_CFA_REMEMBER_STATE);
                    c.def_cfa(REG_RSP, 8);
                    c.b.push(DW_CFA_RESTORE | REG_RBP);
                    for &(reg, _) in &f.saves {
                        c.b.push(DW_CFA_RESTORE | reg);
                    }
                    if returned < hi {
                        c.to(returned);
                        c.b.push(DW_CFA_RESTORE_STATE);
                    }
                }
            } else {
                continue;
            }
            let start = b.len();
            u32le(&mut b, 0); // length, patched
            u32le(&mut b, 0); // CIE_pointer: the CIE above
            u64le(&mut b, u.code_base + lo);
            u64le(&mut b, hi - lo);
            b.extend_from_slice(&c.b);
            while !(b.len() - start).is_multiple_of(8) {
                b.push(0);
            }
            close_length(&mut b, start);
        }
    }
    b
}

/// The scale of a delta 1/`den` (`fixed.rs`: N is a product of powers of
/// 2 and 5): 2^-k, 10^-k, or 1/N, as GNAT describes Ada's `small`.
pub fn scale_of(den: u64) -> Scale {
    let (mut twos, mut fives, mut n) = (0i64, 0i64, den);
    while n > 1 && n.is_multiple_of(2) {
        n /= 2;
        twos += 1;
    }
    while n > 1 && n.is_multiple_of(5) {
        n /= 5;
        fives += 1;
    }
    if n == 1 && fives == 0 {
        Scale::Binary(-twos)
    } else if n == 1 && twos == fives {
        Scale::Decimal(-twos)
    } else {
        Scale::Ratio(1, den)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leb128_round_trips_at_the_edges() {
        let mut b = Vec::new();
        uleb(&mut b, 624_485);
        assert_eq!(b, [0xe5, 0x8e, 0x26]);
        b.clear();
        sleb(&mut b, -123_456);
        assert_eq!(b, [0xc0, 0xbb, 0x78]);
        b.clear();
        sleb(&mut b, 63);
        sleb(&mut b, 64);
        sleb(&mut b, -64);
        sleb(&mut b, -65);
        assert_eq!(b, [0x3f, 0xc0, 0x00, 0x40, 0xbf, 0x7f]);
    }

    #[test]
    fn deltas_scale_by_two_ten_or_a_ratio() {
        assert_eq!(scale_of(256), Scale::Binary(-8));
        assert_eq!(scale_of(2), Scale::Binary(-1));
        assert_eq!(scale_of(100), Scale::Decimal(-2));
        assert_eq!(scale_of(1000), Scale::Decimal(-3));
        assert_eq!(scale_of(20), Scale::Ratio(1, 20));
        assert_eq!(scale_of(5), Scale::Ratio(1, 5));
    }
}
