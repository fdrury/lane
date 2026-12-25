//! DWARF 4 debug information for `lane build --debug-info` (LN-1586).
//!
//! The code generator describes the program in the plain terms below
//! (`Unit`: the files, the line rows, the routines with their frames and
//! variables, the types), and `sections` encodes them as the sections gdb
//! and LLDB read: `.debug_abbrev`, `.debug_info`, `.debug_str`,
//! `.debug_line`, `.debug_ranges`, `.debug_loc`, `.debug_aranges` and
//! `.debug_frame`.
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
    /// The call frame information: where each stretch of code keeps its
    /// caller's frame.
    pub frames: Vec<Fde>,
}

/// The call frame information of a stretch of code, from `start` to `end`:
/// its rule from each offset on where it changes. `outermost`: the
/// process's entry point, whose return address is undefined, so a
/// backtrace ends there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fde {
    pub start: u64,
    pub end: u64,
    pub rows: Vec<(u64, Cfa)>,
    pub outermost: bool,
}

/// Where the caller's frame is: the CFA (the caller's rsp before the call)
/// is register `reg` (DWARF's number: rsp or rbp) plus `offset`, and each
/// saved register is `n` bytes below it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cfa {
    pub reg: u8,
    pub offset: u64,
    /// (DWARF register number, bytes below the CFA), by register.
    pub saved: Vec<(u8, u64)>,
}

impl Cfa {
    /// On entry, as the CIE says: rsp + 8, nothing saved.
    pub fn entry() -> Cfa {
        Cfa {
            reg: REG_RSP,
            offset: 8,
            saved: Vec::new(),
        }
    }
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
    /// Its dimensions, outermost first, and, when it isn't laid out row
    /// after row (a parameter that may be passed a block or a column,
    /// R84), each dimension's step in bytes (none: row after row).
    Array {
        element: TypeId,
        dims: Vec<Bound>,
        strides: Vec<Bound>,
    },
    /// A choice: its members, numbered from 0 in order.
    Enum {
        name: String,
        size: u64,
        members: Vec<String>,
    },
    /// A value of one of several shapes, as an outcome (LN-1703): the
    /// member `discr` says which, and each variant, by the value of
    /// `discr` that selects it, is a member holding that shape (a
    /// structure of the size of the whole, its fields where they are in
    /// it) at offset 0. DWARF's variant part, as Rust describes its enums
    /// and GNAT Ada's variant records.
    Variant {
        name: String,
        size: u64,
        discr: Member,
        variants: Vec<(u64, Member)>,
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

/// An array dimension's element count or step: known when compiling, or
/// known only when running, as the 8-byte word at a place (a parameter's
/// length or step, read from its slot; text's characters in use, from its
/// length word).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Bound {
    Count(u64),
    Word(Place),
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
    /// Where it is before `place`: up to this offset, at that place (a
    /// parameter held in a register, which the prologue loads from its
    /// argument word).
    pub entry: Option<(u64, Place)>,
    /// The same value described with no length known only when running,
    /// for formats that have no such lengths (the PDB): text whose
    /// characters in use are `ty`, as its whole stored form (its length
    /// word, then its characters to its capacity), where that starts.
    pub stored: Option<(TypeId, Place)>,
}

/// Where a value is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// `[rbp + offset]`: a frame slot, or a parameter's argument word.
    Frame(i64),
    /// A register, by its DWARF number: the value is the register's.
    Reg(u8),
    /// A static address.
    Static(u64),
    /// At the address `Place` holds: a parameter passed by address.
    Via(Box<Place>),
}

impl Place {
    /// The DWARF location expression. A routine's frame base is its CFA
    /// (`DW_OP_call_frame_cfa`), which is rbp + 16 once its frame is set
    /// up, and which the call frame information gives at every
    /// instruction, so an argument word is right from the routine's first
    /// instruction on.
    pub fn expr(&self) -> Vec<u8> {
        match self {
            Place::Frame(o) => op_fbreg(*o - 16),
            Place::Reg(r) => op_reg(*r),
            Place::Static(a) => op_addr(*a),
            Place::Via(p) => op_deref(p.expr()),
        }
    }

