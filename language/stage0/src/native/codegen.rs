//! Lane to x86-64: template code generation from the Lane IR.
//!
//! The program is lowered once (`ir/lower.rs`) and its IR compiled in one
//! pass: the same instructions the VM runs (`vm.rs`) and Taster measures.
//! The IR is stack code; read as triples (`ir::Program::operands`), each
//! statement's instruction is the root of a tree of the instructions that
//! give its operands, and a template is chosen for a whole tree, so a
//! value lives in rax, in a frame slot, or where it already is (a
//! variable's storage). Every name is a slot, every jump goes to an
//! instruction, and every decision the lowering made is read from the IR:
//! each run-time check's (kept, or left out with the ranges' proof,
//! R100), for-each copies, restart counters, the order of an `on`'s
//! compares, which parameters take views with steps of their own. Each
//! value's machine type is its static type's (`sc_of`, see `README.md` in
//! this folder), with the slot's declared name for what its unit implies.
//! Every operation is emitted from one fixed template, with its run-time
//! check, so the output can be read against the source line by line.
//!
//! Semantics follow the Lane VM (`vm.rs`). Where the VM would stop with a
//! type error (L1010, L1017) that is decided by types alone, nothing is
//! compiled: the checker reports it (L0834), or the build stops with the
//! VM's message, given by the typing rules of the operators (`types.rs`,
//! pure functions of types). Code that can never run, such as a check that can't fail, isn't
//! emitted (R100); every instruction is tagged with the source line or
//! the inserted code it belongs to, for `lane build --listing`
//! (`listing.rs`).
//!
//! Frame layout (rbp-based, rsp 16-byte aligned inside a function):
//! `[rbp + 16 + 8k]` incoming argument words, `[rbp - n]` locals and
//! temporaries, `[rsp + 8k]` outgoing argument words (at least 32 bytes,
//! which doubles as the shadow space for runtime calls). A scalar argument
//! is one word; an array argument is a pointer plus one word per
//! dimension (and, for a parameter that may be passed a block or a column
//! of a view, one step per dimension after them, `codegen/views.rs`); a
//! function with an array result takes the destination's address as its
//! last word. Scalar results return in rax.
//!
//! Records and nullable values live in memory (see `README.md`): they are
//! passed by address, and returned through a result slot like arrays.
//! Choices are scalars (the member's position). Named text types, the
//! text helpers, and collections are in `coll.rs`; views in `views.rs`.

use std::collections::HashMap;
use std::rc::Rc;

mod coll;
mod cover;
mod floats;
mod holes;
mod io;
mod oven;
mod patterns;
mod views;
mod wide;

use coll::{Source, CAPACITY, COUNT};
pub use cover::{CoverSpec, ObjectBranch};

use super::format_runtime::FormatRuntime;
use super::huge_runtime::HugeRuntime;
use super::io_runtime::IoRuntime;
use super::listing::{self, Item as Ins, Omitted, Tracer, What};
use super::pe::Image;
use super::regex_runtime::RegexRuntime;
use super::runtime::{encode_record, placeholder, Runtime, STACK_BYTES};
use super::target::Target;
use super::wide_runtime::WideRuntime;
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Shift, Symbol, Width};
use crate::ast::*;
use crate::builtins::Method;
use crate::collections::SortKey;
use crate::diag::{render_human, Diagnostic};
use crate::ir::{self, Decision, Op, PStep, Program as Ir, Slot, SlotInfo};
use crate::names::{self, CollKind};
use crate::semantics::Fault;
use crate::span::Span;
use crate::taster::CheckKind;
use crate::types::{self, Operand, Type};
use crate::value::{mask, Value};

mod debuginfo;
pub mod export;
mod places;
mod stmts;

use places::{LenBase, PathTy, Reached, Recv, ViewBase};
use stmts::IInit;

/// An instruction of the IR that gives a value: the root of the tree of
/// the instructions that give its operands.
type X = u32;

use Reg::*;
use Width::*;

/// Room for Windows (kernel32 and below) on top of the computed stack.
const OS_STACK_BYTES: u64 = 0x4_0000;
/// Largest stack frame or array the back end accepts.
const MAX_OBJECT: u64 = 0x6000_0000;

// ---------------------------------------------------------------------------
// Static types
// ---------------------------------------------------------------------------

/// A scalar's machine type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Sc {
    /// 64-bit signed whole number.
    Int,
    /// A float (R116): the 64 bits of a binary64 value, moved through the
    /// general registers like a whole number and computed in `xmm0` and
    /// `xmm1` with SSE2 scalar instructions.
    Float,
    /// A binary32 float (LN-620): in a register, the binary64 value equal
    /// to it (every binary32 value is one), so it is shown, compared and
    /// rounded to a whole number as `Float` is; computed with the SSE
    /// single-precision instructions, its operands narrowed exactly
    /// (`cvtsd2ss`) and its result widened exactly (`cvtss2sd`). In
    /// memory (an element, a field, a collection's item) it takes 4 bytes,
    /// its binary32 bits, as a C `float` does (LN-988): narrowed when
    /// stored and widened when loaded, both exact.
    Float32,
    /// One byte.
    Char,
    /// One byte, 0 or 1.
    Bool,
    /// An exact-width bit pattern. Width 0 is a literal that takes the
    /// width of where it is used (as in the VM).
    Bits(u8),
    /// A member of choice number `.0` (R80): the member's position; 4 bytes
    /// in memory.
    Choice(u16),
    /// A value kept in memory, a record or a nullable value: its entry in
    /// `Cg::aggs`, and its size in bytes. Never held in a register.
    Agg(u16, u32),
}

impl Sc {
    /// Bytes per array element.
    fn size(self) -> u32 {
        match self {
            Sc::Int | Sc::Float | Sc::Bits(0) => 8,
            Sc::Float32 => 4,
            Sc::Char | Sc::Bool => 1,
            Sc::Bits(w) => w as u32 / 8,
            Sc::Choice(_) => 4,
            Sc::Agg(_, size) => size,
        }
    }

    fn is_agg(self) -> bool {
        matches!(self, Sc::Agg(..))
    }

    /// What the typing rules (`types.rs`) see for a value of this type,
    /// with a bit-pattern literal's value. A value kept in memory is
    /// compared and stored by code of its own, never by the rules: it is
    /// `null` to them, which they let through.
    fn operand(self, lit: Option<u64>) -> Operand {
        match self {
            Sc::Int => Operand::Whole,
            Sc::Float => Operand::Float,
            Sc::Float32 => Operand::Float32,
            Sc::Char => Operand::Character,
            Sc::Bool => Operand::Flag,
            Sc::Bits(width) => Operand::Bits {
                width,
                literal: lit,
            },
            Sc::Choice(_) => Operand::Choice,
            Sc::Agg(..) => Operand::Null,
        }
    }

    /// The type of a single value the rules give.
    fn of(o: Operand) -> Option<Sc> {
        match o {
            Operand::Whole => Some(Sc::Int),
            Operand::Float => Some(Sc::Float),
            Operand::Float32 => Some(Sc::Float32),
            Operand::Character => Some(Sc::Char),
            Operand::Flag => Some(Sc::Bool),
            Operand::Bits { width, .. } => Some(Sc::Bits(width)),
            _ => None,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Sc::Agg(..) => "record",
            other => other.operand(None).kind(),
        }
    }

    fn describe(self) -> String {
        match self {
            Sc::Bits(0) => "bit-pattern literal".into(),
            Sc::Bits(w) => format!("bits{w} pattern"),
            Sc::Agg(..) => "record or nullable value".into(),
            other => other.kind().into(),
        }
    }
}

/// An array dimension: known when compiling, or carried by a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dim {
    Fixed(u64),
    Dynamic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Ty {
    S(Sc),
    A(Sc, Vec<Dim>),
    /// A collection, with its capacity if known when compiling (a
    /// parameter takes any capacity; a result has its own).
    C(CollTy, Option<u64>),
}

/// What a collection holds (R92, R95): its kind, its items (a map: its
/// keys), and a map's values. Named text items are `AggKind::Text`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CollTy {
    kind: CollKind,
    item: Sc,
    /// A map's values (unused for a queue or set).
    value: Sc,
    /// A set's own order (R103): 0 for the default (R88), otherwise one
    /// more than its position in `Codegen::orders`. Part of the type, so
    /// sets with different orders never share code or storage.
    order: u16,
}

impl Ty {
    fn describe(&self) -> String {
        match self {
            Ty::S(s) => s.describe(),
            Ty::A(e, dims) => {
                let d: Vec<String> = dims
                    .iter()
                    .map(|d| match d {
                        Dim::Fixed(n) => n.to_string(),
                        Dim::Dynamic => String::new(),
                    })
                    .collect();
                format!("{}[{}]", e.describe(), d.join("]["))
            }
            Ty::C(c, _) => c.kind.word().to_string(),
        }
    }
}

/// What a name says about its value's type.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Implied {
    Sc(Sc),
    Text,
    /// A named text type of this many characters (R95): an array of them.
    Named(u32),
    /// A collection (R92).
    Coll(CollTy),
}

/// What a plain unit (not a record, choice, or nullable) says.
fn plain_unit(unit: &str, widths: &crate::floats::Widths) -> Option<Implied> {
    Some(match unit {
        "flag" => Implied::Sc(Sc::Bool),
        "character" => Implied::Sc(Sc::Char),
        "text" => Implied::Text,
        // A byte (raw data, LN-246) is held as an 8-bit pattern.
        "bits8" | "byte" => Implied::Sc(Sc::Bits(8)),
        "bits16" => Implied::Sc(Sc::Bits(16)),
        "bits32" => Implied::Sc(Sc::Bits(32)),
        "bits64" => Implied::Sc(Sc::Bits(64)),
        // A fixed-point value is its stored whole number (LN-108).
        u if u.ends_with("_i") || u.ends_with("_q") => Implied::Sc(Sc::Int),
        // LN-620: binary32 where the unit's recipe says `float 32`.
        u if u.ends_with("_f") => match widths.of_unit(u) {
            Some(crate::floats::Width::B32) => Implied::Sc(Sc::Float32),
            _ => Implied::Sc(Sc::Float),
        },
        // Bounded fractions are not built yet (LN-066): every engine holds
        // an `_r` value as a whole number, as the VM does (LN-382).
        u if u.ends_with("_r") => Implied::Sc(Sc::Int),
        _ => return None,
    })
}

/// A field of a record, laid out.
#[derive(Clone, Debug)]
struct FieldInfo {
    norm: String,
    elem: Sc,
    /// Array sizes; empty for a single value.
    dims: Vec<u64>,
    /// Bytes from the start of the record.
    offset: u32,
    /// Text's capacity (LN-195, R95): the field's element is text kept as
    /// one value, and values are fitted to it.
    named: Option<u32>,
    /// A collection (an outcome's payload, LN-1105), with its capacity:
    /// its block (`coll.rs`) is the field's words, `dims`.
    coll: Option<(CollTy, u64)>,
}

/// A type kept in memory.
#[derive(Clone, Debug)]
enum AggKind {
    /// Fields in declaration order, and the name as declared (for printing).
    Record {
        text: String,
        fields: Vec<FieldInfo>,
    },
    /// The value (of this type) at offset 0, then a presence byte (1 when
    /// present). A null value is all zero bytes.
    Nullable(Sc),
    /// A named text type's characters (R95), as one value: the item of a
    /// collection, or what a nullable named text holds. Elsewhere a named
    /// text is an array of characters.
    Text(u32),
    /// A whole number beyond 64 bits, of this width (LN-1403, LN-1940):
    /// its words, least significant first (`codegen/wide.rs`).
    Wide(crate::types::Width),
}

#[derive(Clone, Debug)]
struct AggInfo {
    kind: AggKind,
    align: u32,
}

/// What an expression is, before it is evaluated.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A value in rax (a nullable scalar known to be present counts, read
    /// from memory).
    Scalar,
    Array,
    /// A record or nullable value in memory, of this type.
    Obj(Sc),
    /// The `null` literal.
    Null,
    /// A collection in memory.
    Coll(CollTy),
}

/// A writable place inside a record or an array field.
enum Place {
    Elem(ABase, Sc),
    Arr(ArrRef),
}

// ---------------------------------------------------------------------------
// Storage
// ---------------------------------------------------------------------------

/// Where a value lives.
#[derive(Clone, Copy, Debug)]
enum Loc {
    /// `[rbp + offset]`.
    Frame(i32),
    /// Static memory (`.bss`, `.rdata`).
    Sym(Symbol, i32),
    /// A register: the home of a scalar local (`stmts.rs`, `homes`), which
    /// has no address. Only `Cg::load_loc` and `Cg::store_loc` reach it.
    Reg(Reg),
}

impl Loc {
    fn mem(self, extra: i32) -> Mem {
        match self {
            Loc::Frame(o) => Mem::Base(Rbp, o + extra),
            Loc::Sym(s, a) => Mem::Symbol(s, a + extra),
            Loc::Reg(r) => unreachable!("a value held in {r:?} has no address"),
        }
    }

    fn plus(self, extra: i32) -> Loc {
        match self {
            Loc::Frame(o) => Loc::Frame(o + extra),
            Loc::Sym(s, a) => Loc::Sym(s, a + extra),
            Loc::Reg(r) => unreachable!("a value held in {r:?} has no address"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum ABase {
    /// The elements start at this location.
    At(Loc),
    /// This 8-byte slot holds the elements' address.
    Via(Loc),
}

#[derive(Clone, Copy, Debug)]
enum DimV {
    K(u64),
    /// This 8-byte slot holds the length.
    At(Loc),
}

/// An array at run time: where its elements are, and its dimensions.
#[derive(Clone, Debug)]
struct ArrRef {
    base: ABase,
    elem: Sc,
    dims: Vec<DimV>,
    /// Bytes from one position to the next in each dimension, for an
    /// array not laid out row after row: a view's block or column, or a
    /// parameter that may be passed one (R84). `None`: the natural layout,
    /// where a dimension's step is the product of the dimensions after it
    /// times the element's size.
    steps: Option<Vec<DimV>>,
    /// Text (LN-195): its capacity. Its characters in use are the array
    /// (the first dimension is the length), and, where it is stored, its
    /// length is the 8 bytes before its characters. `None`: a plain array.
    text: Option<DimV>,
}

impl ArrRef {
    /// The rows `n` dimensions in, starting at `base`: their dimensions
    /// and steps.
    fn rows(&self, n: usize, base: ABase) -> ArrRef {
        ArrRef {
            base,
            elem: self.elem,
            dims: self.dims[n..].to_vec(),
            steps: self.steps.as_ref().map(|s| s[n..].to_vec()),
            text: None,
        }
    }

    fn ty(&self) -> Ty {
        Ty::A(
            self.elem,
            self.dims
                .iter()
                .map(|d| match d {
                    DimV::K(n) => Dim::Fixed(*n),
                    DimV::At(_) => Dim::Dynamic,
                })
                .collect(),
        )
    }

    fn fixed_dims(&self) -> Option<Vec<u64>> {
        self.dims
            .iter()
            .map(|d| match d {
                DimV::K(n) => Some(*n),
                DimV::At(_) => None,
            })
            .collect()
    }
}

/// The element of an array literal: a text literal's characters, or the
/// bytes of one passed where bytes are held (LN-405).
fn const_elem(items: &[Value]) -> Sc {
    match items.first() {
        Some(Value::Bits { .. }) => Sc::Bits(8),
        _ => Sc::Char,
    }
}

/// The bytes of an array literal (`const_elem`).
fn const_bytes(items: &[Value]) -> Vec<u8> {
    items
        .iter()
        .map(|v| match v {
            Value::Char(c) => *c,
            Value::Bits { value, .. } => *value as u8,
            _ => b'?',
        })
        .collect()
}

/// The SSE register that widens and narrows a binary32 float as it is
/// loaded and stored (LN-988); the float templates use `xmm0` and `xmm1`.
const SCRATCH_XMM: super::x86::Xmm = super::x86::Xmm(2);

/// A record or nullable value in memory.
#[derive(Clone, Copy, Debug)]
struct ObjRef {
    base: ABase,
    sc: Sc,
}

/// A collection in memory (see `coll.rs` for the layout).
#[derive(Clone, Copy, Debug)]
struct CollRef {
    base: ABase,
    ty: CollTy,
    /// The capacity, if known when compiling (not for a parameter).
    cap: Option<u64>,
}

#[derive(Clone, Debug)]
enum Var {
    /// In an 8-byte slot (never `Sc::Agg`).
    Scalar(Sc, Loc),
    Array(ArrRef),
    Obj(ObjRef),
    Coll(CollRef),
}

#[derive(Clone, Debug)]
struct VarInfo {
    var: Var,
    global: bool,
    /// For whole-number constants with a literal value (array sizes).
    konst: Option<i128>,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

enum CErr {
    /// The program can't be compiled by the native back end.
    Compile(Diagnostic),
    /// A length or size known when compiling doesn't fit (L1011, L0620,
    /// L1009 for a literal): the VM stops here whenever it gets here, so
    /// the native program does too, and nothing after it in the block is
    /// compiled.
    Trap(Diagnostic),
}

type CR<T> = Result<T, CErr>;

fn unsupported(span: Span, msg: impl Into<String>) -> CErr {
    CErr::Compile(
        Diagnostic::error("L0701", span, msg).with_help(
            "`lane run` runs every stage 0 program; the native back end covers a subset",
        ),
    )
}

/// An error decided when compiling: the VM would stop here with it every
/// time it gets here.
fn trap(code: &'static str, span: Span, msg: impl Into<String>) -> CErr {
    type_error(Diagnostic::error(code, span, msg))
}

/// A type error (L1010, L1017, L1012) is never compiled into a stop, code
/// with no other path (R100): the checker reports the ones it can be sure
/// of (L0834), and any other is a build error here. Any other error
/// decided when compiling is a compiled stop (`CErr::Trap`).
fn type_error(d: Diagnostic) -> CErr {
    if !matches!(d.code, "L1010" | "L1017" | "L1012") {
        return CErr::Trap(d);
    }
    CErr::Compile(d.with_help(
        "`lane run` stops here with this error every time it gets here; the native back end \
         doesn't compile a statement that can only stop (R100)",
    ))
}

/// Turn a compiled stop into `Some(diagnostic)` for the caller to emit.
fn trapped<T>(r: CR<T>) -> CR<Option<Diagnostic>> {
    match r {
        Ok(_) => Ok(None),
        Err(CErr::Trap(d)) => Ok(Some(d)),
        Err(e) => Err(e),
    }
}

fn ph(kind: char, arg: u8) -> String {
    placeholder(kind, arg)
}

// ---------------------------------------------------------------------------
// Compiler state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Pending,
    Compiling,
    Done,
}

struct FnEntry<'p> {
    /// The function in the IR.
    info: &'p ir::FuncInfo,
    label: Label,
    status: Status,
    params: Vec<Ty>,
    /// Known once compiled; `None` for procedures.
    result: Option<Ty>,
    /// A one-dimensional array result whose `return`s differ in length
    /// (LN-452): `result` has a length known only when running, which
    /// the function gives in rax, and the caller keeps room for this many.
    result_cap: Option<u64>,
    has_contracts: bool,
    /// Bytes of stack this function needs, including its callees. For a
    /// recursive routine, its whole cycle at its stated depth (R5,
    /// LN-065): set once every routine of the cycle is compiled.
    stack: u64,
    /// Its own frame (return address, saved rbp, locals, outgoing
    /// arguments), and the most its callees outside its cycle need: the
    /// parts of a recursive routine's stack.
    frame: u64,
    outside: u64,
    /// The result a recursive call took while the routine was still being
    /// compiled, from its name and static type, checked once it is.
    predicted: Option<Ty>,
    /// For each parameter: may it be passed a view laid out with steps of
    /// its own (a block or a column, R84)? Such a parameter takes a step
    /// per dimension after its lengths (`views.rs`).
    strided: Vec<bool>,
}

/// A register move before calling a failure routine.
#[derive(Clone, Copy)]
enum Pre {
    Load(Reg, Loc),
    Mov(Reg, Reg),
    /// The address of a second failure record (`fail_bounds`' message for
    /// an empty array).
    Record(Reg, Symbol),
    /// The fixed-point value in rax (LN-108) at delta 1/N, formatted as its
    /// exact decimal: rdx = the text, r8 = its length.
    Fixed(u64),
    /// The 128-bit number whose address is in this slot (LN-1403), as its
    /// decimal text: rdx = the text, r8 = its length.
    Wide(Loc),
    /// The 256-bit number whose address is in this slot (LN-1940), as its
    /// decimal text: rdx = the text, r8 = its length.
    Huge(Loc),
    /// The 128-bit fixed-point value whose address is in this slot, at
    /// delta 1/N (LN-1573), as its exact decimal: rdx, r8 as above.
    WideFixed(Loc, u64),
}

struct Stub {
    label: Label,
    record: Symbol,
    routine: Label,
    pre: Vec<Pre>,
    /// The check's diagnostic code and position, for the listing.
    code: &'static str,
    span: Span,
    /// Where the code was when the check asked for it (for the debug
    /// information's scopes).
    site: usize,
    /// Under `lane taste --native`: the checks it counts as passed.
    cover: Option<cover::StubCover>,
}

/// Per-function compilation state.
#[derive(Default)]
struct FnState<'p> {
    name: String,
    frame: u64,
    out_words: u32,
    /// The values of the function's local slots, once declared.
    vars: HashMap<u32, VarInfo>,
    /// The function's local slots.
    locals: &'p [SlotInfo],
    /// Its first instruction, and each instruction's operands from there.
    start: u32,
    args: Rc<Vec<Vec<u32>>>,
    /// The label of each instruction a jump goes to, and how far labels
    /// are bound.
    labels: HashMap<u32, Label>,
    targets: std::collections::BTreeSet<u32>,
    bound: u32,
    stubs: Vec<Stub>,
    /// Compiling module-level declarations: they go to static memory.
    is_init: bool,
    /// Compiling the main procedure, which nothing calls (L0640): its
    /// locals go to static memory too (LN-1125), and its frame holds only
    /// what its calls pass.
    static_frame: bool,
    result: Option<Ty>,
    /// `FnEntry::result_cap`, while the function compiles.
    result_cap: Option<u64>,
    result_name: Option<String>,
    /// The local slot of the result as `ensures` names it.
    result_local: Option<u32>,
    /// A record or nullable result, from the function's name.
    result_agg: Option<Sc>,
    /// A text result's capacity (LN-195): its characters go to the
    /// caller's storage and their count comes back in rax, as an array
    /// whose `return`s differ in length does (LN-452).
    result_text: Option<Option<u64>>,
    result_slot: Option<Loc>,
    /// Slot holding the destination address of an array, record, or
    /// nullable result.
    hidden: Option<Loc>,
    call_line: Option<Loc>,
    has_ensures: bool,
    /// One past the last instruction being compiled.
    end: u32,
    /// The next omission (`ir::Program::omitted`) to record.
    omit_next: usize,
    /// The tag an arm's condition replaced, while it compiles.
    arm_tag: Option<u32>,
    /// The slot of the collection a for-each tests, for its item.
    each_slot: Option<Loc>,
    callee_stack: u64,
    /// The cycle of a recursive routine (R5, LN-065), whose calls inside
    /// it count in the cycle's stack, not in `callee_stack`.
    cycle: Option<u32>,
    /// After `RecursionEnter`: the frame slots holding the measures this
    /// call replaced as its cycle's, and the cycle's state in static
    /// memory (calls running, then the innermost measures), put back by
    /// every return (`epilogue`).
    recursion: Option<(Loc, Symbol)>,
    /// The local slots held in registers, and their registers (`homes`).
    homes: HashMap<u32, Reg>,
    /// Each home register, and the frame slot keeping its caller's value.
    saved: Vec<(Reg, Loc)>,
    /// A condition compiled as a compare and a jump (13.1a, rule 4): its
    /// instruction, the jump's target, and whether it jumps when true.
    fuse: Option<(X, Label, bool)>,
    /// That jump, for the compare about to be emitted.
    fuse_now: Option<(Label, bool)>,
    /// Whether the compare took the jump.
    fused: bool,
    /// For `--debug-info` (LN-1586), and recorded either way, since they
    /// change no code: where the prologue's `push rbp` and `mov rbp, rsp`
    /// end, where the home registers' saves end, and where each
    /// epilogue's `pop rbp` and `ret` end.
    dbg_frame: (usize, usize, usize),
    dbg_epilogues: Vec<(usize, usize)>,
    /// Where the code of each instruction compiled as a root starts (its
    /// first offset), by instruction: where a local's scope starts and
    /// ends (LN-1615).
    dbg_reached: Vec<(u32, usize)>,
    /// Each failure path: where it starts and ends, and where the check
    /// that jumps to it is (a local is in scope there if it is at the
    /// check).
    dbg_stubs: Vec<(usize, usize, usize)>,
    /// Each parameter the prologue loads into a register: its slot, where
    /// the load ends, and its argument word.
    dbg_loads: Vec<(u32, usize, i32)>,
    /// Where the routine's code starts (its prologue), and the frame
    /// size's field in it, which `finish_frame` patches.
    code: usize,
    frame_patch: usize,
}

impl FnState<'_> {
    /// The routine's code moved (`Asm::end_routine`): each offset it
    /// recorded, where `to` puts it.
    fn moved(&mut self, to: &dyn Fn(usize) -> usize) {
        self.code = to(self.code);
        self.frame_patch = to(self.frame_patch);
        let (a, b, c) = self.dbg_frame;
        self.dbg_frame = (to(a), to(b), to(c));
        for e in &mut self.dbg_epilogues {
            *e = (to(e.0), to(e.1));
        }
        for r in &mut self.dbg_reached {
            r.1 = to(r.1);
        }
        for s in &mut self.dbg_stubs {
            *s = (to(s.0), to(s.1), to(s.2));
        }
        for l in &mut self.dbg_loads {
            l.1 = to(l.1);
        }
        for s in &mut self.stubs {
            s.site = to(s.site);
        }
    }
}

/// A scalar in rax, with its type, and its value if it is a bit-pattern
/// literal.
#[derive(Clone, Copy)]
struct Val {
    sc: Sc,
    lit: Option<u64>,
}

impl Val {
    fn of(sc: Sc) -> Val {
        Val { sc, lit: None }
    }
}

/// An evaluated argument of a built-in.
enum Arg {
    S(Val, Loc),
    A,
}

impl Arg {
    fn kind(&self) -> &'static str {
        match self {
            Arg::S(v, _) => v.sc.kind(),
            Arg::A => "array",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StoreMode {
    /// `x := value;` (exact length).
    Assign,
    /// `variable x[n] := value;` (exact length).
    Declare,
}

struct Cg<'p> {
    /// The main procedure, by its index in the IR's functions, once known:
    /// its locals are static memory (LN-1125).
    entry: Option<usize>,
    /// Oven, the kernel, when the program is a test program's scenario
    /// driving a program with tasks (LN-511, `oven.rs`).
    kernel: Option<oven::Oven>,
    /// Each cycle's state in static memory, once a routine of it enters
    /// (`RecursionEnter`): calls running, then the innermost measure.
    cycle_state: HashMap<u32, Symbol>,
    /// The binary32 units (LN-620).
    widths: crate::floats::Widths,
    a: Asm,
    img: Image,
    rt: Runtime,
    target: Target,
    /// The process built-ins' routines (`io.rs`), emitted only if used.
    io: IoRuntime,
    /// The routines of named formats in holes (`holes.rs`), emitted only
    /// if used.
    fmt: FormatRuntime,
    /// The routines of 128-bit whole numbers (LN-1403), emitted only if
    /// used.
    wide: WideRuntime,
    /// The routines for 256-bit whole numbers (LN-1940).
    huge: HugeRuntime,
    /// The routines of patterns (LN-476), emitted only if used.
    regex: RegexRuntime,
    /// The machine type of a 128-bit whole number, once used.
    wide_types: Vec<(crate::types::Width, Sc)>,
    /// (path, text) of each source file, numbered as spans number them,
    /// for error reports.
    files: Vec<(String, String)>,
    funcs: Vec<FnEntry<'p>>,
    /// Module-level values, by slot.
    globals: HashMap<u32, VarInfo>,
    /// The program, lowered: what is compiled.
    ir: &'p Ir,
    f: FnState<'p>,
    records: HashMap<Vec<u8>, Symbol>,
    strings: HashMap<Vec<u8>, Symbol>,
    /// Records and nullable types, laid out when first used.
    aggs: Vec<AggInfo>,
    record_decls: HashMap<String, &'p ir::RecordType>,
    record_types: HashMap<String, Sc>,
    nullable_types: HashMap<Sc, Sc>,
    /// Records being laid out (a record can't contain itself).
    laying_out: Vec<String>,
    /// Each choice's member names, as declared.
    choices: Vec<Vec<String>>,
    choice_ids: HashMap<String, u16>,
    /// Choice member: (choice, position).
    members: HashMap<String, (u16, u32)>,
    /// Named text types (R95) and their sizes.
    text_types: HashMap<String, u32>,
    /// The `AggKind::Text` type of each size.
    text_aggs: HashMap<u32, Sc>,
    /// Comparison and search routines for set items and map keys, emitted
    /// after the program (see `coll.rs`).
    routines: HashMap<(bool, Sc, u16), Label>,
    pending_routines: Vec<(Label, bool, Sc, u16)>,
    /// The orders sets declare (R103), numbered from 1 by `CollTy::order`.
    orders: Vec<Rc<[SortKey]>>,
    /// Module-level initialization always stops with an error.
    init_traps: bool,
    /// Tags tracing each instruction to its source, for the listing.
    tracer: Tracer,
    /// The listing section being compiled into.
    section: u32,
    /// Failure paths, by label: (label, code, position).
    stub_labels: Vec<(Label, &'static str, Span)>,
    /// The sites of the instruction checks, as the IR decided them, by
    /// instruction: where each starts in `ir.sites`.
    sites: HashMap<u32, usize>,
    /// Module-level constants given by a literal, and the literal's bits
    /// (13.1a, rule 3).
    literals: HashMap<u32, i64>,
    /// What `--debug-info` describes (LN-1586), recorded while compiling
    /// whether or not it is asked for: it never changes the code.
    dbg: debuginfo::Record,
    /// For each routine begun and not yet ended, outermost first: how
    /// many statements `dbg` held when it began and before its own (after
    /// those of the routines compiled inside it, which moved before it),
    /// and how many routines when it began.
    routine_marks: Vec<(usize, usize, usize)>,
    /// `lane taste --native` (`cover.rs`): the probes' counters. `None`
    /// in every other build, whose code is then the same as without it.
    cover: Option<cover::Cover>,
}

/// A compiled program.
pub struct Output {
    pub exe: Vec<u8>,
    pub stack_bytes: u64,
    pub code_bytes: usize,
    pub functions: usize,
    /// What `lane build --listing` needs (always recorded; the code is the
    /// same with or without a listing).
    pub listing: listing::Input,
    /// Each statement compiled: where its code starts (an offset in the
    /// code), and its position (for tests of the debug information).
    #[cfg_attr(not(test), allow(dead_code))]
    pub statements: Vec<(usize, Span)>,
    /// The separate debug file `--debug-info` writes beside the executable
    /// (LN-1610): a PDB on Windows, a `.debug` file on Linux.
    pub debug_file: Option<Vec<u8>>,
    /// For `lane taste --native`: where the executable's coverage
    /// counters are in the file it writes (`cover.rs`).
    pub cover: Option<cover::Layout>,
}

/// What `lane build --debug-info` needs beyond the program (LN-1586).
pub struct DebugOptions {
    /// The delta of each fixed-point name, read from the checked program
    /// (the IR keeps none: with `--ir`, fixed-point values are described
    /// as their stored whole numbers).
    pub dens: crate::debug::values::Dens,
    /// The folder the build runs in: the compile unit's `DW_AT_comp_dir`,
    /// which relative source paths are taken from.
    pub comp_dir: String,
    /// Where the debug information goes (LN-1610).
    pub place: DebugPlace,
}

/// Where `--debug-info` puts the debug information (LN-1610).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugPlace {
    /// `--debug-info=embedded`: DWARF in the executable, after every
    /// loaded byte, for tools that read it only there.
    Embedded,
    /// `--debug-info`: in a file of its own beside the executable, which
    /// the executable names by `name` (no folder): a PDB on Windows, a
    /// `.debug` file of DWARF on Linux.
    Separate { name: String },
}

impl DebugOptions {
    /// Source file `p` as the debug information names it: from
    /// `comp_dir` when it is relative.
    pub fn path(&self, p: &str) -> String {
        let path = std::path::Path::new(p);
        if path.is_absolute() || self.comp_dir.is_empty() {
            p.to_string()
        } else {
            std::path::Path::new(&self.comp_dir)
                .join(path)
                .display()
                .to_string()
        }
    }
}

/// Compile `program` into a Windows x86-64 executable that starts at the
/// procedure `entry`. `file` and `source` are used for error messages,
/// which the executable prints exactly as `lane run` would.
#[cfg(test)]
pub fn build(
    program: &Program,
    entry: &str,
    file: &str,
    source: &str,
) -> Result<Output, Diagnostic> {
    build_files(program, entry, vec![(file.to_string(), source.to_string())])
}

/// `build`, for a program loaded from several files (modules, R43):
/// `files[n]` is the (path, text) of the file whose spans have `file` n.
#[cfg(test)]
pub fn build_files(
    program: &Program,
    entry: &str,
    files: Vec<(String, String)>,
) -> Result<Output, Diagnostic> {
    build_files_for(program, entry, files, Target::WindowsX64)
}

/// `build_files`, for a chosen target (`target.rs`).
pub fn build_files_for(
    program: &Program,
    entry: &str,
    files: Vec<(String, String)>,
    target: Target,
) -> Result<Output, Diagnostic> {
    build_files_debug(program, entry, files, target, None)
}

/// `build_files_for`, with debug information when `debug` is given
/// (`--debug-info`, LN-1586): the same code and data, and DWARF sections
/// that are never loaded.
pub fn build_files_debug(
    program: &Program,
    entry: &str,
    files: Vec<(String, String)>,
    target: Target,
    debug: Option<&DebugOptions>,
) -> Result<Output, Diagnostic> {
    // The IR every engine shares; `--audit-checks` audits the VM, and
    // native code leaves out what the ranges proved, audited or not.
    let lowered = ir::lower(program);
    // Where a program may start, as every engine checks it (R37), and
    // the exit code of each member of its status (R122).
    let start = crate::start::find(program, entry)
        .map(|ef| (ef.name.norm.clone(), crate::start::exit_codes(program, ef)));
    build_ir_debug(&lowered, start, entry, files, target, debug)
}

/// Compile the Lane IR `ir` (lowered, or read back from its text,
/// LN-1129) into an executable for `target` that starts at its main
/// procedure: `start` is its lowercased name and the exit codes of its
/// status, or why it can't start there. `entry` is the name as given.
#[cfg(test)]
pub fn build_ir(
    ir: &Ir,
    start: Result<(String, Option<Vec<u8>>), Diagnostic>,
    entry: &str,
    files: Vec<(String, String)>,
    target: Target,
) -> Result<Output, Diagnostic> {
    build_ir_debug(ir, start, entry, files, target, None)
}

/// `build_ir`, with debug information when `debug` is given (LN-1586).
pub fn build_ir_debug(
    ir: &Ir,
    start: Result<(String, Option<Vec<u8>>), Diagnostic>,
    entry: &str,
    files: Vec<(String, String)>,
    target: Target,
    debug: Option<&DebugOptions>,
) -> Result<Output, Diagnostic> {
    build_ir_with(ir, start, entry, files, target, debug, None, None)
}

/// Compile the IR `ir`, lowered with Taster's probes (`ir::lower_covered`),
/// into an executable that counts them and writes the counts to
/// `spec.counts_path` as it ends (`lane taste --native`, LN-2390): the
/// program's output and exit status are those of the program without
/// them. The output's `cover` says how to read the counts back.
pub fn build_covered(
    ir: &Ir,
    start: Result<(String, Option<Vec<u8>>), Diagnostic>,
    entry: &str,
    files: Vec<(String, String)>,
    target: Target,
    spec: &CoverSpec,
) -> Result<Output, Diagnostic> {
    build_ir_with(ir, start, entry, files, target, None, None, Some(spec))
}

/// Compile a test program whose scenario `entry` drives `system`, a
/// program with tasks (LN-1265), with Oven, Lane's kernel, in logical
/// time (LN-511, `native/kernel`): the executable writes what `lane run`
/// does. Only the tests call it; `lane build` calls `build_tasks_with`.
#[cfg(test)]
pub fn build_tasks(
    program: &Program,
    system: &crate::tasks::System,
    entry: &str,
    files: Vec<(String, String)>,
    target: Target,
    debug: Option<&DebugOptions>,
) -> Result<Output, Diagnostic> {
    build_tasks_with(program, system, entry, files, target, debug, false)
}

/// `build_tasks`, in real time when `real_time` (LN-2248): the host's
/// clock paces the instants and measures each job against its budget.
pub fn build_tasks_with(
    program: &Program,
    system: &crate::tasks::System,
    entry: &str,
    files: Vec<(String, String)>,
    target: Target,
    debug: Option<&DebugOptions>,
    real_time: bool,
) -> Result<Output, Diagnostic> {
    let lowered = ir::lower(program);
    let (f, _) = crate::tasks::run::scenario(program, system, entry)?;
    let codes = if f.result.is_some() {
        crate::start::exit_codes(program, f)
    } else {
        None
    };
    let start = Ok((f.name.norm.clone(), codes));
    build_ir_with(
        &lowered,
        start,
        entry,
        files,
        target,
        debug,
        Some((system, real_time)),
        None,
    )
}

impl<'p> Cg<'p> {
    /// The routines generated for the program's collections, and the
    /// runtime routines that only some programs need, after its own.
    fn emit_support(&mut self) {
        self.section = self
            .tracer
            .section("generated routines (sets and maps)".into());
        self.emit_routines();
        if self.io.used {
            self.section = self
                .tracer
                .section("runtime routines (process built-ins)".into());
            self.tag(What::Inserted(Ins::IoRuntime), Span::default());
            for (label, name) in [
                (self.io.arg_count, "arg_count"),
                (self.io.arg_copy, "arg_copy"),
                (self.io.stdin, "stdin"),
                (self.io.open, "open"),
                (self.io.read, "read"),
                (self.io.close, "close"),
                (self.io.err_out, "err_out"),
                (self.io.err_i64, "err_i64"),
            ] {
                self.a.name_label(label, name);
            }
        }
        self.io
            .emit(&mut self.a, &mut self.img, &self.rt, self.target);
        if self.fmt.used() {
            self.section = self
                .tracer
                .section("runtime routines (named formats)".into());
            self.tag(What::Inserted(Ins::Runtime), Span::default());
            self.fmt.name_labels(&mut self.a);
            self.fmt.emit(&mut self.a);
        }
        if self.wide.used() {
            self.section = self
                .tracer
                .section("runtime routines (128-bit whole numbers)".into());
            self.tag(What::Inserted(Ins::Runtime), Span::default());
            self.wide.name_labels(&mut self.a);
            self.wide.emit(&mut self.a);
        }
        if self.huge.used() {
            self.section = self
                .tracer
                .section("runtime routines (256-bit whole numbers)".into());
            self.tag(What::Inserted(Ins::Runtime), Span::default());
            self.huge.name_labels(&mut self.a);
            self.huge.emit(&mut self.a);
        }
        if self.regex.used() {
            self.section = self.tracer.section("runtime routines (patterns)".into());
            self.tag(What::Inserted(Ins::Runtime), Span::default());
            self.regex.name_labels(&mut self.a);
            self.regex.emit(&mut self.a, &mut self.img);
        }
    }
}

/// The code generator for `ir`, with the runtime routines emitted first
/// (a program's, `library` none, or a library's, R54, `export.rs`),
/// continuing the code in `a` and the static data in `img`.
fn new_cg_with<'p>(
    ir: &'p Ir,
    files: Vec<(String, String)>,
    target: Target,
    library: Option<&super::runtime::LibraryHooks>,
    a: Asm,
    img: Image,
) -> Cg<'p> {
    match new_cg_covered(ir, files, target, library, a, img, None) {
        Ok(cg) => cg,
        // Only coverage's tables can fail to be made.
        Err(d) => unreachable!("{}", d.message),
    }
}

