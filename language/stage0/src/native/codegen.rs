//! Lane to x86-64: static types and template code generation.
//!
//! The checked syntax tree is compiled in one pass. Each value's machine
//! type is known at compile time (see `README.md` in this folder): it comes
//! from the value's declaration (its initializer, as in `lane run`) and,
//! for parameters, from the name. Every operation is emitted from one fixed
//! template, with its run-time check, so the output can be read against
//! the source line by line.
//!
//! Semantics follow the Lane VM (`vm.rs`). Where the VM would stop with a
//! type error (L1010, L1017) that is decided by types alone, nothing is
//! compiled: the checker reports it (L0834), or the build stops with the
//! VM's message, computed here by asking the reference semantics
//! (`Interp::binary` and friends) about sample values of the static
//! types. Code that can never run, such as a check that can't fail, isn't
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
mod io;
mod views;

use coll::{Source, CAPACITY, COUNT};

use super::io_runtime::IoRuntime;
use super::listing::{self, Item as Ins, Omitted, Tracer, What};
use super::pe::Image;
use super::runtime::{encode_record, placeholder, Runtime, STACK_BYTES};
use super::target::Target;
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Shift, Symbol, Width};
use crate::ast::*;
use crate::builtins::Method;
use crate::collections::SortKey;
use crate::diag::{render_human, Diagnostic};
use crate::interp::{mask, Interp, Value};
use crate::names::{self, CollKind};
use crate::ranges::Obligation;
use crate::span::Span;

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
            Sc::Int | Sc::Bits(0) => 8,
            Sc::Char | Sc::Bool => 1,
            Sc::Bits(w) => w as u32 / 8,
            Sc::Choice(_) => 4,
            Sc::Agg(_, size) => size,
        }
    }

    fn is_agg(self) -> bool {
        matches!(self, Sc::Agg(..))
    }

    /// A value of this type, for asking the reference semantics (never
    /// asked for values kept in memory).
    fn sample(self, lit: Option<u64>) -> Value {
        match self {
            Sc::Int => Value::Int(1),
            Sc::Char => Value::Char(b'a'),
            Sc::Bool => Value::Bool(true),
            Sc::Bits(width) => Value::Bits {
                value: lit.unwrap_or(0),
                width,
            },
            Sc::Choice(_) => Value::Choice {
                index: 0,
                member: Rc::from(""),
            },
            Sc::Agg(..) => Value::Null,
        }
    }

    fn of(v: &Value) -> Option<Sc> {
        match v {
            Value::Int(_) => Some(Sc::Int),
            Value::Char(_) => Some(Sc::Char),
            Value::Bool(_) => Some(Sc::Bool),
            Value::Bits { width, .. } => Some(Sc::Bits(*width)),
            Value::Array(_)
            | Value::Null
            | Value::Choice { .. }
            | Value::Record(_)
            | Value::Collection(_) => None,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Sc::Agg(..) => "record",
            other => other.sample(None).kind(),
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
fn plain_unit(unit: &str, name: &Name) -> CR<Option<Implied>> {
    Ok(Some(match unit {
        "flag" => Implied::Sc(Sc::Bool),
        "character" => Implied::Sc(Sc::Char),
        "text" => Implied::Text,
        // A byte (raw data, LN-246) is held as an 8-bit pattern.
        "bits8" | "byte" => Implied::Sc(Sc::Bits(8)),
        "bits16" => Implied::Sc(Sc::Bits(16)),
        "bits32" => Implied::Sc(Sc::Bits(32)),
        "bits64" => Implied::Sc(Sc::Bits(64)),
        u if u.ends_with("_i") => Implied::Sc(Sc::Int),
        u if u.ends_with("_q") || u.ends_with("_r") || u.ends_with("_f") => {
            return Err(unsupported(
                name.span,
                format!(
                    "`{}`: fixed point, fractions, and floats (`_q`, `_r`, `_f`) are not \
                     supported by the native back end yet",
                    name.text
                ),
            ))
        }
        _ => return Ok(None),
    }))
}

/// A field of a record, laid out.
#[derive(Clone, Debug)]
struct FieldInfo {
    norm: String,
    /// As declared, for printing.
    text: String,
    elem: Sc,
    /// Array sizes; empty for a single value.
    dims: Vec<u64>,
    /// Bytes from the start of the record.
    offset: u32,
    /// A named text type's size: `dims` ends with it, and values are
    /// fitted to it (R95).
    named: Option<u32>,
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
}

impl Loc {
    fn mem(self, extra: i32) -> Mem {
        match self {
            Loc::Frame(o) => Mem::Base(Rbp, o + extra),
            Loc::Sym(s, a) => Mem::Symbol(s, a + extra),
        }
    }

    fn plus(self, extra: i32) -> Loc {
        match self {
            Loc::Frame(o) => Loc::Frame(o + extra),
            Loc::Sym(s, a) => Loc::Sym(s, a + extra),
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
    /// Parameters and for-each items: read-only, never assigned.
    read_only: bool,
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
    ast: &'p Function,
    label: Label,
    status: Status,
    params: Vec<Ty>,
    /// Known once compiled; `None` for procedures.
    result: Option<Ty>,
    has_contracts: bool,
    /// Bytes of stack this function needs, including its callees.
    stack: u64,
    /// For each parameter: may it be passed a view laid out with steps of
    /// its own (a block or a column, R84)? Such a parameter takes a step
    /// per dimension after its lengths (`views.rs`).
    strided: Vec<bool>,
}

struct Ctx {
    name: String,
    restart: Label,
    end: Label,
    /// `None` when nothing reads `.restarts()` (and it isn't a for-each).
    counter: Option<Loc>,
}

/// A register move before calling a failure routine.
#[derive(Clone, Copy)]
enum Pre {
    Load(Reg, Loc),
    Mov(Reg, Reg),
    /// The address of a second failure record (`fail_bounds`' message for
    /// an empty array).
    Record(Reg, Symbol),
}

struct Stub {
    label: Label,
    record: Symbol,
    routine: Label,
    pre: Vec<Pre>,
    /// The check's diagnostic code and position, for the listing.
    code: &'static str,
    span: Span,
}

/// Per-function compilation state.
#[derive(Default)]
struct FnState<'p> {
    name: String,
    frame: u64,
    out_words: u32,
    scopes: Vec<HashMap<String, VarInfo>>,
    contexts: Vec<Ctx>,
    stubs: Vec<Stub>,
    /// Compiling module-level declarations: they go to static memory.
    is_init: bool,
    result: Option<Ty>,
    result_name: Option<String>,
    /// A record or nullable result, from the function's name.
    result_agg: Option<Sc>,
    result_slot: Option<Loc>,
    /// Slot holding the destination address of an array, record, or
    /// nullable result.
    hidden: Option<Loc>,
    call_line: Option<Loc>,
    ensures: &'p [Expr],
    callee_stack: u64,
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
    /// `x := value;` (text pads, R21).
    Assign,
    /// `variable x[n] := value;` (exact length).
    Declare,
    /// `variable x__text[n] := text;` (padded; longer is L0620).
    DeclareText,
}

struct Cg<'p> {
    a: Asm,
    img: Image,
    rt: Runtime,
    target: Target,
    /// The process built-ins' routines (`io.rs`), emitted only if used.
    io: IoRuntime,
    /// (path, text) of each source file, numbered as spans number them,
    /// for error reports.
    files: Vec<(String, String)>,
    funcs: Vec<FnEntry<'p>>,
    fn_index: HashMap<String, usize>,
    globals: HashMap<String, VarInfo>,
    f: FnState<'p>,
    records: HashMap<Vec<u8>, Symbol>,
    strings: HashMap<Vec<u8>, Symbol>,
    /// Records and nullable types, laid out when first used.
    aggs: Vec<AggInfo>,
    record_decls: HashMap<String, &'p RecordDecl>,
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
    /// View brackets the ranges prove inside their dimensions (R100), by
    /// the view's position and the bracket: why the start (or index) and
    /// the length can't be outside.
    view_proofs: HashMap<(u16, u32, u32, usize), (Option<String>, Option<String>)>,
    /// The ranges' proofs that overflow, division, and bounds checks can
    /// never fail (R86, R100), by position.
    ranges: &'p crate::ranges::Report,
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
    // `--audit-checks` audits the engines; native code leaves out what the
    // ranges proved, audited or not.
    let stripped;
    let program = if crate::ranges::audit() {
        let mut p = program.clone();
        crate::ranges::strip_audits(&mut p);
        stripped = p;
        &stripped
    } else {
        program
    };
    let mut a = Asm::new();
    let mut img = Image::new();
    let mut tracer = Tracer::new();
    let runtime = tracer.section("runtime routines".into());
    a.set_tag(tracer.id(listing::Tag {
        section: runtime,
        what: What::Inserted(Ins::Runtime),
        span: Span::default(),
    }));
    let rt = Runtime::emit(&mut a, &mut img, target);
    rt.name_labels(&mut a);
    let io = IoRuntime::new(&mut a);
    let listed_files = files.clone();
    let mut cg = Cg {
        a,
        img,
        rt,
        target,
        io,
        files,
        funcs: Vec::new(),
        fn_index: HashMap::new(),
        globals: HashMap::new(),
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
        view_proofs: program
            .ranges
            .views
            .iter()
            .map(|v| {
                (
                    (v.span.file, v.span.line, v.span.col, v.bracket),
                    (v.start.clone(), v.length.clone()),
                )
            })
            .collect(),
        ranges: &program.ranges,
    };
    for item in &program.items {
        match item {
            Item::Record(r) => {
                cg.record_decls.insert(r.name.norm.clone(), r);
            }
            Item::Choice(c) => {
                let id = cg.choices.len() as u16;
                cg.choice_ids.insert(c.name.norm.clone(), id);
                for (k, m) in c.members.iter().enumerate() {
                    cg.members.insert(m.norm.clone(), (id, k as u32));
                }
                cg.choices
                    .push(c.members.iter().map(|m| m.text.clone()).collect());
            }
            Item::TextType(t) => {
                if let ExprKind::Int(s) = &t.size.kind {
                    cg.text_types
                        .insert(t.name.norm.clone(), s.parse().unwrap_or(1));
                }
            }
            _ => {}
        }
    }
    let strided = views::strided_params(program);
    for item in &program.items {
        if let Item::Function(f) = item {
            let label = cg.a.new_label();
            cg.fn_index.insert(f.name.norm.clone(), cg.funcs.len());
            cg.funcs.push(FnEntry {
                ast: f,
                label,
                status: Status::Pending,
                params: Vec::new(),
                result: None,
                has_contracts: !f.requires.is_empty() || !f.ensures.is_empty(),
                stack: 0,
                strided: strided.get(&f.name.norm).cloned().unwrap_or_default(),
            });
        }
    }
    // Where a program may start, as every engine checks it (R37).
    let ef = crate::start::find(program, entry)?;
    let Some(&entry_index) = cg.fn_index.get(&ef.name.norm) else {
        return Err(Diagnostic::error(
            "L0623",
            Span::default(),
            format!("no procedure `{entry}` to start at"),
        ));
    };
    // Its result, if it gives one, is a member of its status choice, which
    // leaves the process as that member's exit code (R122).
    let exit_codes = crate::start::exit_codes(program, ef);
    let unwrap = |r: CR<()>| match r {
        Ok(()) => Ok(()),
        Err(CErr::Compile(d)) | Err(CErr::Trap(d)) => Err(d),
    };
    let init = cg.a.new_label();
    unwrap(cg.compile_init(program, init))?;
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
        unwrap(cg.ensure_fn(entry_index, false))?;
        cg.funcs[entry_index].label
    };
    let entry_stack = cg.funcs[entry_index].stack;
    cg.section = cg
        .tracer
        .section("generated routines (sets and maps)".into());
    cg.emit_routines();
    if cg.io.used {
        cg.section = cg
            .tracer
            .section("runtime routines (process built-ins)".into());
        cg.tag(What::Inserted(Ins::IoRuntime), Span::default());
        for (label, name) in [
            (cg.io.arg_count, "arg_count"),
            (cg.io.arg_copy, "arg_copy"),
            (cg.io.stdin, "stdin"),
            (cg.io.open, "open"),
            (cg.io.read, "read"),
            (cg.io.close, "close"),
            (cg.io.err_out, "err_out"),
            (cg.io.err_i64, "err_i64"),
        ] {
            cg.a.name_label(label, name);
        }
    }
    cg.io.emit(&mut cg.a, &mut cg.img, &cg.rt, target);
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
    let functions = cg.funcs.iter().filter(|f| f.status == Status::Done).count();
    let code = cg.a.finish().map_err(|e| {
        Diagnostic::error(
            "L0701",
            Span::default(),
            format!("internal code generation error: {e}"),
        )
    })?;
    let entry_offset = code.label_offset(start);
    let mut trace = std::mem::take(&mut cg.tracer.trace);
    trace.stubs = cg
        .stub_labels
        .iter()
        .map(|&(l, c, s)| (code.label_offset(l), c, s))
        .collect();
    let listing = listing::Input::new(trace, &code, listed_files, target);
    let exe = match target {
        Target::WindowsX64 => cg.img.write(&code, entry_offset),
        Target::LinuxX64 => super::elf::write(&cg.img, &code, entry_offset),
    };
    let exe = exe.map_err(|e| {
        Diagnostic::error(
            "L0701",
            Span::default(),
            format!("cannot write the executable: {e}"),
        )
    })?;
    Ok(Output {
        exe,
        stack_bytes: stack,
        code_bytes: code.code.len(),
        functions,
        listing,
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
            AggKind::Record { .. } | AggKind::Text(_) => None,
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
    fn lay_out(&mut self, decl: &'p RecordDecl, at: Span) -> CR<Sc> {
        let mut fields = Vec::new();
        let (mut offset, mut align) = (0u64, 1u32);
        for f in &decl.fields {
            let what = |msg: &str| {
                unsupported(
                    at,
                    format!(
                        "field `{}` of record `{}`: {msg}",
                        f.name.text, decl.name.text
                    ),
                )
            };
            let mut text = None;
            let elem = match self.implied(&f.name, at)? {
                Some(Implied::Sc(s)) => s,
                Some(Implied::Text) if !f.dims.is_empty() => Sc::Char,
                Some(Implied::Text) => return Err(what("text needs a size")),
                Some(Implied::Named(n)) => {
                    text = Some(n);
                    Sc::Char
                }
                Some(Implied::Coll(_)) => return Err(what("collections can't be fields")),
                None => return Err(what("its name doesn't say what it holds")),
            };
            let mut dims = Vec::new();
            let mut count = 1u64;
            for d in &f.dims {
                let n = match &d.kind {
                    ExprKind::Int(s) => s.parse::<u64>().ok().filter(|&n| n > 0),
                    _ => None,
                }
                .ok_or_else(|| what("array sizes must be positive numbers"))?;
                count = count.saturating_mul(n);
                dims.push(n);
            }
            if let Some(n) = text {
                count = count.saturating_mul(n as u64);
                dims.push(n as u64);
            }
            let a = self.align_of(elem) as u64;
            let start = offset.div_ceil(a) * a;
            let end = start.saturating_add((elem.size() as u64).saturating_mul(count));
            if end > MAX_OBJECT {
                return Err(what("the record is too large for the native back end"));
            }
            fields.push(FieldInfo {
                norm: f.name.norm.clone(),
                text: f.name.text.clone(),
                elem,
                dims,
                offset: start as u32,
                named: text,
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
                None => match plain_unit(&base, name)? {
                    Some(Implied::Sc(s @ (Sc::Int | Sc::Char | Sc::Bool))) => s,
                    _ => {
                        return Err(unsupported(
                            name.span,
                            format!(
                                "`{}`: nullable plain text and bit patterns are not supported by \
                                 the native back end yet",
                                name.text
                            ),
                        ))
                    }
                },
            };
            return Ok(Some(Implied::Sc(self.nullable(b))));
        }
        plain_unit(unit, name)
    }

    /// The type of a parameter, from its name. Names that say nothing are
    /// whole numbers.
    fn param_ty(&mut self, p: &Param) -> CR<Ty> {
        let elem = match self.implied(&p.name, p.name.span)? {
            Some(Implied::Coll(c)) => {
                let c = self.with_order(c, &p.name, &p.order);
                return Ok(Ty::C(c, None));
            }
            Some(Implied::Named(n)) => {
                // Text of exactly `n` characters: the caller fits it.
                let mut dims = vec![Dim::Dynamic; p.dims.len()];
                dims.push(Dim::Fixed(n as u64));
                return Ok(Ty::A(Sc::Char, dims));
            }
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

    /// The record or nullable type a function's name gives its result.
    fn result_agg(&mut self, f: &Function) -> CR<Option<Sc>> {
        if f.result.is_none() {
            return Ok(None);
        }
        self.obj_named(&f.name)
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

    /// Whether the ranges prove the check `what` at `span` never fails:
    /// then it is left out (R100), and recorded as omitted.
    fn proved(&mut self, what: Obligation, label: &'static str, span: Span) -> bool {
        match self.ranges.proof(span, what) {
            Some(reason) => {
                let reason = reason.to_string();
                self.omit(label, span, reason);
                true
            }
            None => false,
        }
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

    /// Load an element of type `sc` from `mem` into `r`, zero-extended.
    fn load_elem(&mut self, r: Reg, sc: Sc, mem: Mem) {
        match sc.size() {
            1 => self.a.load_u8(r, mem),
            2 => self.a.load_u16(r, mem),
            4 => self.a.load(W32, r, mem),
            _ => self.a.load(W64, r, mem),
        }
    }

    fn store_elem(&mut self, sc: Sc, mem: Mem, r: Reg) {
        match sc.size() {
            1 => self.a.store8(mem, r),
            2 => self.a.store16(mem, r),
            4 => self.a.store(W32, mem, r),
            _ => self.a.store(W64, mem, r),
        }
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
        if self.f.is_init {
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

    fn out_static(&mut self, bytes: &[u8]) {
        let s = self.string(bytes);
        self.a.lea(Rcx, Mem::Symbol(s, 0));
        self.a.mov_ri(W32, Rdx, bytes.len() as i32);
        self.a.call(self.rt.out);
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
        s
    }

    /// A failure path placed after the function body. Jump to the label
    /// with the record's arguments in rdx, r8, r9 (after `pre`).
    fn stub(&mut self, d: &Diagnostic, routine: Label, pre: Vec<Pre>) -> Label {
        let record = self.record(d);
        let label = self.a.new_label();
        self.f.stubs.push(Stub {
            label,
            record,
            routine,
            pre,
            code: d.code,
            span: d.span,
        });
        label
    }

    fn fail_stub(&mut self, code: &'static str, span: Span, msg: &str, pre: Vec<Pre>) -> Label {
        let d = Diagnostic::error(code, span, msg);
        let fail = self.rt.fail;
        self.stub(&d, fail, pre)
    }

    fn emit_stubs(&mut self) {
        for s in std::mem::take(&mut self.f.stubs) {
            self.a.bind(s.label);
            self.tag(What::Inserted(Ins::Check(s.code)), s.span);
            self.stub_labels.push((s.label, s.code, s.span));
            for p in s.pre {
                match p {
                    Pre::Load(r, loc) => self.a.load(W64, r, loc.mem(0)),
                    Pre::Mov(d, s) => self.a.mov_rr(W64, d, s),
                    Pre::Record(r, s) => self.a.lea(r, Mem::Symbol(s, 0)),
                }
            }
            self.a.lea(Rcx, Mem::Symbol(s.record, 0));
            self.a.call(s.routine);
            self.a.int3();
        }
    }

    fn lookup(&self, norm: &str) -> Option<&VarInfo> {
        for scope in self.f.scopes.iter().rev() {
            if let Some(v) = scope.get(norm) {
                return Some(v);
            }
        }
        self.globals.get(norm)
    }

    fn var(&self, n: &Name) -> CR<VarInfo> {
        self.lookup(&n.norm).cloned().ok_or_else(|| {
            unsupported(
                n.span,
                format!(
                    "`{}` is not known here (the native back end needs module-level values \
                     declared before the functions that run while they are initialized)",
                    n.text
                ),
            )
        })
    }

    fn declare(&mut self, name: &Name, info: VarInfo) {
        match self.f.scopes.last_mut() {
            Some(scope) => {
                scope.insert(name.norm.clone(), info);
            }
            None => {
                self.globals.insert(name.norm.clone(), info);
            }
        }
    }

    // ----- functions -------------------------------------------------------

    /// Compile function `idx` if it has not been compiled yet. In the middle
    /// of other code (`nested`), the new function is jumped over.
    fn ensure_fn(&mut self, idx: usize, nested: bool) -> CR<()> {
        match self.funcs[idx].status {
            Status::Done => Ok(()),
            Status::Compiling => Err(unsupported(
                self.funcs[idx].ast.name.span,
                "recursion is not allowed",
            )),
            Status::Pending => {
                let skip = self.a.new_label();
                if nested {
                    let old = self.tag_item(Ins::SkipNested);
                    self.a.jmp(skip);
                    self.untag(old);
                }
                let saved = std::mem::take(&mut self.f);
                let (section, tag) = (self.section, self.a.tag());
                let r = self.compile_fn(idx);
                self.section = section;
                self.untag(tag);
                self.f = saved;
                self.a.bind(skip);
                r
            }
        }
    }

    fn prologue(&mut self) -> usize {
        let old = self.tag_item(Ins::FrameEnter);
        self.a.push(Rbp);
        self.a.mov_rr(W64, Rbp, Rsp);
        let patch = self.a.sub_rsp_imm32(0);
        self.untag(old);
        patch
    }

    fn epilogue(&mut self) {
        let old = self.tag_item(Ins::FrameExit);
        self.a.mov_rr(W64, Rsp, Rbp);
        self.a.pop(Rbp);
        self.a.ret();
        self.untag(old);
    }

    /// Patch the frame size; returns the stack this function needs.
    fn finish_frame(&mut self, patch: usize) -> u64 {
        let out = (self.f.out_words as u64 * 8).max(32).div_ceil(16) * 16;
        let total = self.f.frame.div_ceil(16) * 16 + out;
        self.a.patch_u32(patch, total as u32);
        16 + total + self.f.callee_stack.max(STACK_BYTES)
    }

    fn compile_fn(&mut self, idx: usize) -> CR<()> {
        let f = self.funcs[idx].ast;
        self.funcs[idx].status = Status::Compiling;
        let mut params = Vec::new();
        for p in &f.params {
            params.push(self.param_ty(p)?);
        }
        self.funcs[idx].params = params.clone();
        let result_agg = self.result_agg(f)?;
        self.f = FnState {
            name: f.name.text.clone(),
            scopes: vec![HashMap::new()],
            ensures: &f.ensures,
            result_name: f.result.as_ref().map(|r| r.norm.clone()),
            result_agg,
            ..FnState::default()
        };
        let (kind, file) = (
            if f.is_procedure {
                "procedure"
            } else {
                "function"
            },
            self.files
                .get(f.name.span.file as usize)
                .map_or("", |(p, _)| p.as_str()),
        );
        self.section = self.tracer.section(format!(
            "{kind} {} ({file}:{})",
            f.name.text, f.name.span.line
        ));
        self.tag(What::Source, f.name.span);
        self.a.bind(self.funcs[idx].label);
        self.a.name_label(self.funcs[idx].label, &f.name.text);
        let patch = self.prologue();
        let mut word = 0i32;
        let strided = self.funcs[idx].strided.clone();
        for (k, (p, ty)) in f.params.iter().zip(&params).enumerate() {
            let at = |w: i32| Loc::Frame(16 + 8 * w);
            let var = match ty {
                Ty::S(s) if s.is_agg() => {
                    // Passed by address; read-only.
                    word += 1;
                    Var::Obj(ObjRef {
                        base: ABase::Via(at(word - 1)),
                        sc: *s,
                    })
                }
                Ty::S(s) => {
                    word += 1;
                    Var::Scalar(*s, at(word - 1))
                }
                Ty::C(c, _) => {
                    // Passed by address; read-only.
                    word += 1;
                    Var::Coll(CollRef {
                        base: ABase::Via(at(word - 1)),
                        ty: *c,
                        cap: None,
                    })
                }
                Ty::A(e, dims) => {
                    let base = ABase::Via(at(word));
                    let dims = dims
                        .iter()
                        .enumerate()
                        .map(|(k, d)| match d {
                            // A named text type's characters (R95).
                            Dim::Fixed(n) => DimV::K(*n),
                            Dim::Dynamic => DimV::At(at(word + 1 + k as i32)),
                        })
                        .collect();
                    word += 1 + params_dims(ty) as i32;
                    // A parameter that may be passed a block or a column
                    // takes the step of each dimension too (R84).
                    let steps = if self.takes_steps(&strided, k, ty) {
                        let s = (0..params_dims(ty))
                            .map(|j| DimV::At(at(word + j as i32)))
                            .collect();
                        word += params_dims(ty) as i32;
                        Some(s)
                    } else {
                        None
                    };
                    Var::Array(ArrRef {
                        base,
                        elem: *e,
                        dims,
                        steps,
                    })
                }
            };
            self.declare(
                &p.name,
                VarInfo {
                    var,
                    global: false,
                    read_only: true,
                    konst: None,
                },
            );
        }
        self.f.hidden = Some(Loc::Frame(16 + 8 * word));
        if self.funcs[idx].has_contracts {
            let slot = self.temp();
            let old = self.tag_item(Ins::CallLineSave);
            self.a.load(W64, Rax, Mem::Symbol(self.rt.call_line, 0));
            self.a.store(W64, slot.mem(0), Rax);
            self.untag(old);
            self.f.call_line = Some(slot);
        }
        let mut ended = false;
        for c in &f.requires {
            let msg = format!("precondition of `{}` failed at the call", f.name.text);
            let r = self.contract(c, "L1013", &msg);
            if let Some(d) = trapped(r)? {
                self.emit_trap(&d);
                ended = true;
                break;
            }
        }
        if !ended {
            self.block(&f.body)?;
        }
        // Every path through the body ends in `return` (the checker, L0504),
        // so nothing is compiled after it: no stop for "ended without
        // `return`" (R100).
        if !crate::check::terminates(&f.body) {
            return Err(unsupported(
                f.body.close,
                format!(
                    "`{}` can reach its end without `return` (L0504)",
                    f.name.text
                ),
            ));
        }
        self.omit(
            "L0504 end of function",
            f.body.close,
            "every path ends in `return` (checked, L0504): no stop after the body".into(),
        );
        self.emit_stubs();
        let stack = self.finish_frame(patch);
        let e = &mut self.funcs[idx];
        e.stack = stack;
        e.result = self.f.result.clone();
        e.status = Status::Done;
        if f.result.is_some() && e.result.is_none() {
            return Err(unsupported(
                f.name.span,
                format!(
                    "can't tell what `{}` returns: none of its `return` statements compiles",
                    f.name.text
                ),
            ));
        }
        Ok(())
    }

    /// Module-level declarations, in order, as one routine.
    fn compile_init(&mut self, program: &'p Program, label: Label) -> CR<()> {
        self.f = FnState {
            name: "initialization".into(),
            is_init: true,
            ..FnState::default()
        };
        self.section = self
            .tracer
            .section("initialization of module-level values".into());
        self.tag(What::Source, Span::default());
        self.a.bind(label);
        self.a.name_label(label, "initialization");
        let patch = self.prologue();
        for item in &program.items {
            if let Item::Decl(d) = item {
                self.tag(What::Source, d.span);
                if let Some(d) = trapped(self.decl(d))? {
                    // Initialization always stops here: nothing after it
                    // runs, the entry procedure included.
                    self.emit_trap(&d);
                    self.init_traps = true;
                    break;
                }
            }
        }
        self.epilogue();
        self.emit_stubs();
        let stack = self.finish_frame(patch);
        self.f.callee_stack = stack;
        Ok(())
    }

    /// A `requires` or `ensures` condition: on false, stop with `code`
    /// and "called from line N".
    fn contract(&mut self, c: &'p Expr, code: &'static str, msg: &str) -> CR<()> {
        let old = self.tag(What::Source, c.span);
        self.cond(c, c.span)?;
        let d = Diagnostic::error(code, c.span, msg)
            .with_help(format!("called from line {}", ph('d', 0)));
        let pre = match self.f.call_line {
            Some(slot) => vec![Pre::Load(Rdx, slot)],
            None => vec![],
        };
        let fail = self.rt.fail;
        let stub = self.stub(&d, fail, pre);
        self.a.test_rr(W32, Rax, Rax);
        self.a.jcc(Cond::E, stub);
        self.untag(old);
        Ok(())
    }

    // ----- statements ------------------------------------------------------

    fn block(&mut self, b: &'p Block) -> CR<()> {
        self.f.scopes.push(HashMap::new());
        let r = self.stmts(&b.stmts);
        self.f.scopes.pop();
        r
    }

    fn stmts(&mut self, list: &'p [Stmt]) -> CR<()> {
        for s in list {
            let r = self.stmt(s);
            if let Some(d) = trapped(r)? {
                // Everything after this statement is unreachable, and is
                // not compiled.
                self.emit_trap(&d);
                return Ok(());
            }
        }
        Ok(())
    }

    fn stmt(&mut self, s: &'p Stmt) -> CR<()> {
        let old = self.tag(What::Source, s.span);
        let r = self.stmt_kind(s);
        self.untag(old);
        r
    }

    fn stmt_kind(&mut self, s: &'p Stmt) -> CR<()> {
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => self.assign(target, value),
            StmtKind::AssignList { target, init } => self.assign_list(target, init, s.span),
            StmtKind::Call(e) => {
                let ExprKind::Call { callee, args } = &e.kind else {
                    return Err(unsupported(e.span, "expected a call"));
                };
                if callee.norm == "print" {
                    return self.print(&args[0]);
                }
                if io::is_statement(&callee.norm) {
                    return self.io_statement(callee, args, e.span);
                }
                match self.fn_index.get(&callee.norm) {
                    Some(_) => {
                        self.user_call(e, None)?;
                        Ok(())
                    }
                    None => Err(unsupported(
                        e.span,
                        format!("`{}` can't be used as a statement", callee.text),
                    )),
                }
            }
            StmtKind::Return { value, cond: None } => self.ret(value.as_ref(), s.span),
            StmtKind::Return {
                value,
                cond: Some(c),
            } => {
                // `return ... if cond;` returns only when the condition holds.
                let skip = self.a.new_label();
                self.cond(c, s.span)?;
                self.a.test_rr(W32, Rax, Rax);
                self.a.jcc(Cond::E, skip);
                self.ret(value.as_ref(), s.span)?;
                self.a.bind(skip);
                Ok(())
            }
            StmtKind::Leave { target, cond } | StmtKind::Restart { target, cond } => {
                let is_leave = matches!(s.kind, StmtKind::Leave { .. });
                let ctx = self
                    .f
                    .contexts
                    .iter()
                    .rev()
                    .find(|c| c.name == target.norm)
                    .ok_or_else(|| unsupported(target.span, "not an enclosing context"))?;
                let label = if is_leave { ctx.end } else { ctx.restart };
                match cond {
                    Some(c) => {
                        self.cond(c, s.span)?;
                        self.a.test_rr(W32, Rax, Rax);
                        self.a.jcc(Cond::Ne, label);
                    }
                    None => self.a.jmp(label),
                }
                Ok(())
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                ..
            } => self.context(name, each.as_ref(), arms, default.as_ref()),
            StmtKind::On {
                name,
                value,
                branches,
                ..
            } => self.on(name, value, branches),
            StmtKind::Discard(e) => {
                match self.shape(e)? {
                    Shape::Array => {
                        self.arr(e)?;
                    }
                    Shape::Obj(_) => {
                        self.obj(e)?;
                    }
                    Shape::Coll(_) => {
                        self.coll(e)?;
                    }
                    Shape::Scalar => {
                        self.expr(e)?;
                    }
                    Shape::Null => {}
                }
                Ok(())
            }
        }
    }

    /// `start context_x on value { ... } end context_x` (R81): a context
    /// whose branches are chosen by a choice member's position, or by
    /// whether a nullable value is present. `restart` evaluates it again.
    fn on(&mut self, name: &Name, value: &'p Expr, branches: &'p [OnBranch]) -> CR<()> {
        let used = branches
            .iter()
            .any(|b| stmts_use_restarts(&b.body.stmts, &name.norm));
        let (restart, end) = (self.a.new_label(), self.a.new_label());
        let counter = self.counter(name, used, restart);
        self.f.contexts.push(Ctx {
            name: name.norm.clone(),
            restart,
            end,
            counter,
        });
        let r = self.on_body(value, branches, end);
        self.a.bind(end);
        self.f.contexts.pop();
        r
    }

    fn on_body(&mut self, value: &'p Expr, branches: &'p [OnBranch], end: Label) -> CR<()> {
        let not = || unsupported(value.span, "`on` needs a choice or a nullable value");
        // How many cases there are: a choice's members, or null and present.
        let cases = match self.shape(value)? {
            Shape::Obj(sc) => {
                // The presence byte: 0 for null.
                let b = self.nullable_base(sc).ok_or_else(not)?;
                let o = self.obj(value)?;
                self.addr_of(Rax, o.base);
                self.a.load_u8(Rax, Mem::Base(Rax, b.size() as i32));
                2
            }
            Shape::Scalar => {
                let v = self.expr(value)?;
                let Sc::Choice(id) = v.sc else {
                    return Err(not());
                };
                self.choices[id as usize].len()
            }
            _ => return Err(not()),
        };
        // Every case has exactly one branch (the checker, L0811); a choice
        // always holds one of its members (records are zeroed, and nothing
        // computes a choice). So the last branch is taken without a test,
        // and nothing follows the branches: no stop for "no branch
        // matches" (R100).
        let mut covered = vec![false; cases];
        for b in branches {
            for label in &b.labels {
                let k = match label {
                    OnLabel::Member(m) => {
                        self.members
                            .get(&m.norm)
                            .ok_or_else(|| unsupported(m.span, "not a choice member"))?
                            .1 as usize
                    }
                    OnLabel::Null(_) => 0,
                    OnLabel::NotNull(_) => 1,
                };
                if let Some(c) = covered.get_mut(k) {
                    *c = true;
                }
            }
        }
        if covered.iter().any(|c| !c) || branches.is_empty() {
            return Err(unsupported(
                value.span,
                "an `on` must have a branch for every case (L0811)",
            ));
        }
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        let last = branches.len() - 1;
        for (n, b) in branches.iter().enumerate() {
            let next = self.a.new_label();
            if n < last {
                let body = self.a.new_label();
                for label in &b.labels {
                    self.a.load(W64, Rax, t.mem(0));
                    match label {
                        OnLabel::Member(m) => {
                            let k = self.members[&m.norm].1;
                            self.a.cmp_ri(W64, Rax, k as i32);
                            self.a.jcc(Cond::E, body);
                        }
                        OnLabel::Null(_) => {
                            self.a.test_rr(W32, Rax, Rax);
                            self.a.jcc(Cond::E, body);
                        }
                        OnLabel::NotNull(_) => {
                            self.a.test_rr(W32, Rax, Rax);
                            self.a.jcc(Cond::Ne, body);
                        }
                    }
                }
                self.a.jmp(next);
                self.a.bind(body);
            }
            self.block(&b.body)?;
            if n < last {
                self.jump_after(&b.body, end);
            }
            self.a.bind(next);
        }
        self.omit(
            "L1005 `on`",
            value.span,
            format!(
                "every case has a branch (L0811): the last branch is taken without a \
                 compare, and there is no stop after the branches ({} compare(s) left out)",
                branches[last].labels.len()
            ),
        );
        Ok(())
    }

    /// The jump to `end` after a branch's body, unless the body never
    /// reaches its end (it ends in `return`, `leave`, `restart`, or a
    /// context that always does, L0504's rule): then the jump could never
    /// run (R100).
    fn jump_after(&mut self, body: &Block, end: Label) {
        if !crate::check::terminates(body) {
            self.a.jmp(end);
        }
    }

    /// The restart counter of a context and its `restart` path. A for-each
    /// walks its items by it, and a context that reads `.restarts()`
    /// counts with it; any other context has none (R100, D7 (b)):
    /// `restart` just checks the arms again. Binds `restart`.
    fn counter(&mut self, name: &Name, used: bool, restart: Label) -> Option<Loc> {
        if !used {
            self.a.bind(restart);
            self.omit(
                "restart counter",
                name.span,
                format!("`{}.restarts()` is never read", name.text),
            );
            return None;
        }
        let counter = self.temp();
        let old = self.tag_item(Ins::ContextCounter);
        let top = self.a.new_label();
        self.a.store_imm(W64, counter.mem(0), 0);
        self.a.jmp(top);
        self.a.bind(restart);
        self.a.load(W64, Rax, counter.mem(0));
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.store(W64, counter.mem(0), Rax);
        self.a.bind(top);
        self.untag(old);
        Some(counter)
    }

    fn context(
        &mut self,
        name: &Name,
        each: Option<&'p ForEach>,
        arms: &'p [Branch],
        default: Option<&'p Block>,
    ) -> CR<()> {
        // Layout (as in the VM):
        //     counter := 0; [array]; jump top
        //   restart: counter := counter + 1
        //   top: arms (or: if counter < length, item := array[counter]) ...
        //   end:
        let array = match (each, default) {
            (Some(fe), Some(body)) => Some(self.foreach_items(&fe.array, body)?),
            _ => None,
        };
        let used = each.is_some()
            || arms.iter().any(|a| {
                expr_uses_restarts(&a.cond, &name.norm)
                    || stmts_use_restarts(&a.body.stmts, &name.norm)
            })
            || default.is_some_and(|d| stmts_use_restarts(&d.stmts, &name.norm));
        let (restart, end) = (self.a.new_label(), self.a.new_label());
        let counter = self.counter(name, used, restart);
        self.f.contexts.push(Ctx {
            name: name.norm.clone(),
            restart,
            end,
            counter,
        });
        let r = self.context_body(counter, each, array, arms, default, end);
        self.a.bind(end);
        self.f.contexts.pop();
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn context_body(
        &mut self,
        counter: Option<Loc>,
        each: Option<&'p ForEach>,
        array: Option<Each>,
        arms: &'p [Branch],
        default: Option<&'p Block>,
        end: Label,
    ) -> CR<()> {
        let walk = || unsupported(Span::default(), "a for-each without its position");
        if let (Some(fe), Some(Each::Coll(c)), Some(body)) = (each, &array, default) {
            let counter = counter.ok_or_else(walk)?;
            return self.foreach_coll(counter, fe, *c, body, end);
        }
        if let (Some(fe), Some(Each::Arr(arr)), Some(body)) = (each, array, default) {
            let counter = counter.ok_or_else(walk)?;
            // R76: stop when the items run out; otherwise bind the item.
            self.a.load(W64, Rcx, counter.mem(0));
            self.dim(Rdx, arr.dims[0]);
            self.a.cmp_rr(W64, Rcx, Rdx);
            self.a.jcc(Cond::Ge, end);
            let rest = arr.dims[1..].to_vec();
            self.step(R10, &arr, 0);
            self.a.imul_rr(W64, Rcx, R10);
            self.addr_of(Rax, arr.base);
            self.a.alu_rr(Alu::Add, W64, Rax, Rcx);
            let slot = self.temp();
            let var = if rest.is_empty() && arr.elem.is_agg() {
                self.a.store(W64, slot.mem(0), Rax);
                Var::Obj(ObjRef {
                    base: ABase::Via(slot),
                    sc: arr.elem,
                })
            } else if rest.is_empty() {
                self.load_elem(Rax, arr.elem, Mem::Base(Rax, 0));
                self.a.store(W64, slot.mem(0), Rax);
                Var::Scalar(arr.elem, slot)
            } else {
                self.a.store(W64, slot.mem(0), Rax);
                Var::Array(arr.rows(1, ABase::Via(slot)))
            };
            let mut scope = HashMap::new();
            scope.insert(
                fe.item.norm.clone(),
                VarInfo {
                    var,
                    global: false,
                    read_only: true,
                    konst: None,
                },
            );
            self.f.scopes.push(scope);
            let r = self.block(body);
            self.f.scopes.pop();
            r?;
            // Falling off the body leaves the for-each: `end` is next.
            return Ok(());
        }
        for arm in arms {
            let old = self.tag(What::Source, arm.cond.span);
            let r = self.cond(&arm.cond, arm.cond.span);
            if let Some(d) = trapped(r)? {
                // This arm's condition always stops the program, so later
                // arms are never reached.
                self.emit_trap(&d);
                self.untag(old);
                return Ok(());
            }
            let next = self.a.new_label();
            self.a.test_rr(W32, Rax, Rax);
            self.a.jcc(Cond::E, next);
            self.untag(old);
            self.block(&arm.body)?;
            // After the last arm with no `else`, `end` is the next label.
            if default.is_some() || !std::ptr::eq(arm, arms.last().expect("an arm")) {
                self.jump_after(&arm.body, end);
            }
            self.a.bind(next);
        }
        if let Some(d) = default {
            self.block(d)?;
        }
        Ok(())
    }

    /// The array or collection a for-each walks. The VM walks a copy of
    /// its items; a copy is made only when the body could change the
    /// original.
    fn foreach_items(&mut self, e: &'p Expr, body: &'p Block) -> CR<Each> {
        if let Shape::Coll(_) = self.shape(e)? {
            return Ok(Each::Coll(self.foreach_coll_items(e, body)?));
        }
        if !self.is_array(e)? {
            let v = self.expr(e)?;
            return Err(trap(
                "L1010",
                e.span,
                format!(
                    "`for ... in` needs an array or a collection, found a {}",
                    v.sc.kind()
                ),
            ));
        }
        let r = self.arr(e)?;
        let Some(base) = root(e) else {
            return Ok(Each::Arr(r));
        };
        let info = self.var(base)?;
        let changes = !info.read_only
            && (assigns(&body.stmts, &base.norm)
                || (info.global && calls_procedure(&body.stmts, &self.fn_index, &self.funcs)));
        if !changes {
            return Ok(Each::Arr(r));
        }
        let Some(dims) = r.fixed_dims() else {
            if matches!(e.kind, ExprKind::View { .. }) {
                return Err(unsupported(
                    e.span,
                    "a for-each over a view of an array that its body changes is not \
                     supported natively yet",
                ));
            }
            return Ok(Each::Arr(r));
        };
        let copy = self.temp_array(r.elem, &dims, e.span)?;
        let old = self.tag_item(Ins::Snapshot);
        self.copy_array(&r, &copy, e.span, StoreMode::Declare)?;
        self.untag(old);
        Ok(Each::Arr(copy))
    }

    fn print(&mut self, arg: &'p Expr) -> CR<()> {
        match self.shape(arg)? {
            Shape::Array => {
                let r = self.arr(arg)?;
                self.display_array(&r, arg.span)?;
            }
            Shape::Coll(_) => {
                let c = self.coll(arg)?;
                self.display_coll(&c, arg.span)?;
            }
            Shape::Obj(_) => {
                let o = self.obj(arg)?;
                self.display_obj(o.base, o.sc, arg.span)?;
            }
            Shape::Null => self.out_static(b"null"),
            Shape::Scalar => {
                let v = self.expr(arg)?;
                self.display_scalar(v.sc);
            }
        }
        self.a.mov_ri(W32, Rcx, b'\n' as i32);
        self.a.call(self.rt.out_byte);
        Ok(())
    }

    fn display_scalar(&mut self, sc: Sc) {
        match sc {
            Sc::Int => {
                self.a.mov_rr(W64, Rcx, Rax);
                self.a.call(self.rt.out_i64);
            }
            Sc::Char => {
                self.a.mov_rr(W64, Rcx, Rax);
                self.a.call(self.rt.out_byte);
            }
            Sc::Bool => {
                let (no, done) = (self.a.new_label(), self.a.new_label());
                self.a.test_rr(W32, Rax, Rax);
                self.a.jcc(Cond::E, no);
                self.out_static(b"true");
                self.a.jmp(done);
                self.a.bind(no);
                self.out_static(b"false");
                self.a.bind(done);
            }
            Sc::Bits(w) => {
                self.a.mov_rr(W64, Rcx, Rax);
                self.a.mov_ri(W32, Rdx, (w as i32 / 4).max(1));
                self.a.call(self.rt.out_hex);
            }
            Sc::Choice(id) => {
                // The member's name, as declared.
                let names = self.choices[id as usize].clone();
                let done = self.a.new_label();
                for (k, name) in names.iter().enumerate() {
                    let next = self.a.new_label();
                    self.a.cmp_ri(W32, Rax, k as i32);
                    self.a.jcc(Cond::Ne, next);
                    self.out_static(name.as_bytes());
                    self.a.jmp(done);
                    self.a.bind(next);
                }
                self.a.bind(done);
            }
            Sc::Agg(..) => unreachable!("records and nullable values print from memory"),
        }
    }

    /// Print a record (`Name { field := value, ... }`) or a nullable value
    /// (`null`, or the value) as the VM displays it.
    fn display_obj(&mut self, base: ABase, sc: Sc, span: Span) -> CR<()> {
        let p = self.temp();
        self.addr_of(Rax, base);
        self.a.store(W64, p.mem(0), Rax);
        let kind = self.agg_kind(sc).expect("a type kept in memory").clone();
        match kind {
            AggKind::Nullable(b) => {
                let (null, done) = (self.a.new_label(), self.a.new_label());
                self.a.load(W64, Rax, p.mem(0));
                self.a.load_u8(Rax, Mem::Base(Rax, b.size() as i32));
                self.a.test_rr(W32, Rax, Rax);
                self.a.jcc(Cond::E, null);
                self.display_at(p, 0, b, &[], span)?;
                self.a.jmp(done);
                self.a.bind(null);
                self.out_static(b"null");
                self.a.bind(done);
            }
            AggKind::Record { text, fields } => {
                self.out_static(format!("{text} {{ ").as_bytes());
                for (k, f) in fields.iter().enumerate() {
                    let sep = if k == 0 { "" } else { ", " };
                    self.out_static(format!("{sep}{} := ", f.text).as_bytes());
                    self.display_at(p, f.offset, f.elem, &f.dims, span)?;
                }
                self.out_static(b" }");
            }
            AggKind::Text(n) => {
                // Text, without its padding (R21).
                self.a.load(W64, Rcx, p.mem(0));
                self.imm(Rdx, n as i64);
                self.a.call(self.rt.out_text);
            }
        }
        Ok(())
    }

    /// Print the value `off` bytes after the address held in slot `p`.
    fn display_at(&mut self, p: Loc, off: u32, elem: Sc, dims: &[u64], span: Span) -> CR<()> {
        self.a.load(W64, Rax, p.mem(0));
        if !dims.is_empty() || elem.is_agg() {
            if off != 0 {
                self.a.alu_ri(Alu::Add, W64, Rax, off as i32);
            }
            let q = self.rax_base();
            if dims.is_empty() {
                return self.display_obj(q, elem, span);
            }
            let r = ArrRef {
                base: q,
                elem,
                dims: dims.iter().map(|&d| DimV::K(d)).collect(),
                steps: None,
            };
            return self.display_array(&r, span);
        }
        self.load_elem(Rax, elem, Mem::Base(Rax, off as i32));
        self.display_scalar(elem);
        Ok(())
    }

    /// Print an array as the VM displays it: text (trimmed) for a row of
    /// characters, `{a, b}` otherwise.
    fn display_array(&mut self, r: &ArrRef, span: Span) -> CR<()> {
        if self.nullable_base(r.elem) == Some(Sc::Char) {
            // The VM prints these as text when no item is null.
            return Err(unsupported(
                span,
                "printing an array of nullable characters is not supported natively yet",
            ));
        }
        if r.dims.len() == 1 && r.elem == Sc::Char && r.steps.is_some() {
            self.display_text_strided(r);
            return Ok(());
        }
        if r.dims.len() == 1 && r.elem == Sc::Char {
            match r.dims[0] {
                DimV::K(0) => self.out_static(b"{}"),
                DimV::K(n) => {
                    self.addr_of(Rcx, r.base);
                    self.imm(Rdx, n as i64);
                    self.a.call(self.rt.out_text);
                }
                DimV::At(loc) => {
                    let (text, done) = (self.a.new_label(), self.a.new_label());
                    self.a.load(W64, Rdx, loc.mem(0));
                    self.a.test_rr(W64, Rdx, Rdx);
                    self.a.jcc(Cond::Ne, text);
                    self.out_static(b"{}");
                    self.a.jmp(done);
                    self.a.bind(text);
                    self.addr_of(Rcx, r.base);
                    self.a.load(W64, Rdx, loc.mem(0));
                    self.a.call(self.rt.out_text);
                    self.a.bind(done);
                }
            }
            return Ok(());
        }
        let (p, n, i) = (self.temp(), self.temp(), self.temp());
        self.addr_of(Rax, r.base);
        self.a.store(W64, p.mem(0), Rax);
        self.dim(Rax, r.dims[0]);
        self.a.store(W64, n.mem(0), Rax);
        self.a.store_imm(W64, i.mem(0), 0);
        self.out_static(b"{");
        let (top, first, done) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.bind(top);
        self.a.load(W64, Rax, i.mem(0));
        self.a.load(W64, Rcx, n.mem(0));
        self.a.cmp_rr(W64, Rax, Rcx);
        self.a.jcc(Cond::Ge, done);
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::E, first);
        self.out_static(b", ");
        self.a.bind(first);
        let rest = r.dims[1..].to_vec();
        self.step(Rcx, r, 0);
        self.a.load(W64, Rax, i.mem(0));
        self.a.imul_rr(W64, Rax, Rcx);
        self.a.alu_rm(Alu::Add, W64, Rax, p.mem(0));
        if rest.is_empty() && r.elem.is_agg() {
            let q = self.rax_base();
            self.display_obj(q, r.elem, span)?;
        } else if rest.is_empty() {
            self.load_elem(Rax, r.elem, Mem::Base(Rax, 0));
            self.display_scalar(r.elem);
        } else {
            let q = self.temp();
            self.a.store(W64, q.mem(0), Rax);
            let row = r.rows(1, ABase::Via(q));
            self.display_array(&row, span)?;
        }
        self.a.load(W64, Rax, i.mem(0));
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.store(W64, i.mem(0), Rax);
        self.a.jmp(top);
        self.a.bind(done);
        self.out_static(b"}");
        Ok(())
    }

    fn ret(&mut self, v: Option<&'p Expr>, span: Span) -> CR<()> {
        let Some(e) = v else {
            self.ensures(None)?;
            self.epilogue();
            return Ok(());
        };
        if self.f.result_name.is_none() {
            return Err(unsupported(
                span,
                "a procedure returns with a bare `return;`",
            ));
        }
        if let Shape::Coll(_) = self.shape(e)? {
            return self.ret_coll(e, span);
        }
        // An array result (a nullable named text known present counts,
        // unless the result is nullable too).
        let array_result = match self.shape(e)? {
            Shape::Array => true,
            Shape::Obj(s) => self.text_len(s).is_some() && self.f.result_agg.is_none(),
            _ => false,
        };
        if array_result {
            let hidden = self
                .f
                .hidden
                .ok_or_else(|| unsupported(span, "a procedure returns with a bare `return;`"))?;
            if !self.f.ensures.is_empty() {
                return Err(unsupported(
                    span,
                    "`ensures` on a function with an array result is not supported natively yet",
                ));
            }
            let src_ty = self.array_ty(e)?;
            let Ty::A(elem, dims) = &src_ty else {
                unreachable!()
            };
            let fixed: Option<Vec<u64>> = dims
                .iter()
                .map(|d| match d {
                    Dim::Fixed(n) => Some(*n),
                    Dim::Dynamic => None,
                })
                .collect();
            let Some(fixed) = fixed else {
                return Err(unsupported(
                    e.span,
                    "an array result needs a size known when compiling (return a local array)",
                ));
            };
            self.set_result(src_ty.clone(), span)?;
            let dest = ArrRef {
                base: ABase::Via(hidden),
                elem: *elem,
                dims: fixed.iter().map(|&d| DimV::K(d)).collect(),
                steps: None,
            };
            if let ExprKind::Call { callee, .. } = &e.kind {
                if self.fn_index.contains_key(&callee.norm) {
                    // The callee writes straight into our own result.
                    self.user_call(e, Some(dest.base))?;
                    self.epilogue();
                    return Ok(());
                }
            }
            let src = self.arr(e)?;
            self.copy_array(&src, &dest, span, StoreMode::Declare)?;
            self.epilogue();
            return Ok(());
        }
        let want = match (self.f.result_agg, self.shape(e)?) {
            (Some(w), _) => Some(w),
            // The name says nothing: a record is returned as one; a
            // nullable value is known present here, so its value is.
            (None, Shape::Obj(s)) => match self.nullable_base(s) {
                Some(b) if !b.is_agg() => None,
                Some(b) => Some(b),
                None => Some(s),
            },
            (None, Shape::Null) => {
                return Err(unsupported(
                    e.span,
                    "only a function whose name is nullable can return `null`",
                ))
            }
            _ => None,
        };
        if let Some(want) = want {
            // A record or nullable result goes to the caller's result slot.
            let hidden = self
                .f
                .hidden
                .ok_or_else(|| unsupported(span, "a procedure returns with a bare `return;`"))?;
            if !self.f.ensures.is_empty() {
                return Err(unsupported(
                    span,
                    "`ensures` on a function with a record or nullable result is not supported \
                     natively yet",
                ));
            }
            self.set_result(Ty::S(want), span)?;
            self.store_value(ABase::Via(hidden), want, e, true, span)?;
            self.epilogue();
            return Ok(());
        }
        let v = self.expr(e)?;
        self.set_result(Ty::S(v.sc), span)?;
        self.ensures(Some(v.sc))?;
        self.epilogue();
        Ok(())
    }

    fn set_result(&mut self, ty: Ty, span: Span) -> CR<()> {
        match &self.f.result {
            None => {
                self.f.result = Some(ty);
                Ok(())
            }
            Some(t) if *t == ty => Ok(()),
            Some(t) => Err(unsupported(
                span,
                format!(
                    "`{}` returns a {} here but a {} elsewhere",
                    self.f.name,
                    ty.describe(),
                    t.describe()
                ),
            )),
        }
    }

    /// Postconditions, checked before returning. The result (if any) is in rax.
    fn ensures(&mut self, result: Option<Sc>) -> CR<()> {
        if self.f.ensures.is_empty() {
            return Ok(());
        }
        let mut scope = HashMap::new();
        let slot = match result {
            Some(sc) => {
                let slot = match self.f.result_slot {
                    Some(s) => s,
                    None => {
                        let s = self.temp();
                        self.f.result_slot = Some(s);
                        s
                    }
                };
                self.a.store(W64, slot.mem(0), Rax);
                if let Some(name) = self.f.result_name.clone() {
                    scope.insert(
                        name,
                        VarInfo {
                            var: Var::Scalar(sc, slot),
                            global: false,
                            read_only: true,
                            konst: None,
                        },
                    );
                }
                Some(slot)
            }
            None => None,
        };
        self.f.scopes.push(scope);
        let msg = format!("postcondition of `{}` failed", self.f.name);
        let mut r = Ok(());
        let ensures = self.f.ensures;
        for c in ensures {
            r = self.contract(c, "L1014", &msg);
            if r.is_err() {
                break;
            }
        }
        self.f.scopes.pop();
        r?;
        if let Some(slot) = slot {
            self.a.load(W64, Rax, slot.mem(0));
        }
        Ok(())
    }

    // ----- declarations and assignment --------------------------------------

    /// The value of constant arithmetic, folded as the checker folds it.
    fn fold(&self, e: &Expr) -> Option<i128> {
        let value_of = |norm: &str| self.lookup(norm).and_then(|v| v.konst);
        crate::check::fold_constant(e, &value_of).and_then(|r| r.ok())
    }

    fn const_dim(&self, e: &Expr) -> CR<u64> {
        let v = self.fold(e);
        match v {
            Some(v) if v > 0 && (v as u64) <= MAX_OBJECT => Ok(v as u64),
            _ => Err(unsupported(
                e.span,
                "array size must be a positive constant",
            )),
        }
    }

    /// The element type a declaration's name asks for, checked against the
    /// type its value has. Bit patterns take the declared width (VM: sized).
    fn decl_elem(&mut self, d: &Decl, value: Sc) -> CR<Sc> {
        let want = match self.implied(&d.name, d.name.span)? {
            Some(Implied::Sc(s)) => s,
            Some(Implied::Text) | Some(Implied::Named(_)) => Sc::Char,
            Some(Implied::Coll(_)) => {
                return Err(unsupported(d.name.span, "a collection is not an array"))
            }
            None => return Ok(value),
        };
        if let (Sc::Bits(_), Sc::Bits(_)) = (want, value) {
            return Ok(want);
        }
        if want != value {
            return Err(unsupported(
                d.name.span,
                format!(
                    "`{}` holds a {} by its name, but starts as a {}",
                    d.name.text,
                    want.describe(),
                    value.describe()
                ),
            ));
        }
        Ok(want)
    }

    /// A variable declared with no value (R112): its storage, which
    /// nothing writes here, since the checker proved it is assigned before
    /// it is read (R100: no store of a value nobody reads). `false` for a
    /// collection or a named text, which start as their lowered value says.
    fn decl_no_value(&mut self, d: &'p Decl) -> CR<bool> {
        let elem = match self.implied(&d.name, d.name.span)? {
            Some(Implied::Coll(_)) | Some(Implied::Named(_)) => return Ok(false),
            Some(Implied::Sc(s)) => s,
            Some(Implied::Text) => Sc::Char,
            None => Sc::Int,
        };
        let var = if d.dims.is_empty() {
            if elem.is_agg() {
                let loc = self.alloc(elem.size() as u64, 8, d.span)?;
                Var::Obj(ObjRef {
                    base: ABase::At(loc),
                    sc: elem,
                })
            } else {
                Var::Scalar(elem, self.alloc(8, 8, d.span)?)
            }
        } else {
            let mut dims = Vec::new();
            for dim in &d.dims {
                dims.push(self.const_dim(dim)?);
            }
            Var::Array(self.alloc_array(elem, &dims, d.span)?)
        };
        let global = self.f.is_init;
        self.declare(
            &d.name,
            VarInfo {
                var,
                global,
                read_only: false,
                konst: None,
            },
        );
        Ok(true)
    }

    fn decl(&mut self, d: &'p Decl) -> CR<()> {
        if d.no_value && self.decl_no_value(d)? {
            return Ok(());
        }
        let konst = match (&d.init, d.is_const) {
            (Some(Init::Expr(e)), true) => self.fold(e),
            _ => None,
        };
        let global = self.f.is_init;
        match self.implied(&d.name, d.name.span)? {
            Some(Implied::Coll(ct)) => {
                let ct = self.with_order(ct, &d.name, &d.order);
                return self.decl_coll(d, ct);
            }

            Some(Implied::Named(n)) => return self.decl_named_text(d, n),
            _ => {}
        }
        if d.dims.is_empty() {
            let Init::Expr(e) = d.value() else {
                return Err(unsupported(
                    d.span,
                    "only arrays take `{ ... }` initializers",
                ));
            };
            let shape = self.shape(e)?;
            let obj_ty = match (self.obj_named(&d.name)?, shape) {
                (Some(s), _) => Some(s),
                (None, Shape::Obj(s)) if matches!(self.implied(&d.name, d.name.span), Ok(None)) => {
                    Some(s)
                }
                _ => None,
            };
            if let Some(sc) = obj_ty {
                // A record or nullable value: built in its own storage.
                let loc = self.alloc(sc.size() as u64, 8, d.span)?;
                self.store_value(ABase::At(loc), sc, e, true, d.span)?;
                self.declare(
                    &d.name,
                    VarInfo {
                        var: Var::Obj(ObjRef {
                            base: ABase::At(loc),
                            sc,
                        }),
                        global,
                        read_only: false,
                        konst: None,
                    },
                );
                return Ok(());
            }
            match shape {
                Shape::Array => {
                    return Err(unsupported(
                        e.span,
                        "a single value can't start as an array",
                    ))
                }
                Shape::Obj(_) | Shape::Null | Shape::Coll(_) => {
                    return Err(unsupported(
                        e.span,
                        format!("`{}` can't hold this value", d.name.text),
                    ))
                }
                Shape::Scalar => {}
            }
            let v = self.expr(e)?;
            let sc = self.decl_scalar(d, v)?;
            let loc = self.alloc(8, 8, d.span)?;
            self.a.store(W64, loc.mem(0), Rax);
            self.declare(
                &d.name,
                VarInfo {
                    var: Var::Scalar(sc, loc),
                    global,
                    read_only: false,
                    konst,
                },
            );
            return Ok(());
        }
        let mut dims = Vec::new();
        for dim in &d.dims {
            dims.push(self.const_dim(dim)?);
        }
        let r = match d.value() {
            Init::Fill { value, .. } => {
                let shape = self.shape(value)?;
                let obj_ty = match (self.obj_named(&d.name)?, shape) {
                    (Some(s), _) => Some(s),
                    (None, Shape::Obj(s))
                        if matches!(self.implied(&d.name, d.name.span), Ok(None)) =>
                    {
                        Some(s)
                    }
                    _ => None,
                };
                if let Some(elem) = obj_ty {
                    let r = self.alloc_array(elem, &dims, d.span)?;
                    self.fill_agg(&r, value, d.span)?;
                    self.declare(
                        &d.name,
                        VarInfo {
                            var: Var::Array(r),
                            global,
                            read_only: false,
                            konst: None,
                        },
                    );
                    return Ok(());
                }
                if shape != Shape::Scalar {
                    return Err(unsupported(value.span, "fill values are single values"));
                }
                let v = self.expr(value)?;
                let sc = self.decl_scalar(d, v)?;
                let r = self.alloc_array(sc, &dims, d.span)?;
                let count: u64 = dims.iter().product();
                self.addr_of(Rdi, r.base);
                self.imm(Rcx, count as i64);
                self.a.rep_stos(sc.size());
                r
            }
            Init::List { .. } => {
                let elem = match self.implied(&d.name, d.name.span)? {
                    Some(Implied::Sc(s)) => s,
                    Some(Implied::Text) | Some(Implied::Named(_)) => Sc::Char,
                    Some(Implied::Coll(_)) => {
                        return Err(unsupported(d.name.span, "a collection is not an array"))
                    }
                    None => list_elem_guess(d.value()),
                };
                let r = self.alloc_array(elem, &dims, d.span)?;
                let mut index = 0u64;
                self.init_list(
                    (&d.name, d.span),
                    d.value(),
                    &dims,
                    elem,
                    r.base,
                    &mut index,
                )?;
                r
            }
            Init::Expr(e) => self.decl_array_expr(d, e, &dims)?,
        };
        self.declare(
            &d.name,
            VarInfo {
                var: Var::Array(r),
                global,
                read_only: false,
                konst: None,
            },
        );
        Ok(())
    }

    /// Check a declared scalar (or fill value) in rax against its name,
    /// sizing bit-pattern literals as the VM does.
    fn decl_scalar(&mut self, d: &Decl, v: Val) -> CR<Sc> {
        if let Some(Implied::Sc(Sc::Bits(w))) = self.implied(&d.name, d.name.span)? {
            Interp::size_bits(v.sc.sample(v.lit), w, d.span).map_err(type_error)?;
            self.fit_check(v, w, d.span);
            return Ok(Sc::Bits(w));
        }
        self.decl_elem(d, v.sc)
    }

    /// A bit-pattern literal of unknown value (in rax) stored as `width`
    /// bits must fit (VM: `size_bits`).
    fn fit_check(&mut self, v: Val, width: u8, span: Span) {
        if v.sc != Sc::Bits(0) || v.lit.is_some() || width == 64 {
            return;
        }
        let msg = format!("0x{} does not fit in {width} bits", ph('x', 0));
        let stub = self.fail_stub("L1017", span, &msg, vec![Pre::Mov(Rdx, Rax)]);
        self.imm(Rcx, mask(width) as i64);
        self.a.cmp_rr(W64, Rax, Rcx);
        self.a.jcc(Cond::A, stub);
    }

    /// `{ item, item, }` (nested for more dimensions) into the array at
    /// `base`. `(name, span)` are the array's (or the record field's) name
    /// and declaration.
    fn init_list(
        &mut self,
        (name, span): (&Name, Span),
        init: &'p Init,
        dims: &[u64],
        elem: Sc,
        base: ABase,
        index: &mut u64,
    ) -> CR<()> {
        match init {
            Init::List { items, open, .. } => {
                if dims.is_empty() || items.len() as u64 != dims[0] {
                    return Err(unsupported(
                        *open,
                        "the initializer does not match the array's size",
                    ));
                }
                for item in items {
                    self.init_list((name, span), item, &dims[1..], elem, base, index)?;
                }
                Ok(())
            }
            Init::Expr(e) if dims.is_empty() && elem.is_agg() => {
                let offset = (*index * elem.size() as u64) as u32;
                let at = self.offset_base(base, offset);
                self.store_value(at, elem, e, true, span)?;
                *index += 1;
                Ok(())
            }
            Init::Expr(e) if dims.is_empty() => {
                if self.shape(e)? != Shape::Scalar {
                    return Err(unsupported(e.span, "array items are single values"));
                }
                let v = self.expr(e)?;
                let sc = match elem {
                    // A name without a unit takes the width of its first item.
                    Sc::Bits(w) if w != 0 => {
                        Interp::size_bits(v.sc.sample(v.lit), w, e.span).map_err(type_error)?;
                        self.fit_check(v, w, span);
                        elem
                    }
                    _ => v.sc,
                };
                if sc != elem {
                    return Err(unsupported(
                        e.span,
                        format!(
                            "every item of `{}` must be a {}, not a {}",
                            name.text,
                            elem.describe(),
                            sc.describe()
                        ),
                    ));
                }
                let offset = (*index * elem.size() as u64) as i32;
                match base {
                    ABase::At(loc) => self.store_elem(elem, loc.mem(offset), Rax),
                    ABase::Via(slot) => {
                        self.a.load(W64, Rcx, slot.mem(0));
                        self.store_elem(elem, Mem::Base(Rcx, offset), Rax);
                    }
                }
                *index += 1;
                Ok(())
            }
            Init::Expr(e) if dims.len() == 1 && !elem.is_agg() => {
                // A whole row, fitted as the VM fits it: a text literal is
                // padded with spaces (longer stops with L0620); any other
                // array must have the row's length (L1011).
                let offset = (*index * elem.size() as u64) as u32;
                let row = ArrRef {
                    base: self.offset_base(base, offset),
                    elem,
                    dims: vec![DimV::K(dims[0])],
                    steps: None,
                };
                match &e.kind {
                    ExprKind::Str(s) if elem == Sc::Char => {
                        if s.len() as u64 > dims[0] {
                            return Err(trap("L0620", e.span, "text is longer than the array"));
                        }
                        let src = self.string(s.as_bytes());
                        self.addr_of(Rdi, row.base);
                        self.a.lea(Rsi, Mem::Symbol(src, 0));
                        self.imm(Rcx, s.len() as i64);
                        self.a.rep_movsb();
                        self.imm(Rcx, (dims[0] - s.len() as u64) as i64);
                        self.a.mov_ri(W32, Rax, b' ' as i32);
                        self.a.rep_stos(1);
                    }
                    _ if self.is_array(e)? => {
                        let src = self.arr(e)?;
                        self.copy_array(&src, &row, e.span, StoreMode::Declare)?;
                    }
                    _ => {
                        return Err(unsupported(
                            e.span,
                            "the initializer does not match the array's shape",
                        ))
                    }
                }
                *index += dims[0];
                Ok(())
            }
            other => Err(unsupported(
                other.span(),
                "the initializer does not match the array's shape",
            )),
        }
    }

    fn decl_array_expr(&mut self, d: &'p Decl, e: &'p Expr, dims: &[u64]) -> CR<ArrRef> {
        // A text literal pads the declared size (R21).
        if let ExprKind::Str(s) = &e.kind {
            if dims.len() != 1 {
                return Err(unsupported(
                    e.span,
                    "text initializes a one-dimensional array",
                ));
            }
            self.decl_elem(d, Sc::Char)?;
            if s.len() as u64 > dims[0] {
                return Err(trap("L0620", d.span, "text is longer than the array"));
            }
            let r = self.alloc_array(Sc::Char, dims, d.span)?;
            let src = self.string(s.as_bytes());
            self.addr_of(Rdi, r.base);
            self.a.lea(Rsi, Mem::Symbol(src, 0));
            self.imm(Rcx, s.len() as i64);
            self.a.rep_movsb();
            self.imm(Rcx, (dims[0] - s.len() as u64) as i64);
            self.a.mov_ri(W32, Rax, b' ' as i32);
            self.a.rep_stos(1);
            return Ok(r);
        }
        if let ExprKind::Call { callee, args } = &e.kind {
            if callee.norm == "read_file" {
                self.decl_elem(d, Sc::Char)?;
                let r = self.alloc_array(Sc::Char, dims, d.span)?;
                // Declared text is padded (R21, R97).
                let mode = if dims.len() == 1 && names::is_text_unit(&d.name.norm) {
                    StoreMode::DeclareText
                } else {
                    StoreMode::Declare
                };
                self.read_file_into(&r, &args[0], e.span, d.span, mode)?;
                return Ok(r);
            }
        }
        // A view of text pads the declared size too (R84), and so does any
        // text declared as text (R21, R97).
        let pads = matches!(e.kind, ExprKind::View { .. }) || names::is_text_unit(&d.name.norm);
        if dims.len() == 1 && pads && self.is_array(e)? {
            if let Ty::A(Sc::Char, sd) = self.array_ty(e)? {
                if sd.len() == 1 {
                    self.decl_elem(d, Sc::Char)?;
                    let r = self.alloc_array(Sc::Char, dims, d.span)?;
                    let src = self.arr(e)?;
                    self.copy_array(&src, &r, d.span, StoreMode::DeclareText)?;
                    return Ok(r);
                }
            }
        }
        if !self.is_array(e)? {
            return Err(unsupported(e.span, "an array needs an array value"));
        }
        let Ty::A(elem, src_dims) = self.array_ty(e)? else {
            unreachable!()
        };
        let elem = self.decl_elem(d, elem)?;
        if src_dims.len() != dims.len() {
            return Err(unsupported(
                e.span,
                format!(
                    "`{}` has {} dimension(s) but its value has {}",
                    d.name.text,
                    dims.len(),
                    src_dims.len()
                ),
            ));
        }
        // The VM checks the first dimension; the others come from the value.
        let mut shape = vec![dims[0]];
        for (k, sd) in src_dims.iter().enumerate().skip(1) {
            shape.push(match sd {
                Dim::Fixed(n) => *n,
                Dim::Dynamic => dims[k],
            });
        }
        let r = self.alloc_array(elem, &shape, d.span)?;
        if let ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } = &e.kind
        {
            if self.fn_index.contains_key(&callee.norm)
                && src_dims
                    .iter()
                    .zip(&shape)
                    .all(|(s, &n)| *s == Dim::Fixed(n))
            {
                // Exactly the right shape: the result goes straight in.
                self.user_call(e, Some(r.base))?;
                return Ok(r);
            }
        }
        let src = self.arr(e)?;
        self.copy_array(&src, &r, d.span, StoreMode::Declare)?;
        Ok(r)
    }

    fn assign(&mut self, target: &'p Expr, value: &'p Expr) -> CR<()> {
        match &target.kind {
            ExprKind::Name(n) => {
                let info = self.var(n)?;
                match info.var {
                    Var::Scalar(sc, loc) => {
                        if self.is_array(value)? {
                            self.arr(value)?;
                            return Err(trap(
                                "L1010",
                                target.span,
                                format!("cannot store a array where a {} is held", sc.kind()),
                            ));
                        }
                        let v = self.expr(value)?;
                        self.store_check(sc, v, target.span)?;
                        self.a.store(W64, loc.mem(0), Rax);
                        Ok(())
                    }
                    Var::Array(r) => self.assign_array(&r, n, info.global, value, target.span),
                    // The value is built apart first: it may read the old one.
                    Var::Obj(o) => self.store_value(o.base, o.sc, value, false, target.span),
                    Var::Coll(c) => self.assign_coll(&c, n, value, target.span),
                }
            }
            ExprKind::Index { base, indices } => {
                let info = self.var(base)?;
                if let Var::Coll(c) = info.var {
                    // `m[key] := value;` (R92).
                    return self.map_store(&c, &indices[0], value, target.span);
                }
                let Var::Array(r) = info.var else {
                    return Err(trap(
                        "L1010",
                        target.span,
                        "indexing something that is not an array",
                    ));
                };
                if indices.len() > r.dims.len() {
                    return Err(unsupported(target.span, "too many indices"));
                }
                if indices.len() < r.dims.len() {
                    // A row (a named text in an array of them): indices,
                    // the value, then the bounds check, as in the VM.
                    let idx = self.indices(indices)?;
                    let src = self.text_source(value)?;
                    self.index_addr(&r, &idx, target.span);
                    let at = self.rax_base();
                    let row = r.rows(indices.len(), at);
                    return self.store_source(src, &row, target.span);
                }
                let idx = self.indices(indices)?;
                if r.elem.is_agg() {
                    // Indices, then the value (built apart), then the bounds
                    // check, as in the VM.
                    let t = self.temp_obj(r.elem, target.span)?;
                    self.store_value(ABase::At(t), r.elem, value, true, target.span)?;
                    self.index_addr(&r, &idx, target.span);
                    let at = self.rax_base();
                    self.copy_bytes(ABase::At(t), at, r.elem.size() as u64);
                    return Ok(());
                }
                let value_slot = self.temp();
                let v = if self.is_array(value)? {
                    self.arr(value)?;
                    None
                } else {
                    let v = self.expr(value)?;
                    self.a.store(W64, value_slot.mem(0), Rax);
                    Some(v)
                };
                self.index_addr(&r, &idx, target.span);
                let Some(v) = v else {
                    return Err(trap(
                        "L1010",
                        target.span,
                        format!("cannot store a array where a {} is held", r.elem.kind()),
                    ));
                };
                let addr = self.temp();
                self.a.store(W64, addr.mem(0), Rax);
                self.a.load(W64, Rax, value_slot.mem(0));
                self.store_check(r.elem, v, target.span)?;
                self.a.load(W64, Rcx, addr.mem(0));
                self.store_elem(r.elem, Mem::Base(Rcx, 0), Rax);
                Ok(())
            }
            ExprKind::Field { .. } | ExprKind::Element { .. } => self.assign_path(target, value),
            ExprKind::View { .. } => self.assign_view(target, value),
            _ => Err(unsupported(
                target.span,
                "only a variable, an array element, or a field can be assigned",
            )),
        }
    }

    /// `grid := { all 0 };` or `row := { a, b, };` (R113): into the
    /// place's own storage, as a declaration fills its own. The place
    /// first (a row's bounds check), then the value, as in the VM. A list
    /// is built apart (its items may read the place), then copied in.
    fn assign_list(&mut self, target: &'p Expr, init: &'p Init, span: Span) -> CR<()> {
        if let ExprKind::Name(n) = &target.kind {
            if let Var::Coll(c) = self.var(n)?.var {
                // `q := {};` (R121; the checker allows only `{}`).
                return self.empty_coll(&c, span);
            }
        }
        let Some(name) = root(target) else {
            return Err(unsupported(target.span, "an array is needed here"));
        };
        let dst = self.list_place(target)?;
        let dims = dst.fixed_dims();
        if dims.is_none() && !matches!(init, Init::Fill { .. }) {
            return Err(unsupported(
                target.span,
                "an array of known sizes is needed here",
            ));
        }
        let dims = dims.unwrap_or_default();
        match init {
            Init::Fill { value, .. } if dst.steps.is_some() || dst.fixed_dims().is_none() => {
                // A block or a column (R84): each element in place.
                let v = self.temp();
                if dst.elem.is_agg() {
                    let t = self.temp_obj(dst.elem, span)?;
                    if self.shape(value)? == Shape::Null {
                        if self.nullable_base(dst.elem).is_none() {
                            return Err(unsupported(
                                value.span,
                                "`null` goes only into nullable values",
                            ));
                        }
                        self.zero(ABase::At(t), dst.elem.size() as u64);
                    } else {
                        self.store_value(ABase::At(t), dst.elem, value, true, span)?;
                    }
                    self.a.lea(Rax, t.mem(0));
                } else {
                    if self.shape(value)? != Shape::Scalar {
                        return Err(unsupported(value.span, "fill values are single values"));
                    }
                    let val = self.expr(value)?;
                    self.store_check(dst.elem, val, span)?;
                }
                self.a.store(W64, v.mem(0), Rax);
                self.fill_strided(&dst, v)
            }
            Init::Fill { value, .. } => {
                if dst.elem.is_agg() {
                    return self.fill_agg(&dst, value, span);
                }
                if self.shape(value)? != Shape::Scalar {
                    return Err(unsupported(value.span, "fill values are single values"));
                }
                let v = self.expr(value)?;
                self.store_check(dst.elem, v, span)?;
                let count: u64 = dims.iter().product();
                self.addr_of(Rdi, dst.base);
                self.imm(Rcx, count as i64);
                self.a.rep_stos(dst.elem.size());
                Ok(())
            }
            _ => {
                let tmp = self.alloc_array(dst.elem, &dims, span)?;
                let mut index = 0u64;
                self.init_list((name, span), init, &dims, dst.elem, tmp.base, &mut index)?;
                if dst.steps.is_some() {
                    return self.copy_strided(&tmp, &dst, false);
                }
                let bytes = dims.iter().product::<u64>() * dst.elem.size() as u64;
                self.copy_bytes(tmp.base, dst.base, bytes);
                Ok(())
            }
        }
    }

    /// The array an R113 assignment fills: a variable, a row of one (its
    /// bounds checked), or an array field.
    fn list_place(&mut self, target: &'p Expr) -> CR<ArrRef> {
        let not_array = || unsupported(target.span, "an array is needed here");
        match &target.kind {
            ExprKind::Name(n) => match self.var(n)?.var {
                Var::Array(r) => Ok(r),
                _ => Err(not_array()),
            },
            ExprKind::Index { base, indices } => {
                let Var::Array(r) = self.var(base)?.var else {
                    return Err(not_array());
                };
                if indices.len() >= r.dims.len() {
                    return Err(not_array());
                }
                let idx = self.indices(indices)?;
                self.index_addr(&r, &idx, target.span);
                let at = self.rax_base();
                Ok(r.rows(indices.len(), at))
            }
            ExprKind::Field { .. } | ExprKind::Element { .. } => match self.place(target)? {
                Place::Arr(a) => Ok(a),
                Place::Elem(..) => Err(not_array()),
            },
            // A view of a variable's array (R84), checked when it is made.
            ExprKind::View { .. } => self.arr(target),
            _ => Err(not_array()),
        }
    }

    /// `record.field := value;` or `record.array[i] := value;`: the value
    /// first, then the path to the place, then the store (as in the VM).
    fn assign_path(&mut self, target: &'p Expr, value: &'p Expr) -> CR<()> {
        let span = target.span;
        match self.shape(target)? {
            Shape::Scalar => {
                if self.shape(value)? != Shape::Scalar {
                    return Err(unsupported(value.span, "a single value is needed here"));
                }
                let v = self.expr(value)?;
                let vt = self.temp();
                self.a.store(W64, vt.mem(0), Rax);
                let Place::Elem(at, elem) = self.place(target)? else {
                    return Err(unsupported(span, "a single value is needed here"));
                };
                self.addr_of(Rax, at);
                let addr = self.temp();
                self.a.store(W64, addr.mem(0), Rax);
                self.a.load(W64, Rax, vt.mem(0));
                self.store_check(elem, v, span)?;
                self.a.load(W64, Rcx, addr.mem(0));
                self.store_elem(elem, Mem::Base(Rcx, 0), Rax);
                Ok(())
            }
            Shape::Obj(sc) => {
                let t = self.temp_obj(sc, span)?;
                self.store_value(ABase::At(t), sc, value, true, span)?;
                let Place::Elem(at, _) = self.place(target)? else {
                    return Err(unsupported(span, "a record is needed here"));
                };
                self.copy_bytes(ABase::At(t), at, sc.size() as u64);
                Ok(())
            }
            Shape::Array => {
                let src = self.text_source(value)?;
                let Place::Arr(dst) = self.place(target)? else {
                    return Err(unsupported(span, "an array is needed here"));
                };
                self.store_source(src, &dst, span)
            }
            Shape::Null | Shape::Coll(_) => Err(unsupported(span, "this can't be assigned to")),
        }
    }

    /// Where a field, or an element of an array field, is.
    fn place(&mut self, target: &'p Expr) -> CR<Place> {
        match &target.kind {
            ExprKind::Field { base, field } => {
                let (f, at) = self.field_place(base, field)?;
                Ok(if f.dims.is_empty() {
                    Place::Elem(at, f.elem)
                } else {
                    Place::Arr(ArrRef {
                        base: at,
                        elem: f.elem,
                        dims: f.dims.iter().map(|&d| DimV::K(d)).collect(),
                        steps: None,
                    })
                })
            }
            ExprKind::Element { base, indices } => {
                let r = self.arr(base)?;
                if indices.len() > r.dims.len() {
                    return Err(unsupported(target.span, "too many indices"));
                }
                let idx = self.indices(indices)?;
                self.index_addr(&r, &idx, target.span);
                let at = self.rax_base();
                Ok(if indices.len() == r.dims.len() {
                    Place::Elem(at, r.elem)
                } else {
                    Place::Arr(r.rows(indices.len(), at))
                })
            }
            _ => Err(unsupported(target.span, "not a field")),
        }
    }

    /// The VM's assignment rules for a scalar (`store_into`), with the
    /// value in rax.
    fn store_check(&mut self, target: Sc, v: Val, span: Span) -> CR<()> {
        let mut t = target.sample(None);
        Interp::store_into(&mut t, v.sc.sample(v.lit), span).map_err(type_error)?;
        if let Sc::Bits(w) = target {
            if w == 0 && v.sc == Sc::Bits(0) && v.lit.is_none() {
                // Only 0 fits in a width-0 pattern (VM: `size_bits`).
                let msg = format!("0x{} does not fit in 0 bits", ph('x', 0));
                let stub = self.fail_stub("L1017", span, &msg, vec![Pre::Mov(Rdx, Rax)]);
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::Ne, stub);
            } else {
                self.fit_check(v, w, span);
            }
        }
        Ok(())
    }

    fn assign_array(
        &mut self,
        dst: &ArrRef,
        name: &Name,
        global: bool,
        value: &'p Expr,
        span: Span,
    ) -> CR<()> {
        if let ExprKind::Call { callee, args } = &value.kind {
            if callee.norm == "read_file" {
                return self.read_file_into(dst, &args[0], value.span, span, StoreMode::Assign);
            }
            if let Some(&idx) = self.fn_index.get(&callee.norm) {
                self.ensure_fn(idx, true)?;
                if let Some(Ty::A(elem, dims)) = self.funcs[idx].result.clone() {
                    let same = elem == dst.elem
                        && dims.len() == dst.dims.len()
                        && dims.iter().zip(&dst.dims).all(|(a, b)| match (a, b) {
                            (Dim::Fixed(x), DimV::K(y)) => x == y,
                            _ => false,
                        });
                    let aliased = global || args.iter().any(|a| mentions(a, &name.norm));
                    if same && !aliased {
                        self.user_call(value, Some(dst.base))?;
                        return Ok(());
                    }
                }
            }
        }
        if !self.is_array(value)? && self.shape(value)? != Shape::Scalar {
            return Err(unsupported(value.span, "an array is needed here"));
        }
        let src = self.text_source(value)?;
        self.store_source(src, dst, span)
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
        let is_text = mode != StoreMode::Declare && dst.dims.len() == 1 && dst.elem == Sc::Char;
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
            StoreMode::DeclareText => "text is longer than the array".to_string(),
        };
        let code = if mode == StoreMode::DeclareText {
            "L0620"
        } else {
            "L1011"
        };
        let mut d = Diagnostic::error(code, span, msg);
        if mode == StoreMode::Assign {
            d = d.with_help("text longer than its array is never truncated silently");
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
        if is_text {
            self.dim(Rcx, dst.dims[0]);
            self.dim(R10, src.dims[0]);
            self.a.alu_rr(Alu::Sub, W64, Rcx, R10);
            self.a.mov_ri(W32, Rax, b' ' as i32);
            self.a.rep_stos(1);
        }
        Ok(())
    }

    /// `x := read_file(path);` or `variable x[n] := read_file(path);`.
    fn read_file_into(
        &mut self,
        dst: &ArrRef,
        path: &'p Expr,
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
        self.addr_of(R8, dst.base);
        self.dim(R9, dst.dims[0]);
        self.a.load(W64, Rcx, p.mem(0));
        self.a.load(W64, Rdx, n.mem(0));
        self.a.call(self.rt.read_file);
        self.file_checks(p, n, call);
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
            StoreMode::DeclareText => "text is longer than the array".to_string(),
        };
        let code = if mode == StoreMode::DeclareText {
            "L0620"
        } else {
            "L1011"
        };
        let mut d = Diagnostic::error(code, span, msg);
        if mode == StoreMode::Assign {
            d = d.with_help("text longer than its array is never truncated silently");
        }
        let fail = self.rt.fail;
        let stub = self.stub(&d, fail, vec![]);
        self.a.mov_rr(W64, Rdx, Rax);
        self.dim(R8, dst.dims[0]);
        self.a.cmp_rr(W64, Rdx, R8);
        match mode {
            StoreMode::Assign | StoreMode::DeclareText => {
                self.a.jcc(Cond::A, stub);
                self.addr_of(Rdi, dst.base);
                self.a.alu_rr(Alu::Add, W64, Rdi, Rdx);
                self.a.mov_rr(W64, Rcx, R8);
                self.a.alu_rr(Alu::Sub, W64, Rcx, Rdx);
                self.a.mov_ri(W32, Rax, b' ' as i32);
                self.a.rep_stos(1);
            }
            StoreMode::Declare => self.a.jcc(Cond::Ne, stub),
        }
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
    fn text_arg(&mut self, e: &'p Expr) -> CR<(Loc, Loc)> {
        self.text_arg_with(e, true)
    }

    /// Text as (address slot, length slot): without its trailing spaces
    /// (`trim`), or whole, for a routine that reads only as far as it
    /// needs (`find`, `starts_with`, `parse_integer`), so a view to the
    /// end of a long text costs no more than a short one.
    pub(super) fn text_arg_with(&mut self, e: &'p Expr, trim: bool) -> CR<(Loc, Loc)> {
        let (p, n) = (self.temp(), self.temp());
        if self.is_array(e)? {
            let r = self.arr(e)?;
            if r.elem != Sc::Char || r.dims.len() != 1 {
                return Err(unsupported(e.span, "text is needed here"));
            }
            self.needs_rows(&r, e.span, "a text helper")?;
            self.addr_of(Rcx, r.base);
            self.a.store(W64, p.mem(0), Rcx);
            self.dim(Rdx, r.dims[0]);
            if trim {
                self.a.call(self.rt.text_size);
            } else {
                self.a.mov_rr(W64, Rax, Rdx);
            }
            self.a.store(W64, n.mem(0), Rax);
        } else {
            let v = self.expr(e)?;
            if v.sc != Sc::Char {
                return Err(unsupported(e.span, "text is needed here"));
            }
            let byte = self.temp();
            self.a.store(W64, byte.mem(0), Rax);
            self.a.lea(Rax, byte.mem(0));
            self.a.store(W64, p.mem(0), Rax);
            self.a.store_imm(W64, n.mem(0), 1);
        }
        Ok((p, n))
    }

    // ----- arrays ------------------------------------------------------------

    /// Evaluate indices into slots (all of them first, as the VM does),
    /// with what is known about each when compiling.
    fn indices(&mut self, indices: &'p [Expr]) -> CR<Vec<Ix>> {
        let mut out = Vec::new();
        for i in indices {
            let position = self.const_position(i)?;
            if self.is_array(i)? {
                self.arr(i)?;
                return Err(trap("L1010", i.span, "expected a number, found a array"));
            }
            let v = self.expr(i)?;
            // A choice member indexes an array declared with its choice by
            // its position (R102).
            if !matches!(v.sc, Sc::Int | Sc::Choice(_)) {
                return Err(trap(
                    "L1010",
                    i.span,
                    format!("expected a number, found a {}", v.sc.kind()),
                ));
            }
            let t = self.temp();
            self.a.store(W64, t.mem(0), Rax);
            let known = match v.sc {
                Sc::Choice(id) => Known::Choice(id),
                _ => position.map_or(Known::Nothing, Known::Position),
            };
            out.push(Ix {
                loc: t,
                known,
                span: i.span,
            });
        }
        Ok(out)
    }

    /// Whether index `ix` is proved inside a dimension of `dim` when
    /// compiling, and why: a choice's member is always below its member
    /// count (R102), and a constant position (`first`, `last`, `last - 1`
    /// of a declared array) is checked here. Then its run-time check could
    /// never fail, and is left out (R100).
    fn index_proof(&self, ix: &Ix, dim: DimV) -> Option<String> {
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
        // Otherwise the index's interval against the dimension's sizes
        // (`lane ranges`).
        known.or_else(|| {
            self.ranges
                .proof(ix.span, Obligation::Index)
                .map(|p| p.to_string())
        })
    }

    /// rax = address of `r[idx...]`, checking each index (L1001) that
    /// isn't proved inside its dimension.
    fn index_addr(&mut self, r: &ArrRef, idx: &[Ix], span: Span) {
        let proofs: Vec<Option<String>> = idx
            .iter()
            .enumerate()
            .map(|(k, ix)| self.index_proof(ix, r.dims[k]))
            .collect();
        let stub = if proofs.iter().any(|p| p.is_none()) {
            let msg = format!("index {} is outside 0..{}", ph('d', 0), ph('d', 1));
            let d = Diagnostic::error("L1001", span, msg);
            let msg = format!("index {} is outside an empty array", ph('d', 0));
            let empty = self.record(&Diagnostic::error("L1001", span, msg));
            let routine = self.rt.fail_bounds;
            Some(self.stub(&d, routine, vec![Pre::Record(R9, empty)]))
        } else {
            None
        };
        for (k, (ix, proof)) in idx.iter().zip(proofs).enumerate() {
            self.a.load(W64, Rdx, ix.loc.mem(0));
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
                self.a.mov_rr(W64, R10, Rdx);
            } else {
                self.a.imul_rr(W64, R10, R8);
                self.a.alu_rr(Alu::Add, W64, R10, Rdx);
            }
        }
        if r.steps.is_none() {
            let rest = r.dims[idx.len()..].to_vec();
            self.stride(Rcx, &rest, r.elem);
            self.a.imul_rr(W64, R10, Rcx);
        }
        self.addr_of(Rax, r.base);
        self.a.alu_rr(Alu::Add, W64, Rax, R10);
    }

    /// The value of a position known when compiling: `first`, `last` of an
    /// array whose length is known, constants, and `+`/`-` of them.
    fn const_position(&mut self, e: &Expr) -> CR<Option<i128>> {
        Ok(match &e.kind {
            ExprKind::First => Some(0),
            ExprKind::Last { length } => self.static_length(length)?.map(|n| n as i128 - 1),
            ExprKind::Binary {
                op: op @ (BinOp::Add | BinOp::Sub),
                lhs,
                rhs,
            } => match (self.const_position(lhs)?, self.const_position(rhs)?) {
                (Some(l), Some(r)) if *op == BinOp::Add => Some(l + r),
                (Some(l), Some(r)) => Some(l - r),
                _ => None,
            },
            ExprKind::Int(_)
            | ExprKind::Name(_)
            | ExprKind::Unary { .. }
            | ExprKind::Binary { .. } => self.fold(e),
            _ => None,
        })
    }

    /// The length `length` (a `.length` expression) has when it is known
    /// when compiling: a declared array's, or a function result's (whose
    /// size is always fixed). `last` of a call's result is then a
    /// constant, and the call is made once (R100).
    fn static_length(&mut self, length: &Expr) -> CR<Option<u64>> {
        let ExprKind::Length { base, used: false } = &length.kind else {
            return Ok(None);
        };
        if !self.is_array(base)? {
            return Ok(None);
        }
        Ok(match self.array_ty(base) {
            Ok(Ty::A(_, dims)) => match dims.first() {
                Some(Dim::Fixed(n)) => Some(*n),
                _ => None,
            },
            _ => None,
        })
    }

    /// Is this expression an array value? A nullable named text is one
    /// where it is used as a value (it is known present there, R82).
    fn is_array(&mut self, e: &Expr) -> CR<bool> {
        Ok(match self.shape(e)? {
            Shape::Array => true,
            Shape::Obj(s) => self.text_len(s).is_some(),
            _ => false,
        })
    }

    /// What an expression is (a single value, an array, a record or
    /// nullable value in memory, or `null`), without evaluating it.
    fn shape(&mut self, e: &Expr) -> CR<Shape> {
        let of = |sc: Sc| {
            if sc.is_agg() {
                Shape::Obj(sc)
            } else {
                Shape::Scalar
            }
        };
        Ok(match &e.kind {
            ExprKind::Name(n) => {
                if self.members.contains_key(&n.norm) {
                    return Ok(Shape::Scalar);
                }
                match self.lookup(&n.norm).map(|v| &v.var) {
                    Some(Var::Array(_)) => Shape::Array,
                    Some(Var::Obj(o)) => Shape::Obj(o.sc),
                    Some(Var::Coll(c)) => Shape::Coll(c.ty),
                    _ => Shape::Scalar,
                }
            }
            ExprKind::Index { base, .. } if self.is_coll_name(&base.norm) => {
                // `m[key]`: the value, or null (R92).
                let c = self.coll_ty_of(&base.norm).expect("a collection");
                Shape::Obj(self.nullable(c.value))
            }
            ExprKind::MethodCall {
                receiver, method, ..
            } if self.lang_method_name(method).is_some() => {
                let m = self.lang_method_name(method).expect("a method");
                self.lang_shape(m, receiver)?
            }
            ExprKind::View { .. } => Shape::Array,
            ExprKind::Index { base, indices } => match self.lookup(&base.norm).map(|v| &v.var) {
                Some(Var::Array(r)) if indices.len() < r.dims.len() => Shape::Array,
                Some(Var::Array(r)) => of(r.elem),
                _ => Shape::Scalar,
            },
            ExprKind::Str(s) => {
                if s.len() != 1 {
                    Shape::Array
                } else {
                    Shape::Scalar
                }
            }
            ExprKind::Call { callee, .. }
                if matches!(callee.norm.as_str(), "read_file" | "argument") =>
            {
                Shape::Array
            }
            ExprKind::Call { callee, .. }
                if crate::builtins::typed_result(&callee.norm).is_some() =>
            {
                let ty = crate::builtins::typed_result(&callee.norm).unwrap_or_default();
                Shape::Obj(self.io_type(ty, e.span)?)
            }
            ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
                match self.fn_index.get(&callee.norm) {
                    Some(&idx) => {
                        self.ensure_fn(idx, true)?;
                        match self.funcs[idx].result {
                            Some(Ty::A(..)) => Shape::Array,
                            Some(Ty::S(s)) => of(s),
                            Some(Ty::C(c, _)) => Shape::Coll(c),
                            None => Shape::Scalar,
                        }
                    }
                    None => Shape::Scalar,
                }
            }
            ExprKind::Field { base, field } => match self.field_of(base, field)? {
                Some(f) if !f.dims.is_empty() => Shape::Array,
                Some(f) => of(f.elem),
                None => Shape::Scalar,
            },
            ExprKind::Element { base, indices } => match self.array_ty(base) {
                Ok(Ty::A(_, dims)) if indices.len() < dims.len() => Shape::Array,
                Ok(Ty::A(elem, _)) => of(elem),
                _ => Shape::Scalar,
            },
            ExprKind::RecordLit { ty, .. } => match self.record_type(&ty.norm, ty.span)? {
                Some(sc) => Shape::Obj(sc),
                None => Shape::Scalar,
            },
            ExprKind::Null => Shape::Null,
            ExprKind::RangeCheck { value, .. } => self.shape(value)?,
            _ => Shape::Scalar,
        })
    }

    /// The field `field` of the record `base` is, without evaluating it.
    fn field_of(&mut self, base: &Expr, field: &Name) -> CR<Option<FieldInfo>> {
        let Shape::Obj(s) = self.shape(base)? else {
            return Ok(None);
        };
        let Some(rec) = self.record_part(s) else {
            return Ok(None);
        };
        Ok(self.fields(rec).into_iter().find(|f| f.norm == field.norm))
    }

    /// The static type of an array expression, without evaluating it.
    fn array_ty(&mut self, e: &Expr) -> CR<Ty> {
        if let Shape::Obj(s) = self.shape(e)? {
            if let Some(n) = self.text_len(s) {
                return Ok(Ty::A(Sc::Char, vec![Dim::Fixed(n as u64)]));
            }
        }
        match &e.kind {
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => match self.array_ty(base)? {
                Ty::A(elem, dims) if dims.len() > rest.len() => {
                    // A range keeps its dimension (its length, when known
                    // when compiling); an index drops it (R84).
                    let mut out = vec![self.view_length_ty(start, length.as_deref(), dims[0])?];
                    for (k, part) in rest.iter().enumerate() {
                        if let Some(l) = &part.length {
                            out.push(self.view_length_ty(&part.start, l.as_ref(), dims[k + 1])?);
                        }
                    }
                    out.extend_from_slice(&dims[1 + rest.len()..]);
                    Ok(Ty::A(elem, out))
                }
                _ => Err(unsupported(e.span, "a view needs an array")),
            },
            ExprKind::Name(n) => match self.var(n)?.var {
                Var::Array(r) => Ok(r.ty()),
                _ => Err(unsupported(e.span, "not an array")),
            },
            ExprKind::Index { base, indices } => match self.var(base)?.var {
                Var::Array(r) => {
                    let Ty::A(elem, dims) = r.ty() else {
                        unreachable!()
                    };
                    Ok(Ty::A(elem, dims[indices.len().min(dims.len())..].to_vec()))
                }
                _ => Err(unsupported(e.span, "not an array")),
            },
            ExprKind::Str(s) => Ok(Ty::A(Sc::Char, vec![Dim::Fixed(s.len() as u64)])),
            ExprKind::Call { callee, .. } if callee.norm == "argument" => {
                Ok(Ty::A(Sc::Bits(8), vec![Dim::Dynamic]))
            }
            ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
                match self.fn_index.get(&callee.norm) {
                    Some(&idx) => {
                        self.ensure_fn(idx, true)?;
                        self.funcs[idx]
                            .result
                            .clone()
                            .ok_or_else(|| unsupported(e.span, "a procedure has no value"))
                    }
                    None => Err(unsupported(
                        e.span,
                        "`read_file` can only be assigned to a character array natively",
                    )),
                }
            }
            ExprKind::Field { base, field } => match self.field_of(base, field)? {
                Some(f) if !f.dims.is_empty() => Ok(Ty::A(
                    f.elem,
                    f.dims.iter().map(|&d| Dim::Fixed(d)).collect(),
                )),
                _ => Err(unsupported(e.span, "not an array")),
            },
            ExprKind::Element { base, indices } => match self.array_ty(base)? {
                Ty::A(elem, dims) if indices.len() < dims.len() => {
                    Ok(Ty::A(elem, dims[indices.len()..].to_vec()))
                }
                _ => Err(unsupported(e.span, "not an array")),
            },
            _ => Err(unsupported(e.span, "not an array")),
        }
    }

    /// Evaluate an array expression to a reference.
    fn arr(&mut self, e: &'p Expr) -> CR<ArrRef> {
        if let Shape::Obj(s) = self.shape(e)? {
            if let Some(n) = self.text_len(s) {
                // A named text kept as one value: its characters.
                let o = self.obj(e)?;
                return Ok(ArrRef {
                    base: o.base,
                    elem: Sc::Char,
                    dims: vec![DimV::K(n as u64)],
                    steps: None,
                });
            }
        }
        match &e.kind {
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => self.view(base, start, length.as_deref(), rest, e.span),
            ExprKind::Name(n) => match self.var(n)?.var {
                Var::Array(r) => Ok(r),
                _ => Err(unsupported(e.span, "not an array")),
            },
            ExprKind::Index { base, indices } => {
                let Var::Array(r) = self.var(base)?.var else {
                    return Err(trap(
                        "L1010",
                        e.span,
                        "indexing something that is not an array",
                    ));
                };
                let idx = self.indices(indices)?;
                self.index_addr(&r, &idx, e.span);
                let slot = self.temp();
                self.a.store(W64, slot.mem(0), Rax);
                Ok(r.rows(indices.len(), ABase::Via(slot)))
            }
            ExprKind::Str(s) => {
                let sym = self.string(s.as_bytes());
                Ok(ArrRef {
                    base: ABase::At(Loc::Sym(sym, 0)),
                    elem: Sc::Char,
                    dims: vec![DimV::K(s.len() as u64)],
                    steps: None,
                })
            }
            ExprKind::Call { callee, args } if callee.norm == "argument" => {
                self.io_argument(args, e.span)
            }
            ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
                if !self.fn_index.contains_key(&callee.norm) {
                    return Err(unsupported(
                        e.span,
                        "`read_file` can only be assigned to a character array natively",
                    ));
                }
                match self.user_call(e, None)? {
                    Some(Called::Array(r)) => Ok(r),
                    _ => Err(unsupported(e.span, "not an array")),
                }
            }
            ExprKind::Field { .. } | ExprKind::Element { .. } => match self.place(e)? {
                Place::Arr(r) => Ok(r),
                Place::Elem(..) => Err(unsupported(e.span, "not an array")),
            },
            _ => Err(unsupported(e.span, "not an array")),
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
        let msg = format!(
            "cannot compare text of different lengths ({} and {})",
            ph('d', 0),
            ph('d', 1)
        );
        let d = Diagnostic::error("L1011", span, msg)
            .with_help("strings must be the same length to compare");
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
        if s.is_agg() {
            return Err(unsupported(span, "a record can't be used here"));
        }
        self.load_elem(Rax, s, Mem::Base(Rax, 0));
        Ok(Val::of(s))
    }

    /// Evaluate a record or nullable expression to where its value is.
    fn obj(&mut self, e: &'p Expr) -> CR<ObjRef> {
        let not = || unsupported(e.span, "a record or nullable value is needed here");
        match &e.kind {
            ExprKind::Name(n) if !self.members.contains_key(&n.norm) => match self.var(n)?.var {
                Var::Obj(o) => Ok(o),
                _ => Err(not()),
            },
            ExprKind::Index { base, indices } => match self.var(base)?.var {
                Var::Array(r) => self.element_obj(&r, indices, e.span),
                Var::Coll(c) => {
                    let want = self.nullable(c.ty.value);
                    let at = ABase::At(self.temp_obj(want, e.span)?);
                    self.map_load(&c, &indices[0], at, e.span)?;
                    Ok(ObjRef { base: at, sc: want })
                }
                _ => Err(not()),
            },
            ExprKind::MethodCall { method, .. } if self.lang_method_name(method).is_some() => {
                self.lang_obj(e, None)
            }
            ExprKind::Element { base, indices } => {
                let r = self.arr(base)?;
                self.element_obj(&r, indices, e.span)
            }
            ExprKind::Field { base, field } => {
                let (f, at) = self.field_place(base, field)?;
                if !f.dims.is_empty() || !f.elem.is_agg() {
                    return Err(not());
                }
                Ok(ObjRef {
                    base: at,
                    sc: f.elem,
                })
            }
            ExprKind::Call { .. } | ExprKind::MethodCall { .. } => {
                match self.user_call(e, None)? {
                    Some(Called::Obj(o)) => Ok(o),
                    _ => Err(not()),
                }
            }
            ExprKind::RecordLit { ty, fields, .. } => {
                let sc = self.record_type(&ty.norm, ty.span)?.ok_or_else(not)?;
                let at = ABase::At(self.temp_obj(sc, e.span)?);
                self.construct(at, sc, fields)?;
                Ok(ObjRef { base: at, sc })
            }
            ExprKind::RangeCheck {
                value,
                audit: Some(_),
                ..
            } => self.obj(value),
            ExprKind::RangeCheck {
                value,
                low,
                high,
                dest,
                audit: None,
            } => {
                // A nullable whole number: checked when present, as the VM
                // does (`null` passes).
                let o = self.obj(value)?;
                if self.nullable_base(o.sc) != Some(Sc::Int) {
                    return Err(trap(
                        "L1010",
                        e.span,
                        "only whole numbers have a range, found a record",
                    ));
                }
                let skip = self.a.new_label();
                self.addr_of(Rax, o.base);
                self.a.load_u8(Rcx, Mem::Base(Rax, Sc::Int.size() as i32));
                self.a.test_rr(W32, Rcx, Rcx);
                self.a.jcc(Cond::E, skip);
                self.a.load(W64, Rax, Mem::Base(Rax, 0));
                self.range_check(*low, *high, dest, e.span);
                self.a.bind(skip);
                Ok(o)
            }
            _ => Err(not()),
        }
    }

    /// An element of an array of records or nullable values.
    fn element_obj(&mut self, r: &ArrRef, indices: &'p [Expr], span: Span) -> CR<ObjRef> {
        if indices.len() != r.dims.len() || !r.elem.is_agg() {
            return Err(unsupported(
                span,
                "a record or nullable value is needed here",
            ));
        }
        let idx = self.indices(indices)?;
        self.index_addr(r, &idx, span);
        let base = self.rax_base();
        Ok(ObjRef { base, sc: r.elem })
    }

    /// Where field `field` of the record `base` is.
    fn field_place(&mut self, base: &'p Expr, field: &Name) -> CR<(FieldInfo, ABase)> {
        let o = self.obj(base)?;
        let rec = self
            .record_part(o.sc)
            .ok_or_else(|| unsupported(field.span, "a field of something that is not a record"))?;
        let f = self
            .fields(rec)
            .into_iter()
            .find(|f| f.norm == field.norm)
            .ok_or_else(|| unsupported(field.span, format!("no field `{}`", field.text)))?;
        let at = self.offset_base(o.base, f.offset);
        Ok((f, at))
    }

    /// A single value (in rax) stored where a `want` is declared or
    /// initialized: bit patterns are sized (VM: `size_bits`); any other
    /// type must match, as for declarations.
    fn init_check(&mut self, want: Sc, v: Val, span: Span) -> CR<()> {
        if let (Sc::Bits(w), Sc::Bits(_)) = (want, v.sc) {
            Interp::size_bits(v.sc.sample(v.lit), w, span).map_err(type_error)?;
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
    fn store_value(
        &mut self,
        dst: ABase,
        want: Sc,
        e: &'p Expr,
        fresh: bool,
        span: Span,
    ) -> CR<()> {
        if let Some(AggKind::Text(n)) = self.agg_kind(want).cloned() {
            // A named text kept as one value (R95).
            return self.fit_text(dst, n, e, span);
        }
        if !want.is_agg() {
            // A nullable value is known present here (R82).
            let present = match self.shape(e)? {
                Shape::Scalar => true,
                Shape::Obj(s) => self.nullable_base(s).is_some_and(|b| !b.is_agg()),
                _ => false,
            };
            if !present {
                return Err(unsupported(e.span, "a single value is needed here"));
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
                    e.span,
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
            // Named text: fitted to its size (R95).
            self.fit_text(dst, n, e, span)?;
        } else if base.is_agg() {
            let same = match shape {
                Shape::Obj(s) => s == base || self.nullable_base(s) == Some(base),
                _ => false,
            };
            if !same {
                return Err(unsupported(
                    e.span,
                    "a record is stored only where the same record is held",
                ));
            }
            let o = self.obj(e)?;
            self.zero(dst, want.size() as u64);
            self.copy_bytes(o.base, dst, base.size() as u64);
        } else {
            if shape != Shape::Scalar {
                return Err(unsupported(e.span, "a single value is needed here"));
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
    fn store_same(&mut self, dst: ABase, want: Sc, e: &'p Expr, fresh: bool) -> CR<()> {
        if fresh {
            let exact = self.shape(e)? == Shape::Obj(want);
            match &e.kind {
                ExprKind::RecordLit { fields, .. } => return self.construct(dst, want, fields),
                ExprKind::MethodCall { method, .. }
                    if exact && self.lang_method_name(method).is_some() =>
                {
                    // Written straight into `dst`.
                    self.lang_obj(e, Some(dst))?;
                    return Ok(());
                }
                ExprKind::Index { base, indices } if exact && self.is_coll_name(&base.norm) => {
                    let Var::Coll(c) = self.var(base)?.var else {
                        unreachable!("a collection")
                    };
                    return self.map_load(&c, &indices[0], dst, e.span);
                }
                ExprKind::Call { .. } | ExprKind::MethodCall { .. } if exact => {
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

    /// A record literal (R87), built in `dst`: zero bytes, then each field
    /// in the order written, as the VM evaluates them.
    fn construct(&mut self, dst: ABase, sc: Sc, inits: &'p [FieldInit]) -> CR<()> {
        self.zero(dst, sc.size() as u64);
        let fields = self.fields(sc);
        for fi in inits {
            let f = fields
                .iter()
                .find(|f| f.norm == fi.name.norm)
                .cloned()
                .ok_or_else(|| unsupported(fi.name.span, format!("no field `{}`", fi.name.text)))?;
            let at = self.offset_base(dst, f.offset);
            if let Some(n) = f.named {
                // Fitted to the named text type (R95).
                let declared = f.dims[..f.dims.len() - 1].to_vec();
                self.init_named_text(at, &declared, n, &fi.init, fi.span)?;
            } else if f.dims.is_empty() {
                let Init::Expr(e) = &fi.init else {
                    return Err(unsupported(
                        fi.span,
                        "only arrays take `{ ... }` initializers",
                    ));
                };
                self.store_value(at, f.elem, e, true, fi.span)?;
            } else {
                let r = ArrRef {
                    base: at,
                    elem: f.elem,
                    dims: f.dims.iter().map(|&d| DimV::K(d)).collect(),
                    steps: None,
                };
                self.init_array(&fi.name, &fi.init, &r, fi.span)?;
            }
        }
        Ok(())
    }

    /// Initialize an array field, as a declaration would (VM: `Fit`).
    fn init_array(&mut self, name: &Name, init: &'p Init, r: &ArrRef, span: Span) -> CR<()> {
        let dims = r.fixed_dims().expect("fields have fixed sizes");
        match init {
            Init::Fill { value, .. } => {
                if r.elem.is_agg() {
                    return self.fill_agg(r, value, span);
                }
                if self.shape(value)? != Shape::Scalar {
                    return Err(unsupported(value.span, "fill values are single values"));
                }
                let v = self.expr(value)?;
                self.init_check(r.elem, v, span)?;
                let count: u64 = dims.iter().product();
                self.addr_of(Rdi, r.base);
                self.imm(Rcx, count as i64);
                self.a.rep_stos(r.elem.size());
                Ok(())
            }
            Init::List { .. } => {
                let mut index = 0u64;
                self.init_list((name, span), init, &dims, r.elem, r.base, &mut index)
            }
            Init::Expr(e) => self.array_expr_into(name, span, e, r),
        }
    }

    /// An array field initialized from text, `read_file`, or an array.
    fn array_expr_into(&mut self, name: &Name, span: Span, e: &'p Expr, r: &ArrRef) -> CR<()> {
        if let ExprKind::Str(s) = &e.kind {
            // Text pads the field (R21).
            let (DimV::K(n), 1, Sc::Char) = (r.dims[0], r.dims.len(), r.elem) else {
                return Err(unsupported(
                    e.span,
                    "text initializes a one-dimensional character array",
                ));
            };
            if s.len() as u64 > n {
                return Err(trap("L0620", span, "text is longer than the array"));
            }
            let src = self.string(s.as_bytes());
            self.addr_of(Rdi, r.base);
            self.a.lea(Rsi, Mem::Symbol(src, 0));
            self.imm(Rcx, s.len() as i64);
            self.a.rep_movsb();
            self.imm(Rcx, (n - s.len() as u64) as i64);
            self.a.mov_ri(W32, Rax, b' ' as i32);
            self.a.rep_stos(1);
            return Ok(());
        }
        if let ExprKind::Call { callee, args } = &e.kind {
            if callee.norm == "read_file" {
                return self.read_file_into(r, &args[0], e.span, span, StoreMode::Declare);
            }
        }
        if self.shape(e)? != Shape::Array {
            return Err(unsupported(e.span, "an array needs an array value"));
        }
        let Ty::A(elem, src_dims) = self.array_ty(e)? else {
            unreachable!()
        };
        if elem != r.elem || src_dims.len() != r.dims.len() {
            return Err(unsupported(
                e.span,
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
        if exact && matches!(e.kind, ExprKind::Call { .. } | ExprKind::MethodCall { .. }) {
            self.user_call(e, Some(r.base))?;
            return Ok(());
        }
        let src = self.arr(e)?;
        self.copy_array(&src, r, span, StoreMode::Declare)
    }

    /// `{ all value }` for an array of records or nullable values: `null`
    /// is zero bytes; anything else is built once and copied to each item.
    fn fill_agg(&mut self, r: &ArrRef, value: &'p Expr, span: Span) -> CR<()> {
        let count: u64 = r.fixed_dims().expect("fixed sizes").iter().product();
        let size = r.elem.size() as u64;
        if self.shape(value)? == Shape::Null {
            if self.nullable_base(r.elem).is_none() {
                return Err(unsupported(
                    value.span,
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
        args: &[&'p Expr],
        span: Span,
        dest: Option<ABase>,
    ) -> CR<Option<Called>> {
        self.ensure_fn(idx, true)?;
        let params = self.funcs[idx].params.clone();
        let result = self.funcs[idx].result.clone();
        let is_procedure = self.funcs[idx].ast.is_procedure;
        let fname = self.funcs[idx].ast.name.text.clone();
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
                            let t = ABase::At(self.temp_obj(ps, arg.span)?);
                            let old = self.tag_item(Ins::Snapshot);
                            self.copy_bytes(o.base, t, ps.size() as u64);
                            self.untag(old);
                            t
                        } else {
                            o.base
                        }
                    } else {
                        let t = ABase::At(self.temp_obj(ps, arg.span)?);
                        self.store_value(t, ps, arg, true, arg.span)?;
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
                            arg.span,
                            format!("argument {} of `{fname}` is an array, but the parameter is a single value", k + 1),
                        ));
                    }
                    let v = self.expr(arg)?;
                    if v.sc != *ps {
                        return Err(unsupported(
                            arg.span,
                            format!(
                                "argument {} of `{fname}` is a {}, but its parameter `{}` holds a {}",
                                k + 1,
                                v.sc.describe(),
                                self.funcs[idx].ast.params[k].name.text,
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
                            arg.span,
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
                        c = self.coll_snapshot(&c, arg.span)?;
                    }
                    let t = self.temp();
                    self.addr_of(Rax, c.base);
                    self.a.store(W64, t.mem(0), Rax);
                    words.push(Word::Slot(t));
                }
                Ty::A(Sc::Char, pdims) if matches!(pdims[..], [Dim::Fixed(_)]) => {
                    // A named text type (R95): text of exactly `n`
                    // characters, fitted once every argument is known.
                    let Dim::Fixed(n) = pdims[0] else {
                        unreachable!()
                    };
                    let src = self.text_source(arg)?;
                    let t = self.temp();
                    let exact = matches!(&src, Source::Arr(r)
                        if r.elem == Sc::Char && matches!(r.dims[..], [DimV::K(m)] if m == n));
                    if exact && !(is_procedure && self.arg_is_global(arg)) {
                        let Source::Arr(r) = &src else { unreachable!() };
                        self.addr_of(Rax, r.base);
                        self.a.store(W64, t.mem(0), Rax);
                    } else {
                        fits.push((t, src, n as u32));
                    }
                    words.push(Word::Slot(t));
                    words.push(Word::K(n as i64));
                }
                Ty::A(Sc::Char, pdims) if pdims.len() == 1 && !self.is_array(arg)? => {
                    // A single character passed as text is a text of one
                    // (VM: `CharAsText`, R21).
                    let v = self.expr(arg)?;
                    if v.sc != Sc::Char {
                        return Err(unsupported(
                            arg.span,
                            format!("argument {} of `{fname}` must be text", k + 1),
                        ));
                    }
                    let c = self.temp();
                    self.a.store(W64, c.mem(0), Rax);
                    let buf = self.temp_array(Sc::Char, &[1], arg.span)?;
                    self.addr_of(Rdi, buf.base);
                    self.a.load(W64, Rax, c.mem(0));
                    self.a.store8(Mem::Base(Rdi, 0), Rax);
                    let t = self.temp();
                    self.a.store(W64, t.mem(0), Rdi);
                    words.push(Word::Slot(t));
                    words.push(Word::K(1));
                }
                Ty::A(pe, pdims) => {
                    if !self.is_array(arg)? {
                        return Err(unsupported(
                            arg.span,
                            format!("argument {} of `{fname}` must be an array", k + 1),
                        ));
                    }
                    let mut r = self.arr(arg)?;
                    let sizes_fit = r.dims.iter().zip(pdims).all(|(d, p)| match p {
                        Dim::Fixed(n) => matches!(d, DimV::K(m) if m == n),
                        Dim::Dynamic => true,
                    });
                    if r.elem != *pe || r.dims.len() != pdims.len() || !sizes_fit {
                        return Err(unsupported(
                            arg.span,
                            format!(
                                "argument {} of `{fname}` is a {}, but its parameter `{}` holds a {}",
                                k + 1,
                                r.ty().describe(),
                                self.funcs[idx].ast.params[k].name.text,
                                pty.describe()
                            ),
                        ));
                    }
                    // A procedure may change module-level arrays while it
                    // reads its (by-value) argument: pass a copy.
                    if is_procedure && self.arg_is_global(arg) {
                        if let Some(dims) = r.fixed_dims() {
                            let copy = self.temp_array(r.elem, &dims, arg.span)?;
                            let old = self.tag_item(Ins::Snapshot);
                            self.copy_array(&r, &copy, arg.span, StoreMode::Declare)?;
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
                            arg.span,
                            format!(
                                "argument {} of `{fname}` is a view with steps of its own, which this parameter wasn't compiled to take",
                                k + 1
                            ),
                        ));
                    }
                }
            }
        }
        for (t, src, n) in fits {
            // VM: each named text parameter is fitted on entry, with the
            // call's position.
            let buf = self.temp_array(Sc::Char, &[n as u64], span)?;
            self.fit_source(buf.base, n, src, span)?;
            self.addr_of(Rax, buf.base);
            self.a.store(W64, t.mem(0), Rax);
        }
        let mut out = None;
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
        self.a.call(self.funcs[idx].label);
        self.f.callee_stack = self.f.callee_stack.max(self.funcs[idx].stack);
        if let Some(Ty::S(s)) = result {
            if !s.is_agg() {
                out = Some(Called::Scalar(s));
            }
        }
        Ok(out)
    }

    /// A call `f(args)`, or a method call `x.f(args)` meaning `f(x, args)`
    /// (R85), of a user function or procedure.
    fn user_call(&mut self, e: &'p Expr, dest: Option<ABase>) -> CR<Option<Called>> {
        let (callee, args): (&Name, Vec<&'p Expr>) = match &e.kind {
            ExprKind::Call { callee, args } => (callee, args.iter().collect()),
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => (
                method,
                std::iter::once(&**receiver).chain(args.iter()).collect(),
            ),
            _ => return Err(unsupported(e.span, "expected a call")),
        };
        if let ExprKind::Call { args, .. } = &e.kind {
            if crate::builtins::typed_result(&callee.norm).is_some() {
                return self.io_obj_call(callee, args, e.span, dest).map(Some);
            }
        }
        let idx = *self.fn_index.get(&callee.norm).ok_or_else(|| {
            unsupported(
                e.span,
                format!("`{}` is not a function of this program", callee.text),
            )
        })?;
        self.call_user(idx, &args, e.span, dest)
    }

    /// The single value a call returns, in rax (a nullable one must be
    /// known present).
    fn call_value(&mut self, e: &'p Expr) -> CR<Val> {
        match self.user_call(e, None)? {
            Some(Called::Scalar(s)) => Ok(Val::of(s)),
            Some(Called::Obj(o)) => {
                self.addr_of(Rax, o.base);
                self.load_value(o.sc, e.span)
            }
            Some(Called::Array(_)) => Err(unsupported(e.span, "an array can't be used here")),
            Some(Called::Coll(_)) => Err(unsupported(e.span, "a collection can't be used here")),
            None => Err(unsupported(e.span, "a procedure has no value")),
        }
    }

    fn arg_is_global(&self, arg: &Expr) -> bool {
        root(arg).is_some_and(|base| self.lookup(&base.norm).is_some_and(|v| v.global))
    }

    // ----- expressions -------------------------------------------------------

    /// A condition: rax = 0 or 1. Anything else stops as in the VM.
    fn cond(&mut self, e: &'p Expr, span: Span) -> CR<()> {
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
    fn expr(&mut self, e: &'p Expr) -> CR<Val> {
        match &e.kind {
            ExprKind::Convert {
                value,
                num,
                add,
                den,
                rounding,
                from,
                to,
            } => {
                let v = self.expr(value)?;
                if v.sc != Sc::Int {
                    return Err(trap(
                        "L1010",
                        e.span,
                        format!("only numbers convert, found a {}", v.sc.kind()),
                    ));
                }
                self.convert((*num, *add, *den, *rounding), from, to, e.span);
                Ok(Val::of(Sc::Int))
            }
            // `--audit-checks`: a check proved to never fail stays out of
            // native code.
            ExprKind::RangeCheck {
                value,
                audit: Some(_),
                ..
            } => self.expr(value),
            ExprKind::RangeCheck {
                value,
                low,
                high,
                dest,
                audit: None,
            } => {
                let v = self.expr(value)?;
                if v.sc != Sc::Int {
                    return Err(trap(
                        "L1010",
                        e.span,
                        format!("only whole numbers have a range, found a {}", v.sc.kind()),
                    ));
                }
                self.range_check(*low, *high, dest, e.span);
                Ok(Val::of(Sc::Int))
            }
            ExprKind::Int(s) => match s.parse::<i64>() {
                Ok(v) => {
                    self.imm(Rax, v);
                    Ok(Val::of(Sc::Int))
                }
                Err(_) => Err(trap(
                    "L1009",
                    e.span,
                    "number too large for 64-bit native code",
                )),
            },
            ExprKind::Bits(v) => {
                self.imm(Rax, *v as i64);
                Ok(Val {
                    sc: Sc::Bits(0),
                    lit: Some(*v),
                })
            }
            ExprKind::Bool(b) => {
                self.a.mov_ri(W32, Rax, *b as i32);
                Ok(Val::of(Sc::Bool))
            }
            ExprKind::Decimal(_) => Err(trap(
                "L1012",
                e.span,
                "decimal numbers are not supported by the stage 0 interpreter yet",
            )),
            ExprKind::Str(s) if s.len() == 1 => {
                self.a.mov_ri(W32, Rax, s.as_bytes()[0] as i32);
                Ok(Val::of(Sc::Char))
            }
            ExprKind::Name(n) => {
                if let Some(&(id, k)) = self.members.get(&n.norm) {
                    // A choice member: its position (R80).
                    self.imm(Rax, k as i64);
                    return Ok(Val::of(Sc::Choice(id)));
                }
                match self.var(n)?.var {
                    Var::Scalar(sc, loc) => {
                        self.a.load(W64, Rax, loc.mem(0));
                        Ok(Val::of(sc))
                    }
                    Var::Array(_) => Err(unsupported(e.span, "an array can't be used here")),
                    Var::Obj(o) => {
                        self.addr_of(Rax, o.base);
                        self.load_value(o.sc, e.span)
                    }
                    Var::Coll(_) => Err(unsupported(e.span, "a collection can't be used here")),
                }
            }
            ExprKind::Index { base, .. } if self.is_coll_name(&base.norm) => {
                // A map's value, known present here.
                let o = self.obj(e)?;
                self.addr_of(Rax, o.base);
                self.load_value(o.sc, e.span)
            }
            ExprKind::Index { base, indices } => {
                let Var::Array(r) = self.var(base)?.var else {
                    self.indices(indices)?;
                    return Err(trap(
                        "L1010",
                        e.span,
                        "indexing something that is not an array",
                    ));
                };
                if indices.len() != r.dims.len() {
                    return Err(unsupported(e.span, "an array can't be used here"));
                }
                let idx = self.indices(indices)?;
                self.index_addr(&r, &idx, e.span);
                self.load_value(r.elem, e.span)
            }
            ExprKind::Element { .. } | ExprKind::Field { .. } => match self.place(e)? {
                Place::Elem(at, elem) => {
                    self.addr_of(Rax, at);
                    self.load_value(elem, e.span)
                }
                Place::Arr(_) => Err(unsupported(e.span, "an array can't be used here")),
            },
            ExprKind::Call { callee, args } => {
                if self.fn_index.contains_key(&callee.norm) {
                    return self.call_value(e);
                }
                self.call_expr(callee, args, e.span)
            }
            ExprKind::MethodCall { method, .. } if self.lang_method_name(method).is_some() => {
                self.lang_value(e)
            }
            ExprKind::MethodCall { .. } => self.call_value(e),
            ExprKind::IsNull { value, negated } => {
                // VM: whether the value is `null`.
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
                                if !*negated {
                                    self.a.alu_ri(Alu::Xor, W32, Rax, 1);
                                }
                            }
                            None => known = Some(false),
                        }
                    }
                }
                if let Some(is_null) = known {
                    self.a.mov_ri(W32, Rax, (is_null != *negated) as i32);
                }
                Ok(Val::of(Sc::Bool))
            }
            ExprKind::Null => Err(unsupported(e.span, "`null` can't be used here")),
            ExprKind::RecordLit { .. } => Err(unsupported(e.span, "a record can't be used here")),
            ExprKind::Restarts(ctx) => {
                let counter = self
                    .f
                    .contexts
                    .iter()
                    .rev()
                    .find(|c| c.name == ctx.norm)
                    .and_then(|c| c.counter)
                    .ok_or_else(|| unsupported(ctx.span, "not an enclosing context"))?;
                self.a.load(W64, Rax, counter.mem(0));
                Ok(Val::of(Sc::Int))
            }
            ExprKind::Length { base, used } => self.length(base, *used, e.span),
            // R99: the first position.
            ExprKind::First => {
                self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
                Ok(Val::of(Sc::Int))
            }
            // R99: the last position, the length of what is indexed less
            // one (a length is never negative, so this can't overflow).
            ExprKind::Last { length } => {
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
            ExprKind::Unary { op, operand } => self.unary(*op, operand, e.span),
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs, e.span),
            ExprKind::Str(_) => Err(unsupported(e.span, "text can't be used here")),
            ExprKind::View { .. } => Err(unsupported(e.span, "a view can't be used here")),
        }
    }

    fn length(&mut self, base: &'p Expr, used: bool, span: Span) -> CR<Val> {
        if let Shape::Coll(_) = self.shape(base)? {
            // R58: how many items it holds now, or its capacity.
            let c = self.coll(base)?;
            self.addr_of(Rax, c.base);
            let field = if used { COUNT } else { CAPACITY };
            self.a.load(W64, Rax, Mem::Base(Rax, field));
            return Ok(Val::of(Sc::Int));
        }
        if !self.is_array(base)? {
            if !matches!(base.kind, ExprKind::Name(_)) {
                self.expr(base)?;
            }
            return Err(trap("L1010", span, "`.length` needs an array"));
        }
        let r = self.arr(base)?;
        if !used {
            self.dim(Rax, r.dims[0]);
            return Ok(Val::of(Sc::Int));
        }
        if r.elem != Sc::Char || r.dims.len() != 1 {
            return Err(trap("L1010", span, "`.size()` is for text; use `.length`"));
        }
        self.needs_rows(&r, span, "`.size()`")?;
        self.addr_of(Rcx, r.base);
        self.dim(Rdx, r.dims[0]);
        self.a.call(self.rt.text_size);
        Ok(Val::of(Sc::Int))
    }

    fn unary(&mut self, op: UnOp, operand: &'p Expr, span: Span) -> CR<Val> {
        if let (UnOp::Neg, ExprKind::Int(s)) = (op, &operand.kind) {
            if let Ok(v) = format!("-{s}").parse::<i64>() {
                self.imm(Rax, v);
                return Ok(Val::of(Sc::Int));
            }
        }
        if self.is_array(operand)? {
            self.arr(operand)?;
            return Err(trap("L1010", span, "invalid operand: a array"));
        }
        let v = self.expr(operand)?;
        match (op, v.sc) {
            (UnOp::Neg, Sc::Int) => {
                if self.proved(Obligation::Fits, "L1009 overflow", span) {
                    self.a.neg(W64, Rax);
                } else {
                    let stub = self.fail_stub("L1009", span, "arithmetic overflow", vec![]);
                    self.a.neg(W64, Rax);
                    self.a.jcc(Cond::O, stub);
                }
                Ok(Val::of(Sc::Int))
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

    fn binary(&mut self, op: BinOp, lhs: &'p Expr, rhs: &'p Expr, span: Span) -> CR<Val> {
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
                let end = self.a.new_label();
                self.a.test_rr(W32, Rax, Rax);
                self.a
                    .jcc(if op == BinOp::And { Cond::E } else { Cond::Ne }, end);
                let r = self.cond(rhs, span);
                if let Some(d) = trapped(r)? {
                    self.emit_trap(&d);
                }
                self.a.bind(end);
                return Ok(Val::of(Sc::Bool));
            }
            let t = self.temp();
            self.a.store(W64, t.mem(0), Rax);
            return self.binary_rest(op, Some((l, t)), rhs, span);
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
                return Err(self.sample_error(
                    op,
                    Value::array(vec![]),
                    Value::array(vec![]),
                    span,
                ));
            }
            let r = self.expr(rhs)?;
            return Err(self.sample_error(op, Value::array(vec![]), r.sc.sample(r.lit), span));
        }
        let l = self.expr(lhs)?;
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        self.binary_rest(op, Some((l, t)), rhs, span)
    }

    /// `==` and `!=` on records: field by field (R79). Equal values have the
    /// same bytes (padding and null values are always zero), so the bytes
    /// are compared.
    fn record_equal(
        &mut self,
        op: BinOp,
        lhs: &'p Expr,
        rhs: &'p Expr,
        rec: Sc,
        span: Span,
    ) -> CR<Val> {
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

    /// The error the VM reports for `op` on these values.
    fn sample_error(&self, op: BinOp, l: Value, r: Value, span: Span) -> CErr {
        let e = if matches!(op, BinOp::And | BinOp::Or) {
            Interp::bits_op(op, l, r, span)
        } else {
            Interp::binary(op, l, r, span)
        };
        match e {
            Err(d) => type_error(d),
            Ok(_) => unsupported(span, format!("`{}` on these values", op.symbol())),
        }
    }

    fn binary_rest(
        &mut self,
        op: BinOp,
        left: Option<(Val, Loc)>,
        rhs: &'p Expr,
        span: Span,
    ) -> CR<Val> {
        let (l, t) = left.expect("left operand");
        if self.is_array(rhs)? {
            self.arr(rhs)?;
            return Err(self.sample_error(op, l.sc.sample(l.lit), Value::array(vec![]), span));
        }
        let r = self.expr(rhs)?;
        let (ls, rs) = (l.sc.sample(l.lit), r.sc.sample(r.lit));
        let result = if matches!(op, BinOp::And | BinOp::Or) {
            Interp::bits_op(op, ls, rs, span)
        } else {
            Interp::binary(op, ls, rs, span)
        };
        let result = result.map_err(type_error)?;
        let rsc = Sc::of(&result).ok_or_else(|| unsupported(span, "unexpected array result"))?;
        self.a.mov_rr(W64, Rcx, Rax);
        self.a.load(W64, Rax, t.mem(0));
        match (l.sc, r.sc) {
            (Sc::Int, Sc::Int) => self.int_op(op, span),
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
                self.bits_op(op, w, span);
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
    /// in 128 bits and rounded as the program wrote, as `Interp::convert`.
    /// The whole number in rax, stored where the range is `low..=high`
    /// (R22): a compare and a branch each way to the shared failure
    /// routine, with the VM's message (L1020). rax is kept; rcx is used.
    fn range_check(&mut self, low: i64, high: i64, dest: &str, span: Span) {
        let msg = format!(
            "{} is outside the range {low} to {high} of {dest}",
            ph('d', 0)
        );
        let stub = self.fail_stub("L1020", span, &msg, vec![Pre::Mov(Rdx, Rax)]);
        let old = self.tag_item(Ins::Check("L1020"));
        for (bound, cond) in [(low, Cond::L), (high, Cond::G)] {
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

    fn convert(
        &mut self,
        (num, add, den, rounding): (i64, i64, i64, Rounding),
        from: &str,
        to: &str,
        span: Span,
    ) {
        let overflow = (!self.proved(Obligation::Fits, "L1009 overflow", span)).then(|| {
            self.fail_stub(
                "L1009",
                span,
                &format!("arithmetic overflow converting {from} to {to}"),
                vec![],
            )
        });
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
    fn int_op(&mut self, op: BinOp, span: Span) {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let stub = (!self.proved(Obligation::Fits, "L1009 overflow", span))
                    .then(|| self.fail_stub("L1009", span, "arithmetic overflow", vec![]));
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
                if !self.proved(Obligation::Divisor, "L1002 divisor", span) {
                    let zero = self.fail_stub("L1002", span, "division by zero", vec![]);
                    self.a.test_rr(W64, Rcx, Rcx);
                    self.a.jcc(Cond::E, zero);
                }
                if !self.proved(Obligation::Fits, "L1009 overflow", span) {
                    let overflow = self.fail_stub("L1009", span, "arithmetic overflow", vec![]);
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
                if !self.proved(Obligation::Divisor, "L1002 divisor", span) {
                    let zero = self.fail_stub("L1002", span, "division by zero", vec![]);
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
        self.a.setcc(cond, Rax);
        self.a.movzx_r8(W32, Rax, Rax);
    }

    /// rax = rax `op` rcx on `width`-bit patterns (R63). Shift amounts are
    /// whole numbers; shifting by the width or more gives 0, rotating uses
    /// the amount mod width, and a negative amount stops (L1015).
    fn bits_op(&mut self, op: BinOp, w: u8, span: Span) {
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
                if matches!(op, BinOp::ShiftLeft | BinOp::ShiftRight) {
                    let zero = self.a.new_label();
                    self.a.cmp_ri(W64, Rcx, w as i32);
                    self.a.jcc(Cond::Ae, zero);
                    let s = if op == BinOp::ShiftLeft {
                        Shift::Shl
                    } else {
                        Shift::Shr
                    };
                    self.a.shift_cl(s, W64, Rax);
                    self.mask_rax(w);
                    self.a.jmp(done);
                    self.a.bind(zero);
                    self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
                } else {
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
                self.a.bind(done);
                self.untag(old);
            }
            _ => self.compare(op, false),
        }
    }

    /// Evaluate a built-in's arguments, all of them first (as the VM does).
    fn builtin_args(&mut self, args: &'p [Expr]) -> CR<Vec<Arg>> {
        let mut out = Vec::new();
        for a in args {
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
    fn call_expr(&mut self, callee: &Name, args: &'p [Expr], span: Span) -> CR<Val> {
        let name = callee.norm.as_str();
        if name == "file_length" {
            let (p, n) = self.text_arg(&args[0])?;
            self.a.load(W64, Rcx, p.mem(0));
            self.a.load(W64, Rdx, n.mem(0));
            self.a.alu_rr(Alu::Xor, W32, R8, R8);
            self.a.alu_rr(Alu::Xor, W32, R9, R9);
            self.a.call(self.rt.read_file);
            self.file_checks(p, n, span);
            return Ok(Val::of(Sc::Int));
        }
        if matches!(name, "read_file" | "print") {
            return Err(unsupported(span, format!("`{name}` can't be used here")));
        }
        if let Some(v) = self.io_scalar(name) {
            return Ok(v);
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
                let sample = |a: &Arg| match a {
                    Arg::S(v, _) => v.sc.sample(v.lit),
                    Arg::A => Value::array(vec![]),
                };
                Interp::less(&sample(&vals[0]), &sample(&vals[1]), span).map_err(type_error)?;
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
                        // The VM's numbers are 128-bit; these are 64-bit.
                        let stub = self.fail_stub(
                            "L1009",
                            span,
                            "number too large for 64-bit native code",
                            vec![],
                        );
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
                    let stub = (!self.proved(Obligation::Fits, "L1009 overflow", span))
                        .then(|| self.fail_stub("L1009", span, "overflow", vec![]));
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
            _ => Err(unsupported(
                span,
                format!("unknown built-in `{}`", callee.text),
            )),
        }
    }
}

/// An evaluated index: its slot, and what is known about it when
/// compiling.
struct Ix {
    loc: Loc,
    known: Known,
    span: Span,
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

/// What a for-each walks.
enum Each {
    Arr(ArrRef),
    Coll(CollRef),
}

fn params_dims(ty: &Ty) -> usize {
    match ty {
        Ty::S(_) | Ty::C(..) => 0,
        Ty::A(_, d) => d.len(),
    }
}

fn is_shift(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
    )
}

fn negate(c: Cond) -> Cond {
    match c {
        Cond::L => Cond::Ge,
        Cond::B => Cond::Ae,
        other => other,
    }
}

/// The element type of a `{ ... }` list whose name says nothing: that of
/// its first item.
fn list_elem_guess(init: &Init) -> Sc {
    match init {
        Init::List { items, .. } => items.first().map_or(Sc::Int, list_elem_guess),
        Init::Fill { .. } => Sc::Int,
        Init::Expr(e) => match &e.kind {
            ExprKind::Str(s) if s.len() == 1 => Sc::Char,
            ExprKind::Bool(_) => Sc::Bool,
            ExprKind::Bits(_) => Sc::Bits(0),
            _ => Sc::Int,
        },
    }
}

/// The variable a place starts from: `x`, `x[i]`, `x.f[i].g`.
fn root(e: &Expr) -> Option<&Name> {
    match &e.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Index { base, .. } => Some(base),
        ExprKind::Field { base, .. }
        | ExprKind::Element { base, .. }
        | ExprKind::View { base, .. } => root(base),
        _ => None,
    }
}

/// Does `e` mention the name `norm` anywhere?
fn mentions(e: &Expr, norm: &str) -> bool {
    let init = |i: &Init| match i {
        Init::Expr(e) | Init::Fill { value: e, .. } => mentions(e, norm),
        Init::List { .. } => true,
    };
    match &e.kind {
        ExprKind::Name(n) => n.norm == norm,
        ExprKind::Index { base, indices } => {
            base.norm == norm || indices.iter().any(|i| mentions(i, norm))
        }
        ExprKind::Call { args, .. } => args.iter().any(|a| mentions(a, norm)),
        ExprKind::MethodCall { receiver, args, .. } => {
            mentions(receiver, norm) || args.iter().any(|a| mentions(a, norm))
        }
        ExprKind::Element { base, indices } => {
            mentions(base, norm) || indices.iter().any(|i| mentions(i, norm))
        }
        ExprKind::Field { base, .. }
        | ExprKind::Length { base, .. }
        | ExprKind::Last { length: base } => mentions(base, norm),
        ExprKind::Unary { operand, .. } => mentions(operand, norm),
        ExprKind::IsNull { value, .. }
        | ExprKind::Convert { value, .. }
        | ExprKind::RangeCheck { value, .. } => mentions(value, norm),
        ExprKind::Binary { lhs, rhs, .. } => mentions(lhs, norm) || mentions(rhs, norm),
        ExprKind::RecordLit { fields, .. } => fields.iter().any(|f| init(&f.init)),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            mentions(base, norm)
                || mentions(start, norm)
                || length.as_ref().is_some_and(|l| mentions(l, norm))
                || rest.iter().any(|p| {
                    mentions(&p.start, norm) || p.count().is_some_and(|l| mentions(l, norm))
                })
        }
        _ => false,
    }
}

/// Does `e` read `ctx.restarts()` (`ctx` lowercased)?
fn expr_uses_restarts(e: &Expr, ctx: &str) -> bool {
    let any = |es: &[Expr]| es.iter().any(|e| expr_uses_restarts(e, ctx));
    let init = |i: &Init| init_uses_restarts(i, ctx);
    match &e.kind {
        ExprKind::Restarts(n) => n.norm == ctx,
        ExprKind::Int(_)
        | ExprKind::Bits(_)
        | ExprKind::Bool(_)
        | ExprKind::Decimal(_)
        | ExprKind::Str(_)
        | ExprKind::Name(_)
        | ExprKind::Null
        | ExprKind::First => false,
        ExprKind::Index { indices, .. } => any(indices),
        ExprKind::Call { args, .. } => any(args),
        ExprKind::Length { base, .. }
        | ExprKind::Field { base, .. }
        | ExprKind::Last { length: base } => expr_uses_restarts(base, ctx),
        ExprKind::Unary { operand, .. } => expr_uses_restarts(operand, ctx),
        ExprKind::Binary { lhs, rhs, .. } => {
            expr_uses_restarts(lhs, ctx) || expr_uses_restarts(rhs, ctx)
        }
        ExprKind::Element { base, indices } => expr_uses_restarts(base, ctx) || any(indices),
        ExprKind::MethodCall { receiver, args, .. } => {
            expr_uses_restarts(receiver, ctx) || any(args)
        }
        ExprKind::RecordLit { fields, .. } => fields.iter().any(|f| init(&f.init)),
        ExprKind::IsNull { value, .. }
        | ExprKind::Convert { value, .. }
        | ExprKind::RangeCheck { value, .. } => expr_uses_restarts(value, ctx),
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            expr_uses_restarts(base, ctx)
                || expr_uses_restarts(start, ctx)
                || length.as_ref().is_some_and(|l| expr_uses_restarts(l, ctx))
                || rest.iter().any(|p| {
                    expr_uses_restarts(&p.start, ctx)
                        || p.count().is_some_and(|l| expr_uses_restarts(l, ctx))
                })
        }
    }
}

fn init_uses_restarts(i: &Init, ctx: &str) -> bool {
    match i {
        Init::Expr(e) | Init::Fill { value: e, .. } => expr_uses_restarts(e, ctx),
        Init::List { items, .. } => items.iter().any(|i| init_uses_restarts(i, ctx)),
    }
}

/// Does any statement (at any depth) read `ctx.restarts()`?
fn stmts_use_restarts(stmts: &[Stmt], ctx: &str) -> bool {
    let e = |e: &Expr| expr_uses_restarts(e, ctx);
    let opt = |c: &Option<Expr>| c.as_ref().is_some_and(|c| expr_uses_restarts(c, ctx));
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Decl(d) => {
            d.dims.iter().any(e) || d.init.as_ref().is_some_and(|i| init_uses_restarts(i, ctx))
        }
        StmtKind::Assign { target, value } => e(target) || e(value),
        StmtKind::AssignList { target, init } => e(target) || init_uses_restarts(init, ctx),
        StmtKind::Call(x) | StmtKind::Discard(x) => e(x),
        StmtKind::Return { value, cond } => opt(value) || opt(cond),
        StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => opt(cond),
        StmtKind::Context {
            each,
            arms,
            default,
            ..
        } => {
            each.as_ref().is_some_and(|fe| e(&fe.array))
                || arms
                    .iter()
                    .any(|a| e(&a.cond) || stmts_use_restarts(&a.body.stmts, ctx))
                || default
                    .as_ref()
                    .is_some_and(|d| stmts_use_restarts(&d.stmts, ctx))
        }
        StmtKind::On {
            value, branches, ..
        } => {
            e(value)
                || branches
                    .iter()
                    .any(|b| stmts_use_restarts(&b.body.stmts, ctx))
        }
    })
}

/// Does any statement assign to `norm` (or an element or field of it)?
fn assigns(stmts: &[Stmt], norm: &str) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Assign { target, .. } | StmtKind::AssignList { target, .. } => {
            root(target).is_some_and(|n| n.norm == norm)
        }
        StmtKind::Context { arms, default, .. } => {
            arms.iter().any(|a| assigns(&a.body.stmts, norm))
                || default.as_ref().is_some_and(|d| assigns(&d.stmts, norm))
        }
        StmtKind::On { branches, .. } => branches.iter().any(|b| assigns(&b.body.stmts, norm)),
        _ => false,
    })
}

/// Does any statement call a user procedure (which may change module-level
/// values)? A procedure that gives a result is the whole value of a
/// declaration, an assignment, a `return`, or `null :=` (R37).
fn calls_procedure(stmts: &[Stmt], index: &HashMap<String, usize>, funcs: &[FnEntry]) -> bool {
    let procedure = |e: &Expr| match &e.kind {
        ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => index
            .get(&callee.norm)
            .is_some_and(|&i| funcs[i].ast.is_procedure),
        _ => false,
    };
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Call(e) | StmtKind::Discard(e) => procedure(e),
        StmtKind::Assign { value: e, .. }
        | StmtKind::Return { value: Some(e), .. }
        | StmtKind::Decl(Decl {
            init: Some(Init::Expr(e)),
            ..
        }) => procedure(e),
        StmtKind::Context { arms, default, .. } => {
            arms.iter()
                .any(|a| calls_procedure(&a.body.stmts, index, funcs))
                || default
                    .as_ref()
                    .is_some_and(|d| calls_procedure(&d.stmts, index, funcs))
        }
        StmtKind::On { branches, .. } => branches
            .iter()
            .any(|b| calls_procedure(&b.body.stmts, index, funcs)),
        _ => false,
    })
}