    /// An expression whose value is the 8-byte word here (an array's
    /// length or step), from rbp in a frame, as a type's attribute is
    /// evaluated in the frame of the value it describes.
    pub fn value(&self) -> Vec<u8> {
        match self {
            Place::Frame(o) => op_deref(op_breg(REG_RBP, *o)),
            Place::Reg(r) => op_breg(*r, 0),
            Place::Static(a) => op_deref(op_addr(*a)),
            Place::Via(p) => op_deref(p.value()),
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
    /// A Lane routine's frame (for the PDB); `None` for a runtime
    /// routine.
    pub frame: Option<Frame>,
    pub artificial: bool,
    /// The type of the value it gives, when a debugger reads it where the
    /// code leaves it (LN-1623); `None`: it gives nothing, or not so.
    pub result: Option<TypeId>,
    /// Its parameters, and the locals that are its whole code's.
    pub vars: Vec<Variable>,
    /// Its other locals, each in the scope its name means something in.
    pub scopes: Vec<Scope>,
}

/// A lexical scope inside a routine: its code (as offsets), the locals
/// named there, and the scopes inside it, whose code is inside its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    pub ranges: Vec<(u64, u64)>,
    pub vars: Vec<Variable>,
    pub scopes: Vec<Scope>,
}

/// A Lane routine's frame (`stmts.rs`: `prologue`, `epilogue`), for the
/// PDB: `push rbp` ends at `pushed`, `mov rbp, rsp` at `framed`; the home
/// registers are saved at their `[rbp + offset]` by `saved`; each return's
/// `pop rbp` and `ret` end at the epilogue's two offsets. (DWARF's call
/// frame information comes from the machine code, `Unit::frames`.)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub pushed: u64,
    pub framed: u64,
    /// (DWARF register number, offset from rbp).
    pub saves: Vec<(u8, i64)>,
    pub saved: u64,
    pub epilogues: Vec<(u64, u64)>,
    /// The bytes `sub rsp` reserves below rbp (the PDB's `S_FRAMEPROC`).
    pub size: u64,
}

// ----- DWARF constants ---------------------------------------------------------

const DW_TAG_ARRAY_TYPE: u64 = 0x01;
const DW_TAG_ENUMERATION_TYPE: u64 = 0x04;
const DW_TAG_FORMAL_PARAMETER: u64 = 0x05;
const DW_TAG_LEXICAL_BLOCK: u64 = 0x0b;
const DW_TAG_MEMBER: u64 = 0x0d;
const DW_TAG_VARIANT: u64 = 0x19;
const DW_TAG_VARIANT_PART: u64 = 0x33;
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
const DW_AT_DISCR: u64 = 0x15;
const DW_AT_DISCR_VALUE: u64 = 0x16;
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
const DW_AT_BYTE_STRIDE: u64 = 0x51;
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
const DW_OP_CALL_FRAME_CFA: u8 = 0x9c;

/// The DWARF numbers of the registers this back end names (rbp, rsp, the
/// return address, and the home registers r12 to r15).
pub const REG_RBP: u8 = 6;
pub const REG_RSP: u8 = 7;
const REG_RA: u8 = 16;

// ----- location expressions ------------------------------------------------------