/// `new_cg_with`, counting Taster's probes when `cover` is given (`lane
/// taste --native`, LN-2390): a program's build, never a library's.
fn new_cg_covered<'p>(
    ir: &'p Ir,
    files: Vec<(String, String)>,
    target: Target,
    library: Option<&super::runtime::LibraryHooks>,
    mut a: Asm,
    mut img: Image,
    cover: Option<&CoverSpec>,
) -> Result<Cg<'p>, Diagnostic> {
    let mut tracer = Tracer::new();
    let runtime = tracer.section("runtime routines".into());
    a.set_tag(tracer.id(listing::Tag {
        section: runtime,
        what: What::Inserted(Ins::Runtime),
        span: Span::default(),
    }));
    let cover = match cover {
        Some(spec) => Some(cover::Cover::new(ir, spec, &mut a, &mut img)?),
        None => None,
    };
    let rt = match &cover {
        Some(c) => Runtime::emit_covered(&mut a, &mut img, target, Some(c.hook())),
        None => Runtime::emit_with(&mut a, &mut img, target, library),
    };
    rt.name_labels(&mut a);
    let io = IoRuntime::new(&mut a);
    let fmt = FormatRuntime::new(&mut a);
    let wide = WideRuntime::new(&mut a);
    let huge = HugeRuntime::new(&mut a);
    let regex = RegexRuntime::new(&mut a);
    let mut cg = Cg {
        entry: None,
        kernel: None,
        cycle_state: HashMap::new(),
        widths: ir.widths.clone(),
        a,
        img,
        rt,
        target,
        io,
        fmt,
        wide,
        huge,
        regex,
        wide_types: Vec::new(),
        files,
        funcs: Vec::new(),
        globals: HashMap::new(),
        ir,
        f: FnState::default(),
        records: HashMap::new(),
        strings: HashMap::new(),
        aggs: Vec::new(),
        record_decls: HashMap::new(),
        record_types: HashMap::new(),
        nullable_types: HashMap::new(),
        laying_out: Vec::new(),
        choices: Vec::new(),
        choice_ids: HashMap::new(),
        members: HashMap::new(),
        text_types: HashMap::new(),
        text_aggs: HashMap::new(),
        routines: HashMap::new(),
        pending_routines: Vec::new(),
        orders: Vec::new(),
        init_traps: false,
        tracer,
        section: runtime,
        stub_labels: Vec::new(),
        sites: HashMap::new(),
        literals: literal_globals(ir),
        dbg: debuginfo::Record::default(),
        routine_marks: Vec::new(),
        cover,
    };
    for (k, s) in ir.sites.iter().enumerate() {
        cg.sites.entry(s.at).or_insert(k);
    }
    for r in &ir.record_types {
        cg.record_decls.insert(r.name.norm.clone(), r);
    }
    for (name, members) in &ir.choices {
        let id = cg.choices.len() as u16;
        cg.choice_ids.insert(name.norm.clone(), id);
        for (k, m) in members.iter().enumerate() {
            cg.members.insert(m.norm.clone(), (id, k as u32));
        }
        cg.choices
            .push(members.iter().map(|m| m.text.clone()).collect());
    }
    for (name, n) in &ir.text_types {
        cg.text_types.insert(name.norm.clone(), *n);
    }
    for f in &ir.funcs {
        let label = cg.a.new_label();
        cg.funcs.push(FnEntry {
            info: f,
            label,
            status: Status::Pending,
            params: Vec::new(),
            result: None,
            result_cap: None,
            has_contracts: f.has_contracts,
            stack: 0,
            frame: 0,
            outside: 0,
            predicted: None,
            strided: f.strided.clone(),
        });
    }
    Ok(cg)
}

/// `build_ir_debug`, with Oven for `system` when one is given.
fn build_ir_with<'p>(
    ir: &'p Ir,
    start: Result<(String, Option<Vec<u8>>), Diagnostic>,
    entry: &str,
    files: Vec<(String, String)>,
    target: Target,
    debug: Option<&DebugOptions>,
    system: Option<(&'p crate::tasks::System, bool)>,
    cover: Option<&CoverSpec>,
) -> Result<Output, Diagnostic> {
    // LN-511: a job's built-ins need the kernel, which only a test
    // program's build has (`build_tasks_with`).
    for (at, op) in ir.code.iter().enumerate() {
        if system.is_some() {
            break;
        }
        let task = match op {
            Op::CallBuiltin(ir::Builtin::Task(k), _) => {
                Some(crate::builtins::TASK_BUILTINS[*k as usize])
            }
            Op::MethodAt(_, crate::builtins::Method::Dropped, _)
            | Op::MethodTop(crate::builtins::Method::Dropped, _) => Some("dropped"),
            _ => None,
        };
        if let Some(name) = task {
            return Err(Diagnostic::error(
                "L0701",
                ir.spans[at],
                format!("native code doesn't run `{name}` here: it belongs to a job of a program with tasks, which Oven, Lane's kernel, runs only from a test program that drives it (LN-511)"),
            )
            .with_help("build the test program instead (`program x_test { tests: x, main: ..., }` in the bakery, LN-1265): its executable runs the tasks in the scenario's logical time"));
        }
    }
    let listed_files = files.clone();
    let mut cg = new_cg_covered(ir, files, target, None, Asm::new(), Image::new(), cover)?;
    let unwrap_setup = |r: CR<()>| match r {
        Ok(()) => Ok(()),
        Err(CErr::Compile(d)) | Err(CErr::Trap(d)) => Err(d),
    };
    // Where a program may start, as every engine checks it (R37).
    let (start_norm, exit_codes) = start?;
    let Some(&entry_index) = ir.func_index.get(&start_norm) else {
        return Err(Diagnostic::error(
            "L0623",
            Span::default(),
            format!("no procedure `{entry}` to start at"),
        ));
    };
    // Its result, if it gives one, is a member of its status choice, which
    // leaves the process as that member's exit code (R122).
    let unwrap = |r: CR<()>| match r {
        Ok(()) => Ok(()),
        Err(CErr::Compile(d)) | Err(CErr::Trap(d)) => Err(d),
    };
    let entry_index = entry_index as usize;
    // LN-1330: nothing calls the main procedure, so its locals can be
    // static memory (LN-1125). The checker refuses a call to it (L0640);
    // IR read back from text (`lane build --ir`) is checked here.
    if let Some(at) = (0..ir.code.len())
        .find(|&at| matches!(ir.code[at], Op::Call(f, ..) if f as usize == entry_index))
    {
        return Err(Diagnostic::error(
            "L0640",
            ir.spans[at],
            format!("`{entry}` is the main procedure, and nothing may call it"),
        ));
    }
    cg.entry = Some(entry_index);
    if let Some((system, real_time)) = system {
        unwrap_setup(cg.oven_setup(system, real_time))?;
    }
    let init = cg.a.new_label();
    unwrap(cg.compile_init(init))?;
    let init_stack = cg.f.callee_stack;
    let entry_label = if cg.init_traps {
        // Initialization always stops with an error: the entry procedure
        // is never reached, so it isn't compiled (R100); its label marks
        // an `int3` that the call to initialization never returns to.
        let l = cg.a.new_label();
        cg.a.bind(l);
        cg.tag(What::Inserted(Ins::Entry), Span::default());
        cg.a.int3();
        l
    } else {
        unwrap(cg.ensure_fn(entry_index))?;
        cg.funcs[entry_index].label
    };
    let mut entry_stack = cg.funcs[entry_index].stack;
    // Oven (LN-511): the kernel starts the system, runs the scenario,
    // and the steps run inside its `run_until`.
    let entry_label = match (system, cg.init_traps) {
        (Some((system, _)), false) => {
            let (main, extra) = match cg.oven_emit(entry_label, system) {
                Ok(m) => m,
                Err(CErr::Compile(d)) | Err(CErr::Trap(d)) => return Err(d),
            };
            entry_stack += extra;
            main
        }
        _ => entry_label,
    };
    cg.emit_support();
    let lane_stack = init_stack.max(entry_stack) + 0x30;
    let stack = (lane_stack + STACK_BYTES + OS_STACK_BYTES).div_ceil(0x1_0000) * 0x1_0000;
    cg.section = cg.tracer.section("entry point".into());
    cg.tag(What::Inserted(Ins::Entry), Span::default());
    let start = cg.rt.emit_start(
        &mut cg.a,
        &mut cg.img,
        init,
        entry_label,
        exit_codes.as_deref(),
        stack,
    );
    cg.a.name_label(start, "start");
    cg.img.set_stack(stack, stack);
    cg.cover_emit_dump();
    // Each routine's code is one stretch (`ensure_fn`): no two overlap.
    debug_assert!(
        {
            let mut spans: Vec<(usize, usize)> = cg.dbg.routines.iter().map(|r| r.span()).collect();
            spans.sort_unstable();
            spans.windows(2).all(|w| w[0].1 <= w[1].0)
        },
        "a routine's code is in the middle of another's"
    );
    let functions = cg.funcs.iter().filter(|f| f.status == Status::Done).count()
        + cg.kernel.as_ref().map_or(0, |k| k.partner_functions());
    let branches = cg.a.take_branches();
    let code = std::mem::take(&mut cg.a).finish().map_err(|e| {
        Diagnostic::error(
            "L0701",
            Span::default(),
            format!("internal code generation error: {e}"),
        )
    })?;
    let entry_offset = code.label_offset(start);
    let cover = cg.cover_layout(&code, branches);
    let mut trace = std::mem::take(&mut cg.tracer.trace);
    trace.stubs = cg
        .stub_labels
        .iter()
        .map(|&(l, c, s)| (code.label_offset(l), c, s))
        .collect();
    let listing = listing::Input::new(trace, &code, listed_files, target);
    // `--debug-info`: DWARF for the code and data at the addresses the
    // writer gives them, in sections after every loaded byte.
    let addresses = match target {
        Target::WindowsX64 => cg.img.addresses(code.code.len()),
        Target::LinuxX64 => super::elf::addresses(&cg.img, code.code.len()),
    };
    let unit = match (debug, &addresses) {
        (Some(opts), Ok(at)) => Some((
            opts,
            cg.debug_unit(&code, &listing.trace, at, opts, entry_offset)
                .map_err(|e| {
                    Diagnostic::error(
                        "L0701",
                        Span::default(),
                        format!("internal code generation error: the call frame information: {e}"),
                    )
                })?,
        )),
        _ => None,
    };
    // On Windows, either form has the unwind information Windows debuggers
    // walk the stack by (LN-1628, LN-1633), read back from the code.
    let unwind = match (target, &unit) {
        (Target::WindowsX64, Some(_)) => Some(
            super::unwind::describe(&code.code, &code.names).map_err(|e| {
                Diagnostic::error(
                    "L0701",
                    Span::default(),
                    format!("internal code generation error: the unwind information: {e}"),
                )
            })?,
        ),
        _ => None,
    };
    let (exe, debug_file) = match (target, unit) {
        (_, None) => (
            match target {
                Target::WindowsX64 => cg.img.write(&code, entry_offset),
                Target::LinuxX64 => super::elf::write_with_debug(&cg.img, &code, entry_offset, &[]),
            },
            None,
        ),
        (Target::WindowsX64, Some((opts, unit))) => match &opts.place {
            DebugPlace::Embedded => {
                let sections = super::dwarf::sections(&unit);
                (
                    cg.img
                        .write_with_debug(&code, entry_offset, &sections, unwind.as_ref()),
                    None,
                )
            }
            // A PDB, which a debug directory entry names; its GUID, in
            // both files, is from a hash of both, so a build is the same
            // bytes each time.
            DebugPlace::Separate { name } => {
                match cg
                    .img
                    .write_with_codeview(&code, entry_offset, name, unwind.as_ref())
                {
                    Ok((mut exe, guid_at)) => {
                        let input = super::pdb::Input {
                            unit: &unit,
                            image_base: super::pe::IMAGE_BASE_ADDRESS,
                            sections: super::pe::section_table(&exe),
                            sources: cg.files.iter().map(|(_, t)| t.clone()).collect(),
                            module: unit.name.clone(),
                            pdb_name: name.clone(),
                        };
                        let mut pdb = super::pdb::write(&input);
                        let mut h = crate::sha256::Sha256::new();
                        h.update(&exe);
                        h.update(&pdb.bytes);
                        let d = h.digest();
                        exe[guid_at..guid_at + 16].copy_from_slice(&d[..16]);
                        pdb.bytes[pdb.guid_at..pdb.guid_at + 16].copy_from_slice(&d[..16]);
                        pdb.bytes[pdb.signature_at..pdb.signature_at + 4]
                            .copy_from_slice(&d[16..20]);
                        (Ok(exe), Some(pdb.bytes))
                    }
                    Err(e) => (Err(e), None),
                }
            }
        },
        (Target::LinuxX64, Some((opts, unit))) => {
            let sections = super::dwarf::sections(&unit);
            match &opts.place {
                DebugPlace::Embedded => (
                    super::elf::write_with_debug(&cg.img, &code, entry_offset, &sections),
                    None,
                ),
                // The DWARF in a `.debug` file, which `.gnu_debuglink`
                // names; the executable gains only that section and the
                // section headers.
                DebugPlace::Separate { name } => {
                    match super::elf::write_debug_file(
                        &cg.img,
                        code.code.len(),
                        entry_offset,
                        &sections,
                    ) {
                        Ok(file) => {
                            let link = super::elf::debuglink(name, &file);
                            (
                                super::elf::write_with_debug(
                                    &cg.img,
                                    &code,
                                    entry_offset,
                                    &[(super::elf::GNU_DEBUGLINK, link)],
                                ),
                                Some(file),
                            )
                        }
                        Err(e) => (Err(e), None),
                    }
                }
            }
        }
    };
    let exe = exe.map_err(|e| {
        Diagnostic::error(
            "L0701",
            Span::default(),
            format!("cannot write the executable: {e}"),
        )
    })?;
    let statements = cg
        .dbg
        .stmts
        .iter()
        .map(|&(k, at)| (at, ir.stmts[k].span))
        .collect();
    Ok(Output {
        exe,
        stack_bytes: stack,
        code_bytes: code.code.len(),
        functions,
        listing,
        statements,
        debug_file,
        cover,
    })
}

impl<'p> Cg<'p> {
    // ----- types -------------------------------------------------------------

    fn align_of(&self, sc: Sc) -> u32 {
        match sc {
            Sc::Agg(id, _) => self.aggs[id as usize].align,
            Sc::Bits(0) => 8,
            other => other.size(),
        }
    }

    fn agg_kind(&self, sc: Sc) -> Option<&AggKind> {
        match sc {
            Sc::Agg(id, _) => Some(&self.aggs[id as usize].kind),
            _ => None,
        }
    }

    /// The type a nullable `sc` holds when present.
    fn nullable_base(&self, sc: Sc) -> Option<Sc> {
        match self.agg_kind(sc)? {
            AggKind::Nullable(b) => Some(*b),
            AggKind::Record { .. } | AggKind::Text(_) | AggKind::Wide(_) => None,
        }
    }

    /// The record `sc` is, or holds if it is a nullable record (known to be
    /// present wherever it is used as a record: it starts at offset 0).
    fn record_part(&self, sc: Sc) -> Option<Sc> {
        let s = self.nullable_base(sc).unwrap_or(sc);
        matches!(self.agg_kind(s)?, AggKind::Record { .. }).then_some(s)
    }

    fn fields(&self, rec: Sc) -> Vec<FieldInfo> {
        match self.agg_kind(rec) {
            Some(AggKind::Record { fields, .. }) => fields.clone(),
            _ => Vec::new(),
        }
    }

    /// The nullable type holding a `base`: the value, then a presence byte,
    /// padded to the value's alignment.
    fn nullable(&mut self, base: Sc) -> Sc {
        if let Some(&s) = self.nullable_types.get(&base) {
            return s;
        }
        let align = self.align_of(base);
        let size = (base.size() + 1).div_ceil(align) * align;
        let id = self.aggs.len() as u16;
        self.aggs.push(AggInfo {
            kind: AggKind::Nullable(base),
            align,
        });
        let sc = Sc::Agg(id, size);
        self.nullable_types.insert(base, sc);
        sc
    }

    /// The record type named `norm` (lowercased), laid out when first
    /// used. `at` is where to report a record that can't be compiled.
    fn record_type(&mut self, norm: &str, at: Span) -> CR<Option<Sc>> {
        if let Some(&sc) = self.record_types.get(norm) {
            return Ok(Some(sc));
        }
        let Some(&decl) = self.record_decls.get(norm) else {
            return Ok(None);
        };
        if self.laying_out.iter().any(|n| n == norm) {
            return Err(unsupported(
                at,
                format!("record `{}` contains itself", decl.name.text),
            ));
        }
        self.laying_out.push(norm.to_string());
        let r = self.lay_out(decl, at);
        self.laying_out.pop();
        let sc = r?;
        self.record_types.insert(norm.to_string(), sc);
        Ok(Some(sc))
    }