/// `[frame base + offset]`: the frame base is the CFA (`DW_AT_frame_base`).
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
    (
        A_SUBPROGRAM_TYPED,
        DW_TAG_SUBPROGRAM,
        true,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_DECL_FILE, DW_FORM_UDATA),
            (DW_AT_DECL_LINE, DW_FORM_UDATA),
            (DW_AT_TYPE, DW_FORM_REF4),
            (DW_AT_LOW_PC, DW_FORM_ADDR),
            (DW_AT_HIGH_PC, DW_FORM_DATA8),
            (DW_AT_FRAME_BASE, DW_FORM_EXPRLOC),
            (DW_AT_EXTERNAL, DW_FORM_FLAG_PRESENT),
        ],
    ),
    (
        A_SUBPROGRAM_RANGES_TYPED,
        DW_TAG_SUBPROGRAM,
        true,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_DECL_FILE, DW_FORM_UDATA),
            (DW_AT_DECL_LINE, DW_FORM_UDATA),
            (DW_AT_TYPE, DW_FORM_REF4),
            (DW_AT_RANGES, DW_FORM_SEC_OFFSET),
            (DW_AT_FRAME_BASE, DW_FORM_EXPRLOC),
            (DW_AT_EXTERNAL, DW_FORM_FLAG_PRESENT),
        ],
    ),
    (
        A_BLOCK,
        DW_TAG_LEXICAL_BLOCK,
        true,
        &[(DW_AT_LOW_PC, DW_FORM_ADDR), (DW_AT_HIGH_PC, DW_FORM_DATA8)],
    ),
    (
        A_BLOCK_RANGES,
        DW_TAG_LEXICAL_BLOCK,
        true,
        &[(DW_AT_RANGES, DW_FORM_SEC_OFFSET)],
    ),
    (
        A_PARAM_LIST,
        DW_TAG_FORMAL_PARAMETER,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_DECL_FILE, DW_FORM_UDATA),
            (DW_AT_DECL_LINE, DW_FORM_UDATA),
            (DW_AT_TYPE, DW_FORM_REF4),
            (DW_AT_LOCATION, DW_FORM_SEC_OFFSET),
        ],
    ),
    (
        A_VARIABLE_LIST,
        DW_TAG_VARIABLE,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_DECL_FILE, DW_FORM_UDATA),
            (DW_AT_DECL_LINE, DW_FORM_UDATA),
            (DW_AT_TYPE, DW_FORM_REF4),
            (DW_AT_LOCATION, DW_FORM_SEC_OFFSET),
        ],
    ),
    (
        A_SUBRANGE_STRIDE,
        DW_TAG_SUBRANGE_TYPE,
        false,
        &[
            (DW_AT_COUNT, DW_FORM_UDATA),
            (DW_AT_BYTE_STRIDE, DW_FORM_UDATA),
        ],
    ),
    (
        A_SUBRANGE_STRIDE_EXPR,
        DW_TAG_SUBRANGE_TYPE,
        false,
        &[
            (DW_AT_COUNT, DW_FORM_UDATA),
            (DW_AT_BYTE_STRIDE, DW_FORM_EXPRLOC),
        ],
    ),
    (
        A_SUBRANGE_EXPR_STRIDE,
        DW_TAG_SUBRANGE_TYPE,
        false,
        &[
            (DW_AT_COUNT, DW_FORM_EXPRLOC),
            (DW_AT_BYTE_STRIDE, DW_FORM_UDATA),
        ],
    ),
    (
        A_SUBRANGE_EXPR_STRIDE_EXPR,
        DW_TAG_SUBRANGE_TYPE,
        false,
        &[
            (DW_AT_COUNT, DW_FORM_EXPRLOC),
            (DW_AT_BYTE_STRIDE, DW_FORM_EXPRLOC),
        ],
    ),
    (
        A_SUBRANGE_REF,
        DW_TAG_SUBRANGE_TYPE,
        false,
        &[(DW_AT_COUNT, DW_FORM_REF4)],
    ),
    (
        A_SUBRANGE_REF_STRIDE,
        DW_TAG_SUBRANGE_TYPE,
        false,
        &[
            (DW_AT_COUNT, DW_FORM_REF4),
            (DW_AT_BYTE_STRIDE, DW_FORM_UDATA),
        ],
    ),
    (
        A_SUBRANGE_REF_STRIDE_EXPR,
        DW_TAG_SUBRANGE_TYPE,
        false,
        &[
            (DW_AT_COUNT, DW_FORM_REF4),
            (DW_AT_BYTE_STRIDE, DW_FORM_EXPRLOC),
        ],
    ),
    (
        A_VARIANT_PART,
        DW_TAG_VARIANT_PART,
        true,
        &[(DW_AT_DISCR, DW_FORM_REF4)],
    ),
    (
        A_VARIANT,
        DW_TAG_VARIANT,
        true,
        &[(DW_AT_DISCR_VALUE, DW_FORM_UDATA)],
    ),
    (
        A_VARIABLE_ARTIFICIAL,
        DW_TAG_VARIABLE,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRP),
            (DW_AT_TYPE, DW_FORM_REF4),
            (DW_AT_LOCATION, DW_FORM_EXPRLOC),
            (DW_AT_ARTIFICIAL, DW_FORM_FLAG_PRESENT),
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
const A_SUBPROGRAM_TYPED: u64 = 21;
const A_SUBPROGRAM_RANGES_TYPED: u64 = 22;
const A_BLOCK: u64 = 23;
const A_BLOCK_RANGES: u64 = 24;
const A_PARAM_LIST: u64 = 25;
const A_VARIABLE_LIST: u64 = 26;
const A_SUBRANGE_STRIDE: u64 = 27;
const A_SUBRANGE_STRIDE_EXPR: u64 = 28;
const A_SUBRANGE_EXPR_STRIDE: u64 = 29;
const A_SUBRANGE_EXPR_STRIDE_EXPR: u64 = 30;
const A_SUBRANGE_REF: u64 = 31;
const A_SUBRANGE_REF_STRIDE: u64 = 32;
const A_SUBRANGE_REF_STRIDE_EXPR: u64 = 33;
const A_VARIABLE_ARTIFICIAL: u64 = 34;
const A_VARIANT_PART: u64 = 35;
const A_VARIANT: u64 = 36;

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
    let mut out_info = Info {
        b: Vec::new(),
        ranges: Vec::new(),
        loc: Vec::new(),
        type_at: Vec::new(),
        code_base: u.code_base,
        types: &u.types,
    };
    out_info.unit(u, &mut strings);
    let Info {
        b: info,
        ranges,
        loc,
        ..
    } = out_info;
    let mut out = vec![
        (".debug_abbrev", abbrev_section()),
        (".debug_info", info),
        (".debug_line", line_section(u)),
    ];
    if !ranges.is_empty() {
        out.push((".debug_ranges", ranges));
    }
    if !loc.is_empty() {
        out.push((".debug_loc", loc));
    }
    out.push((".debug_aranges", aranges_section(u)));
    out.push((".debug_frame", frame_section(u)));
    out.push((".debug_str", strings.bytes));
    out
}