    /// Fields in declaration order, each at the next offset that is a
    /// multiple of its alignment; the size is rounded up to the largest
    /// alignment.
    fn lay_out(&mut self, decl: &'p ir::RecordType, at: Span) -> CR<Sc> {
        let mut fields = Vec::new();
        let (mut offset, mut align) = (0u64, 1u32);
        for (k, (name, field_dims)) in decl.fields.iter().enumerate() {
            let what = |msg: &str| {
                unsupported(
                    at,
                    format!(
                        "field `{}` of record `{}`: {msg}",
                        name.text, decl.name.text
                    ),
                )
            };
            let mut text = None;
            let mut field_dims = field_dims.as_slice();
            let mut coll = None;
            // A field of whole numbers beyond 64 bits (LN-1403, LN-1940).
            let implied = self.implied(name, at)?;
            let implied = match decl.wide.get(k).copied().flatten() {
                Some(w) => self.widen_implied(implied, &Type::Wide(w)),
                None => implied,
            };
            let elem = match implied {
                Some(Implied::Sc(s)) => s,
                // Text (LN-195): its one size is its capacity, and it is
                // kept as one value (its length, then its characters).
                Some(Implied::Text) if field_dims.len() == 1 => {
                    let n = field_dims[0]
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| what("text's capacity must be a number"))?;
                    field_dims = &[];
                    text = Some(n);
                    self.text_agg(n)
                }
                Some(Implied::Text) => return Err(what("text has one size, its capacity")),
                Some(Implied::Named(n)) => {
                    text = Some(n);
                    self.text_agg(n)
                }
                // An outcome's collection payload (LN-1105): its block,
                // held as whole words, so it is copied with the record.
                Some(Implied::Coll(ct)) => match field_dims {
                    [Some(cap)] if *cap > 0 => {
                        coll = Some((ct, *cap));
                        Sc::Int
                    }
                    _ => return Err(what("a collection field needs its capacity")),
                },
                None => return Err(what("its name doesn't say what it holds")),
            };
            let field_dims: Vec<Option<u64>> = match coll {
                Some((ct, cap)) => vec![Some(coll::coll_words(&ct, cap))],
                None => field_dims.to_vec(),
            };
            let mut dims = Vec::new();
            let mut count = 1u64;
            for d in &field_dims {
                let n = d
                    .filter(|&n| n > 0)
                    .ok_or_else(|| what("array sizes must be positive numbers"))?;
                count = count.saturating_mul(n);
                dims.push(n);
            }
            let a = self.align_of(elem) as u64;
            let start = offset.div_ceil(a) * a;
            let end = start.saturating_add((elem.size() as u64).saturating_mul(count));
            if end > MAX_OBJECT {
                return Err(what("the record is too large for the native back end"));
            }
            fields.push(FieldInfo {
                norm: name.norm.clone(),
                elem,
                dims,
                offset: start as u32,
                named: text,
                coll,
            });
            offset = end;
            align = align.max(a as u32);
        }
        let size = (offset as u32).div_ceil(align) * align;
        let id = self.aggs.len() as u16;
        self.aggs.push(AggInfo {
            kind: AggKind::Record {
                text: decl.name.text.clone(),
                fields,
            },
            align,
        });
        Ok(Sc::Agg(id, size))
    }

    /// A record or choice named by a unit.
    fn named_type(&mut self, unit: &str, at: Span) -> CR<Option<Sc>> {
        if let Some(&id) = self.choice_ids.get(unit) {
            return Ok(Some(Sc::Choice(id)));
        }
        self.record_type(unit, at)
    }

    /// What a name says about its value's type: its unit is a record, a
    /// choice, a nullable one of those or of a plain unit (R82), or a plain
    /// unit. `at` is where to report a record that can't be compiled.
    fn implied(&mut self, name: &Name, at: Span) -> CR<Option<Implied>> {
        let Some(unit) = names::unit(&name.norm) else {
            return Ok(None);
        };
        if let Some((kind, inner)) = names::collection(unit) {
            return Ok(Some(Implied::Coll(self.coll_ty(kind, inner, name)?)));
        }
        if let Some(&n) = self.text_types.get(unit) {
            return Ok(Some(Implied::Named(n)));
        }
        if let Some(sc) = self.named_type(unit, at)? {
            return Ok(Some(Implied::Sc(sc)));
        }
        if let Some(base) = names::nullable_base(unit) {
            let b = match self.named_type(&base, at)? {
                Some(s) => s,
                None if self.text_types.contains_key(&base) => {
                    let n = self.text_types[&base];
                    self.text_agg(n)
                }
                None => match plain_unit(&base, &self.widths) {
                    Some(Implied::Sc(
                        s @ (Sc::Int | Sc::Float | Sc::Float32 | Sc::Char | Sc::Bool | Sc::Bits(_)),
                    )) => s,
                    _ => {
                        return Err(unsupported(
                            name.span,
                            format!(
                                "`{}`: nullable plain text is not supported by the native back \
                                 end yet",
                                name.text
                            ),
                        ))
                    }
                },
            };
            return Ok(Some(Implied::Sc(self.nullable(b))));
        }
        Ok(plain_unit(unit, &self.widths))
    }

    /// The machine type of a single value of static type `t`: `None` for
    /// an array, a collection, or no value.
    fn sc_of(&mut self, t: &Type, at: Span) -> CR<Option<Sc>> {
        Ok(Some(match t {
            Type::Whole => Sc::Int,
            Type::Wide(w) => self.wide_sc_of(*w),
            Type::Float => Sc::Float,
            Type::Float32 => Sc::Float32,
            Type::Character => Sc::Char,
            Type::Flag => Sc::Bool,
            Type::Bits(w) => Sc::Bits(*w),
            // A byte (raw data, LN-246) is held as an 8-bit pattern.
            Type::Byte => Sc::Bits(8),
            Type::Choice(c) => match self.choice_ids.get(&**c) {
                Some(&id) => Sc::Choice(id),
                None => return Ok(None),
            },
            Type::Record(r) => return self.record_type(r, at),
            Type::Nullable(b) => match self.sc_of(b, at)? {
                Some(b) => self.nullable(b),
                None => return Ok(None),
            },
            _ => return Ok(None),
        }))
    }

    /// The element type of a declared static type.
    fn declared_elem(&mut self, t: &Type, at: Span) -> CR<Option<Sc>> {
        match t {
            Type::Array(e, _) => self.sc_of(e, at),
            t => self.sc_of(t, at),
        }
    }

    /// The type of a parameter, from its name. Names that say nothing are
    /// whole numbers.
    fn param_ty(&mut self, p: &SlotInfo) -> CR<Ty> {
        let elem = match self.implied_ty(&p.name, p.name.span, &p.ty)? {
            Some(Implied::Coll(c)) => {
                let c = self.with_order(c, &p.name, &p.order);
                return Ok(Ty::C(c, None));
            }
            // Text (LN-195): its characters in use, passed as an array
            // with its capacity after its length (`param_text`).
            Some(Implied::Named(_)) if p.dims.is_empty() => {
                return Ok(Ty::A(Sc::Char, vec![Dim::Dynamic]));
            }
            // An array of named texts: of texts kept as one value each.
            Some(Implied::Named(n)) => self.text_agg(n),
            Some(Implied::Sc(s)) => s,
            Some(Implied::Text) if !p.dims.is_empty() => Sc::Char,
            Some(Implied::Text) => {
                return Err(unsupported(
                    p.name.span,
                    format!(
                        "text parameter `{}` must be written `{}[]`",
                        p.name.text, p.name.text
                    ),
                ))
            }
            None => Sc::Int,
        };
        Ok(if p.dims.is_empty() {
            Ty::S(elem)
        } else {
            Ty::A(elem, vec![Dim::Dynamic; p.dims.len()])
        })
    }

    /// Whether parameter `k` of function `idx` is text (LN-195), and its
    /// capacity if its type gives one (a named text type, R95): it takes
    /// its characters' address, their count, and its capacity.
    pub(super) fn param_text(&self, idx: usize, k: usize) -> Option<Option<u64>> {
        let p = &self.funcs[idx].info.locals[k];
        match &p.ty {
            Type::Text(types::Dim::Fixed(n)) => Some(Some(*n)),
            Type::Text(types::Dim::Dynamic) => Some(None),
            _ => None,
        }
    }

    /// The record or nullable type a function's name gives its result.
    fn result_agg(&mut self, f: &ir::FuncInfo) -> CR<Option<Sc>> {
        if f.result.is_none() {
            return Ok(None);
        }
        // A 128-bit whole number, or a nullable one (LN-1403).
        if matches!(f.ty.present(), Type::Wide(_)) {
            return self.sc_of(&f.ty, f.span);
        }
        self.obj_named(&f.fname)
    }

    /// The record or nullable type a name gives its value, if any. (Other
    /// names are left to `implied`, after the value is known.)
    fn obj_named(&mut self, name: &Name) -> CR<Option<Sc>> {
        let Some(unit) = names::unit(&name.norm) else {
            return Ok(None);
        };
        if !self.record_decls.contains_key(unit) && names::nullable_base(unit).is_none() {
            return Ok(None);
        }
        match self.implied(name, name.span)? {
            Some(Implied::Sc(s)) if s.is_agg() => Ok(Some(s)),
            _ => Ok(None),
        }
    }

    /// Stop here with an error decided when compiling (`CErr::Trap`).
    fn emit_trap(&mut self, d: &Diagnostic) {
        self.tracer.trace.stops.push((d.code, d.span));
        let old = self.tag(What::Inserted(Ins::Stop(d.code)), d.span);
        let record = self.record(d);
        self.a.lea(Rcx, Mem::Symbol(record, 0));
        self.a.call(self.rt.fail);
        self.a.int3();
        self.untag(old);
    }

    // ----- tags for the listing ------------------------------------------

    /// Attribute the instructions emitted from now on to `what` at `span`,
    /// in the current section; returns the previous tag for `untag`.
    fn tag(&mut self, what: What, span: Span) -> u32 {
        let id = self.tracer.id(listing::Tag {
            section: self.section,
            what,
            span,
        });
        self.a.set_tag(id)
    }

    /// Attribute what follows to inserted code `item`, at the current
    /// position in the source.
    fn tag_item(&mut self, item: Ins) -> u32 {
        let span = self.tracer.trace.tags[self.a.tag() as usize].span;
        self.tag(What::Inserted(item), span)
    }

    fn untag(&mut self, old: u32) {
        self.a.set_tag(old);
    }

    /// Record a check left out because it can never fail (R100).
    fn omit(&mut self, what: &'static str, span: Span, reason: String) {
        self.tracer
            .trace
            .omitted
            .push(Omitted { what, span, reason });
    }

    // ----- small emitters ------------------------------------------------

    fn imm(&mut self, r: Reg, v: i64) {
        if let Ok(v32) = i32::try_from(v) {
            self.a.mov_ri(W64, r, v32);
        } else {
            self.a.mov_ri64(r, v);
        }
    }

    /// `r` = the 8-byte value at `loc`: a load, or a move from its home
    /// register.
    fn load_loc(&mut self, r: Reg, loc: Loc) {
        match loc {
            Loc::Reg(home) => self.a.mov_rr(W64, r, home),
            _ => self.a.load(W64, r, loc.mem(0)),
        }
    }

    /// The 8-byte value at `loc` = `r`.
    fn store_loc(&mut self, loc: Loc, r: Reg) {
        match loc {
            Loc::Reg(home) => self.a.mov_rr(W64, home, r),
            _ => self.a.store(W64, loc.mem(0), r),
        }
    }

    /// An operand read where it is, with nothing to evaluate (13.1a, rule
    /// 2): a literal, `first`, a module-level constant given by a literal,
    /// or a single value held in a variable. With its type, as `expr`
    /// gives it.
    fn leaf(&mut self, x: X) -> CR<Option<(Leaf, Val)>> {
        // A flag a coverage probe reads is computed into rax (`cover.rs`).
        if self.cover.as_ref().is_some_and(|c| c.read_after(x)) {
            return Ok(None);
        }
        let span = self.sp(x);
        Ok(match *self.op(x) {
            Op::Const(k) => match &self.ir.consts[k as usize] {
                Value::Int(v) => Some((Leaf::Imm(*v), Val::of(Sc::Int))),
                Value::Float(v) => Some((Leaf::Imm(v.to_bits() as i64), Val::of(Sc::Float))),
                // Held as the binary64 equal to it (LN-620).
                Value::Float32(v) => Some((
                    Leaf::Imm(f64::from(*v).to_bits() as i64),
                    Val::of(Sc::Float32),
                )),
                Value::Bits { value, width } => Some((
                    Leaf::Imm(*value as i64),
                    Val {
                        // Sized where it goes (LN-1180), or a literal of no width.
                        sc: Sc::Bits(*width),
                        lit: Some(*value),
                    },
                )),
                Value::Bool(b) => Some((Leaf::Imm(*b as i64), Val::of(Sc::Bool))),
                Value::Char(c) => Some((Leaf::Imm(*c as i64), Val::of(Sc::Char))),
                Value::Choice { index, .. } => {
                    let sc = self.sc_of(self.ty_of(x), span)?.unwrap_or(Sc::Int);
                    Some((Leaf::Imm(*index as i64), Val::of(sc)))
                }
                _ => None,
            },
            Op::First => Some((Leaf::Imm(0), Val::of(Sc::Int))),
            Op::Load(slot) => match self.var_of(slot).map(|v| v.var.clone()) {
                Some(Var::Scalar(sc, loc)) => match (slot, self.literal(slot)) {
                    (Slot::Global(_), Some(v)) => Some((Leaf::Imm(v), Val::of(sc))),
                    _ => Some((Leaf::At(loc), Val::of(sc))),
                },
                _ => None,
            },
            _ => None,
        })
    }

    /// A leaf whose value nothing evaluated after it can change: a
    /// literal, or a local variable (an expression never assigns one; a
    /// procedure it calls may assign a module-level variable).
    fn stable_leaf(&mut self, x: X) -> CR<Option<(Leaf, Val)>> {
        Ok(self
            .leaf(x)?
            .filter(|(l, _)| !matches!(l, Leaf::At(Loc::Sym(..)))))
    }

    /// `r` = the leaf's value.
    fn leaf_into(&mut self, r: Reg, leaf: Leaf) {
        match leaf {
            Leaf::Imm(v) => self.imm(r, v),
            Leaf::At(loc) => self.load_loc(r, loc),
        }
    }

    /// The literal a module-level constant is given by (13.1a, rule 3),
    /// once compiling a function: the module's initialization stores
    /// that value before any function runs.
    fn literal(&self, slot: Slot) -> Option<i64> {
        match slot {
            Slot::Global(g) if !self.f.is_init => self.literals.get(&g).copied(),
            _ => None,
        }
    }

    fn addr_of(&mut self, r: Reg, b: ABase) {
        match b {
            ABase::At(loc) => self.a.lea(r, loc.mem(0)),
            ABase::Via(loc) => self.a.load(W64, r, loc.mem(0)),
        }
    }

    fn dim(&mut self, r: Reg, d: DimV) {
        match d {
            DimV::K(n) => self.imm(r, n as i64),
            DimV::At(loc) => self.a.load(W64, r, loc.mem(0)),
        }
    }

    /// `r` = bytes per step over `dims` (the product of the dimensions
    /// times the element size). Uses r11; `r` must not be r11.
    fn stride(&mut self, r: Reg, dims: &[DimV], elem: Sc) {
        self.imm(r, elem.size() as i64);
        for d in dims {
            match *d {
                DimV::K(1) => {}
                DimV::K(n) => match i32::try_from(n) {
                    Ok(n) => self.a.imul_rri(W64, r, r, n),
                    Err(_) => {
                        self.imm(R11, n as i64);
                        self.a.imul_rr(W64, r, R11);
                    }
                },
                DimV::At(loc) => {
                    self.a.load(W64, R11, loc.mem(0));
                    self.a.imul_rr(W64, r, R11);
                }
            }
        }
    }

    /// Load an element of type `sc` from `mem` into `r`, zero-extended; a
    /// binary32 float is widened to the binary64 value it is held as.
    fn load_elem(&mut self, r: Reg, sc: Sc, mem: Mem) {
        match sc.size() {
            1 => self.a.load_u8(r, mem),
            2 => self.a.load_u16(r, mem),
            4 => self.a.load(W32, r, mem),
            _ => self.a.load(W64, r, mem),
        }
        if sc == Sc::Float32 {
            self.widen32(r);
        }
    }

    /// Store `r`, an element of type `sc`, to `mem`; a binary32 float is
    /// stored as its 4 bytes (LN-988), and `r` keeps its value.
    fn store_elem(&mut self, sc: Sc, mem: Mem, r: Reg) {
        if sc == Sc::Float32 {
            self.narrow32(r);
            self.a.store(W32, mem, r);
            self.widen32(r);
            return;
        }
        match sc.size() {
            1 => self.a.store8(mem, r),
            2 => self.a.store16(mem, r),
            4 => self.a.store(W32, mem, r),
            _ => self.a.store(W64, mem, r),
        }
    }

    /// The binary64 value of the binary32 float whose bits are in the low
    /// half of `r`, exactly (`cvtss2sd`).
    fn widen32(&mut self, r: Reg) {
        self.a.movq_to_xmm(SCRATCH_XMM, r);
        self.a.cvtss2sd(SCRATCH_XMM, SCRATCH_XMM);
        self.a.movq_from_xmm(r, SCRATCH_XMM);
    }

    /// The binary32 bits, in the low half of `r`, of the binary32 float
    /// `r` holds as a binary64 value, exactly (`cvtsd2ss`).
    fn narrow32(&mut self, r: Reg) {
        self.a.movq_to_xmm(SCRATCH_XMM, r);
        self.a.cvtsd2ss(SCRATCH_XMM, SCRATCH_XMM);
        self.a.movq_from_xmm(r, SCRATCH_XMM);
    }

    /// Fill with `rep stos`: rax, a value of type `sc`, in its stored form.
    fn fill_stos(&mut self, sc: Sc) {
        if sc == Sc::Float32 {
            self.narrow32(Rax);
        }
        self.a.rep_stos(sc.size());
    }

    /// Keep only the low `width` bits of rax.
    fn mask_rax(&mut self, width: u8) {
        match width {
            8 => self.a.alu_ri(Alu::And, W32, Rax, 0xFF),
            16 => self.a.alu_ri(Alu::And, W32, Rax, 0xFFFF),
            32 => self.a.mov_rr(W32, Rax, Rax),
            _ => {}
        }
    }

    fn alloc(&mut self, size: u64, align: u64, span: Span) -> CR<Loc> {
        if self.f.is_init || self.f.static_frame {
            if size > MAX_OBJECT {
                return Err(unsupported(
                    span,
                    "this array is too large for the native back end",
                ));
            }
            let sym = self.img.bss(size.max(1) as u32, align as u32);
            return Ok(Loc::Sym(sym, 0));
        }
        let frame = (self.f.frame + size).div_ceil(align) * align;
        if frame > MAX_OBJECT {
            return Err(unsupported(
                span,
                "this function's locals are too large for the native back end",
            ));
        }
        self.f.frame = frame;
        Ok(Loc::Frame(-(frame as i32)))
    }

    /// An 8-byte slot in the frame (also during initialization).
    fn temp(&mut self) -> Loc {
        let frame = (self.f.frame + 8).div_ceil(8) * 8;
        self.f.frame = frame;
        Loc::Frame(-(frame as i32))
    }

    /// `n` 8-byte slots in a row in the frame: the first, whose `mem(8 *
    /// k)` is the k-th.
    fn temp_words(&mut self, n: u32) -> Loc {
        let mut first = self.temp();
        for _ in 1..n {
            first = self.temp();
        }
        first
    }

    /// Fresh storage for an array with fixed dimensions.
    fn alloc_array(&mut self, elem: Sc, dims: &[u64], span: Span) -> CR<ArrRef> {
        let mut total = elem.size() as u64;
        for &d in dims {
            total = total.saturating_mul(d);
        }
        let loc = self.alloc(total, 8, span)?;
        Ok(ArrRef {
            base: ABase::At(loc),
            elem,
            dims: dims.iter().map(|&d| DimV::K(d)).collect(),
            steps: None,
            text: None,
        })
    }

    /// Fresh frame storage for an array (never static memory).
    fn temp_array(&mut self, elem: Sc, dims: &[u64], span: Span) -> CR<ArrRef> {
        let was = self.f.is_init;
        self.f.is_init = false;
        let r = self.alloc_array(elem, dims, span);
        self.f.is_init = was;
        r
    }

    fn string(&mut self, bytes: &[u8]) -> Symbol {
        if let Some(&s) = self.strings.get(bytes) {
            return s;
        }
        let s = self.img.rdata(bytes, 1);
        self.strings.insert(bytes.to_vec(), s);
        s
    }

    fn record(&mut self, d: &Diagnostic) -> Symbol {
        let (file, source) = self
            .files
            .get(d.span.file as usize)
            .or(self.files.first())
            .map_or(("", ""), |(f, s)| (f.as_str(), s.as_str()));
        let text = render_human(d, file, source);
        let bytes = encode_record(&text);
        if let Some(&s) = self.records.get(&bytes) {
            return s;
        }
        let s = self.img.rdata(&bytes, 1);
        self.records.insert(bytes, s);
        self.cover_record(s, d.code, d.span);
        s
    }

    /// A failure path placed after the function body. Jump to the label
    /// with the record's arguments in rdx, r8, r9 (after `pre`).
    fn stub(&mut self, d: &Diagnostic, routine: Label, pre: Vec<Pre>) -> Label {
        let record = self.record(d);
        let label = self.a.new_label();
        let site = self.a.offset();
        let cover = self.cover_stub(d.code, d.span);
        self.f.stubs.push(Stub {
            label,
            record,
            routine,
            pre,
            code: d.code,
            span: d.span,
            site,
            cover,
        });
        label
    }

    fn fail_stub(&mut self, code: &'static str, span: Span, msg: &str, pre: Vec<Pre>) -> Label {
        let d = Diagnostic::error(code, span, msg);
        let fail = self.rt.fail;
        self.stub(&d, fail, pre)
    }

    /// A stub for `fail_bounds` (rdx = a position, r8 = its dimension's
    /// length): `start`, the position from `first`, then `past` and
    /// `last` (`{p1}`), `empty`, or `before`, then the dimension in an
    /// array of more than one: the VM's texts (`value::outside`,
    /// `collections::view_cuts`, LN-1482).
    pub(super) fn bounds_stub(
        &mut self,
        span: Span,
        start: &str,
        [past, empty, before]: [&str; 3],
        dim: Option<usize>,
    ) -> Label {
        let within = crate::value::in_dimension(dim);
        let at = format!("{start}{}", ph('p', 0));
        let message =
            |rest: String| Diagnostic::error("L1001", span, format!("{at}{rest}{within}"));
        let d = message(format!("{past} ({})", ph('p', 1)));
        let empty = self.record(&message(empty.to_string()));
        let before = self.record(&message(before.to_string()));
        let routine = self.rt.fail_bounds;
        self.stub(
            &d,
            routine,
            vec![Pre::Record(R9, empty), Pre::Record(R10, before)],
        )
    }

    /// `bounds_stub` for an index (L1001).
    pub(super) fn index_stub(&mut self, span: Span, dim: Option<usize>) -> Label {
        let words = [
            " is past last",
            " is outside an empty array",
            " is before first",
        ];
        self.bounds_stub(span, "", words, dim)
    }

    fn emit_stubs(&mut self) {
        for s in std::mem::take(&mut self.f.stubs) {
            let start = self.a.offset();
            self.a.bind(s.label);
            self.tag(What::Inserted(Ins::Check(s.code)), s.span);
            self.stub_labels.push((s.label, s.code, s.span));
            for p in s.pre {
                match p {
                    Pre::Load(r, loc) => self.load_loc(r, loc),
                    Pre::Mov(d, s) => self.a.mov_rr(W64, d, s),
                    Pre::Record(r, s) => self.a.lea(r, Mem::Symbol(s, 0)),
                    Pre::Wide(at) => self.wide_text_args(at),
                    Pre::Huge(at) => self.huge_text_args(at),
                    Pre::WideFixed(at, den) => self.wide_fixed_text_args(at, den),
                    Pre::Fixed(den) => {
                        let text = self.rt.float_text;
                        self.a.mov_rr(W64, Rcx, Rax);
                        self.a.lea(Rdx, Mem::Symbol(text, 0));
                        self.fixed_args(den);
                        self.a.call(self.rt.fmt_fixed);
                        self.a.lea(Rdx, Mem::Symbol(text, 0));
                        self.a.mov_rr(W64, R8, Rax);
                        self.a.alu_rr(Alu::Sub, W64, R8, Rdx);
                    }
                }
            }
            if let Some(sc) = &s.cover {
                self.cover_stub_counts(sc);
            }
            self.a.lea(Rcx, Mem::Symbol(s.record, 0));
            self.a.call(s.routine);
            self.a.int3();
            self.f.dbg_stubs.push((start, self.a.offset(), s.site));
        }
    }

    /// Copy a whole array with the VM's checks: lengths must match, except
    /// that shorter text is padded with spaces when assigned (R21).
    fn copy_array(&mut self, src: &ArrRef, dst: &ArrRef, span: Span, mode: StoreMode) -> CR<()> {
        if src.elem != dst.elem || src.dims.len() != dst.dims.len() {
            return Err(unsupported(
                span,
                format!(
                    "can't store a {} in a {}",
                    src.ty().describe(),
                    dst.ty().describe()
                ),
            ));
        }
        // An array is stored whole, from an array of its length (text is
        // stored by `store_text`).
        let is_text = false;
        let msg = match mode {
            StoreMode::Assign => format!(
                "cannot store {} items into an array of {}",
                ph('d', 0),
                ph('d', 1)
            ),
            StoreMode::Declare => format!(
                "{} items can't initialize an array of {}",
                ph('d', 0),
                ph('d', 1)
            ),
        };
        let mut d = Diagnostic::error("L1011", span, msg);
        if mode == StoreMode::Assign {
            d = d.with_help("an array is stored whole, from an array of its length");
        }
        let fail = self.rt.fail;
        for k in 0..dst.dims.len() {
            match (src.dims[k], dst.dims[k]) {
                (DimV::K(a), DimV::K(b)) if a == b || (k == 0 && is_text && a < b) => {}
                (DimV::K(a), DimV::K(b)) if k == 0 => {
                    let mut d = d.clone();
                    d.message = d.message.replacen(&ph('d', 0), &a.to_string(), 1).replacen(
                        &ph('d', 1),
                        &b.to_string(),
                        1,
                    );
                    return Err(type_error(d));
                }
                (DimV::K(_), DimV::K(_)) => {
                    return Err(unsupported(
                        span,
                        "the rows of these arrays differ in length",
                    ));
                }
                (a, b) => {
                    let stub = self.stub(&d, fail, vec![]);
                    self.dim(Rdx, a);
                    self.dim(R8, b);
                    self.a.cmp_rr(W64, Rdx, R8);
                    self.a
                        .jcc(if k == 0 && is_text { Cond::A } else { Cond::Ne }, stub);
                }
            }
        }
        if src.steps.is_some() || dst.steps.is_some() {
            // A block or a column (R84): element by element, in place.
            return self.copy_strided(src, dst, is_text);
        }
        self.addr_of(Rsi, src.base);
        self.addr_of(Rdi, dst.base);
        let rest = src.dims[1..].to_vec();
        self.stride(R10, &rest, src.elem);
        self.dim(Rcx, src.dims[0]);
        self.a.imul_rr(W64, Rcx, R10);
        self.a.rep_movsb();
        Ok(())
    }

    /// `x := read_file(path);` or `variable x[n] := read_file(path);`.
    pub(super) fn read_file_into(
        &mut self,
        dst: &ArrRef,
        path: X,
        call: Span,
        span: Span,
        mode: StoreMode,
    ) -> CR<()> {
        if dst.elem != Sc::Char || dst.dims.len() != 1 {
            return Err(unsupported(
                call,
                "`read_file` fills a one-dimensional character array",
            ));
        }
        let (p, n) = self.text_arg(path)?;
        // Text (LN-195) takes as many characters as the file has, up to
        // its capacity; any other array exactly its length.
        let room = dst.text.unwrap_or(dst.dims[0]);
        self.addr_of(R8, dst.base);
        self.dim(R9, room);
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rdx, n.mem(0));
        self.a.call(self.rt.read_file);
        self.file_checks(p, n, call);
        let fail = self.rt.fail;
        if let Some(DimV::K(cap)) = dst.text {
            let d = Diagnostic::error(
                "L1011",
                span,
                format!(
                    "text of {} characters doesn't fit in a text of {cap}",
                    ph('d', 0)
                ),
            )
            .with_help("text longer than where it is stored is never cut (LN-232)");
            let stub = self.stub(&d, fail, vec![]);
            self.a.mov_rr(W64, Rdx, Rax);
            self.cmp_cap(Rdx, cap);
            self.a.jcc(Cond::A, stub);
            // Its length, and 0 in the rest of its capacity.
            self.addr_of(Rdi, dst.base);
            self.a.store(W64, Mem::Base(Rdi, -8), Rdx);
            self.a.alu_rr(Alu::Add, W64, Rdi, Rdx);
            self.imm(Rcx, cap as i64);
            self.a.alu_rr(Alu::Sub, W64, Rcx, Rdx);
            self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
            self.a.rep_stos(1);
            return Ok(());
        }
        let msg = match mode {
            StoreMode::Assign => format!(
                "cannot store {} items into an array of {}",
                ph('d', 0),
                ph('d', 1)
            ),
            StoreMode::Declare => format!(
                "{} items can't initialize an array of {}",
                ph('d', 0),
                ph('d', 1)
            ),
        };
        let mut d = Diagnostic::error("L1011", span, msg);
        if mode == StoreMode::Assign {
            d = d.with_help("an array is stored whole, from an array of its length");
        }
        let stub = self.stub(&d, fail, vec![]);
        self.a.mov_rr(W64, Rdx, Rax);
        self.dim(R8, dst.dims[0]);
        self.a.cmp_rr(W64, Rdx, R8);
        self.a.jcc(Cond::Ne, stub);
        Ok(())
    }

    /// After `read_file`: rax = length, rdx = first non-ASCII byte or -1;
    /// or rax = -1 and rdx = the operating system's error code. The
    /// messages are the ones `lane run` prints there (Rust's text for the
    /// common error codes).
    fn file_checks(&mut self, p: Loc, n: Loc, call: Span) {
        let path = vec![Pre::Load(Rdx, p), Pre::Load(R8, n)];
        let opened = self.a.new_label();
        self.a.cmp_ri(W64, Rax, -1);
        self.a.jcc(Cond::Ne, opened);
        for (code, text) in self.target.os_errors() {
            let msg = format!("cannot read `{}`: {text} (os error {code})", ph('t', 0));
            let stub = self.fail_stub("L1008", call, &msg, path.clone());
            self.a.cmp_ri(W64, Rdx, *code);
            self.a.jcc(Cond::E, stub);
        }
        let msg = format!("cannot read `{}`: (os error {})", ph('t', 0), ph('d', 2));
        let mut pre = vec![Pre::Mov(R9, Rdx)];
        pre.extend(path.iter().copied());
        let stub = self.fail_stub("L1008", call, &msg, pre);
        self.a.jmp(stub);
        self.a.bind(opened);
        let ascii = format!("`{}` is not ASCII (byte {})", ph('t', 0), ph('d', 2));
        let mut pre = vec![Pre::Mov(R9, Rdx)];
        pre.extend(path);
        let stub_ascii = self.fail_stub("L1008", call, &ascii, pre);
        self.a.cmp_ri(W64, Rdx, -1);
        self.a.jcc(Cond::Ne, stub_ascii);
    }

    /// A path argument as (slot holding its address, slot holding its
    /// length), as the VM displays it: text without trailing spaces.
    fn text_arg(&mut self, e: X) -> CR<(Loc, Loc)> {
        self.text_arg_with(e, true)
    }

    /// Text as (address slot, length slot): without its trailing spaces
    /// (`trim`), or whole, for a routine that reads only as far as it
    /// needs (`find`, `starts_with`, `parse_integer`), so a view to the
    /// end of a long text costs no more than a short one.
    pub(super) fn text_arg_with(&mut self, e: X, trim: bool) -> CR<(Loc, Loc)> {
        let (p, n) = (self.temp(), self.temp());
        let text = if self.is_array(e)? {
            Ok(self.arr(e)?)
        } else {
            Err(self.expr(e)?)
        };
        self.text_into(text, p, n, self.sp(e), trim)?;
        Ok((p, n))
    }

    // ----- arrays ------------------------------------------------------------

    /// Evaluate indices into slots (all of them first, as the VM does),
    /// with what is known about each when compiling. A literal or a local
    /// variable is read where it is when the bounds are checked, and with
    /// `now` (the bounds are checked next, with nothing evaluated in
    /// between) the last index stays in rax (13.1a, rule 5).
    fn indices(&mut self, indices: &[X], now: bool) -> CR<Vec<Ix>> {
        let mut out = Vec::new();
        for (k, &i) in indices.iter().enumerate() {
            let position = self.const_position(i)?;
            if self.is_array(i)? {
                self.arr(i)?;
                return Err(trap(
                    "L1010",
                    self.sp(i),
                    "expected a number, found a array",
                ));
            }
            let stable = self.stable_leaf(i)?;
            let v = match stable {
                Some((_, v)) => v,
                None => self.expr(i)?,
            };
            // A choice member indexes an array declared with its choice by
            // its position (R102).
            if !matches!(v.sc, Sc::Int | Sc::Choice(_)) {
                return Err(trap(
                    "L1010",
                    self.sp(i),
                    format!("expected a number, found a {}", v.sc.kind()),
                ));
            }
            let src = match stable {
                Some((leaf, _)) => IxSrc::Leaf(leaf),
                None if now && k + 1 == indices.len() => IxSrc::Rax,
                None => {
                    let t = self.temp();
                    self.a.store(W64, t.mem(0), Rax);
                    IxSrc::At(t)
                }
            };
            let known = match v.sc {
                Sc::Choice(id) => Known::Choice(id),
                _ => position.map_or(Known::Nothing, Known::Position),
            };
            out.push(Ix {
                src,
                known,
                span: self.sp(i),
            });
        }
        Ok(out)
    }

    /// Whether index `ix` is proved inside a dimension of `dim` when
    /// compiling, and why: a choice's member is always below its member
    /// count (R102), and a constant position (`first`, `last`, `last - 1`
    /// of a declared array) is checked here. Then its run-time check could
    /// never fail, and is left out (R100). Otherwise `ranges`, the IR's
    /// decision from the index's interval (`lane ranges`).
    fn index_proof(&self, ix: &Ix, dim: DimV, ranges: Option<String>) -> Option<String> {
        let known = match (ix.known, dim) {
            (Known::Choice(id), DimV::K(n)) => {
                let members = self.choices[id as usize].len() as u64;
                (members <= n).then(|| {
                    format!("a choice index: always one of its {members} members, below {n} (R102)")
                })
            }
            (Known::Position(k), DimV::K(n)) => (0..n as i128).contains(&k).then(|| {
                format!(
                    "a constant position {k}, inside 0..{} of a declared array",
                    n - 1
                )
            }),
            _ => None,
        };
        known.or(ranges)
    }

    /// rax = address of `r[idx...]`, checking each index (L1001) that
    /// isn't proved inside its dimension. `x` is the instruction that
    /// indexes: its position, and the IR's decision for each index.
    fn index_addr(&mut self, r: &ArrRef, idx: &[Ix], x: X) {
        self.index_addr_from(r, idx, x, 0, self.sp(x));
    }

    /// `index_addr`, for the indices of `x` from its `first` on (a path's
    /// later step), reported at `span` (that step's).
    pub(super) fn index_addr_from(
        &mut self,
        r: &ArrRef,
        idx: &[Ix],
        x: X,
        first: usize,
        span: Span,
    ) {
        let mut decided = self.index_proofs(x).into_iter().skip(first);
        let proofs: Vec<Option<String>> = idx
            .iter()
            .enumerate()
            .map(|(k, ix)| self.index_proof(ix, r.dims[k], decided.next().flatten()))
            .collect();
        // A stub for each unproved index, naming its dimension in an
        // array of more than one (LN-1482).
        let rank = r.dims.len();
        let stubs: Vec<Option<Label>> = proofs
            .iter()
            .enumerate()
            .map(|(k, p)| {
                p.is_none()
                    .then(|| self.index_stub(span, crate::value::dimension(k, rank)))
            })
            .collect();
        for (k, ((ix, proof), stub)) in idx.iter().zip(proofs).zip(stubs).enumerate() {
            match ix.src {
                IxSrc::At(t) => self.a.load(W64, Rdx, t.mem(0)),
                IxSrc::Leaf(leaf) => self.leaf_into(Rdx, leaf),
                IxSrc::Rax => self.a.mov_rr(W64, Rdx, Rax),
            }
            match (proof, stub) {
                (Some(reason), _) => {
                    self.omit("L1001 index", ix.span, reason);
                    if k > 0 {
                        // The row length, for the step below.
                        self.dim(R8, r.dims[k]);
                    }
                }
                (None, Some(stub)) => {
                    let old = self.tag_item(Ins::Check("L1001"));
                    self.dim(R8, r.dims[k]);
                    self.a.cmp_rr(W64, Rdx, R8);
                    self.a.jcc(Cond::Ae, stub);
                    self.untag(old);
                }
                (None, None) => unreachable!("a stub for every unproved index"),
            }
            if let Some(steps) = &r.steps {
                // A view's own steps (R84): each position times its step.
                let s = steps[k];
                self.dim(Rcx, s);
                self.a.imul_rr(W64, Rdx, Rcx);
                if k == 0 {
                    self.a.mov_rr(W64, R10, Rdx);
                } else {
                    self.a.alu_rr(Alu::Add, W64, R10, Rdx);
                }
            } else if k == 0 {
                if idx.len() > 1 {
                    self.a.mov_rr(W64, R10, Rdx);
                }
            } else {
                self.a.imul_rr(W64, R10, R8);
                self.a.alu_rr(Alu::Add, W64, R10, Rdx);
            }
        }
        // The position (rdx for one index, r10 for more) times the bytes
        // per step, added to the base.
        let index = if idx.len() == 1 && r.steps.is_none() {
            Rdx
        } else {
            R10
        };
        if r.steps.is_none() {
            let rest = r.dims[idx.len()..].to_vec();
            // 13.1a, rule 5: a step of 1, 2, 4 or 8 bytes known when
            // compiling is the scale of one `lea`.
            let step = rest
                .iter()
                .try_fold(r.elem.size() as u64, |s, d| match d {
                    DimV::K(n) => s.checked_mul(*n),
                    DimV::At(_) => None,
                })
                .filter(|s| matches!(s, 1 | 2 | 4 | 8));
            if let Some(step) = step {
                match r.base {
                    ABase::At(Loc::Frame(o)) => {
                        self.a.lea(Rax, Mem::Index(Rbp, index, step as u8, o))
                    }
                    base => {
                        self.addr_of(Rax, base);
                        self.a.lea(Rax, Mem::Index(Rax, index, step as u8, 0));
                    }
                }
                return;
            }
            self.stride(Rcx, &rest, r.elem);
            self.a.imul_rr(W64, index, Rcx);
        }
        self.addr_of(Rax, r.base);
        self.a.alu_rr(Alu::Add, W64, Rax, index);
    }

    /// The value of a position known when compiling: `first`, `last` of an
    /// array whose length is known, constants, and `+`/`-` of them.
    fn const_position(&mut self, e: X) -> CR<Option<i128>> {
        Ok(match self.op(e) {
            Op::First => Some(0),
            Op::Last => self.static_length(self.arg(e, 0))?.map(|n| n as i128 - 1),
            // A chain from its left end, in a loop (LN-758).
            Op::Binary(op @ (BinOp::Add | BinOp::Sub)) => {
                let mut nodes = vec![e];
                let mut base = self.arg(e, 0);
                while matches!(self.op(base), Op::Binary(o) if o == op) {
                    nodes.push(base);
                    base = self.arg(base, 0);
                }
                let mut l = self.const_position(base)?;
                for n in nodes.into_iter().rev() {
                    let r = self.const_position(self.arg(n, 1))?;
                    l = match (l, r) {
                        (Some(l), Some(r)) if *op == BinOp::Add => Some(l + r),
                        (Some(l), Some(r)) => Some(l - r),
                        _ => None,
                    };
                }
                l
            }
            Op::Const(_) | Op::Load(_) | Op::Negate | Op::Binary(_) => self.fold(e),
            _ => None,
        })
    }

    /// The length `length` (a `.capacity()` instruction) has when it is known
    /// when compiling: a declared array's, or a function result's (whose
    /// size is always fixed). `last` of a call's result is then a
    /// constant, and the call is made once (R100).
    fn static_length(&mut self, length: X) -> CR<Option<u64>> {
        let (base, k) = match *self.op(length) {
            Op::LengthTop(false) => (self.arg(length, 0), 0),
            Op::LengthDim(k) => (self.arg(length, 0), k as usize),
            Op::LengthOf(slot, n, false) => {
                return Ok(match self.var_of(slot).map(|v| v.var.clone()) {
                    Some(Var::Array(r)) => match r.ty() {
                        Ty::A(_, dims) => match dims.get(n as usize) {
                            Some(Dim::Fixed(k)) if (n as usize) < dims.len() => Some(*k),
                            _ => None,
                        },
                        _ => None,
                    },
                    _ => None,
                })
            }
            _ => return Ok(None),
        };
        if !self.is_array(base)? {
            return Ok(None);
        }
        Ok(match self.array_ty(base) {
            Ok(Ty::A(_, dims)) => match dims.get(k) {
                Some(Dim::Fixed(n)) => Some(*n),
                _ => None,
            },
            _ => None,
        })
    }

    /// Is this expression a single value, as `expr` reads one: a value in
    /// rax, or a nullable single value, which is known present wherever it
    /// is used as a value (R82, LN-980), so its value is read.
    pub(super) fn is_single(&mut self, e: X) -> CR<bool> {
        Ok(match self.shape(e)? {
            Shape::Scalar => true,
            Shape::Obj(s) => self.nullable_base(s).is_some_and(|b| !b.is_agg()),
            _ => false,
        })
    }

    /// Is this expression an array value? A nullable named text is one
    /// where it is used as a value (it is known present there, R82).
    pub(super) fn is_array(&mut self, e: X) -> CR<bool> {
        Ok(match self.shape(e)? {
            Shape::Array => true,
            Shape::Obj(s) => self.text_len(s).is_some(),
            _ => false,
        })
    }

    /// What an expression is (a single value, an array, a record or
    /// nullable value in memory, or `null`), without evaluating it: read
    /// from the IR's static type of the instruction (LN-443). How a value
    /// is held is native code's own choice in three places, which the
    /// type alone doesn't settle, so there the slot or the callee says: a
    /// nullable proven present is read as a single value, a named text
    /// may be kept whole as one value, and a collection's type carries
    /// the order its name declares. In a test build every answer is also
    /// worked out the old way, from the slots and what was compiled
    /// (`derived_shape`), and the two must agree.
    pub(super) fn shape(&mut self, e: X) -> CR<Shape> {
        let held = self.derived_shape(e)?;
        let span = self.sp(e);
        let ty = self.ir.ty(e).clone();
        let read = match &ty {
            Type::Whole
            | Type::Float
            | Type::Float32
            | Type::Character
            | Type::Flag
            | Type::Bits(_)
            | Type::Byte
            | Type::Choice(_) => Shape::Scalar,
            Type::Null => Shape::Null,
            // Two words, kept in memory as a record is (LN-1403).
            Type::Record(_) | Type::Wide(_) => match self.sc_of(&ty, span)? {
                Some(sc) => Shape::Obj(sc),
                None => held,
            },
            Type::Array(..) | Type::Text(_) => Shape::Array,
            Type::Nullable(_)
            | Type::Collection(_)
            | Type::Connection(..)
            | Type::Void
            | Type::Unknown => held,
        };
        if cfg!(test) {
            assert!(
                read == held,
                "LN-443: the IR's type {ty:?} of `{}` (line {}) gives another shape than native code worked out",
                ir::opcode(self.op(e)),
                span.line
            );
        }
        Ok(read)
    }

    /// `shape` as worked out before native code read the IR's types
    /// (LN-443): from the slots' names and what was compiled. Kept for the
    /// places the type doesn't settle, and checked against the IR's in a
    /// test build.
    fn derived_shape(&mut self, e: X) -> CR<Shape> {
        // Text kept as one value is read as the array of its characters in
        // use (LN-195).
        Ok(match self.derived_shape_held(e)? {
            Shape::Obj(s) if matches!(self.agg_kind(s), Some(AggKind::Text(_))) => Shape::Array,
            other => other,
        })
    }

    fn derived_shape_held(&mut self, e: X) -> CR<Shape> {
        // A 128-bit number (LN-1403), or a nullable one; a range check that
        // narrows one to 64 bits gives a single value.
        match self.ir.ty(e).clone() {
            Type::Wide(w) => return Ok(Shape::Obj(self.wide_sc_of(w))),
            Type::Nullable(t) if matches!(*t, Type::Wide(_)) => {
                let Type::Wide(w) = *t else { unreachable!() };
                let w = self.wide_sc_of(w);
                return Ok(Shape::Obj(self.nullable(w)));
            }
            Type::Whole if matches!(self.op(e), Op::RangeCheck(_)) => return Ok(Shape::Scalar),
            _ => {}
        }
        let of = |sc: Sc| {
            if sc.is_agg() {
                Shape::Obj(sc)
            } else {
                Shape::Scalar
            }
        };
        Ok(match *self.op(e) {
            Op::Load(slot) => match self.var_of(slot).map(|v| &v.var) {
                Some(Var::Array(_)) => Shape::Array,
                Some(Var::Obj(o)) => Shape::Obj(o.sc),
                Some(Var::Coll(c)) => Shape::Coll(c.ty),
                _ => Shape::Scalar,
            },
            Op::MapLoad(slot) => {
                // `m[key]`: the value, or null (R92).
                let c = match self.var_of(slot).map(|v| &v.var) {
                    Some(Var::Coll(c)) => c.ty,
                    _ => return Ok(Shape::Scalar),
                };
                Shape::Obj(self.nullable(c.value))
            }
            Op::MethodAt(..) | Op::MethodTop(..) => {
                let (recv, m, _) = self.method_parts(e);
                self.lang_shape(m, recv)?
            }
            Op::ViewAt(..) | Op::ViewTop(_) | Op::ViewPath(..) | Op::ViewPathTop(..) => {
                Shape::Array
            }
            Op::Transpose(_) => Shape::Array,
            Op::LoadIndex(slot, n) => match self.var_of(slot).map(|v| &v.var) {
                Some(Var::Array(r)) if (n as usize) < r.dims.len() => Shape::Array,
                Some(Var::Array(r)) => of(r.elem),
                _ => Shape::Scalar,
            },
            Op::Const(k) => match &self.ir.consts[k as usize] {
                Value::Array(_) => Shape::Array,
                Value::Null => Shape::Null,
                _ => Shape::Scalar,
            },
            Op::Holes(_) => Shape::Array,
            Op::CallBuiltin(b, _) => {
                let name = ir::builtin_name(b);
                if let Some(s) = self.oven_shape(&name, e)? {
                    return Ok(s);
                }
                match name.as_str() {
                    "read_file" | "argument" => Shape::Array,
                    n => match crate::builtins::typed_result(n) {
                        Some(ty) => Shape::Obj(self.io_type(ty, self.sp(e))?),
                        None => Shape::Scalar,
                    },
                }
            }
            Op::Call(f, ..) => {
                let idx = f as usize;
                self.ensure_fn(idx)?;
                match self.funcs[idx].result {
                    Some(Ty::A(..)) => Shape::Array,
                    Some(Ty::S(s)) => of(s),
                    Some(Ty::C(c, _)) => Shape::Coll(c),
                    None => Shape::Scalar,
                }
            }
            Op::LoadPath(..) | Op::PathTop(_) => match self.path_ty(e)? {
                PathTy::Arr(..) => Shape::Array,
                PathTy::One(sc) => of(sc),
                PathTy::Coll(ct) => Shape::Coll(ct),
                PathTy::None => Shape::Scalar,
            },
            Op::MakeRecord(r, _) => {
                let norm = self.ir.records[r as usize].name.to_ascii_lowercase();
                match self.record_type(&norm, self.sp(e))? {
                    Some(sc) => Shape::Obj(sc),
                    None => Shape::Scalar,
                }
            }
            Op::RangeCheck(_) => self.shape(self.arg(e, 0))?,
            _ => Shape::Scalar,
        })
    }

    /// The static type of an array expression, without evaluating it: its
    /// element and every size the IR's type knows, read from the IR
    /// (LN-443). A size the IR leaves to run time may still be known here,
    /// where native code folds a view's constant length, so that one
    /// comes from what was compiled. In a test build the old derivation
    /// (`derived_array_ty`) must agree with every part the IR gives.
    pub(super) fn array_ty(&mut self, e: X) -> CR<Ty> {
        let held = self.derived_array_ty(e);
        let span = self.sp(e);
        let Type::Array(elem, dims) = self.ir.ty(e).clone() else {
            return held;
        };
        let held = held?;
        let Ty::A(held_elem, held_dims) = &held else {
            return Ok(held);
        };
        let Some(elem) = self.sc_of(&elem, span)? else {
            // An array of named texts: each is held as a row.
            return Ok(held);
        };
        if dims.len() != held_dims.len() {
            // A named text parameter's last dimension is its own.
            return Ok(held);
        }
        let read: Vec<Dim> = dims
            .iter()
            .zip(held_dims)
            .map(|(d, h)| match d {
                types::Dim::Fixed(n) => Dim::Fixed(*n),
                types::Dim::Dynamic => *h,
            })
            .collect();
        if cfg!(test) {
            assert!(
                elem == *held_elem && read == *held_dims,
                "LN-443: the IR's array type of `{}` (line {}) has another element or size than native code worked out: {elem:?} {read:?} against {held_elem:?} {held_dims:?}",
                ir::opcode(self.op(e)),
                span.line
            );
        }
        Ok(Ty::A(elem, read))
    }

    /// `array_ty` as worked out before native code read the IR's types
    /// (LN-443): from the slots, the views' brackets, and the callees.
    fn derived_array_ty(&mut self, e: X) -> CR<Ty> {
        // Text (LN-195): its characters in use, as many as it holds when
        // the program runs (a literal's, and a view's of constant length,
        // are known).
        if let Type::Text(_) = self.ir.ty(e) {
            let views = matches!(
                self.op(e),
                Op::Const(_)
                    | Op::ViewAt(..)
                    | Op::ViewTop(_)
                    | Op::ViewPath(..)
                    | Op::ViewPathTop(..)
            );
            if !views {
                return Ok(Ty::A(Sc::Char, vec![Dim::Dynamic]));
            }
        }
        let span = self.sp(e);
        let not = || unsupported(span, "not an array");
        match *self.op(e) {
            Op::ViewAt(..) | Op::ViewTop(_) | Op::ViewPath(..) | Op::ViewPathTop(..) => {
                let (base, brackets) = self.view_parts(e)?;
                let base = match base {
                    ViewBase::Slot(slot) => match self.var(slot)?.var {
                        Var::Array(r) => r.ty(),
                        _ => return Err(unsupported(self.sp(e), "not an array")),
                    },
                    ViewBase::Val(b) => self.array_ty(b)?,
                    ViewBase::Path => match self.path_ty(e)? {
                        PathTy::Arr(elem, dims) => Ty::A(elem, dims),
                        _ => return Err(unsupported(self.sp(e), "a view needs an array")),
                    },
                };
                match base {
                    Ty::A(elem, dims) if dims.len() >= brackets.len() => {
                        // A range keeps its dimension (its length, when known
                        // when compiling); an index drops it (R84).
                        let mut out = Vec::new();
                        for (k, (start, length)) in brackets.iter().enumerate() {
                            if let Some(l) = length {
                                out.push(self.view_length_ty(*start, *l, dims[k])?);
                            }
                        }
                        out.extend_from_slice(&dims[brackets.len()..]);
                        Ok(Ty::A(elem, out))
                    }
                    _ => Err(unsupported(self.sp(e), "a view needs an array")),
                }
            }
            Op::Transpose(id) => match self.array_ty(self.arg(e, 0))? {
                Ty::A(elem, dims) => {
                    let order = &self.ir.orders[id as usize];
                    Ok(Ty::A(
                        elem,
                        order.iter().map(|&k| dims[k as usize]).collect(),
                    ))
                }
                _ => Err(not()),
            },
            Op::Load(slot) => match self.var(slot)?.var {
                Var::Array(r) => Ok(r.ty()),
                _ => Err(not()),
            },
            Op::LoadIndex(slot, n) => match self.var(slot)?.var {
                Var::Array(r) => {
                    let Ty::A(elem, dims) = r.ty() else {
                        unreachable!()
                    };
                    Ok(Ty::A(elem, dims[(n as usize).min(dims.len())..].to_vec()))
                }
                _ => Err(not()),
            },
            Op::Const(k) => match &self.ir.consts[k as usize] {
                Value::Array(items) => Ok(Ty::A(
                    const_elem(items),
                    vec![Dim::Fixed(items.len() as u64)],
                )),
                _ => Err(not()),
            },
            Op::Holes(id) => match self.ir.holes[id as usize].1 {
                Some(n) => Ok(Ty::A(Sc::Char, vec![Dim::Fixed(n.max(1) as u64)])),
                None => Err(not()),
            },
            Op::CallBuiltin(b, _) if ir::builtin_name(b) == "argument" => {
                Ok(Ty::A(Sc::Bits(8), vec![Dim::Dynamic]))
            }
            Op::CallBuiltin(b, _) if ir::builtin_name(b) == "read_device" => {
                match self.oven_read_ty(e)? {
                    Some(t) => Ok(t),
                    None => Err(not()),
                }
            }
            Op::CallBuiltin(..) => Err(unsupported(
                self.sp(e),
                "`read_file` can only be assigned to a character array natively",
            )),
            Op::Call(f, ..) => {
                let idx = f as usize;
                self.ensure_fn(idx)?;
                self.funcs[idx]
                    .result
                    .clone()
                    .ok_or_else(|| unsupported(self.sp(e), "a procedure has no value"))
            }
            Op::LoadPath(..) | Op::PathTop(_) => match self.path_ty(e)? {
                PathTy::Arr(elem, dims) => Ok(Ty::A(elem, dims)),
                _ => Err(not()),
            },
            _ => Err(not()),
        }
    }

    /// Evaluate an array expression to a reference.
    pub(super) fn arr(&mut self, e: X) -> CR<ArrRef> {
        if self.cover.is_none() {
            return self.arr_node(e);
        }
        self.cover_enter(e);
        let r = self.arr_node(e);
        self.cover_exit(e, None);
        r
    }

    fn arr_node(&mut self, e: X) -> CR<ArrRef> {
        if let Shape::Obj(s) = self.shape(e)? {
            if let Some(n) = self.text_len(s) {
                // Text kept as one value: its characters in use.
                let o = self.obj(e)?;
                return Ok(self.text_ref(o.base, n as u64));
            }
        }
        let span = self.sp(e);
        match *self.op(e) {
            Op::ViewAt(..) | Op::ViewTop(_) | Op::ViewPath(..) | Op::ViewPathTop(..) => {
                self.view_place(e)
            }
            // A transpose (LN-475): the same elements, with the
            // dimensions and their steps in the new order; nothing copied.
            Op::Transpose(id) => {
                let r = self.arr(self.arg(e, 0))?;
                let steps = self.steps_of(&r);
                let order = self.ir.orders[id as usize].clone();
                Ok(ArrRef {
                    base: r.base,
                    elem: r.elem,
                    dims: order.iter().map(|&k| r.dims[k as usize]).collect(),
                    steps: Some(order.iter().map(|&k| steps[k as usize]).collect()),
                    text: None,
                })
            }
            Op::Load(slot) => match self.var(slot)?.var {
                Var::Array(r) => Ok(r),
                _ => Err(unsupported(span, "not an array")),
            },
            Op::LoadIndex(slot, _) => {
                let Var::Array(r) = self.var(slot)?.var else {
                    return Err(trap(
                        "L1010",
                        span,
                        "indexing something that is not an array",
                    ));
                };
                let args = self.argv(e);
                let idx = self.indices(&args, true)?;
                self.index_addr(&r, &idx, e);
                let slot = self.temp();
                self.a.store(W64, slot.mem(0), Rax);
                // An element of an array of texts: a text.
                if args.len() == r.dims.len() {
                    if let Some(n) = self.text_len(r.elem) {
                        return Ok(self.text_ref(ABase::Via(slot), n as u64));
                    }
                }
                Ok(r.rows(args.len(), ABase::Via(slot)))
            }
            Op::Const(k) => match &self.ir.consts[k as usize] {
                Value::Array(items) => {
                    let elem = const_elem(items);
                    let s = const_bytes(items);
                    let sym = self.string(&s);
                    let n = s.len() as u64;
                    Ok(ArrRef {
                        base: ABase::At(Loc::Sym(sym, 0)),
                        elem,
                        dims: vec![DimV::K(n)],
                        steps: None,
                        // A text literal is text as long as it is (LN-195).
                        text: items.is_text().then_some(DimV::K(n)),
                    })
                }
                _ => Err(unsupported(span, "not an array")),
            },
            Op::Holes(id) => Ok(self.holes_value(e, id)?.0),
            Op::CallBuiltin(b, _) if ir::builtin_name(b) == "argument" => {
                let args = self.argv(e);
                self.io_argument(&args, e)
            }
            Op::CallBuiltin(b, _) if ir::builtin_name(b) == "read_device" => {
                match self.oven_read_device(e)? {
                    Some(r) => Ok(r),
                    None => Err(unsupported(span, "not an array")),
                }
            }
            Op::CallBuiltin(..) => Err(unsupported(
                span,
                "`read_file` can only be assigned to a character array natively",
            )),
            Op::Call(..) => match self.user_call(e, None)? {
                Some(Called::Array(r)) => Ok(r),
                _ => Err(unsupported(span, "not an array")),
            },
            Op::LoadPath(..) | Op::PathTop(_) => match self.place(e)? {
                Place::Arr(r) => Ok(r),
                Place::Elem(base, sc) => match self.text_len(sc) {
                    Some(n) => Ok(self.text_ref(base, n as u64)),
                    None => Err(unsupported(span, "not an array")),
                },
            },
            _ => Err(unsupported(span, "not an array")),
        }
    }

    /// rax = 1 if two arrays are equal (VM: `equal`).
    fn array_equal(&mut self, l: &ArrRef, r: &ArrRef, span: Span) -> CR<()> {
        if l.elem != r.elem || l.dims.len() != r.dims.len() {
            return Err(unsupported(
                span,
                format!(
                    "can't compare a {} with a {}",
                    l.ty().describe(),
                    r.ty().describe()
                ),
            ));
        }
        // Text against text compares the characters in use: different
        // lengths are unequal (LN-233).
        if l.text.is_some() && r.text.is_some() && l.dims.len() == 1 {
            if let (DimV::K(a), DimV::K(b)) = (l.dims[0], r.dims[0]) {
                if a != b {
                    self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
                    return Ok(());
                }
            }
            self.needs_rows(l, span, "comparing text")?;
            self.needs_rows(r, span, "comparing text")?;
            let (unequal, done) = (self.a.new_label(), self.a.new_label());
            self.addr_of(Rsi, l.base);
            self.addr_of(Rdi, r.base);
            self.dim(Rcx, l.dims[0]);
            self.dim(Rdx, r.dims[0]);
            self.a.cmp_rr(W64, Rcx, Rdx);
            self.a.jcc(Cond::Ne, unequal);
            self.a.cmp_rr(W32, Rax, Rax);
            self.a.repe_cmpsb();
            self.a.setcc(Cond::E, Rax);
            self.a.movzx_r8(W32, Rax, Rax);
            self.a.jmp(done);
            self.a.bind(unequal);
            self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
            self.a.bind(done);
            return Ok(());
        }
        let msg = format!(
            "cannot compare arrays of different lengths ({} and {})",
            ph('d', 0),
            ph('d', 1)
        );
        let d = Diagnostic::error("L1011", span, msg)
            .with_help("an array compares only with one of its length; text compares with characters through a window as long as the text (LN-233)");
        for k in 0..l.dims.len() {
            match (l.dims[k], r.dims[k]) {
                (DimV::K(a), DimV::K(b)) if a == b => {}
                (DimV::K(a), DimV::K(b)) if k == 0 => {
                    let mut d = d.clone();
                    d.message = d.message.replacen(&ph('d', 0), &a.to_string(), 1).replacen(
                        &ph('d', 1),
                        &b.to_string(),
                        1,
                    );
                    return Err(type_error(d));
                }
                (DimV::K(_), DimV::K(_)) => {
                    return Err(unsupported(
                        span,
                        "the rows of these arrays differ in length",
                    ))
                }
                (a, b) => {
                    let fail = self.rt.fail;
                    let stub = self.stub(&d, fail, vec![]);
                    self.dim(Rdx, a);
                    self.dim(R8, b);
                    self.a.cmp_rr(W64, Rdx, R8);
                    self.a.jcc(Cond::Ne, stub);
                }
            }
        }
        if matches!(l.elem, Sc::Float | Sc::Float32) {
            // The VM compares element by element, and a float is never
            // compared with `==` (LN-1182).
            return Err(type_error(types::float_order().at(span)));
        }
        if l.steps.is_some() || r.steps.is_some() {
            // A block or a column (R84): element by element, in place.
            return self.equal_strided(l, r);
        }
        let rest = l.dims[1..].to_vec();
        self.stride(R10, &rest, l.elem);
        self.dim(Rcx, l.dims[0]);
        self.a.imul_rr(W64, Rcx, R10);
        self.addr_of(Rsi, l.base);
        self.addr_of(Rdi, r.base);
        self.a.cmp_rr(W32, Rax, Rax);
        self.a.repe_cmpsb();
        self.a.setcc(Cond::E, Rax);
        self.a.movzx_r8(W32, Rax, Rax);
        Ok(())
    }

    // ----- records and nullable values in memory (R79, R82, R91) -----------

    /// Fresh frame storage for a record or nullable value.
    fn temp_obj(&mut self, sc: Sc, span: Span) -> CR<Loc> {
        let was = self.f.is_init;
        self.f.is_init = false;
        let r = self.alloc(sc.size() as u64, 8, span);
        self.f.is_init = was;
        r
    }

    /// `base`, `off` bytes further on.
    fn offset_base(&mut self, base: ABase, off: u32) -> ABase {
        match base {
            ABase::At(loc) => ABase::At(loc.plus(off as i32)),
            ABase::Via(_) if off == 0 => base,
            ABase::Via(slot) => {
                self.a.load(W64, Rax, slot.mem(0));
                self.a.alu_ri(Alu::Add, W64, Rax, off as i32);
                self.rax_base()
            }
        }
    }

    /// The address in rax, kept in a slot.
    fn rax_base(&mut self) -> ABase {
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        ABase::Via(t)
    }

    fn zero(&mut self, dst: ABase, bytes: u64) {
        self.addr_of(Rdi, dst);
        self.imm(Rcx, bytes as i64);
        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        self.a.rep_stos(1);
    }

    fn copy_bytes(&mut self, src: ABase, dst: ABase, bytes: u64) {
        self.addr_of(Rsi, src);
        self.addr_of(Rdi, dst);
        self.imm(Rcx, bytes as i64);
        self.a.rep_movsb();
    }

    /// The single value at the address in rax, into rax. A nullable value
    /// used as a single value is known present (the checker proves it,
    /// R82), so its value is read.
    fn load_value(&mut self, sc: Sc, span: Span) -> CR<Val> {
        let s = self.nullable_base(sc).unwrap_or(sc);
        // A 128-bit number where 64 bits are wanted: its low word, where its
        // range is checked or proved (LN-1403).
        if self.is_wide(s) {
            self.a.load(W64, Rax, Mem::Base(Rax, 0));
            return Ok(Val::of(Sc::Int));
        }
        if s.is_agg() {
            return Err(unsupported(span, "a record can't be used here"));
        }
        self.load_elem(Rax, s, Mem::Base(Rax, 0));
        Ok(Val::of(s))
    }

    /// Evaluate a record or nullable expression to where its value is.
    pub(super) fn obj(&mut self, e: X) -> CR<ObjRef> {
        if self.cover.is_none() {
            return self.obj_node(e);
        }
        self.cover_enter(e);
        let r = self.obj_node(e);
        self.cover_exit(e, None);
        r
    }

    fn obj_node(&mut self, e: X) -> CR<ObjRef> {
        let span = self.sp(e);
        let not = || unsupported(span, "a record or nullable value is needed here");
        // A 128-bit value computed here (LN-1403).
        if self.wide_at(e)
            && matches!(
                self.op(e),
                Op::Const(_)
                    | Op::Binary(_)
                    | Op::Negate
                    | Op::CallBuiltin(..)
                    | Op::Convert(_)
                    | Op::ProductConvert(_)
            )
        {
            return self.wide_value(e);
        }
        match *self.op(e) {
            Op::Load(slot) => match self.var(slot)?.var {
                Var::Obj(o) => Ok(o),
                _ => Err(not()),
            },
            Op::LoadIndex(slot, _) => match self.var(slot)?.var {
                Var::Array(r) => {
                    let args = self.argv(e);
                    self.element_obj(&r, &args, e)
                }
                _ => Err(not()),
            },
            Op::MapLoad(slot) => match self.var(slot)?.var {
                Var::Coll(c) => {
                    let want = self.nullable(c.ty.value);
                    let at = ABase::At(self.temp_obj(want, span)?);
                    let key = self.arg(e, 0);
                    self.map_load(&c, key, at, span)?;
                    Ok(ObjRef { base: at, sc: want })
                }
                _ => Err(not()),
            },
            Op::MethodAt(..) | Op::MethodTop(..) => self.lang_obj(e, None),
            Op::LoadPath(..) | Op::PathTop(_) => match self.walk(e)? {
                Reached::Obj(o) => Ok(o),
                _ => Err(not()),
            },
            Op::Call(..) | Op::CallBuiltin(..) => match self.user_call(e, None)? {
                Some(Called::Obj(o)) => Ok(o),
                _ => Err(not()),
            },
            Op::MakeRecord(r, _) => {
                let norm = self.ir.records[r as usize].name.to_ascii_lowercase();
                let sc = self.record_type(&norm, span)?.ok_or_else(not)?;
                let at = ABase::At(self.temp_obj(sc, span)?);
                self.construct(at, sc, e)?;
                Ok(ObjRef { base: at, sc })
            }
            Op::RangeCheck(id) => {
                let value = self.arg(e, 0);
                let (low, high, dest, audit, den) = &self.ir.ranges[id as usize];
                if audit.is_some() {
                    // `--audit-checks`: a check proved to never fail stays
                    // out of native code.
                    return self.obj(value);
                }
                // A nullable whole number: checked when present, as the VM
                // does (`null` passes).
                let (wlow, whigh) = (*low, *high);
                let (low, high, den) = (low.clamp_i128(), high.clamp_i128(), *den);
                let dest = dest.clone();
                let o = self.obj(value)?;
                // The range's width, where the value narrows to it.
                let target = self.width_at(e);
                // A number beyond 64 bits (LN-1403, LN-1940), or a
                // nullable one; narrowed to a narrower range's width, its
                // low words.
                if let Some(from) = self.wide_width(o.sc) {
                    self.wide_range_check(&o, (wlow, whigh, den), &dest, span);
                    return Ok(match target {
                        Some(t) if t < from => ObjRef {
                            base: o.base,
                            sc: self.wide_sc_of(t),
                        },
                        _ => o,
                    });
                }
                if let Some(from) = self.nullable_base(o.sc).and_then(|b| self.wide_width(b)) {
                    let w = self.wide_sc_of(from);
                    let skip = self.a.new_label();
                    self.addr_of(Rax, o.base);
                    self.a.load_u8(Rcx, Mem::Base(Rax, w.size() as i32));
                    self.a.test_rr(W32, Rcx, Rcx);
                    self.a.jcc(Cond::E, skip);
                    self.wide_range_check(
                        &ObjRef {
                            base: o.base,
                            sc: w,
                        },
                        (wlow, whigh, den),
                        &dest,
                        span,
                    );
                    self.a.bind(skip);
                    let Some(t) = target.filter(|t| *t < from) else {
                        return Ok(o);
                    };
                    // Copied narrowed, with its presence byte where the
                    // narrower one has it.
                    let tw = self.wide_sc_of(t);
                    let tn = self.nullable(tw);
                    let dst = ABase::At(self.temp_obj(tn, span)?);
                    self.zero(dst, tn.size() as u64);
                    let done = self.a.new_label();
                    self.addr_of(Rax, o.base);
                    self.a.load_u8(Rcx, Mem::Base(Rax, w.size() as i32));
                    self.a.test_rr(W32, Rcx, Rcx);
                    self.a.jcc(Cond::E, done);
                    self.copy_bytes(o.base, dst, tw.size() as u64);
                    self.addr_of(Rcx, dst);
                    self.a.mov_ri(W32, Rax, 1);
                    self.a.store8(Mem::Base(Rcx, tw.size() as i32), Rax);
                    self.a.bind(done);
                    return Ok(ObjRef { base: dst, sc: tn });
                }
                if self.nullable_base(o.sc) != Some(Sc::Int) {
                    return Err(trap(
                        "L1010",
                        span,
                        "only whole numbers have a range, found a record",
                    ));
                }
                let skip = self.a.new_label();
                self.addr_of(Rax, o.base);
                self.a.load_u8(Rcx, Mem::Base(Rax, Sc::Int.size() as i32));
                self.a.test_rr(W32, Rcx, Rcx);
                self.a.jcc(Cond::E, skip);
                self.a.load(W64, Rax, Mem::Base(Rax, 0));
                self.range_check((low, high, den), &dest, span);
                self.a.bind(skip);
                Ok(o)
            }
            _ => Err(not()),
        }
    }

    /// An element of an array of records or nullable values.
    fn element_obj(&mut self, r: &ArrRef, indices: &[X], x: X) -> CR<ObjRef> {
        if indices.len() != r.dims.len() || !r.elem.is_agg() {
            return Err(unsupported(
                self.sp(x),
                "a record or nullable value is needed here",
            ));
        }
        let idx = self.indices(indices, true)?;
        self.index_addr(r, &idx, x);
        let base = self.rax_base();
        Ok(ObjRef { base, sc: r.elem })
    }

    /// A single value (in rax) stored where a `want` is declared or
    /// initialized: bit patterns are sized (VM: `size_bits`); any other
    /// type must match, as for declarations.
    fn init_check(&mut self, want: Sc, v: Val, span: Span) -> CR<()> {
        if let (Sc::Bits(w), Sc::Bits(_)) = (want, v.sc) {
            types::size_bits(v.sc.operand(v.lit), w).map_err(|f| type_error(f.at(span)))?;
            self.fit_check(v, w, span);
            return Ok(());
        }
        if v.sc != want {
            return Err(unsupported(
                span,
                format!(
                    "a {} is stored where a {} is held",
                    v.sc.describe(),
                    want.describe()
                ),
            ));
        }
        Ok(())
    }

    /// Write the value of `e`, as a `want`, to `dst`. A value goes into a
    /// nullable as present; `null` clears it to zero bytes. `fresh`: `dst`
    /// is new storage that `e` can't see, so literals and calls build their
    /// value in place; otherwise the value is built apart and copied.
    fn store_value(&mut self, dst: ABase, want: Sc, e: X, fresh: bool, span: Span) -> CR<()> {
        if let Some(AggKind::Text(n)) = self.agg_kind(want).cloned() {
            // Text kept as one value (LN-195, R95): fresh storage holds no
            // text yet, so it is emptied first.
            if fresh {
                self.zero(dst, want.size() as u64);
            }
            return self.fit_text(dst, n, e, span);
        }
        // A 128-bit number stored where 64 bits are held: narrowed, its
        // range checked or proved (LN-1403).
        if want == Sc::Int && self.wide_at(e) {
            let v = self.expr(e)?;
            self.addr_of(Rcx, dst);
            self.store_elem(want, Mem::Base(Rcx, 0), Rax);
            let _ = v;
            return Ok(());
        }
        // A 64-bit number stored where 128 or 256 bits are held: widened.
        if let Some(w) = self.wide_width(want) {
            if !self.wide_at(e) && self.is_single(e)? {
                let v = self.expr(e)?;
                if v.sc != Sc::Int {
                    return Err(unsupported(
                        self.sp(e),
                        format!(
                            "a {} is stored where a whole number is held",
                            v.sc.describe()
                        ),
                    ));
                }
                self.widen_rax_to(dst, w);
                return Ok(());
            }
            // A 128-bit one where 256 bits are held: widened too.
            if self.width_at(e).is_some_and(|from| from < w) {
                let o = self.wide_obj_in(e, w)?;
                self.copy_bytes(o.base, dst, want.size() as u64);
                return Ok(());
            }
        }
        if !want.is_agg() {
            // A nullable value is known present here (R82).
            if !self.is_single(e)? {
                return Err(unsupported(self.sp(e), "a single value is needed here"));
            }
            let v = self.expr(e)?;
            if fresh {
                self.init_check(want, v, span)?;
            } else {
                self.store_check(want, v, span)?;
            }
            self.addr_of(Rcx, dst);
            self.store_elem(want, Mem::Base(Rcx, 0), Rax);
            return Ok(());
        }
        let shape = self.shape(e)?;
        let Some(base) = self.nullable_base(want) else {
            // A record.
            return match shape {
                Shape::Obj(s) if s == want || self.nullable_base(s) == Some(want) => {
                    self.store_same(dst, want, e, fresh)
                }
                _ => Err(unsupported(
                    self.sp(e),
                    "a record is stored only where the same record is held",
                )),
            };
        };
        match shape {
            Shape::Null => {
                self.zero(dst, want.size() as u64);
                return Ok(());
            }
            Shape::Obj(s) if s == want => return self.store_same(dst, want, e, fresh),
            _ => {}
        }
        // A value, which is then present.
        if let Some(AggKind::Text(n)) = self.agg_kind(base).cloned() {
            // Text: fitted to its capacity (LN-195, R95).
            if fresh {
                self.zero(dst, want.size() as u64);
            }
            self.fit_text(dst, n, e, span)?;
        } else if self.is_wide(base) && !self.wide_at(e) && self.is_single(e)? {
            // A 64-bit number into a nullable 128-bit or 256-bit one:
            // widened.
            let w = self.wide_width(base).unwrap_or(crate::types::Width::W128);
            let v = self.expr(e)?;
            if v.sc != Sc::Int {
                return Err(unsupported(self.sp(e), "a whole number is needed here"));
            }
            let t = self.temp();
            self.a.store(W64, t.mem(0), Rax);
            self.zero(dst, want.size() as u64);
            self.a.load(W64, Rax, t.mem(0));
            self.widen_rax_to(dst, w);
        } else if let Some((w, _)) = self
            .wide_width(base)
            .zip(self.width_at(e))
            .filter(|(w, from)| from < w)
        {
            // A narrower number beyond 64 bits into a nullable wider one: a
            // null one stays null.
            self.zero(dst, want.size() as u64);
            if let Shape::Obj(s) = shape {
                if let Some(b) = self.nullable_base(s) {
                    let done = self.a.new_label();
                    let o = self.obj(e)?;
                    self.addr_of(Rax, o.base);
                    self.a.load_u8(Rcx, Mem::Base(Rax, b.size() as i32));
                    self.a.test_rr(W32, Rcx, Rcx);
                    self.a.jcc(Cond::E, done);
                    self.extend(
                        &ObjRef {
                            base: o.base,
                            sc: b,
                        },
                        dst,
                        w,
                    );
                    self.addr_of(Rcx, dst);
                    self.a.mov_ri(W32, Rax, 1);
                    self.a.store8(Mem::Base(Rcx, base.size() as i32), Rax);
                    self.a.bind(done);
                    return Ok(());
                }
            }
            let o = self.wide_obj_in(e, w)?;
            self.copy_bytes(o.base, dst, base.size() as u64);
        } else if base == Sc::Int && self.wide_at(e) {
            // A 128-bit number into a nullable 64-bit one: narrowed.
            let v = self.expr(e)?;
            let _ = v;
            let t = self.temp();
            self.a.store(W64, t.mem(0), Rax);
            self.zero(dst, want.size() as u64);
            self.a.load(W64, Rax, t.mem(0));
            self.addr_of(Rcx, dst);
            self.store_elem(base, Mem::Base(Rcx, 0), Rax);
        } else if base.is_agg() {
            let same = match shape {
                Shape::Obj(s) => s == base || self.nullable_base(s) == Some(base),
                _ => false,
            };
            if !same {
                return Err(unsupported(
                    self.sp(e),
                    "a record is stored only where the same record is held",
                ));
            }
            let o = self.obj(e)?;
            self.zero(dst, want.size() as u64);
            self.copy_bytes(o.base, dst, base.size() as u64);
        } else {
            if shape != Shape::Scalar {
                return Err(unsupported(self.sp(e), "a single value is needed here"));
            }
            let v = self.expr(e)?;
            // The VM stores into a null value without checking its type.
            self.init_check(base, v, span)?;
            let t = self.temp();
            self.a.store(W64, t.mem(0), Rax);
            self.zero(dst, want.size() as u64);
            self.a.load(W64, Rax, t.mem(0));
            self.addr_of(Rcx, dst);
            self.store_elem(base, Mem::Base(Rcx, 0), Rax);
        }
        self.addr_of(Rcx, dst);
        self.a.mov_ri(W32, Rax, 1);
        self.a.store8(Mem::Base(Rcx, base.size() as i32), Rax);
        Ok(())
    }

    /// Store a record or nullable `e` of type `want` (or a nullable record
    /// known present, for a record `want`).
    fn store_same(&mut self, dst: ABase, want: Sc, e: X, fresh: bool) -> CR<()> {
        if fresh {
            let exact = self.shape(e)? == Shape::Obj(want);
            match *self.op(e) {
                Op::MakeRecord(..) => return self.construct(dst, want, e),
                Op::MethodAt(..) | Op::MethodTop(..) if exact => {
                    // Written straight into `dst`.
                    self.lang_obj(e, Some(dst))?;
                    return Ok(());
                }
                Op::MapLoad(slot) if exact => {
                    let Var::Coll(c) = self.var(slot)?.var else {
                        unreachable!("a collection")
                    };
                    let key = self.arg(e, 0);
                    return self.map_load(&c, key, dst, self.sp(e));
                }
                Op::Call(..) | Op::CallBuiltin(..) if exact && !self.wide_at(e) => {
                    // The callee writes straight into `dst`.
                    self.user_call(e, Some(dst))?;
                    return Ok(());
                }
                _ => {}
            }
        }
        let o = self.obj(e)?;
        self.copy_bytes(o.base, dst, want.size() as u64);
        Ok(())
    }

    /// A record literal (R87, an IR `MakeRecord`), built in `dst`: zero
    /// bytes, then each field in the order written, as the VM evaluates
    /// them.
    fn construct(&mut self, dst: ABase, sc: Sc, lit: X) -> CR<()> {
        self.zero(dst, sc.size() as u64);
        let fields = self.fields(sc);
        let Op::MakeRecord(r, layout) = *self.op(lit) else {
            unreachable!("a record literal")
        };
        let info = self.ir.records[r as usize].clone();
        let layout = &self.ir.layouts[layout as usize];
        for (k, fit) in layout.iter().zip(self.argv(lit)) {
            let norm = &info.fields[*k];
            let fspan = self.sp(fit);
            let f = fields
                .iter()
                .find(|f| f.norm == *norm)
                .cloned()
                .ok_or_else(|| unsupported(fspan, format!("no field `{}`", info.texts[*k])))?;
            let at = self.offset_base(dst, f.offset);
            if let Some((ty, cap)) = f.coll {
                // An outcome's collection payload (LN-1105): copied in,
                // as a declaration copies one (`CopyCollection`: the
                // capacity, then the collection).
                let value = self.arg(fit, 1);
                if self.shape(value)? != Shape::Coll(ty) {
                    return Err(unsupported(
                        fspan,
                        "a collection payload is built from a collection of the same items",
                    ));
                }
                let src = self.coll(value)?;
                let field = CollRef {
                    base: at,
                    ty,
                    cap: Some(cap),
                };
                self.coll_assign(&src, &field, fspan)?;
                continue;
            }
            let init = self.init_of(self.arg(fit, self.argv(fit).len() - 1));
            let name = self.field_name(r, *k);
            if let Some(n) = f.named {
                // Fitted to its capacity (LN-195, R95).
                let dims = f.dims.clone();
                self.init_texts(at, &dims, n, &init, fspan)?;
            } else if f.dims.is_empty() {
                let IInit::Expr(e) = init else {
                    return Err(unsupported(
                        fspan,
                        "only arrays take `{ ... }` initializers",
                    ));
                };
                self.store_value(at, f.elem, e, true, fspan)?;
            } else {
                let r = ArrRef {
                    base: at,
                    elem: f.elem,
                    dims: f.dims.iter().map(|&d| DimV::K(d)).collect(),
                    steps: None,
                    text: None,
                };
                self.init_array(&name, &init, &r, fspan)?;
            }
        }
        Ok(())
    }

    /// Initialize an array field, as a declaration would (VM: `Fit`).
    fn init_array(&mut self, name: &Name, init: &IInit, r: &ArrRef, span: Span) -> CR<()> {
        let dims = r.fixed_dims().expect("fields have fixed sizes");
        match init {
            IInit::Fill { value, .. } => {
                let value = *value;
                if r.elem.is_agg() {
                    return self.fill_agg(r, value, span);
                }
                if !self.is_single(value)? {
                    return Err(unsupported(self.sp(value), "fill values are single values"));
                }
                let v = self.expr(value)?;
                self.init_check(r.elem, v, span)?;
                let count: u64 = dims.iter().product();
                self.addr_of(Rdi, r.base);
                self.imm(Rcx, count as i64);
                self.fill_stos(r.elem);
                Ok(())
            }
            IInit::List { .. } => {
                let mut index = 0u64;
                self.init_list((name, span), init, &dims, r.elem, r.base, &mut index)
            }
            IInit::Expr(e) => self.array_expr_into(name, span, *e, r),
        }
    }

    /// An array field initialized from text, `read_file`, or an array.
    fn array_expr_into(&mut self, name: &Name, span: Span, e: X, r: &ArrRef) -> CR<()> {
        if let Some(s) = self.text_const(e) {
            // Text pads the field (R21).
            let (DimV::K(n), 1, Sc::Char) = (r.dims[0], r.dims.len(), r.elem) else {
                return Err(unsupported(
                    self.sp(e),
                    "text initializes a one-dimensional character array",
                ));
            };
            if s.len() as u64 > n {
                return Err(trap("L0620", span, "text is longer than the array"));
            }
            let src = self.string(&s);
            self.addr_of(Rdi, r.base);
            self.a.lea(Rsi, Mem::Symbol(src, 0));
            self.imm(Rcx, s.len() as i64);
            self.a.rep_movsb();
            self.imm(Rcx, (n - s.len() as u64) as i64);
            self.a.mov_ri(W32, Rax, b' ' as i32);
            self.a.rep_stos(1);
            return Ok(());
        }
        if let Op::CallBuiltin(ir::Builtin::ReadFile, _) = self.op(e) {
            let path = self.arg(e, 0);
            return self.read_file_into(r, path, self.sp(e), span, StoreMode::Declare);
        }
        if self.shape(e)? != Shape::Array {
            return Err(unsupported(self.sp(e), "an array needs an array value"));
        }
        let Ty::A(elem, src_dims) = self.array_ty(e)? else {
            unreachable!()
        };
        if elem != r.elem || src_dims.len() != r.dims.len() {
            return Err(unsupported(
                self.sp(e),
                format!(
                    "`{}` holds a {}, not a {}",
                    name.text,
                    r.ty().describe(),
                    Ty::A(elem, src_dims).describe()
                ),
            ));
        }
        let exact = src_dims
            .iter()
            .zip(&r.dims)
            .all(|(s, d)| matches!((s, d), (Dim::Fixed(a), DimV::K(b)) if a == b));
        if exact && matches!(self.op(e), Op::Call(..)) {
            self.user_call(e, Some(r.base))?;
            return Ok(());
        }
        let src = self.arr(e)?;
        self.copy_array(&src, r, span, StoreMode::Declare)
    }

    /// `{ all := value }` for an array of records or nullable values: `null`
    /// is zero bytes; anything else is built once and copied to each item.
    pub(super) fn fill_agg(&mut self, r: &ArrRef, value: X, span: Span) -> CR<()> {
        let count: u64 = r.fixed_dims().expect("fixed sizes").iter().product();
        let size = r.elem.size() as u64;
        if self.shape(value)? == Shape::Null {
            if self.nullable_base(r.elem).is_none() {
                return Err(unsupported(
                    self.sp(value),
                    "`null` goes only into nullable values",
                ));
            }
            self.zero(r.base, count * size);
            return Ok(());
        }
        let t = self.temp_obj(r.elem, span)?;
        self.store_value(ABase::At(t), r.elem, value, true, span)?;
        let top = self.a.new_label();
        self.addr_of(Rdi, r.base);
        self.imm(R8, count as i64);
        self.a.bind(top);
        self.a.lea(Rsi, t.mem(0));
        self.imm(Rcx, size as i64);
        self.a.rep_movsb();
        self.a.alu_ri(Alu::Sub, W64, R8, 1);
        self.a.jcc(Cond::Ne, top);
        Ok(())
    }

    // ----- calls -------------------------------------------------------------

    /// Call a user function or procedure. Arguments are evaluated left to
    /// right into slots, then copied to the outgoing area. Arrays are passed
    /// by reference (pointer and lengths), and so are records and nullable
    /// values (a pointer); they are read-only in the callee. An array,
    /// record, or nullable result goes to `dest`, or to a new temporary.
    fn call_user(
        &mut self,
        idx: usize,
        args: &[X],
        span: Span,
        dest: Option<ABase>,
    ) -> CR<Option<Called>> {
        self.ensure_fn(idx)?;
        let params = self.funcs[idx].params.clone();
        let result = match &self.funcs[idx].result {
            None if self.funcs[idx].status == Status::Compiling => {
                self.predicted_result(idx, span)?
            }
            r => r.clone(),
        };
        let is_procedure = self.funcs[idx].info.is_procedure;
        let fname = self.funcs[idx].info.name.clone();
        if params.len() != args.len() {
            return Err(unsupported(
                span,
                format!("`{fname}` takes {} argument(s)", params.len()),
            ));
        }
        enum Word {
            Slot(Loc),
            K(i64),
        }
        let mut words = Vec::new();
        let mut fits = Vec::new();
        for (k, (&arg, pty)) in args.iter().zip(&params).enumerate() {
            match pty {
                Ty::S(ps) if ps.is_agg() => {
                    let ps = *ps;
                    // The argument itself if it has the parameter's type (a
                    // nullable record known present holds the record at its
                    // start); otherwise it is converted into a temporary.
                    let fits = match self.shape(arg)? {
                        Shape::Obj(s) => s == ps || self.nullable_base(s) == Some(ps),
                        _ => false,
                    };
                    let base = if fits {
                        let o = self.obj(arg)?;
                        if is_procedure && self.arg_is_global(arg) {
                            // As for arrays: the procedure may change it.
                            let t = ABase::At(self.temp_obj(ps, self.sp(arg))?);
                            let old = self.tag_item(Ins::Snapshot);
                            self.copy_bytes(o.base, t, ps.size() as u64);
                            self.untag(old);
                            t
                        } else {
                            o.base
                        }
                    } else {
                        let t = ABase::At(self.temp_obj(ps, self.sp(arg))?);
                        self.store_value(t, ps, arg, true, self.sp(arg))?;
                        t
                    };
                    let t = self.temp();
                    self.addr_of(Rax, base);
                    self.a.store(W64, t.mem(0), Rax);
                    words.push(Word::Slot(t));
                }
                Ty::S(ps) => {
                    if self.is_array(arg)? {
                        return Err(unsupported(
                            self.sp(arg),
                            format!("argument {} of `{fname}` is an array, but the parameter is a single value", k + 1),
                        ));
                    }
                    let v = self.expr(arg)?;
                    if let (Sc::Bits(_), Sc::Bits(0)) = (*ps, v.sc) {
                        // A bit-pattern literal takes its parameter's
                        // width, and must fit it, as on the VM (LN-119).
                        self.init_check(*ps, v, self.sp(arg))?;
                    } else if v.sc != *ps {
                        return Err(unsupported(
                            self.sp(arg),
                            format!(
                                "argument {} of `{fname}` is a {}, but its parameter `{}` holds a {}",
                                k + 1,
                                v.sc.describe(),
                                self.funcs[idx].info.locals[k].name.text,
                                ps.describe()
                            ),
                        ));
                    }
                    let t = self.temp();
                    self.a.store(W64, t.mem(0), Rax);
                    words.push(Word::Slot(t));
                }
                Ty::C(pc, _) => {
                    // Passed by address, read-only (R92).
                    if self.shape(arg)? != Shape::Coll(*pc) {
                        return Err(unsupported(
                            self.sp(arg),
                            format!(
                                "argument {} of `{fname}` must be a {} of the same items",
                                k + 1,
                                pc.kind.word()
                            ),
                        ));
                    }
                    let mut c = self.coll(arg)?;
                    if is_procedure && self.arg_is_global(arg) {
                        // As for arrays: the procedure may change it.
                        c = self.coll_snapshot(&c, self.sp(arg))?;
                    }
                    let t = self.temp();
                    self.addr_of(Rax, c.base);
                    self.a.store(W64, t.mem(0), Rax);
                    words.push(Word::Slot(t));
                }
                Ty::A(Sc::Char, pdims) if pdims.len() == 1 && !self.is_array(arg)? => {
                    // A single character passed as text is a text of one
                    // (VM: `CharAsText`, R21).
                    let v = self.expr(arg)?;
                    if v.sc != Sc::Char {
                        return Err(unsupported(
                            self.sp(arg),
                            format!("argument {} of `{fname}` must be text", k + 1),
                        ));
                    }
                    let c = self.temp();
                    self.a.store(W64, c.mem(0), Rax);
                    let buf = self.temp_array(Sc::Char, &[1], self.sp(arg))?;
                    self.addr_of(Rdi, buf.base);
                    self.a.load(W64, Rax, c.mem(0));
                    self.a.store8(Mem::Base(Rdi, 0), Rax);
                    let t = self.temp();
                    self.a.store(W64, t.mem(0), Rdi);
                    words.push(Word::Slot(t));
                    words.push(Word::K(1));
                    match self.param_text(idx, k) {
                        Some(Some(n)) => {
                            if n == 0 {
                                let d = Diagnostic::error(
                                    "L1011",
                                    span,
                                    "text of 1 characters doesn't fit in a text of 0",
                                )
                                .with_help(
                                    "text longer than where it is stored is never cut (LN-232)",
                                );
                                return Err(type_error(d));
                            }
                            words.push(Word::K(n as i64));
                        }
                        Some(None) => words.push(Word::K(1)),
                        None => {}
                    }
                }
                Ty::A(pe, pdims) => {
                    if !self.is_array(arg)? {
                        return Err(unsupported(
                            self.sp(arg),
                            format!("argument {} of `{fname}` must be an array", k + 1),
                        ));
                    }
                    let mut r = self.arr(arg)?;
                    // `""` is no bytes too (LN-405).
                    if r.elem == Sc::Char
                        && *pe == Sc::Bits(8)
                        && self.text_const(arg).is_some_and(|t| t.is_empty())
                    {
                        r.elem = *pe;
                    }
                    let sizes_fit = r.dims.iter().zip(pdims).all(|(d, p)| match p {
                        Dim::Fixed(n) => matches!(d, DimV::K(m) if m == n),
                        Dim::Dynamic => true,
                    });
                    if r.elem != *pe || r.dims.len() != pdims.len() || !sizes_fit {
                        return Err(unsupported(
                            self.sp(arg),
                            format!(
                                "argument {} of `{fname}` is a {}, but its parameter `{}` holds a {}",
                                k + 1,
                                r.ty().describe(),
                                self.funcs[idx].info.locals[k].name.text,
                                pty.describe()
                            ),
                        ));
                    }
                    // A procedure may change module-level arrays while it
                    // reads its (by-value) argument: pass a copy.
                    if is_procedure && self.arg_is_global(arg) {
                        if let Some(dims) = r.fixed_dims() {
                            let copy = self.temp_array(r.elem, &dims, self.sp(arg))?;
                            let old = self.tag_item(Ins::Snapshot);
                            self.copy_array(&r, &copy, self.sp(arg), StoreMode::Declare)?;
                            self.untag(old);
                            r = copy;
                        }
                    }
                    let t = self.temp();
                    self.addr_of(Rax, r.base);
                    self.a.store(W64, t.mem(0), Rax);
                    words.push(Word::Slot(t));
                    for d in &r.dims {
                        words.push(match *d {
                            DimV::K(n) => Word::K(n as i64),
                            DimV::At(loc) => Word::Slot(loc),
                        });
                    }
                    // Text's capacity (LN-195): a named text type's own,
                    // its length checked against it once every argument
                    // is known (VM: `FitText`); otherwise the argument's.
                    match self.param_text(idx, k) {
                        Some(Some(n)) => {
                            match r.dims[0] {
                                DimV::K(m) if m > n => {
                                    let d = Diagnostic::error(
                                        "L1011",
                                        span,
                                        format!(
                                            "text of {m} characters doesn't fit in a text of {n}"
                                        ),
                                    )
                                    .with_help(
                                        "text longer than where it is stored is never cut (LN-232)",
                                    );
                                    return Err(type_error(d));
                                }
                                DimV::K(_) => {}
                                DimV::At(loc) => fits.push((loc, n)),
                            }
                            words.push(Word::K(n as i64));
                        }
                        Some(None) => words.push(match r.text.unwrap_or(r.dims[0]) {
                            DimV::K(n) => Word::K(n as i64),
                            DimV::At(loc) => Word::Slot(loc),
                        }),
                        None => {}
                    }
                    let strided = self.funcs[idx].strided.clone();
                    if self.takes_steps(&strided, k, pty) {
                        for d in self.steps_of(&r) {
                            words.push(match d {
                                DimV::K(n) => Word::K(n as i64),
                                DimV::At(loc) => Word::Slot(loc),
                            });
                        }
                    } else if r.steps.is_some() {
                        return Err(unsupported(
                            self.sp(arg),
                            format!(
                                "argument {} of `{fname}` is a view with steps of its own, which this parameter wasn't compiled to take",
                                k + 1
                            ),
                        ));
                    }
                }
            }
        }
        for (len, n) in fits {
            // VM: each named text parameter is fitted on entry, with the
            // call's position.
            let d = Diagnostic::error(
                "L1011",
                span,
                format!(
                    "text of {} characters doesn't fit in a text of {n}",
                    ph('d', 0)
                ),
            )
            .with_help("text longer than where it is stored is never cut (LN-232)");
            let fail = self.rt.fail;
            let stub = self.stub(&d, fail, vec![]);
            self.a.load(W64, Rdx, len.mem(0));
            self.cmp_cap(Rdx, n);
            self.a.jcc(Cond::A, stub);
        }
        let mut out = None;
        let mut varlen = None;
        match &result {
            Some(Ty::C(ct, cap)) => {
                let cap = cap.expect("a collection result has a capacity");
                let base = match dest {
                    Some(d) => d,
                    None => self.temp_coll(ct, cap, span)?,
                };
                let t = self.temp();
                self.addr_of(Rax, base);
                self.a.store(W64, t.mem(0), Rax);
                words.push(Word::Slot(t));
                out = Some(Called::Coll(CollRef {
                    base,
                    ty: *ct,
                    cap: Some(cap),
                }));
            }
            Some(Ty::A(elem, _)) if self.funcs[idx].result_cap.is_some() => {
                // Room for the longest `return`; the length comes back in
                // rax (LN-452).
                let cap = self.funcs[idx].result_cap.unwrap_or(0);
                let base = match dest {
                    Some(d) => d,
                    None => self.temp_array(*elem, &[cap], span)?.base,
                };
                let t = self.temp();
                self.addr_of(Rax, base);
                self.a.store(W64, t.mem(0), Rax);
                words.push(Word::Slot(t));
                let length = self.temp();
                // A text result (LN-195): text of the longest `return`'s
                // capacity.
                let text = match self.funcs[idx].info.ty {
                    Type::Text(_) => Some(DimV::K(cap)),
                    _ => None,
                };
                out = Some(Called::Array(ArrRef {
                    base,
                    elem: *elem,
                    dims: vec![DimV::At(length)],
                    steps: None,
                    text,
                }));
                varlen = Some(length);
            }
            Some(Ty::A(elem, dims)) => {
                let fixed: Vec<u64> = dims
                    .iter()
                    .map(|d| match d {
                        Dim::Fixed(n) => *n,
                        Dim::Dynamic => 0,
                    })
                    .collect();
                let base = match dest {
                    Some(d) => d,
                    None => self.temp_array(*elem, &fixed, span)?.base,
                };
                let t = self.temp();
                self.addr_of(Rax, base);
                self.a.store(W64, t.mem(0), Rax);
                words.push(Word::Slot(t));
                out = Some(Called::Array(ArrRef {
                    base,
                    elem: *elem,
                    dims: fixed.iter().map(|&d| DimV::K(d)).collect(),
                    steps: None,
                    text: None,
                }));
            }
            Some(Ty::S(s)) if s.is_agg() => {
                let base = match dest {
                    Some(d) => d,
                    None => ABase::At(self.temp_obj(*s, span)?),
                };
                let t = self.temp();
                self.addr_of(Rax, base);
                self.a.store(W64, t.mem(0), Rax);
                words.push(Word::Slot(t));
                out = Some(Called::Obj(ObjRef { base, sc: *s }));
            }
            _ => {}
        }
        for (k, w) in words.iter().enumerate() {
            let at = Mem::Base(Rsp, 8 * k as i32);
            match *w {
                Word::Slot(loc) => {
                    self.a.load(W64, Rax, loc.mem(0));
                    self.a.store(W64, at, Rax);
                }
                Word::K(v) => match i32::try_from(v) {
                    Ok(v) => self.a.store_imm(W64, at, v),
                    Err(_) => {
                        self.imm(Rax, v);
                        self.a.store(W64, at, Rax);
                    }
                },
            }
        }
        self.f.out_words = self.f.out_words.max(words.len() as u32);
        if self.funcs[idx].has_contracts {
            let old = self.tag_item(Ins::CallLineSet);
            self.a
                .store_imm(W64, Mem::Symbol(self.rt.call_line, 0), span.line as i32);
            self.untag(old);
        }
        self.cover_before_call();
        self.a.call(self.funcs[idx].label);
        // A call inside the cycle counts in the cycle's stack (R5, LN-065).
        if self.f.cycle.is_none() || self.f.cycle != self.funcs[idx].info.cycle {
            self.f.callee_stack = self.f.callee_stack.max(self.funcs[idx].stack);
        }
        if let Some(Ty::S(s)) = result {
            if !s.is_agg() {
                out = Some(Called::Scalar(s));
            }
        }
        if let Some(length) = varlen {
            self.a.store(W64, length.mem(0), Rax);
        }
        Ok(out)
    }

    /// A call `f(args)`, or a method call `x.f(args)` meaning `f(x, args)`
    /// (R85), of a user function or procedure; or a process built-in that
    /// gives a record (`open_file`, ...).
    pub(super) fn user_call(&mut self, e: X, dest: Option<ABase>) -> CR<Option<Called>> {
        let span = self.sp(e);
        let args = self.argv(e);
        match *self.op(e) {
            Op::Call(f, ..) => self.call_user(f as usize, &args, span, dest),
            Op::CallBuiltin(b, _) => {
                let name = ir::builtin_name(b);
                if let Some(c) = self.oven_obj(&name, e, dest)? {
                    return Ok(Some(c));
                }
                if crate::builtins::typed_result(&name).is_some() {
                    return self.io_obj_call(&name, &args, span, dest).map(Some);
                }
                Err(unsupported(
                    span,
                    format!("`{name}` is not a function of this program"),
                ))
            }
            _ => Err(unsupported(span, "expected a call")),
        }
    }

    /// The single value a call returns, in rax (a nullable one must be
    /// known present).
    fn call_value(&mut self, e: X) -> CR<Val> {
        let span = self.sp(e);
        match self.user_call(e, None)? {
            Some(Called::Scalar(s)) => Ok(Val::of(s)),
            Some(Called::Obj(o)) => {
                self.addr_of(Rax, o.base);
                self.load_value(o.sc, span)
            }
            Some(Called::Array(_)) => Err(unsupported(span, "an array can't be used here")),
            Some(Called::Coll(_)) => Err(unsupported(span, "a collection can't be used here")),
            None => Err(unsupported(span, "a procedure has no value")),
        }
    }

    fn arg_is_global(&self, arg: X) -> bool {
        matches!(self.root_slot(arg), Some(Slot::Global(_)))
    }

    // ----- expressions -------------------------------------------------------

    /// A condition: rax = 0 or 1. Anything else stops as in the VM.
    pub(super) fn cond(&mut self, e: X, span: Span) -> CR<()> {
        if self.is_array(e)? {
            self.arr(e)?;
            return Err(trap("L1010", span, "expected a condition, found a array"));
        }
        let v = self.expr(e)?;
        if v.sc != Sc::Bool {
            return Err(trap(
                "L1010",
                span,
                format!("expected a condition, found a {}", v.sc.kind()),
            ));
        }
        Ok(())
    }

    /// Evaluate a scalar expression into rax.
    pub(super) fn expr(&mut self, e: X) -> CR<Val> {
        if self.cover.is_none() {
            return self.expr_node(e);
        }
        // With coverage (`cover.rs`): once its code is done, the probe of
        // the check `e` carries, then the ones reading the flag it gives.
        self.cover_enter(e);
        let r = self.expr_node(e);
        self.cover_exit(e, r.as_ref().ok().map(|v| v.sc));
        r
    }

    fn expr_node(&mut self, e: X) -> CR<Val> {
        let span = self.sp(e);
        // A 128-bit number where a 64-bit one is wanted: narrowed, where its
        // range is checked or proved (LN-1403).
        if self.wide_at(e) {
            let o = self.obj(e)?;
            return Ok(self.narrow_into_rax(&o));
        }
        match *self.op(e) {
            Op::ProductConvert(id) => self.product_convert(e, id),
            Op::Convert(id) => {
                let v = self.expr(self.arg(e, 0))?;
                if matches!(v.sc, Sc::Float | Sc::Float32) {
                    let (num, add, den, _, from, to, width) = &self.ir.conversions[id as usize];
                    let message = format!("converting {from} to {to}");
                    // LN-620: the width changes first, then the factor
                    // applies at the new width.
                    let single = match width {
                        Some(w) => *w == crate::floats::Width::B32,
                        None => v.sc == Sc::Float32,
                    };
                    if single && v.sc == Sc::Float {
                        self.float_narrow(&message, span);
                    }
                    self.float_convert((*num, *add, *den), single, &message, span);
                    return Ok(Val::of(if single { Sc::Float32 } else { Sc::Float }));
                }
                if v.sc != Sc::Int {
                    return Err(trap(
                        "L1010",
                        span,
                        format!("only numbers convert, found a {}", v.sc.kind()),
                    ));
                }
                let (num, add, den, rounding, from, to, _) = &self.ir.conversions[id as usize];
                self.convert((*num, *add, *den, *rounding), from, to, e);
                Ok(Val::of(Sc::Int))
            }
            Op::RangeCheck(id) => {
                let value = self.arg(e, 0);
                let (low, high, dest, audit, den) = &self.ir.ranges[id as usize];
                // `--audit-checks`: a check proved to never fail stays out of
                // native code.
                if audit.is_some() {
                    return self.expr(value);
                }
                // A number beyond 64 bits stored into a 64-bit range:
                // checked in its width, then narrowed (LN-1403).
                if self.wide_at(value) {
                    let (low, high, den) = (*low, *high, *den);
                    let dest = dest.clone();
                    let o = self.obj(value)?;
                    self.wide_range_check(&o, (low, high, den), &dest, span);
                    return Ok(self.narrow_into_rax(&o));
                }
                let (low, high, den) = (low.clamp_i128(), high.clamp_i128(), *den);
                let v = self.expr(value)?;
                if v.sc != Sc::Int {
                    return Err(trap(
                        "L1010",
                        span,
                        format!("only whole numbers have a range, found a {}", v.sc.kind()),
                    ));
                }
                self.range_check((low, high, den), dest, span);
                Ok(Val::of(Sc::Int))
            }
            Op::Const(k) => match &self.ir.consts[k as usize] {
                Value::Int(v) => {
                    self.imm(Rax, *v);
                    Ok(Val::of(Sc::Int))
                }
                // A float's 64 bits (R116).
                Value::Float(x) => {
                    self.imm(Rax, x.to_bits() as i64);
                    Ok(Val::of(Sc::Float))
                }
                // A binary32 float, as the binary64 equal to it (LN-620).
                Value::Float32(x) => {
                    self.imm(Rax, f64::from(*x).to_bits() as i64);
                    Ok(Val::of(Sc::Float32))
                }
                Value::Bits { value, width } => {
                    self.imm(Rax, *value as i64);
                    Ok(Val {
                        sc: Sc::Bits(*width),
                        lit: Some(*value),
                    })
                }
                Value::Bool(b) => {
                    self.a.mov_ri(W32, Rax, *b as i32);
                    Ok(Val::of(Sc::Bool))
                }
                Value::Char(c) => {
                    self.a.mov_ri(W32, Rax, *c as i32);
                    Ok(Val::of(Sc::Char))
                }
                Value::Choice { index, .. } => {
                    // A choice member: its position (R80).
                    let sc = self.sc_of(self.ty_of(e), span)?.unwrap_or(Sc::Int);
                    self.imm(Rax, *index as i64);
                    Ok(Val::of(sc))
                }
                Value::Null => Err(unsupported(span, "`null` can't be used here")),
                Value::Array(_) => Err(unsupported(span, "text can't be used here")),
                _ => Err(unsupported(span, "this value can't be used here")),
            },
            Op::Fail(id) => {
                let f = &self.ir.failures[id as usize];
                if f.code == "L1009" {
                    return Err(trap(
                        "L1009",
                        span,
                        "number too large for 64-bit native code",
                    ));
                }
                Err(trap(f.code, span, f.message.clone()))
            }
            Op::Load(slot) => match self.var(slot)?.var {
                Var::Scalar(sc, loc) => {
                    match self.literal(slot) {
                        Some(v) => self.imm(Rax, v),
                        None => self.load_loc(Rax, loc),
                    }
                    Ok(Val::of(sc))
                }
                Var::Array(_) => Err(unsupported(span, "an array can't be used here")),
                Var::Obj(o) => {
                    self.addr_of(Rax, o.base);
                    self.load_value(o.sc, span)
                }
                Var::Coll(_) => Err(unsupported(span, "a collection can't be used here")),
            },
            Op::MapLoad(_) => {
                // A map's value, known present here.
                let o = self.obj(e)?;
                self.addr_of(Rax, o.base);
                self.load_value(o.sc, span)
            }
            Op::LoadIndex(slot, n) => {
                let Var::Array(r) = self.var(slot)?.var else {
                    let args = self.argv(e);
                    self.indices(&args, false)?;
                    return Err(trap(
                        "L1010",
                        span,
                        "indexing something that is not an array",
                    ));
                };
                if n as usize != r.dims.len() {
                    return Err(unsupported(span, "an array can't be used here"));
                }
                let args = self.argv(e);
                let idx = self.indices(&args, true)?;
                self.index_addr(&r, &idx, e);
                self.load_value(r.elem, span)
            }
            Op::LoadPath(..) | Op::PathTop(_) => match self.place(e)? {
                Place::Elem(at, elem) => {
                    self.addr_of(Rax, at);
                    self.load_value(elem, span)
                }
                Place::Arr(_) => Err(unsupported(span, "an array can't be used here")),
            },
            Op::Call(..) => self.call_value(e),
            Op::CallBuiltin(b, _) => {
                let name = ir::builtin_name(b);
                let args = self.argv(e);
                self.call_expr(&name, &args, e)
            }
            Op::MethodAt(..) | Op::MethodTop(..) => self.lang_value(e),
            Op::IsNull(negated) => {
                // VM: whether the value is `null`.
                let value = self.arg(e, 0);
                let mut known = None;
                match self.shape(value)? {
                    Shape::Null => known = Some(true),
                    Shape::Array => {
                        self.arr(value)?;
                        known = Some(false);
                    }
                    Shape::Scalar => {
                        self.expr(value)?;
                        known = Some(false);
                    }
                    Shape::Coll(_) => {
                        self.coll(value)?;
                        known = Some(false);
                    }
                    Shape::Obj(sc) => {
                        let o = self.obj(value)?;
                        match self.nullable_base(sc) {
                            Some(b) => {
                                self.addr_of(Rax, o.base);
                                self.a.load_u8(Rax, Mem::Base(Rax, b.size() as i32));
                                if !negated {
                                    self.a.alu_ri(Alu::Xor, W32, Rax, 1);
                                }
                            }
                            None => known = Some(false),
                        }
                    }
                }
                if let Some(is_null) = known {
                    self.a.mov_ri(W32, Rax, (is_null != negated) as i32);
                }
                Ok(Val::of(Sc::Bool))
            }
            Op::MakeRecord(..) => Err(unsupported(span, "a record can't be used here")),
            Op::LengthOf(..) | Op::LengthTop(_) => self.length(e),
            Op::LengthDim(k) => self.length_dim(e, k as usize),
            // R99: the first position.
            Op::First => {
                self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
                Ok(Val::of(Sc::Int))
            }
            // R99: the last position, the length of what is indexed less
            // one (a length is never negative, so this can't overflow).
            Op::Last => {
                let length = self.arg(e, 0);
                if let Some(n) = self.static_length(length)? {
                    // Known when compiling: what is indexed isn't
                    // evaluated again for its length (a call's result
                    // would be computed twice).
                    self.imm(Rax, n as i64 - 1);
                    return Ok(Val::of(Sc::Int));
                }
                self.expr(length)?;
                self.a.alu_ri(Alu::Sub, W64, Rax, 1);
                Ok(Val::of(Sc::Int))
            }
            Op::Negate => self.unary(UnOp::Neg, e),
            Op::Not => self.unary(UnOp::Not, e),
            Op::Binary(op) => self.binary(op, e),
            Op::LogicEnd(op) => self.binary(op, e),
            Op::Holes(_) => Err(unsupported(span, "text can't be used here")),
            Op::ViewAt(..) | Op::ViewTop(_) | Op::ViewPath(..) | Op::ViewPathTop(..) => {
                Err(unsupported(span, "a view can't be used here"))
            }
            ref other => Err(unsupported(
                span,
                format!("`{}` can't be compiled natively here", ir::opcode(other)),
            )),
        }
    }

    /// The length of dimension `k` of an array (an IR `LengthDim`), from
    /// its sizes: no row is indexed, so an empty earlier dimension leaves
    /// it known (LN-430, LN-433).
    fn length_dim(&mut self, e: X, k: usize) -> CR<Val> {
        let span = self.sp(e);
        let base = self.arg(e, 0);
        if !self.is_array(base)? {
            self.expr(base)?;
            return Err(trap("L1010", span, "`.capacity()` needs an array"));
        }
        let r = self.arr(base)?;
        let Some(&d) = r.dims.get(k) else {
            return Err(trap("L1010", span, "`.capacity()` needs an array"));
        };
        self.dim(Rax, d);
        Ok(Val::of(Sc::Int))
    }

    /// `.capacity()` or `.used()` (an IR `LengthOf` or `LengthTop`).
    fn length(&mut self, e: X) -> CR<Val> {
        let span = self.sp(e);
        let (base, used) = match *self.op(e) {
            Op::LengthTop(used) => (LenBase::Val(self.arg(e, 0)), used),
            Op::LengthOf(slot, 0, used) => (LenBase::Slot(slot), used),
            Op::LengthOf(_, _, used) => (LenBase::Rows(e), used),
            _ => unreachable!("a length"),
        };
        let shape = match base {
            LenBase::Val(b) => self.shape(b)?,
            LenBase::Slot(slot) => match self.var_of(slot).map(|v| &v.var) {
                Some(Var::Array(_)) => Shape::Array,
                Some(Var::Obj(o)) => Shape::Obj(o.sc),
                Some(Var::Coll(c)) => Shape::Coll(c.ty),
                _ => Shape::Scalar,
            },
            LenBase::Rows(_) => Shape::Array,
        };
        if let Shape::Coll(_) = shape {
            // R58: how many items it holds now, or its capacity.
            let c = match base {
                LenBase::Val(b) => self.coll(b)?,
                LenBase::Slot(slot) => match self.var(slot)?.var {
                    Var::Coll(c) => c,
                    _ => unreachable!("a collection"),
                },
                LenBase::Rows(_) => unreachable!("rows of an array"),
            };
            self.addr_of(Rax, c.base);
            let field = if used { COUNT } else { CAPACITY };
            self.a.load(W64, Rax, Mem::Base(Rax, field));
            return Ok(Val::of(Sc::Int));
        }
        let is_array = match shape {
            Shape::Array => true,
            Shape::Obj(s) => self.text_len(s).is_some(),
            _ => false,
        };
        if !is_array {
            if let LenBase::Val(b) = base {
                self.expr(b)?;
            }
            return Err(trap("L1010", span, "`.capacity()` needs an array"));
        }
        let r = match base {
            LenBase::Val(b) => self.arr(b)?,
            LenBase::Slot(slot) => match self.var(slot)?.var {
                Var::Array(r) => r,
                Var::Obj(o) => {
                    let n = self.text_len(o.sc).expect("a named text");
                    self.text_ref(o.base, n as u64)
                }
                _ => unreachable!("an array"),
            },
            LenBase::Rows(x) => {
                let Op::LengthOf(slot, _, _) = *self.op(x) else {
                    unreachable!()
                };
                let Var::Array(r) = self.var(slot)?.var else {
                    return Err(trap(
                        "L1010",
                        span,
                        "indexing something that is not an array",
                    ));
                };
                let args = self.argv(x);
                let idx = self.indices(&args, true)?;
                self.index_addr(&r, &idx, x);
                let slot = self.temp();
                self.a.store(W64, slot.mem(0), Rax);
                match self.text_len(r.elem) {
                    // An element of an array of texts.
                    Some(n) if args.len() == r.dims.len() => {
                        self.text_ref(ABase::Via(slot), n as u64)
                    }
                    _ => r.rows(args.len(), ABase::Via(slot)),
                }
            }
        };
        // R58, LN-006: text's capacity, or its characters in use (the
        // array it is read as); an array's length either way (the checker
        // allows only `.capacity()` of one, L0242).
        let d = match (used, r.text) {
            (false, Some(cap)) => cap,
            _ => r.dims[0],
        };
        self.dim(Rax, d);
        Ok(Val::of(Sc::Int))
    }

    fn unary(&mut self, op: UnOp, e: X) -> CR<Val> {
        let span = self.sp(e);
        let operand = self.arg(e, 0);
        if self.is_array(operand)? {
            self.arr(operand)?;
            return Err(trap("L1010", span, "invalid operand: a array"));
        }
        let v = self.expr(operand)?;
        match (op, v.sc) {
            (UnOp::Neg, Sc::Int) => {
                if self.proved_at(e, CheckKind::Overflow, "L1009 overflow") {
                    self.a.neg(W64, Rax);
                } else {
                    let stub = self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]);
                    self.a.neg(W64, Rax);
                    self.a.jcc(Cond::O, stub);
                }
                Ok(Val::of(Sc::Int))
            }
            // Only the sign changes, at either width (LN-620).
            (UnOp::Neg, sc @ (Sc::Float | Sc::Float32)) => {
                self.float_negate();
                Ok(Val::of(sc))
            }
            (UnOp::Not, Sc::Bool) => {
                self.a.alu_ri(Alu::Xor, W32, Rax, 1);
                Ok(Val::of(Sc::Bool))
            }
            (UnOp::Not, Sc::Bits(w)) if w != 0 => {
                self.a.not(W64, Rax);
                self.mask_rax(w);
                Ok(Val::of(Sc::Bits(w)))
            }
            (_, sc) => Err(trap(
                "L1010",
                span,
                format!("invalid operand: a {}", sc.kind()),
            )),
        }
    }

    /// A binary operator (an IR `Binary`, or `LogicEnd` for `and`/`or`). A
    /// chain of one operator (`a + b + c`) leans left, as deep as it is
    /// long: it is compiled from its left end in a loop (LN-758), each
    /// operator on the value of the one below.
    fn binary(&mut self, op: BinOp, e: X) -> CR<Val> {
        let mut below = Vec::new();
        let mut cur = e;
        while op.is_associative() {
            let lhs = self.arg(cur, 0);
            let same = matches!(self.op(lhs), Op::Binary(o) | Op::LogicEnd(o) if *o == op);
            if !same || self.shape(lhs)? != Shape::Scalar {
                break;
            }
            below.push(lhs);
            cur = lhs;
        }
        let Some(bottom) = below.pop() else {
            return self.binary_node(op, e);
        };
        let mut l = self.binary_node(op, bottom)?;
        for n in below.into_iter().rev().chain(std::iter::once(e)) {
            l = self.binary_above(op, n, l)?;
        }
        Ok(l)
    }

    /// An operator of a chain above the bottom one, whose left operand is
    /// the operator below it, already compiled to `l`: a single value.
    fn binary_above(&mut self, op: BinOp, e: X, l: Val) -> CR<Val> {
        let span = self.sp(e);
        let fuse = match self.f.fuse {
            Some((x, l, when)) if x == e => {
                self.f.fuse = None;
                Some((l, when))
            }
            _ => None,
        };
        let rhs = self.arg(e, 1);
        if matches!(op, BinOp::And | BinOp::Or) && l.sc == Sc::Bool {
            return self.short_circuit(op, rhs, span);
        }
        let t = self.left_slot(rhs)?;
        self.binary_rest(op, Some((l, t)), rhs, e, fuse)
    }

    /// `and` / `or` of conditions, stopping early (like Ada's `and then` /
    /// `or else`): the left one is in rax, a flag.
    fn short_circuit(&mut self, op: BinOp, rhs: X, span: Span) -> CR<Val> {
        let end = self.a.new_label();
        self.a.test_rr(W32, Rax, Rax);
        self.a
            .jcc(if op == BinOp::And { Cond::E } else { Cond::Ne }, end);
        let r = self.cond(rhs, span);
        if let Some(d) = trapped(r)? {
            self.emit_trap(&d);
        }
        self.a.bind(end);
        Ok(Val::of(Sc::Bool))
    }

    /// An operator on its operands, the left one compiled here.
    fn binary_node(&mut self, op: BinOp, e: X) -> CR<Val> {
        let span = self.sp(e);
        // A condition compiled as a compare and a jump (13.1a, rule 4).
        let fuse = match self.f.fuse {
            Some((x, l, when)) if x == e => {
                self.f.fuse = None;
                Some((l, when))
            }
            _ => None,
        };
        let (lhs, rhs) = (self.arg(e, 0), self.arg(e, 1));
        // A comparison with a 128-bit operand (LN-1403).
        if self.wide_at(lhs) || self.wide_at(rhs) {
            if fuse.is_some() {
                self.f.fuse = Some((e, fuse.expect("fused").0, fuse.expect("fused").1));
            }
            return self.wide_compare(op, e);
        }
        let ls = self.shape(lhs)?;
        let record = match ls {
            Shape::Obj(s) => self.record_part(s),
            _ => None,
        };
        if let Some(rec) = record {
            return self.record_equal(op, lhs, rhs, rec, span);
        }
        let l_arr = self.is_array(lhs)?;
        if matches!(op, BinOp::And | BinOp::Or) && !l_arr {
            let l = self.expr(lhs)?;
            if l.sc == Sc::Bool {
                // Conditions stop early (like Ada's `and then` / `or else`).
                return self.short_circuit(op, rhs, span);
            }
            let t = self.left_slot(rhs)?;
            return self.binary_rest(op, Some((l, t)), rhs, e, fuse);
        }
        if l_arr {
            let la = self.arr(lhs)?;
            if self.is_array(rhs)? {
                let ra = self.arr(rhs)?;
                if matches!(op, BinOp::Eq | BinOp::Ne) {
                    self.array_equal(&la, &ra, span)?;
                    if op == BinOp::Ne {
                        self.a.alu_ri(Alu::Xor, W32, Rax, 1);
                    }
                    return Ok(Val::of(Sc::Bool));
                }
                return Err(self.type_fault(op, Operand::Array, Operand::Array, span));
            }
            let r = self.expr(rhs)?;
            return Err(self.type_fault(op, Operand::Array, r.sc.operand(r.lit), span));
        }
        let l = self.expr(lhs)?;
        let t = self.left_slot(rhs)?;
        self.binary_rest(op, Some((l, t)), rhs, e, fuse)
    }

    /// Where the left operand (in rax) waits while the right one is
    /// evaluated: nowhere if the right one is a leaf (13.1a, rule 2), read
    /// straight into rcx; otherwise a temporary.
    fn left_slot(&mut self, rhs: X) -> CR<Option<Loc>> {
        if self.leaf(rhs)?.is_some() {
            return Ok(None);
        }
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        Ok(Some(t))
    }

    /// `==` and `!=` on records: field by field (R79). Equal values have the
    /// same bytes (padding and null values are always zero), so the bytes
    /// are compared.
    fn record_equal(&mut self, op: BinOp, lhs: X, rhs: X, rec: Sc, span: Span) -> CR<Val> {
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            return Err(unsupported(span, format!("`{}` on records", op.symbol())));
        }
        let same = match self.shape(rhs)? {
            Shape::Obj(s) => self.record_part(s) == Some(rec),
            _ => false,
        };
        if !same {
            return Err(unsupported(
                span,
                "a record is compared only with a record of the same type",
            ));
        }
        let l = self.obj(lhs)?;
        let r = self.obj(rhs)?;
        self.addr_of(Rsi, l.base);
        self.addr_of(Rdi, r.base);
        self.imm(Rcx, rec.size() as i64);
        self.a.cmp_rr(W32, Rax, Rax);
        self.a.repe_cmpsb();
        self.a.setcc(Cond::E, Rax);
        self.a.movzx_r8(W32, Rax, Rax);
        if op == BinOp::Ne {
            self.a.alu_ri(Alu::Xor, W32, Rax, 1);
        }
        Ok(Val::of(Sc::Bool))
    }

    /// The error the VM reports for `op` on operands of these types.
    fn type_fault(&self, op: BinOp, l: Operand, r: Operand, span: Span) -> CErr {
        match binary_rule(op, l, r) {
            Err(f) => type_error(f.at(span)),
            Ok(_) => unsupported(span, format!("`{}` on these values", op.symbol())),
        }
    }

    fn binary_rest(
        &mut self,
        op: BinOp,
        left: Option<(Val, Option<Loc>)>,
        rhs: X,
        e: X,
        fuse: Option<(Label, bool)>,
    ) -> CR<Val> {
        let span = self.sp(e);
        let (l, t) = left.expect("left operand");
        if self.is_array(rhs)? {
            self.arr(rhs)?;
            return Err(self.type_fault(op, l.sc.operand(l.lit), Operand::Array, span));
        }
        let (r, leaf) = match t {
            Some(_) => (self.expr(rhs)?, None),
            None => {
                let (leaf, r) = self.leaf(rhs)?.expect("a leaf");
                (r, Some(leaf))
            }
        };
        let result = binary_rule(op, l.sc.operand(l.lit), r.sc.operand(r.lit))
            .map_err(|f| type_error(f.at(span)))?;
        let rsc = Sc::of(result).ok_or_else(|| unsupported(span, "unexpected array result"))?;
        match (t, leaf) {
            (Some(t), _) => {
                self.a.mov_rr(W64, Rcx, Rax);
                self.a.load(W64, Rax, t.mem(0));
            }
            (None, Some(leaf)) => self.leaf_into(Rcx, leaf),
            (None, None) => unreachable!("an operand"),
        }
        // A literal right operand: its value, known when compiling.
        let known = match leaf {
            Some(Leaf::Imm(v)) => Some(v),
            _ => None,
        };
        self.f.fuse_now = fuse;
        let r = self.binary_ops(op, l, r, rsc, e, known);
        self.f.fuse_now = None;
        r
    }

    /// rax = rax `op` rcx, for operands of types `l` and `r` giving `rsc`;
    /// `known`: rcx's value, when it is a literal.
    fn binary_ops(
        &mut self,
        op: BinOp,
        l: Val,
        r: Val,
        rsc: Sc,
        e: X,
        known: Option<i64>,
    ) -> CR<Val> {
        let span = self.sp(e);
        match (l.sc, r.sc) {
            (Sc::Int, Sc::Int) => self.int_op(op, e),
            (Sc::Float, Sc::Float) => self.float_op(op, e, false)?,
            (Sc::Float32, Sc::Float32) => self.float_op(op, e, true)?,
            // `xor` of two flags (LN-144): both are 0 or 1.
            (Sc::Bool, Sc::Bool) if op == BinOp::Xor => self.a.alu_rr(Alu::Xor, W32, Rax, Rcx),
            (Sc::Char, Sc::Char) | (Sc::Bool, Sc::Bool) => self.compare(op, false),
            // Members of the same choice: by position.
            (Sc::Choice(a), Sc::Choice(b)) if a == b => self.compare(op, false),
            (Sc::Bits(_), _) => {
                let Sc::Bits(w) = rsc else {
                    // `==` / `!=` on bit patterns compare the raw values.
                    self.compare(op, false);
                    return Ok(Val::of(rsc));
                };
                let unknown_literal = |v: Val| v.sc == Sc::Bits(0) && v.lit.is_none();
                if (unknown_literal(l) || unknown_literal(r)) && w != 64 && !is_shift(op) {
                    let stub = self.fail_stub(
                        "L1017",
                        span,
                        &format!("a literal does not fit in {w} bits"),
                        vec![],
                    );
                    self.imm(Rdx, mask(w) as i64);
                    self.a.cmp_rr(W64, Rax, Rdx);
                    self.a.jcc(Cond::A, stub);
                    self.a.cmp_rr(W64, Rcx, Rdx);
                    self.a.jcc(Cond::A, stub);
                }
                self.bits_op(op, w, span, known);
            }
            _ => {
                return Err(unsupported(
                    span,
                    format!("`{}` on these values", op.symbol()),
                ))
            }
        }
        Ok(Val::of(rsc))
    }

    /// A unit conversion (R25), as the VM does it: rax = rax * num / den,
    /// exact in 128 bits and rounded once to the nearest whole number, ties
    /// to even, stopping with L1009 if it doesn't fit 64 bits. The
    /// magnitude is divided unsigned (so `div` can't fault: its high half is
    /// checked first) and the sign put back, since ties to even is
    /// symmetric.
    /// rax = rax converted (R25, R101): `(rax * num + add) / den`, computed
    /// in 128 bits and rounded as the program wrote, as `operators::convert`.
    /// The whole number in rax, stored where the range is `low..=high`
    /// (R22): a compare and a branch each way to the shared failure
    /// routine, with the VM's message (L1020). rax is kept; rcx is used.
    /// A fixed-point destination's (`den` above 0, LN-108) shows the value
    /// and its bounds as decimals: the value formatted by `fmt_fixed` in the
    /// stub, as the VM's `fixed::show`.
    fn range_check(&mut self, (low, high, den): (i128, i128, u64), dest: &str, span: Span) {
        // A bound beyond 64 bits can't fail for a 64-bit value: no compare
        // for it (LN-1403, R100).
        let compares: Vec<(i64, Cond)> = [(low, Cond::L), (high, Cond::G)]
            .into_iter()
            .filter_map(|(b, c)| i64::try_from(b).ok().map(|b| (b, c)))
            .collect();
        if compares.is_empty() {
            return;
        }
        let stub = if den > 0 {
            let msg = format!(
                "{} is outside the range {} to {} of {dest}",
                ph('t', 0),
                crate::fixed::show(low, den),
                crate::fixed::show(high, den)
            );
            self.fail_stub("L1020", span, &msg, vec![Pre::Fixed(den)])
        } else {
            let msg = format!(
                "{} is outside the range {low} to {high} of {dest}",
                ph('d', 0)
            );
            self.fail_stub("L1020", span, &msg, vec![Pre::Mov(Rdx, Rax)])
        };
        let old = self.tag_item(Ins::Check("L1020"));
        for (bound, cond) in compares {
            match i32::try_from(bound) {
                Ok(k) => self.a.cmp_ri(W64, Rax, k),
                Err(_) => {
                    self.imm(Rcx, bound);
                    self.a.cmp_rr(W64, Rax, Rcx);
                }
            }
            self.a.jcc(cond, stub);
        }
        self.untag(old);
    }

    fn convert(&mut self, factors: (i64, i64, i64, Rounding), from: &str, to: &str, x: X) {
        let span = self.sp(x);
        let overflow = (!self.proved_at(x, CheckKind::Overflow, "L1009 overflow")).then(|| {
            self.fail_stub(
                "L1009",
                span,
                &format!("arithmetic overflow converting {from} to {to}"),
                vec![],
            )
        });
        self.convert_with(factors, overflow);
    }

    /// `convert`, with the stub for its overflow already made (or `None`,
    /// proved away).
    fn convert_with(
        &mut self,
        (num, add, den, rounding): (i64, i64, i64, Rounding),
        overflow: Option<Label>,
    ) {
        let (magnitude, keep, up, negative, done) = (
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
        );
        let old = self.tag_item(Ins::Convert);
        self.imm(Rcx, num);
        self.a.imul_wide(W64, Rcx);
        if add != 0 {
            // A reading's offset, sign-extended to 128 bits. The product
            // is below 2^126 in size, so the sum can't overflow.
            self.imm(Rcx, add);
            self.a.alu_rr(Alu::Add, W64, Rax, Rcx);
            self.a
                .alu_ri(Alu::Adc, W64, Rdx, if add < 0 { -1 } else { 0 });
        }
        // r8 keeps the sum's sign; rdx:rax becomes its magnitude.
        self.a.mov_rr(W64, R8, Rdx);
        self.a.test_rr(W64, Rdx, Rdx);
        self.a.jcc(Cond::Ns, magnitude);
        self.a.not(W64, Rdx);
        self.a.neg(W64, Rax);
        self.a.jcc(Cond::Ne, magnitude);
        self.a.alu_ri(Alu::Add, W64, Rdx, 1);
        self.a.bind(magnitude);
        // A quotient of 2^64 or more doesn't fit (and would fault `div`).
        self.imm(Rcx, den);
        self.a.cmp_rr(W64, Rdx, Rcx);
        if let Some(o) = overflow {
            self.a.jcc(Cond::Ae, o);
        }
        self.a.div(W64, Rcx);
        match rounding {
            Rounding::Exact | Rounding::NearestEven => {
                // The remainder against what is left of the divisor.
                self.a.mov_rr(W64, R9, Rcx);
                self.a.alu_rr(Alu::Sub, W64, R9, Rdx);
                self.a.cmp_rr(W64, Rdx, R9);
                self.a.jcc(Cond::B, keep);
                self.a.jcc(Cond::A, up);
                // A tie goes to the even neighbour.
                self.a.test_ri(W32, Rax, 1);
                self.a.jcc(Cond::E, keep);
            }
            // The magnitude truncated is toward zero.
            Rounding::TowardZero => self.a.jmp(keep),
            // Away from zero, a remainder grows the magnitude.
            Rounding::AwayFromZero => {
                self.a.test_rr(W64, Rdx, Rdx);
                self.a.jcc(Cond::E, keep);
            }
            // Toward negative infinity: a negative value with a remainder
            // grows in magnitude; toward positive is the mirror image.
            Rounding::TowardNegative | Rounding::TowardPositive => {
                self.a.test_rr(W64, Rdx, Rdx);
                self.a.jcc(Cond::E, keep);
                self.a.test_rr(W64, R8, R8);
                let toward_zero = if rounding == Rounding::TowardNegative {
                    Cond::Ns
                } else {
                    Cond::S
                };
                self.a.jcc(toward_zero, keep);
            }
        }
        self.a.bind(up);
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        if let Some(o) = overflow {
            self.a.jcc(Cond::B, o);
        }
        self.a.bind(keep);
        // Put the sign back: 0..=2^63-1 when positive, down to -2^63 when
        // negative.
        self.a.test_rr(W64, R8, R8);
        self.a.jcc(Cond::S, negative);
        self.a.test_rr(W64, Rax, Rax);
        if let Some(o) = overflow {
            self.a.jcc(Cond::S, o);
        }
        self.a.jmp(done);
        self.a.bind(negative);
        self.a.neg(W64, Rax);
        self.a.test_rr(W64, Rax, Rax);
        if let Some(o) = overflow {
            self.a.jcc(Cond::G, o);
        }
        self.a.bind(done);
        self.untag(old);
    }

    /// After `idiv` (rax = the quotient truncated toward zero, rdx = the
    /// remainder, rcx = the divisor): round rax the way the division says
    /// (R104). A remainder means the divisor is at least 2 in size, so the
    /// quotient is at most 2^62 in size and a step of 1 can't overflow.
    /// Uses r8 and r9; rcx and rdx are lost.
    fn round_quotient(&mut self, rounding: Rounding) {
        if matches!(rounding, Rounding::Exact | Rounding::TowardZero) {
            return;
        }
        let done = self.a.new_label();
        self.a.test_rr(W64, Rdx, Rdx);
        self.a.jcc(Cond::E, done);
        // r8 = -1 if the exact quotient is negative, else 0: the remainder
        // has the dividend's sign.
        self.a.mov_rr(W64, R8, Rdx);
        self.a.alu_rr(Alu::Xor, W64, R8, Rcx);
        self.a.shift_ri(Shift::Sar, W64, R8, 63);
        match rounding {
            // q - 1 when negative.
            Rounding::TowardNegative => self.a.alu_rr(Alu::Add, W64, Rax, R8),
            // q + 1 when positive.
            Rounding::TowardPositive => {
                self.a.alu_rr(Alu::Add, W64, Rax, R8);
                self.a.alu_ri(Alu::Add, W64, Rax, 1);
            }
            Rounding::AwayFromZero => {
                self.a.alu_ri(Alu::Or, W64, R8, 1);
                self.a.alu_rr(Alu::Add, W64, Rax, R8);
            }
            _ => {
                let away = self.a.new_label();
                // r8 = the step away from zero, -1 or 1.
                self.a.alu_ri(Alu::Or, W64, R8, 1);
                // rdx = |remainder|, rcx = |divisor| (2^63 unsigned for
                // the most negative), then rcx = |divisor| - |remainder|.
                for r in [Rdx, Rcx] {
                    self.a.mov_rr(W64, R9, r);
                    self.a.shift_ri(Shift::Sar, W64, R9, 63);
                    self.a.alu_rr(Alu::Xor, W64, r, R9);
                    self.a.alu_rr(Alu::Sub, W64, r, R9);
                }
                self.a.alu_rr(Alu::Sub, W64, Rcx, Rdx);
                self.a.cmp_rr(W64, Rdx, Rcx);
                self.a.jcc(Cond::B, done);
                self.a.jcc(Cond::A, away);
                // A tie goes to the even neighbour.
                self.a.test_ri(W32, Rax, 1);
                self.a.jcc(Cond::E, done);
                self.a.bind(away);
                self.a.alu_rr(Alu::Add, W64, Rax, R8);
            }
        }
        self.a.bind(done);
    }

    /// rax = rax `op` rcx on whole numbers, stopping on overflow (L1009) and
    /// division by zero (L1002).
    fn int_op(&mut self, op: BinOp, x: X) {
        let span = self.sp(x);
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let stub = (!self.proved_at(x, CheckKind::Overflow, "L1009 overflow"))
                    .then(|| self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]));
                match op {
                    BinOp::Add => self.a.alu_rr(Alu::Add, W64, Rax, Rcx),
                    BinOp::Sub => self.a.alu_rr(Alu::Sub, W64, Rax, Rcx),
                    _ => self.a.imul_rr(W64, Rax, Rcx),
                }
                if let Some(stub) = stub {
                    self.a.jcc(Cond::O, stub);
                }
            }
            BinOp::Div(rounding) => {
                if !self.proved_at(x, CheckKind::Division, "L1002 divisor") {
                    let zero = self.fail_stub("L1002", span, Fault::DivideByZero.message(), vec![]);
                    self.a.test_rr(W64, Rcx, Rcx);
                    self.a.jcc(Cond::E, zero);
                }
                if !self.proved_at(x, CheckKind::Overflow, "L1009 overflow") {
                    let overflow = self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]);
                    let ok = self.a.new_label();
                    self.a.cmp_ri(W64, Rcx, -1);
                    self.a.jcc(Cond::Ne, ok);
                    self.imm(Rdx, i64::MIN);
                    self.a.cmp_rr(W64, Rax, Rdx);
                    self.a.jcc(Cond::E, overflow);
                    self.a.bind(ok);
                }
                self.a.cqo();
                self.a.idiv(W64, Rcx);
                self.round_quotient(rounding);
            }
            BinOp::Rem | BinOp::Mod => {
                if !self.proved_at(x, CheckKind::Division, "L1002 divisor") {
                    let zero = self.fail_stub("L1002", span, Fault::DivideByZero.message(), vec![]);
                    self.a.test_rr(W64, Rcx, Rcx);
                    self.a.jcc(Cond::E, zero);
                }
                let (ok, done, same_sign) =
                    (self.a.new_label(), self.a.new_label(), self.a.new_label());
                let old = self.tag_item(Ins::RemMod);
                // x rem -1 is 0 (and idiv would fault on i64::MIN).
                self.a.cmp_ri(W64, Rcx, -1);
                self.a.jcc(Cond::Ne, ok);
                self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
                self.a.jmp(done);
                self.a.bind(ok);
                self.a.cqo();
                self.a.idiv(W64, Rcx);
                if op == BinOp::Mod {
                    // Modulo takes the sign of the divisor (R64).
                    self.a.test_rr(W64, Rdx, Rdx);
                    self.a.jcc(Cond::E, same_sign);
                    self.a.mov_rr(W64, R8, Rdx);
                    self.a.alu_rr(Alu::Xor, W64, R8, Rcx);
                    self.a.jcc(Cond::Ns, same_sign);
                    self.a.alu_rr(Alu::Add, W64, Rdx, Rcx);
                }
                self.a.bind(same_sign);
                self.a.mov_rr(W64, Rax, Rdx);
                self.a.bind(done);
                self.untag(old);
            }
            _ => self.compare(op, true),
        }
    }

    /// rax = (rax `op` rcx) as 0 or 1.
    fn compare(&mut self, op: BinOp, signed: bool) {
        let cond = match (op, signed) {
            (BinOp::Eq, _) => Cond::E,
            (BinOp::Ne, _) => Cond::Ne,
            (BinOp::Lt, true) => Cond::L,
            (BinOp::Le, true) => Cond::Le,
            (BinOp::Gt, true) => Cond::G,
            (BinOp::Ge, true) => Cond::Ge,
            (BinOp::Lt, false) => Cond::B,
            (BinOp::Le, false) => Cond::Be,
            (BinOp::Gt, false) => Cond::A,
            _ => Cond::Ae,
        };
        self.a.cmp_rr(W64, Rax, Rcx);
        if let Some((label, when)) = self.f.fuse_now.take() {
            // 13.1a, rule 4: the jump reads the compare's flags.
            self.a.jcc(if when { cond } else { opposite(cond) }, label);
            self.f.fused = true;
            return;
        }
        self.a.setcc(cond, Rax);
        self.a.movzx_r8(W32, Rax, Rax);
    }

    /// rax = rax `op` rcx on `width`-bit patterns (R63). Shift amounts are
    /// whole numbers; shifting by the width or more gives 0, rotating uses
    /// the amount mod width, and a negative amount stops (L1015).
    fn bits_op(&mut self, op: BinOp, w: u8, span: Span, known: Option<i64>) {
        match op {
            BinOp::And => self.a.alu_rr(Alu::And, W64, Rax, Rcx),
            BinOp::Or => self.a.alu_rr(Alu::Or, W64, Rax, Rcx),
            BinOp::Xor => self.a.alu_rr(Alu::Xor, W64, Rax, Rcx),
            BinOp::WrapAdd => {
                self.a.alu_rr(Alu::Add, W64, Rax, Rcx);
                self.mask_rax(w);
            }
            BinOp::WrapSub => {
                self.a.alu_rr(Alu::Sub, W64, Rax, Rcx);
                self.mask_rax(w);
            }
            BinOp::WrapMul => {
                self.a.imul_rr(W64, Rax, Rcx);
                self.mask_rax(w);
            }
            BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight => {
                let msg = format!("shift amount {} is negative", ph('d', 0));
                let negative = self.fail_stub("L1015", span, &msg, vec![Pre::Mov(Rdx, Rcx)]);
                let done = self.a.new_label();
                self.a.test_rr(W64, Rcx, Rcx);
                self.a.jcc(Cond::S, negative);
                let old = self.tag_item(Ins::ShiftAmount);
                let s = if op == BinOp::ShiftLeft {
                    Shift::Shl
                } else {
                    Shift::Shr
                };
                match known {
                    // 13.1a, rule 6: a literal amount is known when
                    // compiling, so the shift by it is one instruction, or
                    // gives 0 at the width or more.
                    Some(k) if k >= 0 && matches!(op, BinOp::ShiftLeft | BinOp::ShiftRight) => {
                        if k < w as i64 {
                            self.a.shift_ri(s, W64, Rax, k as u8);
                            self.mask_rax(w);
                        } else {
                            self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
                        }
                    }
                    _ if matches!(op, BinOp::ShiftLeft | BinOp::ShiftRight) => {
                        let zero = self.a.new_label();
                        self.a.cmp_ri(W64, Rcx, w as i32);
                        self.a.jcc(Cond::Ae, zero);
                        self.a.shift_cl(s, W64, Rax);
                        self.mask_rax(w);
                        self.a.jmp(done);
                        self.a.bind(zero);
                        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
                    }
                    _ => {
                        let (first, second) = if op == BinOp::RotateLeft {
                            (Shift::Shl, Shift::Shr)
                        } else {
                            (Shift::Shr, Shift::Shl)
                        };
                        self.a.alu_ri(Alu::And, W32, Rcx, w as i32 - 1);
                        self.a.jcc(Cond::E, done);
                        self.a.mov_rr(W64, R9, Rax);
                        self.a.shift_cl(first, W64, Rax);
                        self.a.mov_ri(W32, R10, w as i32);
                        self.a.alu_rr(Alu::Sub, W64, R10, Rcx);
                        self.a.mov_rr(W64, Rcx, R10);
                        self.a.shift_cl(second, W64, R9);
                        self.a.alu_rr(Alu::Or, W64, Rax, R9);
                        self.mask_rax(w);
                    }
                }
                self.a.bind(done);
                self.untag(old);
            }
            _ => self.compare(op, false),
        }
    }

    /// Evaluate a built-in's arguments, all of them first (as the VM does).
    fn builtin_args(&mut self, args: &[X]) -> CR<Vec<Arg>> {
        let mut out = Vec::new();
        for &a in args {
            if self.is_array(a)? {
                self.arr(a)?;
                out.push(Arg::A);
            } else {
                let v = self.expr(a)?;
                let t = self.temp();
                self.a.store(W64, t.mem(0), Rax);
                out.push(Arg::S(v, t));
            }
        }
        Ok(out)
    }

    /// A built-in's value.
    fn call_expr(&mut self, name: &str, args: &[X], x: X) -> CR<Val> {
        let span = self.sp(x);
        if let Some(v) = self.oven_expr(name, x)? {
            return Ok(v);
        }
        if name == "file_length" {
            let (p, n) = self.text_arg(args[0])?;
            self.a.load(W64, Rcx, p.mem(0));
            self.a.load(W64, Rdx, n.mem(0));
            self.a.alu_rr(Alu::Xor, W32, R8, R8);
            self.a.alu_rr(Alu::Xor, W32, R9, R9);
            self.a.call(self.rt.read_file);
            self.file_checks(p, n, span);
            return Ok(Val::of(Sc::Int));
        }
        if name == "read_file" {
            return Err(unsupported(span, format!("`{name}` can't be used here")));
        }
        if let Some(v) = self.io_scalar(name) {
            return Ok(v);
        }
        // `to_float` of a 128-bit number (LN-1575).
        if matches!(name, "to_float" | "to_float (binary32)") && self.wide_at(args[0]) {
            return self.wide_to_float(args[0], name != "to_float");
        }
        // `to_float` of a 128-bit fixed-point value (LN-1573).
        if matches!(name, "fixed_to_float" | "fixed_to_float (binary32)") && self.wide_at(args[0]) {
            return self.wide_fixed_to_float(args[0], args[1], name != "fixed_to_float");
        }
        let vals = self.builtin_args(args)?;
        let expected = |what: &str, a: &Arg| {
            trap(
                "L1010",
                span,
                format!("expected {what}, found a {}", a.kind()),
            )
        };
        match name {
            "character_from_code" => match &vals[0] {
                Arg::S(v, t) if v.sc == Sc::Int => {
                    // ASCII only (L1019).
                    let t = *t;
                    let msg = format!("{} is not an ASCII code (0..127)", ph('d', 0));
                    let stub = self.fail_stub("L1019", span, &msg, vec![Pre::Mov(Rdx, Rax)]);
                    self.a.load(W64, Rax, t.mem(0));
                    self.a.cmp_ri(W64, Rax, 127);
                    self.a.jcc(Cond::A, stub);
                    Ok(Val::of(Sc::Char))
                }
                a => Err(expected("a number", a)),
            },
            "character_code" => match &vals[0] {
                Arg::S(v, t) if v.sc == Sc::Char => {
                    self.a.load(W64, Rax, t.mem(0));
                    Ok(Val::of(Sc::Int))
                }
                a => Err(expected("a character", a)),
            },
            "minimum" | "maximum" => {
                let operand = |a: &Arg| match a {
                    Arg::S(v, _) => v.sc.operand(v.lit),
                    Arg::A => Operand::Array,
                };
                types::less(operand(&vals[0]), operand(&vals[1]))
                    .map_err(|f| type_error(f.at(span)))?;
                let (Arg::S(a, ta), Arg::S(_, tb)) = (&vals[0], &vals[1]) else {
                    unreachable!("less accepts scalars only")
                };
                let less = if a.sc == Sc::Int { Cond::L } else { Cond::B };
                let keep = self.a.new_label();
                let old = self.tag_item(Ins::MinMax);
                self.a.load(W64, Rax, ta.mem(0));
                self.a.load(W64, Rcx, tb.mem(0));
                self.a.cmp_rr(W64, Rax, Rcx);
                // minimum: a if a < b, else b. maximum: b if a < b, else a.
                if name == "minimum" {
                    self.a.jcc(less, keep);
                } else {
                    self.a.jcc(negate(less), keep);
                }
                self.a.mov_rr(W64, Rax, Rcx);
                self.a.bind(keep);
                self.untag(old);
                Ok(Val::of(a.sc))
            }
            "to_bits8" | "to_bits16" | "to_bits32" | "to_bits64" => {
                let w: u8 = name[7..].parse().unwrap_or(64);
                let t = match &vals[0] {
                    Arg::S(v, t) if v.sc == Sc::Int => *t,
                    a => return Err(expected("a number", a)),
                };
                let msg = format!("{} does not fit in {w} bits", ph('d', 0));
                let stub = self.fail_stub("L1017", span, &msg, vec![Pre::Mov(Rdx, Rax)]);
                self.a.load(W64, Rax, t.mem(0));
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::S, stub);
                if w < 64 {
                    self.imm(Rcx, mask(w) as i64);
                    self.a.cmp_rr(W64, Rax, Rcx);
                    self.a.jcc(Cond::A, stub);
                }
                Ok(Val::of(Sc::Bits(w)))
            }
            // A byte is held as an 8-bit pattern: from a character as it
            // is, from a whole number checked to fit (the VM's message).
            "to_byte" => match &vals[0] {
                Arg::S(v, t) if v.sc == Sc::Char => {
                    self.a.load(W64, Rax, t.mem(0));
                    Ok(Val::of(Sc::Bits(8)))
                }
                Arg::S(v, t) if v.sc == Sc::Int => {
                    let t = *t;
                    let msg = format!("{} does not fit in a byte", ph('d', 0));
                    let stub = self.fail_stub("L1017", span, &msg, vec![Pre::Mov(Rdx, Rax)]);
                    self.a.load(W64, Rax, t.mem(0));
                    self.a.test_rr(W64, Rax, Rax);
                    self.a.jcc(Cond::S, stub);
                    self.imm(Rcx, 0xFF);
                    self.a.cmp_rr(W64, Rax, Rcx);
                    self.a.jcc(Cond::A, stub);
                    Ok(Val::of(Sc::Bits(8)))
                }
                a => Err(expected("a number or a character", a)),
            },
            "to_count" => match &vals[0] {
                Arg::S(v, t) if matches!(v.sc, Sc::Bits(_)) => {
                    let (sc, t) = (v.sc, *t);
                    self.a.load(W64, Rax, t.mem(0));
                    if matches!(sc, Sc::Bits(0) | Sc::Bits(64)) {
                        // Every engine: a pattern with its top bit set
                        // doesn't fit a whole number (`semantics::from_bits`).
                        let stub = self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]);
                        self.a.test_rr(W64, Rax, Rax);
                        self.a.jcc(Cond::S, stub);
                    }
                    Ok(Val::of(Sc::Int))
                }
                // A whole number in any unit: the same number, as a count.
                Arg::S(v, t) if v.sc == Sc::Int => {
                    let t = *t;
                    self.a.load(W64, Rax, t.mem(0));
                    Ok(Val::of(Sc::Int))
                }
                a => Err(expected("a bit pattern or a whole number", a)),
            },
            "absolute_value" => match &vals[0] {
                Arg::S(v, t) if v.sc == Sc::Int => {
                    let t = *t;
                    let stub = (!self.proved_at(x, CheckKind::Overflow, "L1009 overflow"))
                        .then(|| self.fail_stub("L1009", span, Fault::Overflow.message(), vec![]));
                    let done = self.a.new_label();
                    let old = self.tag_item(Ins::MinMax);
                    self.a.load(W64, Rax, t.mem(0));
                    self.a.test_rr(W64, Rax, Rax);
                    self.a.jcc(Cond::Ns, done);
                    self.a.neg(W64, Rax);
                    if let Some(stub) = stub {
                        self.a.jcc(Cond::O, stub);
                    }
                    self.a.bind(done);
                    self.untag(old);
                    Ok(Val::of(Sc::Int))
                }
                a => Err(expected("a number", a)),
            },
            "to_float" => match &vals[0] {
                Arg::S(v, t) if v.sc == Sc::Int => {
                    self.a.load(W64, Rax, t.mem(0));
                    self.to_float(false);
                    Ok(Val::of(Sc::Float))
                }
                a => Err(expected("a number", a)),
            },
            // `to_float(n)` where binary32 is wanted (LN-620).
            "to_float (binary32)" => match &vals[0] {
                Arg::S(v, t) if v.sc == Sc::Int => {
                    self.a.load(W64, Rax, t.mem(0));
                    self.to_float(true);
                    Ok(Val::of(Sc::Float32))
                }
                a => Err(expected("a number", a)),
            },
            // LN-923: fixed point to a float, and a float to fixed point,
            // each with the N of the delta.
            "fixed_to_float" | "fixed_to_float (binary32)" => match (&vals[0], &vals[1]) {
                (Arg::S(k, tk), Arg::S(n, tn)) if k.sc == Sc::Int && n.sc == Sc::Int => {
                    let (tk, tn) = (*tk, *tn);
                    let single = name.ends_with("(binary32)");
                    self.a.load(W64, Rax, tk.mem(0));
                    self.a.load(W64, R8, tn.mem(0));
                    self.fixed_to_float(single);
                    Ok(Val::of(if single { Sc::Float32 } else { Sc::Float }))
                }
                (a, _) => Err(expected("a number", a)),
            },
            n if n
                .strip_prefix("to_fixed ")
                .and_then(Rounding::from_method)
                .is_some() =>
            {
                let r = n
                    .strip_prefix("to_fixed ")
                    .and_then(Rounding::from_method)
                    .expect("checked");
                match (&vals[0], &vals[1]) {
                    (Arg::S(y, ty), Arg::S(d, td))
                        if matches!(y.sc, Sc::Float | Sc::Float32) && d.sc == Sc::Int =>
                    {
                        let (ty, td) = (*ty, *td);
                        self.a.load(W64, Rax, ty.mem(0));
                        self.a.load(W64, R8, td.mem(0));
                        self.float_to_fixed(r, span);
                        Ok(Val::of(Sc::Int))
                    }
                    (a, _) => Err(expected("a float", a)),
                }
            }
            "square_root" => match &vals[0] {
                Arg::S(v, t) if matches!(v.sc, Sc::Float | Sc::Float32) => {
                    let sc = v.sc;
                    self.a.load(W64, Rax, t.mem(0));
                    self.square_root(x, span, sc == Sc::Float32);
                    Ok(Val::of(sc))
                }
                a => Err(expected("a float", a)),
            },
            // `on compare(a, b)` (R20): a member of `compare_outcome`.
            "compare" => {
                let operand = |a: &Arg| match a {
                    Arg::S(v, _) => v.sc.operand(v.lit),
                    Arg::A => Operand::Array,
                };
                if let Some(Err(f)) =
                    types::builtin("compare", &[operand(&vals[0]), operand(&vals[1])])
                {
                    return Err(type_error(f.at(span)));
                }
                let (Arg::S(a, ta), Arg::S(_, tb)) = (&vals[0], &vals[1]) else {
                    unreachable!("compare takes numbers only")
                };
                let float = matches!(a.sc, Sc::Float | Sc::Float32);
                self.a.load(W64, Rax, ta.mem(0));
                self.a.load(W64, Rcx, tb.mem(0));
                self.compare_values(float);
                let sc = self.sc_of(self.ty_of(x), span)?.unwrap_or(Sc::Int);
                Ok(Val::of(sc))
            }
            // A float rounded by one of the five methods (LN-202).
            n if Rounding::from_method(n).is_some() => match &vals[0] {
                Arg::S(v, t) if matches!(v.sc, Sc::Float | Sc::Float32) => {
                    let r = Rounding::from_method(n).expect("checked");
                    self.a.load(W64, Rax, t.mem(0));
                    self.float_to_whole(r, span);
                    Ok(Val::of(Sc::Int))
                }
                a => Err(expected("a float", a)),
            },
            _ => Err(unsupported(span, format!("unknown built-in `{name}`"))),
        }
    }
}