/// `.debug_info` (one compile unit) as it is written, with the
/// `.debug_ranges` its split routines and scopes need and the `.debug_loc`
/// its parameters' location lists need.
struct Info<'u> {
    b: Vec<u8>,
    ranges: Vec<u8>,
    loc: Vec<u8>,
    /// Each type's DIE, by its offset.
    type_at: Vec<u32>,
    code_base: u64,
    types: &'u [Type],
}

impl Info<'_> {
    fn ty(&self, id: TypeId) -> u32 {
        *self
            .type_at
            .get(id)
            .expect("a type refers only to types before it")
    }

    /// A range list of `ranges` (offsets from the compile unit's base
    /// address, `code_base`), and its offset in `.debug_ranges`.
    fn range_list(&mut self, ranges: &[(u64, u64)]) -> u32 {
        let at = self.ranges.len() as u32;
        for &(lo, hi) in ranges {
            u64le(&mut self.ranges, lo);
            u64le(&mut self.ranges, hi);
        }
        u64le(&mut self.ranges, 0);
        u64le(&mut self.ranges, 0);
        at
    }

    /// An array dimension's count or step: a constant, or an expression
    /// reading its word.
    fn bound(&mut self, d: &Bound) {
        match d {
            Bound::Count(n) => uleb(&mut self.b, *n),
            Bound::Word(p) => {
                let e = p.value();
                uleb(&mut self.b, e.len() as u64);
                self.b.extend_from_slice(&e);
            }
        }
    }

    fn unit(&mut self, u: &Unit, s: &mut Strings) {
        let b = &mut self.b;
        u32le(b, 0); // unit_length, patched
        u16le(b, 4); // version
        u32le(b, 0); // debug_abbrev_offset
        b.push(8); // address_size

        uleb(b, A_CU);
        u32le(b, s.add(&u.producer));
        u16le(b, DW_LANG_C99);
        u32le(b, s.add(&u.name));
        u32le(b, s.add(&u.comp_dir));
        u64le(b, u.code_base);
        u64le(b, u.code_len);
        u32le(b, 0); // stmt_list: the one line program

        // Types first, each after those it refers to: a reference is the
        // offset of a DIE already written.
        for t in &u.types {
            self.type_die(t, s);
        }
        for g in &u.globals {
            let ty = self.ty(g.ty);
            let b = &mut self.b;
            uleb(b, A_GLOBAL);
            u32le(b, s.add(&g.name));
            uleb(b, g.file as u64);
            uleb(b, g.line as u64);
            u32le(b, ty);
            let location = g.place.expr();
            uleb(b, location.len() as u64);
            b.extend_from_slice(&location);
        }
        for r in &u.routines {
            self.routine(r, s);
        }
        self.b.push(0); // the compile unit's children end
        close_length(&mut self.b, 0);
    }

    fn type_die(&mut self, t: &Type, s: &mut Strings) {
        match t {
            Type::Base {
                name,
                encoding,
                size,
            } => {
                let b = &mut self.b;
                self.type_at.push(b.len() as u32);
                uleb(b, A_BASE);
                u32le(b, s.add(name));
                b.push(*encoding);
                uleb(b, *size);
            }
            Type::Fixed {
                name,
                signed,
                size,
                scale,
            } => {
                let b = &mut self.b;
                let encoding = if *signed {
                    DW_ATE_SIGNED_FIXED
                } else {
                    DW_ATE_UNSIGNED_FIXED
                };
                let small = match scale {
                    Scale::Ratio(n, d) => {
                        let at = b.len() as u32;
                        uleb(b, A_SMALL);
                        uleb(b, *n);
                        uleb(b, *d);
                        Some(at)
                    }
                    _ => None,
                };
                self.type_at.push(b.len() as u32);
                let code = match scale {
                    Scale::Binary(_) => A_FIXED_BINARY,
                    Scale::Decimal(_) => A_FIXED_DECIMAL,
                    Scale::Ratio(..) => A_FIXED_SMALL,
                };
                uleb(b, code);
                u32le(b, s.add(name));
                b.push(encoding);
                uleb(b, *size);
                match scale {
                    Scale::Binary(k) | Scale::Decimal(k) => sleb(b, *k),
                    Scale::Ratio(..) => u32le(b, small.unwrap_or(0)),
                }
            }
            Type::Struct {
                name,
                size,
                members,
            } => {
                let refs: Vec<u32> = members.iter().map(|m| self.ty(m.ty)).collect();
                let b = &mut self.b;
                self.type_at.push(b.len() as u32);
                uleb(
                    b,
                    if members.is_empty() {
                        A_STRUCT_EMPTY
                    } else {
                        A_STRUCT
                    },
                );
                u32le(b, s.add(name));
                uleb(b, *size);
                if !members.is_empty() {
                    for (m, ty) in members.iter().zip(refs) {
                        uleb(b, A_MEMBER);
                        u32le(b, s.add(&m.name));
                        u32le(b, ty);
                        uleb(b, m.offset);
                    }
                    b.push(0);
                }
            }
            Type::Array {
                element,
                dims,
                strides,
            } => {
                let element = self.ty(*element);
                self.type_at.push(self.b.len() as u32);
                uleb(&mut self.b, A_ARRAY);
                u32le(&mut self.b, element);
                for (k, d) in dims.iter().enumerate() {
                    let stride = strides.get(k);
                    let code = match (d, stride) {
                        (Bound::Count(_), None) => A_SUBRANGE,
                        (Bound::Word(_), None) => A_SUBRANGE_EXPR,
                        (Bound::Count(_), Some(Bound::Count(_))) => A_SUBRANGE_STRIDE,
                        (Bound::Count(_), Some(Bound::Word(_))) => A_SUBRANGE_STRIDE_EXPR,
                        (Bound::Word(_), Some(Bound::Count(_))) => A_SUBRANGE_EXPR_STRIDE,
                        (Bound::Word(_), Some(Bound::Word(_))) => A_SUBRANGE_EXPR_STRIDE_EXPR,
                    };
                    uleb(&mut self.b, code);
                    self.bound(d);
                    if let Some(st) = stride {
                        self.bound(st);
                    }
                }
                self.b.push(0);
            }
            Type::Enum {
                name,
                size,
                members,
            } => {
                let b = &mut self.b;
                self.type_at.push(b.len() as u32);
                uleb(b, A_ENUM);
                u32le(b, s.add(name));
                uleb(b, *size);
                for (k, m) in members.iter().enumerate() {
                    uleb(b, A_ENUMERATOR);
                    u32le(b, s.add(m));
                    uleb(b, k as u64);
                }
                b.push(0);
            }
            // The structure holds the discriminant, then the variant part
            // naming it, with a variant per value, each holding its shape.
            // The discriminant is the structure's member, as GNAT writes
            // an Ada record's: Rust's enums have it inside the variant
            // part, which LLDB reads only in a Rust compile unit and
            // otherwise drops, discriminant and all (LN-1761).
            Type::Variant {
                name,
                size,
                discr,
                variants,
            } => {
                let discr_ty = self.ty(discr.ty);
                let refs: Vec<u32> = variants.iter().map(|(_, m)| self.ty(m.ty)).collect();
                let b = &mut self.b;
                self.type_at.push(b.len() as u32);
                uleb(b, A_STRUCT);
                u32le(b, s.add(name));
                uleb(b, *size);
                let discr_at = b.len() as u32;
                uleb(b, A_MEMBER);
                u32le(b, s.add(&discr.name));
                u32le(b, discr_ty);
                uleb(b, discr.offset);
                uleb(b, A_VARIANT_PART);
                u32le(b, discr_at);
                for ((value, m), ty) in variants.iter().zip(refs) {
                    uleb(b, A_VARIANT);
                    uleb(b, *value);
                    uleb(b, A_MEMBER);
                    u32le(b, s.add(&m.name));
                    u32le(b, ty);
                    uleb(b, m.offset);
                    b.push(0); // the variant's children end
                }
                b.push(0); // the variant part's
                b.push(0); // the structure's
            }
        }
    }

    /// A routine: a runtime routine by its name and code alone; a Lane
    /// routine with its declaration, its result's type, its code (one
    /// range, or a range list), its frame base (the CFA), its parameters
    /// and locals, and its scopes.
    fn routine(&mut self, r: &Routine, s: &mut Strings) {
        let Some(&(low, high)) = r.ranges.first() else {
            return;
        };
        if r.frame.is_none() {
            let b = &mut self.b;
            uleb(b, A_SUBPROGRAM_RUNTIME);
            u32le(b, s.add(&r.name));
            u64le(b, self.code_base + low);
            u64le(b, high - low);
            return;
        }
        let result = r.result.map(|t| self.ty(t));
        let list = (r.ranges.len() > 1).then(|| self.range_list(&r.ranges));
        let b = &mut self.b;
        uleb(
            b,
            match (list.is_some(), result.is_some()) {
                (false, false) => A_SUBPROGRAM,
                (false, true) => A_SUBPROGRAM_TYPED,
                (true, false) => A_SUBPROGRAM_RANGES,
                (true, true) => A_SUBPROGRAM_RANGES_TYPED,
            },
        );
        u32le(b, s.add(&r.name));
        uleb(b, r.file as u64);
        uleb(b, r.line as u64);
        if let Some(t) = result {
            u32le(b, t);
        }
        match list {
            Some(at) => u32le(b, at),
            None => {
                u64le(b, self.code_base + low);
                u64le(b, high - low);
            }
        }
        b.push(1); // frame base: one byte,
        b.push(DW_OP_CALL_FRAME_CFA);
        for v in &r.vars {
            self.variable(v, &r.ranges, s);
        }
        for sc in &r.scopes {
            self.scope(sc, s);
        }
        self.b.push(0);
    }

    /// A lexical block: its code (one range, or a range list), its locals,
    /// then the blocks inside it.
    fn scope(&mut self, sc: &Scope, s: &mut Strings) {
        match sc.ranges.as_slice() {
            [] => return,
            [(lo, hi)] => {
                uleb(&mut self.b, A_BLOCK);
                u64le(&mut self.b, self.code_base + lo);
                u64le(&mut self.b, hi - lo);
            }
            more => {
                let at = self.range_list(more);
                uleb(&mut self.b, A_BLOCK_RANGES);
                u32le(&mut self.b, at);
            }
        }
        for v in &sc.vars {
            self.variable(v, &sc.ranges, s);
        }
        for inner in &sc.scopes {
            self.scope(inner, s);
        }
        self.b.push(0);
    }

    /// A parameter or local of a scope whose code is `ranges`: where it is,
    /// as one expression, or, when it is somewhere else at first, as a
    /// location list over that code.
    fn variable(&mut self, v: &Variable, ranges: &[(u64, u64)], s: &mut Strings) {
        let ty = self.counted(v, s).unwrap_or_else(|| self.ty(v.ty));
        let list = v.entry.as_ref().map(|(until, before)| {
            let at = self.loc.len() as u32;
            let place = v.place.expr();
            let before = before.expr();
            let mut entry = |lo: u64, hi: u64, e: &[u8]| {
                if lo < hi {
                    u64le(&mut self.loc, lo);
                    u64le(&mut self.loc, hi);
                    u16le(&mut self.loc, e.len() as u16);
                    self.loc.extend_from_slice(e);
                }
            };
            for &(lo, hi) in ranges {
                entry(lo, hi.min(*until), &before);
                entry(lo.max(*until), hi, &place);
            }
            u64le(&mut self.loc, 0);
            u64le(&mut self.loc, 0);
            at
        });
        let b = &mut self.b;
        uleb(
            b,
            match (v.param, list.is_some()) {
                (true, false) => A_PARAM,
                (false, false) => A_VARIABLE,
                (true, true) => A_PARAM_LIST,
                (false, true) => A_VARIABLE_LIST,
            },
        );
        u32le(b, s.add(&v.name));
        uleb(b, v.file as u64);
        uleb(b, v.line as u64);
        u32le(b, ty);
        match list {
            Some(at) => u32le(b, at),
            None => {
                let location = v.place.expr();
                uleb(b, location.len() as u64);
                b.extend_from_slice(&location);
            }
        }
    }
}

impl Info<'_> {
    /// For a variable that is an array with a count known only when
    /// running (LN-1734): each such count as an artificial variable whose
    /// place is the count's word, then the array's type here, beside the
    /// variable, its `DW_AT_count` naming that variable, as Clang
    /// describes a C variable-length array (`__vla_expr0`). LLDB reads a
    /// count given so (by the variable's name, in the frame), where it
    /// takes the length of an expression for the count; gdb reads both.
    /// A step stays an expression. The type's offset, or `None` when the
    /// variable's type has no such count.
    fn counted(&mut self, v: &Variable, s: &mut Strings) -> Option<u32> {
        let Type::Array {
            element,
            dims,
            strides,
        } = self.types.get(v.ty)?
        else {
            return None;
        };
        if !dims.iter().any(|d| matches!(d, Bound::Word(_))) {
            return None;
        }
        let whole = |t: &Type, named: bool| {
            matches!(t, Type::Base { name, encoding, size: 8 }
                if *encoding == DW_ATE_SIGNED && (!named || name == "count_i"))
        };
        let count_ty = (self.types.iter().position(|t| whole(t, true)))
            .or_else(|| self.types.iter().position(|t| whole(t, false)))?;
        let count_ty = self.ty(count_ty);
        let words = dims.iter().filter(|d| matches!(d, Bound::Word(_))).count();
        let mut counts = Vec::new();
        for (k, d) in dims.iter().enumerate() {
            let Bound::Word(p) = d else {
                counts.push(None);
                continue;
            };
            let name = if words == 1 {
                format!("{}__length", v.name)
            } else {
                format!("{}__length_{k}", v.name)
            };
            counts.push(Some(self.b.len() as u32));
            let b = &mut self.b;
            uleb(b, A_VARIABLE_ARTIFICIAL);
            u32le(b, s.add(&name));
            u32le(b, count_ty);
            let location = p.expr();
            uleb(b, location.len() as u64);
            b.extend_from_slice(&location);
        }
        let element = self.ty(*element);
        let at = self.b.len() as u32;
        uleb(&mut self.b, A_ARRAY);
        u32le(&mut self.b, element);
        for (k, d) in dims.iter().enumerate() {
            let stride = strides.get(k);
            match (counts[k], stride) {
                (Some(var), st) => {
                    uleb(
                        &mut self.b,
                        match st {
                            None => A_SUBRANGE_REF,
                            Some(Bound::Count(_)) => A_SUBRANGE_REF_STRIDE,
                            Some(Bound::Word(_)) => A_SUBRANGE_REF_STRIDE_EXPR,
                        },
                    );
                    u32le(&mut self.b, var);
                }
                (None, st) => {
                    uleb(
                        &mut self.b,
                        match st {
                            None => A_SUBRANGE,
                            Some(Bound::Count(_)) => A_SUBRANGE_STRIDE,
                            Some(Bound::Word(_)) => A_SUBRANGE_STRIDE_EXPR,
                        },
                    );
                    self.bound(d);
                }
            }
            if let Some(st) = stride {
                self.bound(st);
            }
        }
        self.b.push(0);
        Some(at)
    }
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
const DW_CFA_DEF_CFA: u8 = 0x0c;
const DW_CFA_DEF_CFA_REGISTER: u8 = 0x0d;
const DW_CFA_DEF_CFA_OFFSET: u8 = 0x0e;