/// An evaluated index: its slot, and what is known about it when
/// compiling.
struct Ix {
    src: IxSrc,
    known: Known,
    span: Span,
}

/// Where an evaluated index waits for the bounds check.
#[derive(Clone, Copy)]
enum IxSrc {
    /// A temporary.
    At(Loc),
    /// Read where it is (13.1a, rule 2): a literal, or a local variable,
    /// which nothing evaluated meanwhile can change.
    Leaf(Leaf),
    /// The last index, still in rax: nothing is evaluated after it.
    Rax,
}

#[derive(Clone, Copy)]
enum Known {
    /// A member of this choice (R102).
    Choice(u16),
    /// A position known when compiling.
    Position(i128),
    Nothing,
}

/// What a call produced.
enum Called {
    Scalar(Sc),
    Array(ArrRef),
    Obj(ObjRef),
    Coll(CollRef),
}

fn params_dims(ty: &Ty) -> usize {
    match ty {
        Ty::S(_) | Ty::C(..) => 0,
        Ty::A(_, d) => d.len(),
    }
}

/// The rule for `op` (`and` and `or` here are on bit patterns: on
/// conditions they stop early and are compiled apart).
fn binary_rule(op: BinOp, l: Operand, r: Operand) -> types::Rule {
    if matches!(op, BinOp::And | BinOp::Or) {
        types::bits(op, l, r)
    } else {
        types::binary(op, l, r)
    }
}