/// Call frame instructions, with where they apply from.
struct Cfi {
    b: Vec<u8>,
    at: u64,
}

impl Cfi {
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

    /// From here on, the rule is `to` where it was `from`.
    fn change(&mut self, from: &Cfa, to: &Cfa) {
        match (from.reg != to.reg, from.offset != to.offset) {
            (true, true) => self.def_cfa(to.reg, to.offset),
            (true, false) => {
                self.b.push(DW_CFA_DEF_CFA_REGISTER);
                uleb(&mut self.b, to.reg as u64);
            }
            (false, true) => {
                self.b.push(DW_CFA_DEF_CFA_OFFSET);
                uleb(&mut self.b, to.offset);
            }
            (false, false) => {}
        }
        for &(reg, n) in &to.saved {
            if !from.saved.contains(&(reg, n)) {
                self.offset(reg, n / 8);
            }
        }
        for &(reg, _) in &from.saved {
            if !to.saved.iter().any(|&(r, _)| r == reg) {
                self.b.push(DW_CFA_RESTORE | reg);
            }
        }
    }
}

/// `.debug_frame`: one CIE (on entry the CFA is rsp + 8 and the return
/// address is at CFA - 8), and an FDE for each stretch of `Unit::frames`,
/// its rule set from each offset where it changes. The entry point's FDE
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
    let mut cie = Cfi {
        b: Vec::new(),
        at: 0,
    };
    let entry = Cfa::entry();
    cie.def_cfa(entry.reg, entry.offset);
    cie.offset(REG_RA, 1);
    b.extend_from_slice(&cie.b);
    while !b.len().is_multiple_of(8) {
        b.push(0); // DW_CFA_nop
    }
    close_length(&mut b, 0);

    for f in &u.frames {
        if f.start >= f.end {
            continue;
        }
        let mut c = Cfi {
            b: Vec::new(),
            at: f.start,
        };
        if f.outermost {
            c.b.push(DW_CFA_UNDEFINED);
            uleb(&mut c.b, REG_RA as u64);
        }
        let mut now = Cfa::entry();
        for (at, rule) in &f.rows {
            if *rule == now || *at < f.start || *at >= f.end {
                continue;
            }
            c.to(*at);
            c.change(&now, rule);
            now = rule.clone();
        }
        let start = b.len();
        u32le(&mut b, 0); // length, patched
        u32le(&mut b, 0); // CIE_pointer: the CIE above
        u64le(&mut b, u.code_base + f.start);
        u64le(&mut b, f.end - f.start);
        b.extend_from_slice(&c.b);
        while !(b.len() - start).is_multiple_of(8) {
            b.push(0);
        }
        close_length(&mut b, start);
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