fn is_shift(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
    )
}

/// The condition that holds exactly when `c` doesn't: x86 pairs them,
/// differing in the lowest bit of their number.
fn opposite(c: Cond) -> Cond {
    use Cond::*;
    match c {
        O => No,
        No => O,
        B => Ae,
        Ae => B,
        E => Ne,
        Ne => E,
        Be => A,
        A => Be,
        S => Ns,
        Ns => S,
        P => Np,
        Np => P,
        L => Ge,
        Ge => L,
        Le => G,
        G => Le,
    }
}

/// A value read where it is (13.1a, rule 2).
#[derive(Clone, Copy)]
enum Leaf {
    Imm(i64),
    At(Loc),
}

/// Module-level constants given by a literal (13.1a, rule 3): a scalar
/// declaration of a module-level value whose value is a single literal
/// (a whole number, float, bit pattern, flag or character), before the
/// initialization's first call, of a value nothing else in the program
/// stores into. By slot, with the literal's bits as the declaration
/// stores them.
fn literal_globals(ir: &Ir) -> HashMap<u32, i64> {
    let written = |g: u32| {
        ir.code.iter().any(|op| match op {
            Op::Store(s)
            | Op::Set(s)
            | Op::StorePath(s, _)
            | Op::StoreIndex(s, _)
            | Op::MapStore(s)
            | Op::MethodInPlace(s, ..)
            | Op::ViewStore(s, ..) => *s == Slot::Global(g),
            _ => false,
        })
    };
    let first_call = (ir.init_entry..ir.init_end)
        .find(|&at| matches!(ir.code[at as usize], Op::Call(..)))
        .unwrap_or(ir.init_end);
    let args = ir.operands(ir.init_entry, ir.init_end);
    let mut out = HashMap::new();
    for at in ir.init_entry..first_call {
        if let Op::Declare(Slot::Global(g), info) = ir.code[at as usize] {
            let plain = info.sizes == 0 && !info.as_text && info.text.is_none();
            let operand = args[(at - ir.init_entry) as usize].first().copied();
            let value = match operand.map(|x| &ir.code[x as usize]) {
                Some(Op::Const(k)) if plain => match &ir.consts[*k as usize] {
                    Value::Int(v) => Some(*v),
                    Value::Float(v) => Some(v.to_bits() as i64),
                    Value::Float32(v) => Some(f64::from(*v).to_bits() as i64),
                    Value::Bits { value, .. } => Some(*value as i64),
                    Value::Bool(b) => Some(*b as i64),
                    Value::Char(c) => Some(*c as i64),
                    _ => None,
                },
                _ => None,
            };
            if let Some(v) = value {
                out.insert(g, v);
            }
        }
    }
    // Declared once (in the initialization), and never stored into.
    let declared: Vec<u32> = ir
        .code
        .iter()
        .filter_map(|op| match op {
            Op::Declare(Slot::Global(g), _) => Some(*g),
            _ => None,
        })
        .filter(|g| out.contains_key(g))
        .collect();
    out.retain(|g, _| declared.iter().filter(|h| *h == g).count() == 1 && !written(*g));
    out
}

fn negate(c: Cond) -> Cond {
    match c {
        Cond::L => Cond::Ge,
        Cond::B => Cond::Ae,
        other => other,
    }
}
