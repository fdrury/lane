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
//! type error (L1010, L1017) that is decided by types alone, the native
//! program stops at the same point with the same message: the message is
//! computed here by asking the reference semantics (`Interp::binary` and
//! friends) about sample values of the static types.
//!
//! Frame layout (rbp-based, rsp 16-byte aligned inside a function):
//! `[rbp + 16 + 8k]` incoming argument words, `[rbp - n]` locals and
//! temporaries, `[rsp + 8k]` outgoing argument words (at least 32 bytes,
//! which doubles as the shadow space for runtime calls). A scalar argument
//! is one word; an array argument is a pointer plus one word per
//! dimension; a function with an array result takes the destination's
//! address as its last word. Scalar results return in rax.

use std::collections::HashMap;

use super::pe::Image;
use super::runtime::{encode_record, placeholder, Runtime, STACK_BYTES};
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Shift, Symbol, Width};
use crate::ast::*;
use crate::diag::{render_human, Diagnostic};
use crate::interp::{mask, Interp, Value};
use crate::span::Span;

use Reg::*;
use Width::*;

/// Room for Windows (kernel32 and below) on top of the computed stack.
const OS_STACK_BYTES: u64 = 0x4_0000;
/// Largest stack frame or array the back end accepts.
const MAX_OBJECT: u64 = 0x6000_0000;
/// Windows error codes when opening a file, with the text Rust's
/// `std::io::Error` shows for them (as `lane run` reports them).
const OS_ERRORS: &[(i32, &str)] = &[
    (2, "The system cannot find the file specified."),
    (3, "The system cannot find the path specified."),
    (5, "Access is denied."),
    (
        32,
        "The process cannot access the file because it is being used by another process.",
    ),
    (
        123,
        "The filename, directory name, or volume label syntax is incorrect.",
    ),
];

// ---------------------------------------------------------------------------
// Static types
// ---------------------------------------------------------------------------

/// A scalar's machine type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}

impl Sc {
    /// Bytes per array element.
    fn size(self) -> u32 {
        match self {
            Sc::Int | Sc::Bits(0) => 8,
            Sc::Char | Sc::Bool => 1,
            Sc::Bits(w) => w as u32 / 8,
        }
    }

    /// A value of this type, for asking the reference semantics.
    fn sample(self, lit: Option<u64>) -> Value {
        match self {
            Sc::Int => Value::Int(1),
            Sc::Char => Value::Char(b'a'),
            Sc::Bool => Value::Bool(true),
            Sc::Bits(width) => Value::Bits {
                value: lit.unwrap_or(0),
                width,
            },
        }
    }

    fn of(v: &Value) -> Option<Sc> {
        match v {
            Value::Int(_) => Some(Sc::Int),
            Value::Char(_) => Some(Sc::Char),
            Value::Bool(_) => Some(Sc::Bool),
            Value::Bits { width, .. } => Some(Sc::Bits(*width)),
            Value::Array(_) | Value::Null | Value::Choice { .. } | Value::Record(_) => None,
        }
    }

    fn kind(self) -> &'static str {
        self.sample(None).kind()
    }

    fn describe(self) -> String {
        match self {
            Sc::Bits(0) => "bit-pattern literal".into(),
            Sc::Bits(w) => format!("bits{w} pattern"),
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
        }
    }
}

/// What a name says about its value's type.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Implied {
    Sc(Sc),
    Text,
}

fn implied(name: &Name) -> CR<Option<Implied>> {
    let Some((_, unit)) = name.norm.rsplit_once("__") else {
        return Ok(None);
    };
    Ok(Some(match unit {
        "flag" => Implied::Sc(Sc::Bool),
        "character" => Implied::Sc(Sc::Char),
        "text" => Implied::Text,
        "bits8" => Implied::Sc(Sc::Bits(8)),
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

/// The type of a parameter, from its name. Names that say nothing are
/// whole numbers.
fn param_ty(p: &Param) -> CR<Ty> {
    let elem = match implied(&p.name)? {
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
}

impl ArrRef {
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

#[derive(Clone, Debug)]
enum Var {
    Scalar(Sc, Loc),
    Array(ArrRef),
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
    /// The VM would stop here with this error whenever it gets here, so
    /// the native program does too.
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

fn trap(code: &'static str, span: Span, msg: impl Into<String>) -> CErr {
    CErr::Trap(Diagnostic::error(code, span, msg))
}

/// Turn a trap into `Some(diagnostic)` for the caller to emit.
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
}

struct Ctx {
    name: String,
    restart: Label,
    end: Label,
    counter: Loc,
}

/// A register move before calling a failure routine.
#[derive(Clone, Copy)]
enum Pre {
    Load(Reg, Loc),
    Mov(Reg, Reg),
}

struct Stub {
    label: Label,
    record: Symbol,
    routine: Label,
    pre: Vec<Pre>,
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
    result_slot: Option<Loc>,
    /// Slot holding the destination address of an array result.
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
}

struct Cg<'p> {
    a: Asm,
    img: Image,
    rt: Runtime,
    file: String,
    source: String,
    funcs: Vec<FnEntry<'p>>,
    fn_index: HashMap<String, usize>,
    globals: HashMap<String, VarInfo>,
    f: FnState<'p>,
    records: HashMap<Vec<u8>, Symbol>,
    strings: HashMap<Vec<u8>, Symbol>,
    /// Module-level initialization always stops with an error.
    init_traps: bool,
}

/// A compiled program.
pub struct Output {
    pub exe: Vec<u8>,
    pub stack_bytes: u64,
    pub code_bytes: usize,
    pub functions: usize,
}

/// Compile `program` into a Windows x86-64 executable that starts at the
/// procedure `entry`. `file` and `source` are used for error messages,
/// which the executable prints exactly as `lane run` would.
/// Records, choices, nullable values, `on`, and methods (R79-R85) run on
/// `lane run` but are not compiled natively yet: reject any program that
/// uses them, at its first use, with L0701.
fn reject_unsupported(program: &Program) -> Result<(), Diagnostic> {
    let mut types = std::collections::HashSet::new();
    let mut members = std::collections::HashSet::new();
    for item in &program.items {
        match item {
            Item::Record(r) => {
                types.insert(r.name.norm.clone());
            }
            Item::Choice(c) => {
                types.insert(c.name.norm.clone());
                members.extend(c.members.iter().map(|m| m.norm.clone()));
            }
            _ => {}
        }
    }
    let fail = |span: Span, what: &str| {
        Err(Diagnostic::error(
            "L0701",
            span,
            format!("{what} not supported natively yet"),
        )
        .with_help("`lane run` runs this program; the native back end doesn't compile records, choices, nullable values, `on`, or methods yet"))
    };
    let name = |n: &Name| -> Result<(), Diagnostic> {
        let Some(unit) = crate::names::unit(&n.norm) else {
            return Ok(());
        };
        if types.contains(unit) {
            return fail(
                n.span,
                &format!("`{}` holds a record or choice, which is", n.text),
            );
        }
        if crate::names::nullable_base(unit).is_some() {
            return fail(n.span, &format!("`{}` is nullable, which is", n.text));
        }
        Ok(())
    };
    fn expr(
        e: &Expr,
        name: &dyn Fn(&Name) -> Result<(), Diagnostic>,
        members: &std::collections::HashSet<String>,
        fail: &dyn Fn(Span, &str) -> Result<(), Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let go = |e: &Expr| expr(e, name, members, fail);
        match &e.kind {
            ExprKind::Null => fail(e.span, "`null` is"),
            ExprKind::Field { .. } | ExprKind::Element { .. } => fail(e.span, "record fields are"),
            ExprKind::MethodCall { .. } => fail(e.span, "method calls (`x.f(...)`) are"),
            ExprKind::RecordLit { .. } => fail(e.span, "records are"),
            ExprKind::IsNull { .. } => fail(e.span, "`is null` is"),
            ExprKind::Otherwise { .. } => fail(e.span, "`otherwise` is"),
            ExprKind::Name(n) if members.contains(&n.norm) => fail(e.span, "choices are"),
            ExprKind::Name(n) => name(n),
            ExprKind::Index { base, indices } => {
                name(base)?;
                indices.iter().try_for_each(go)
            }
            ExprKind::Call { args, .. } => args.iter().try_for_each(go),
            ExprKind::Length { base, .. } => go(base),
            ExprKind::Unary { operand, .. } => go(operand),
            ExprKind::Binary { lhs, rhs, .. } => {
                go(lhs)?;
                go(rhs)
            }
            ExprKind::Int(_)
            | ExprKind::Bits(_)
            | ExprKind::Bool(_)
            | ExprKind::Decimal(_)
            | ExprKind::Str(_)
            | ExprKind::Restarts(_) => Ok(()),
        }
    }
    fn init(i: &Init, go: &dyn Fn(&Expr) -> Result<(), Diagnostic>) -> Result<(), Diagnostic> {
        match i {
            Init::Expr(e) => go(e),
            Init::Fill { value, .. } => go(value),
            Init::List { items, .. } => items.iter().try_for_each(|i| init(i, go)),
        }
    }
    fn block(
        b: &Block,
        go: &dyn Fn(&Expr) -> Result<(), Diagnostic>,
        name: &dyn Fn(&Name) -> Result<(), Diagnostic>,
        fail: &dyn Fn(Span, &str) -> Result<(), Diagnostic>,
    ) -> Result<(), Diagnostic> {
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Decl(d) => {
                    name(&d.name)?;
                    init(&d.init, go)?;
                }
                StmtKind::Assign { target, value } => {
                    go(target)?;
                    go(value)?;
                }
                StmtKind::Call(e) => go(e)?,
                StmtKind::Return(v) => {
                    if let Some(v) = v {
                        go(v)?;
                    }
                }
                StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                    if let Some(c) = cond {
                        go(c)?;
                    }
                }
                StmtKind::Context {
                    each,
                    arms,
                    default,
                    ..
                } => {
                    if let Some(fe) = each {
                        name(&fe.item)?;
                        go(&fe.array)?;
                    }
                    for a in arms {
                        go(&a.cond)?;
                        block(&a.body, go, name, fail)?;
                    }
                    if let Some(d) = default {
                        block(d, go, name, fail)?;
                    }
                }
                StmtKind::On { .. } => return fail(s.span, "`on` is"),
                StmtKind::Update { .. } => return fail(s.span, "method calls (`x.f(...);`) are"),
                StmtKind::Discard(_) => return fail(s.span, "`null := ...` is"),
            }
        }
        Ok(())
    }
    let go = |e: &Expr| expr(e, &name, &members, &fail);
    for item in &program.items {
        match item {
            Item::Decl(d) => {
                name(&d.name)?;
                init(&d.init, &go)?;
            }
            Item::Function(f) => {
                if f.result.is_some() {
                    name(&f.name)?;
                }
                for p in &f.params {
                    name(&p.name)?;
                }
                for c in f.requires.iter().chain(&f.ensures) {
                    go(c)?;
                }
                block(&f.body, &go, &name, &fail)?;
            }
            Item::Record(_) | Item::Choice(_) => {}
        }
    }
    Ok(())
}

pub fn build(
    program: &Program,
    entry: &str,
    file: &str,
    source: &str,
) -> Result<Output, Diagnostic> {
    reject_unsupported(program)?;
    let mut a = Asm::new();
    let mut img = Image::new();
    let rt = Runtime::emit(&mut a, &mut img);
    let mut cg = Cg {
        a,
        img,
        rt,
        file: file.to_string(),
        source: source.to_string(),
        funcs: Vec::new(),
        fn_index: HashMap::new(),
        globals: HashMap::new(),
        f: FnState::default(),
        records: HashMap::new(),
        strings: HashMap::new(),
        init_traps: false,
    };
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
            });
        }
    }
    let norm = entry.to_ascii_lowercase();
    let Some(&entry_index) = cg.fn_index.get(&norm) else {
        return Err(Diagnostic::error(
            "L0623",
            Span::default(),
            format!("no procedure `{entry}` to start at"),
        ));
    };
    let ef = cg.funcs[entry_index].ast;
    if ef.result.is_some() || !ef.params.is_empty() {
        return Err(Diagnostic::error(
            "L0623",
            ef.name.span,
            format!("the entry point must be `procedure {entry}(void)`"),
        ));
    }
    let unwrap = |r: CR<()>| match r {
        Ok(()) => Ok(()),
        Err(CErr::Compile(d)) | Err(CErr::Trap(d)) => Err(d),
    };
    let init = cg.a.new_label();
    unwrap(cg.compile_init(program, init))?;
    let init_stack = cg.f.callee_stack;
    let entry_label = if cg.init_traps {
        // Initialization always stops with an error: the entry procedure
        // is never reached.
        let l = cg.a.new_label();
        cg.a.bind(l);
        cg.a.int3();
        l
    } else {
        unwrap(cg.ensure_fn(entry_index, false))?;
        cg.funcs[entry_index].label
    };
    let entry_stack = cg.funcs[entry_index].stack;
    let start = cg.rt.emit_start(&mut cg.a, init, entry_label);
    let lane_stack = init_stack.max(entry_stack) + 0x30;
    let stack = (lane_stack + STACK_BYTES + OS_STACK_BYTES).div_ceil(0x1_0000) * 0x1_0000;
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
    let exe = cg.img.write(&code, entry_offset).map_err(|e| {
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
    })
}

impl<'p> Cg<'p> {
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
        let text = render_human(d, &self.file, &self.source);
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
            for p in s.pre {
                match p {
                    Pre::Load(r, loc) => self.a.load(W64, r, loc.mem(0)),
                    Pre::Mov(d, s) => self.a.mov_rr(W64, d, s),
                }
            }
            self.a.lea(Rcx, Mem::Symbol(s.record, 0));
            self.a.call(s.routine);
            self.a.int3();
        }
    }

    /// Stop here with a fixed error.
    fn emit_trap(&mut self, d: &Diagnostic) {
        let record = self.record(d);
        self.a.lea(Rcx, Mem::Symbol(record, 0));
        self.a.call(self.rt.fail);
        self.a.int3();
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
                    self.a.jmp(skip);
                }
                let saved = std::mem::take(&mut self.f);
                let r = self.compile_fn(idx);
                self.f = saved;
                self.a.bind(skip);
                r
            }
        }
    }

    fn prologue(&mut self) -> usize {
        self.a.push(Rbp);
        self.a.mov_rr(W64, Rbp, Rsp);
        self.a.sub_rsp_imm32(0)
    }

    fn epilogue(&mut self) {
        self.a.mov_rr(W64, Rsp, Rbp);
        self.a.pop(Rbp);
        self.a.ret();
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
            params.push(param_ty(p)?);
        }
        self.funcs[idx].params = params.clone();
        self.f = FnState {
            name: f.name.text.clone(),
            scopes: vec![HashMap::new()],
            ensures: &f.ensures,
            result_name: f.result.as_ref().map(|r| r.norm.clone()),
            ..FnState::default()
        };
        self.a.bind(self.funcs[idx].label);
        let patch = self.prologue();
        let mut word = 0i32;
        for (p, ty) in f.params.iter().zip(&params) {
            let at = |w: i32| Loc::Frame(16 + 8 * w);
            let var = match ty {
                Ty::S(s) => {
                    word += 1;
                    Var::Scalar(*s, at(word - 1))
                }
                Ty::A(e, dims) => {
                    let base = ABase::Via(at(word));
                    let dims = (0..dims.len())
                        .map(|k| DimV::At(at(word + 1 + k as i32)))
                        .collect();
                    word += 1 + params_dims(ty) as i32;
                    Var::Array(ArrRef {
                        base,
                        elem: *e,
                        dims,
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
            self.a.load(W64, Rax, Mem::Symbol(self.rt.call_line, 0));
            self.a.store(W64, slot.mem(0), Rax);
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
            let d = Diagnostic::error(
                "L0504",
                f.body.close,
                format!("`{}` ended without `return`", f.name.text),
            );
            self.emit_trap(&d);
        }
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
        self.a.bind(label);
        let patch = self.prologue();
        for item in &program.items {
            if let Item::Decl(d) = item {
                match self.decl(d) {
                    Ok(()) => {}
                    Err(CErr::Trap(d)) => {
                        self.emit_trap(&d);
                        self.init_traps = true;
                        break;
                    }
                    Err(e) => return Err(e),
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
                // Everything after this statement is unreachable.
                self.emit_trap(&d);
                return Ok(());
            }
        }
        Ok(())
    }

    fn stmt(&mut self, s: &'p Stmt) -> CR<()> {
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => self.assign(target, value),
            StmtKind::Call(e) => {
                let ExprKind::Call { callee, args } = &e.kind else {
                    return Err(unsupported(e.span, "expected a call"));
                };
                if callee.norm == "print" {
                    return self.print(&args[0]);
                }
                match self.fn_index.get(&callee.norm) {
                    Some(&idx) => {
                        self.call_user(idx, args, e.span, None)?;
                        Ok(())
                    }
                    None => Err(unsupported(
                        e.span,
                        format!("`{}` can't be used as a statement", callee.text),
                    )),
                }
            }
            StmtKind::Return(v) => self.ret(v.as_ref(), s.span),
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
            // Rejected before compiling (`reject_unsupported`).
            StmtKind::On { .. } | StmtKind::Update { .. } | StmtKind::Discard(_) => {
                Err(unsupported(
                    s.span,
                    "records, choices, and nullable values are not supported natively yet",
                ))
            }
        }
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
        let counter = self.temp();
        let array = match (each, default) {
            (Some(fe), Some(body)) => Some(self.foreach_array(&fe.array, body)?),
            _ => None,
        };
        self.a.store_imm(W64, counter.mem(0), 0);
        let (top, restart, end) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.jmp(top);
        self.a.bind(restart);
        self.a.load(W64, Rax, counter.mem(0));
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.store(W64, counter.mem(0), Rax);
        self.a.bind(top);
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
        counter: Loc,
        each: Option<&'p ForEach>,
        array: Option<ArrRef>,
        arms: &'p [Branch],
        default: Option<&'p Block>,
        end: Label,
    ) -> CR<()> {
        if let (Some(fe), Some(arr), Some(body)) = (each, array, default) {
            // R76: stop when the items run out; otherwise bind the item.
            self.a.load(W64, Rcx, counter.mem(0));
            self.dim(Rdx, arr.dims[0]);
            self.a.cmp_rr(W64, Rcx, Rdx);
            self.a.jcc(Cond::Ge, end);
            let rest = arr.dims[1..].to_vec();
            self.stride(R10, &rest, arr.elem);
            self.a.imul_rr(W64, Rcx, R10);
            self.addr_of(Rax, arr.base);
            self.a.alu_rr(Alu::Add, W64, Rax, Rcx);
            let slot = self.temp();
            let var = if rest.is_empty() {
                self.load_elem(Rax, arr.elem, Mem::Base(Rax, 0));
                self.a.store(W64, slot.mem(0), Rax);
                Var::Scalar(arr.elem, slot)
            } else {
                self.a.store(W64, slot.mem(0), Rax);
                Var::Array(ArrRef {
                    base: ABase::Via(slot),
                    elem: arr.elem,
                    dims: rest,
                })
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
            self.a.jmp(end);
            return Ok(());
        }
        for arm in arms {
            let r = self.cond(&arm.cond, arm.cond.span);
            if let Some(d) = trapped(r)? {
                // This arm's condition always stops the program, so later
                // arms are never reached.
                self.emit_trap(&d);
                return Ok(());
            }
            let next = self.a.new_label();
            self.a.test_rr(W32, Rax, Rax);
            self.a.jcc(Cond::E, next);
            self.block(&arm.body)?;
            self.a.jmp(end);
            self.a.bind(next);
        }
        if let Some(d) = default {
            self.block(d)?;
        }
        Ok(())
    }

    /// The array a for-each walks. The VM walks a copy; a copy is made
    /// only when the body could change the original.
    fn foreach_array(&mut self, e: &'p Expr, body: &Block) -> CR<ArrRef> {
        if !self.is_array(e)? {
            let v = self.expr(e)?;
            return Err(trap(
                "L1010",
                e.span,
                format!("`for ... in` needs an array, found a {}", v.sc.kind()),
            ));
        }
        let r = self.arr(e)?;
        let base = match &e.kind {
            ExprKind::Name(n) => Some(n),
            ExprKind::Index { base, .. } => Some(base),
            _ => None,
        };
        let Some(base) = base else { return Ok(r) };
        let info = self.var(base)?;
        let changes = !info.read_only
            && (assigns(&body.stmts, &base.norm)
                || (info.global && calls_procedure(&body.stmts, &self.fn_index, &self.funcs)));
        if !changes {
            return Ok(r);
        }
        let Some(dims) = r.fixed_dims() else {
            return Ok(r);
        };
        let copy = self.temp_array(r.elem, &dims, e.span)?;
        self.copy_array(&r, &copy, e.span, StoreMode::Declare)?;
        Ok(copy)
    }

    fn print(&mut self, arg: &'p Expr) -> CR<()> {
        if self.is_array(arg)? {
            let r = self.arr(arg)?;
            self.display_array(&r);
        } else {
            let v = self.expr(arg)?;
            self.display_scalar(v.sc);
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
        }
    }

    /// Print an array as the VM displays it: text (trimmed) for a row of
    /// characters, `{a, b}` otherwise.
    fn display_array(&mut self, r: &ArrRef) {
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
            return;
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
        self.stride(Rcx, &rest, r.elem);
        self.a.load(W64, Rax, i.mem(0));
        self.a.imul_rr(W64, Rax, Rcx);
        self.a.alu_rm(Alu::Add, W64, Rax, p.mem(0));
        if rest.is_empty() {
            self.load_elem(Rax, r.elem, Mem::Base(Rax, 0));
            self.display_scalar(r.elem);
        } else {
            let q = self.temp();
            self.a.store(W64, q.mem(0), Rax);
            let row = ArrRef {
                base: ABase::Via(q),
                elem: r.elem,
                dims: rest,
            };
            self.display_array(&row);
        }
        self.a.load(W64, Rax, i.mem(0));
        self.a.alu_ri(Alu::Add, W64, Rax, 1);
        self.a.store(W64, i.mem(0), Rax);
        self.a.jmp(top);
        self.a.bind(done);
        self.out_static(b"}");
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
        if self.is_array(e)? {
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
            };
            if let ExprKind::Call { callee, args } = &e.kind {
                if let Some(&idx) = self.fn_index.get(&callee.norm) {
                    // The callee writes straight into our own result.
                    self.call_user(idx, args, e.span, Some(dest))?;
                    self.epilogue();
                    return Ok(());
                }
            }
            let src = self.arr(e)?;
            self.copy_array(&src, &dest, span, StoreMode::Declare)?;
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

    fn const_dim(&self, e: &Expr) -> CR<u64> {
        let v = match &e.kind {
            ExprKind::Int(s) => s.parse::<i128>().ok(),
            ExprKind::Name(n) => self.lookup(&n.norm).and_then(|v| v.konst),
            _ => None,
        };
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
    fn decl_elem(&self, d: &Decl, value: Sc) -> CR<Sc> {
        let want = match implied(&d.name)? {
            Some(Implied::Sc(s)) => s,
            Some(Implied::Text) => Sc::Char,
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

    fn decl(&mut self, d: &'p Decl) -> CR<()> {
        let konst = match (&d.init, d.is_const) {
            (
                Init::Expr(Expr {
                    kind: ExprKind::Int(s),
                    ..
                }),
                true,
            ) => s.parse::<i128>().ok(),
            _ => None,
        };
        let global = self.f.is_init;
        if d.dims.is_empty() {
            let Init::Expr(e) = &d.init else {
                return Err(unsupported(
                    d.span,
                    "only arrays take `{ ... }` initializers",
                ));
            };
            if self.is_array(e)? {
                return Err(unsupported(
                    e.span,
                    "a single value can't start as an array",
                ));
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
        let r = match &d.init {
            Init::Fill { value, .. } => {
                if self.is_array(value)? {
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
                let elem = match implied(&d.name)? {
                    Some(Implied::Sc(s)) => s,
                    Some(Implied::Text) => Sc::Char,
                    None => list_elem_guess(&d.init),
                };
                let r = self.alloc_array(elem, &dims, d.span)?;
                let ABase::At(loc) = r.base else {
                    unreachable!()
                };
                let mut index = 0u64;
                self.init_list(d, &d.init, &dims, elem, loc, &mut index)?;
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
        if let Some(Implied::Sc(Sc::Bits(w))) = implied(&d.name)? {
            Interp::size_bits(v.sc.sample(v.lit), w, d.span).map_err(CErr::Trap)?;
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

    fn init_list(
        &mut self,
        d: &Decl,
        init: &'p Init,
        dims: &[u64],
        elem: Sc,
        base: Loc,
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
                    self.init_list(d, item, &dims[1..], elem, base, index)?;
                }
                Ok(())
            }
            Init::Expr(e) if dims.is_empty() => {
                if self.is_array(e)? {
                    return Err(unsupported(e.span, "array items are single values"));
                }
                let v = self.expr(e)?;
                let sc = match elem {
                    Sc::Bits(w) if matches!(implied(&d.name)?, Some(Implied::Sc(Sc::Bits(_)))) => {
                        Interp::size_bits(v.sc.sample(v.lit), w, e.span).map_err(CErr::Trap)?;
                        self.fit_check(v, w, d.span);
                        elem
                    }
                    _ => v.sc,
                };
                if sc != elem {
                    return Err(unsupported(
                        e.span,
                        format!(
                            "every item of `{}` must be a {}, not a {}",
                            d.name.text,
                            elem.describe(),
                            sc.describe()
                        ),
                    ));
                }
                let offset = (*index * elem.size() as u64) as i32;
                self.store_elem(elem, base.mem(offset), Rax);
                *index += 1;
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
                self.read_file_into(&r, &args[0], e.span, d.span, StoreMode::Declare)?;
                return Ok(r);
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
        if let ExprKind::Call { callee, args } = &e.kind {
            if let Some(&idx) = self.fn_index.get(&callee.norm) {
                if src_dims
                    .iter()
                    .zip(&shape)
                    .all(|(s, &n)| *s == Dim::Fixed(n))
                {
                    // Exactly the right shape: the result goes straight in.
                    self.call_user(idx, args, e.span, Some(r.clone()))?;
                    return Ok(r);
                }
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
                }
            }
            ExprKind::Index { base, indices } => {
                let info = self.var(base)?;
                let Var::Array(r) = info.var else {
                    return Err(trap(
                        "L1010",
                        target.span,
                        "indexing something that is not an array",
                    ));
                };
                if indices.len() != r.dims.len() {
                    return Err(unsupported(target.span, "assign to a whole element"));
                }
                let idx = self.indices(indices)?;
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
            _ => Err(unsupported(
                target.span,
                "only a variable or an array element can be assigned",
            )),
        }
    }

    /// The VM's assignment rules for a scalar (`store_into`), with the
    /// value in rax.
    fn store_check(&mut self, target: Sc, v: Val, span: Span) -> CR<()> {
        let mut t = target.sample(None);
        Interp::store_into(&mut t, v.sc.sample(v.lit), span).map_err(CErr::Trap)?;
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
                        self.call_user(idx, args, value.span, Some(dst.clone()))?;
                        return Ok(());
                    }
                }
            }
        }
        if !self.is_array(value)? {
            let v = self.expr(value)?;
            return Err(trap(
                "L1010",
                span,
                format!("cannot store a {} where a array is held", v.sc.kind()),
            ));
        }
        let src = self.arr(value)?;
        self.copy_array(&src, dst, span, StoreMode::Assign)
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
        let is_text = mode == StoreMode::Assign && dst.dims.len() == 1 && dst.elem == Sc::Char;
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
                    return Err(CErr::Trap(d));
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
        };
        let mut d = Diagnostic::error("L1011", span, msg);
        if mode == StoreMode::Assign {
            d = d.with_help("text longer than its array is never truncated silently");
        }
        let fail = self.rt.fail;
        let stub = self.stub(&d, fail, vec![]);
        self.a.mov_rr(W64, Rdx, Rax);
        self.dim(R8, dst.dims[0]);
        self.a.cmp_rr(W64, Rdx, R8);
        match mode {
            StoreMode::Assign => {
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
    /// or rax = -1 and rdx = the Windows error code. The messages are the
    /// ones `lane run` prints (Rust's text for the common error codes).
    fn file_checks(&mut self, p: Loc, n: Loc, call: Span) {
        let path = vec![Pre::Load(Rdx, p), Pre::Load(R8, n)];
        let opened = self.a.new_label();
        self.a.cmp_ri(W64, Rax, -1);
        self.a.jcc(Cond::Ne, opened);
        for (code, text) in OS_ERRORS {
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
        let (p, n) = (self.temp(), self.temp());
        if self.is_array(e)? {
            let r = self.arr(e)?;
            if r.elem != Sc::Char || r.dims.len() != 1 {
                return Err(unsupported(e.span, "a file path is text"));
            }
            self.addr_of(Rcx, r.base);
            self.a.store(W64, p.mem(0), Rcx);
            self.dim(Rdx, r.dims[0]);
            self.a.call(self.rt.text_size);
            self.a.store(W64, n.mem(0), Rax);
        } else {
            let v = self.expr(e)?;
            if v.sc != Sc::Char {
                return Err(unsupported(e.span, "a file path is text"));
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

    /// Evaluate indices into slots (all of them first, as the VM does).
    fn indices(&mut self, indices: &'p [Expr]) -> CR<Vec<Loc>> {
        let mut out = Vec::new();
        for i in indices {
            if self.is_array(i)? {
                self.arr(i)?;
                return Err(trap("L1010", i.span, "expected a number, found a array"));
            }
            let v = self.expr(i)?;
            if v.sc != Sc::Int {
                return Err(trap(
                    "L1010",
                    i.span,
                    format!("expected a number, found a {}", v.sc.kind()),
                ));
            }
            let t = self.temp();
            self.a.store(W64, t.mem(0), Rax);
            out.push(t);
        }
        Ok(out)
    }

    /// rax = address of `r[idx...]`, checking each index (L1001).
    fn index_addr(&mut self, r: &ArrRef, idx: &[Loc], span: Span) {
        let msg = format!("index {} is outside 0..{}", ph('d', 0), ph('d', 1));
        let d = Diagnostic::error("L1001", span, msg);
        let routine = self.rt.fail_bounds;
        let stub = self.stub(&d, routine, vec![]);
        for (k, loc) in idx.iter().enumerate() {
            self.a.load(W64, Rdx, loc.mem(0));
            self.dim(R8, r.dims[k]);
            self.a.cmp_rr(W64, Rdx, R8);
            self.a.jcc(Cond::Ae, stub);
            if k == 0 {
                self.a.mov_rr(W64, R10, Rdx);
            } else {
                self.a.imul_rr(W64, R10, R8);
                self.a.alu_rr(Alu::Add, W64, R10, Rdx);
            }
        }
        let rest = r.dims[idx.len()..].to_vec();
        self.stride(Rcx, &rest, r.elem);
        self.a.imul_rr(W64, R10, Rcx);
        self.addr_of(Rax, r.base);
        self.a.alu_rr(Alu::Add, W64, Rax, R10);
    }

    /// Is this expression an array value?
    fn is_array(&mut self, e: &Expr) -> CR<bool> {
        Ok(match &e.kind {
            ExprKind::Name(n) => {
                matches!(self.lookup(&n.norm).map(|v| &v.var), Some(Var::Array(_)))
            }
            ExprKind::Index { base, indices } => match self.lookup(&base.norm).map(|v| &v.var) {
                Some(Var::Array(r)) => indices.len() < r.dims.len(),
                _ => false,
            },
            ExprKind::Str(s) => s.len() != 1,
            ExprKind::Call { callee, .. } => {
                if callee.norm == "read_file" {
                    true
                } else if let Some(&idx) = self.fn_index.get(&callee.norm) {
                    self.ensure_fn(idx, true)?;
                    matches!(self.funcs[idx].result, Some(Ty::A(..)))
                } else {
                    false
                }
            }
            _ => false,
        })
    }

    /// The static type of an array expression, without evaluating it.
    fn array_ty(&mut self, e: &Expr) -> CR<Ty> {
        match &e.kind {
            ExprKind::Name(n) => match self.var(n)?.var {
                Var::Array(r) => Ok(r.ty()),
                Var::Scalar(..) => Err(unsupported(e.span, "not an array")),
            },
            ExprKind::Index { base, indices } => match self.var(base)?.var {
                Var::Array(r) => {
                    let Ty::A(elem, dims) = r.ty() else {
                        unreachable!()
                    };
                    Ok(Ty::A(elem, dims[indices.len()..].to_vec()))
                }
                Var::Scalar(..) => Err(unsupported(e.span, "not an array")),
            },
            ExprKind::Str(s) => Ok(Ty::A(Sc::Char, vec![Dim::Fixed(s.len() as u64)])),
            ExprKind::Call { callee, .. } => match self.fn_index.get(&callee.norm) {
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
            },
            _ => Err(unsupported(e.span, "not an array")),
        }
    }

    /// Evaluate an array expression to a reference.
    fn arr(&mut self, e: &'p Expr) -> CR<ArrRef> {
        match &e.kind {
            ExprKind::Name(n) => match self.var(n)?.var {
                Var::Array(r) => Ok(r),
                Var::Scalar(..) => Err(unsupported(e.span, "not an array")),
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
                Ok(ArrRef {
                    base: ABase::Via(slot),
                    elem: r.elem,
                    dims: r.dims[indices.len()..].to_vec(),
                })
            }
            ExprKind::Str(s) => {
                let sym = self.string(s.as_bytes());
                Ok(ArrRef {
                    base: ABase::At(Loc::Sym(sym, 0)),
                    elem: Sc::Char,
                    dims: vec![DimV::K(s.len() as u64)],
                })
            }
            ExprKind::Call { callee, args } => match self.fn_index.get(&callee.norm) {
                Some(&idx) => match self.call_user(idx, args, e.span, None)? {
                    Some(Called::Array(r)) => Ok(r),
                    _ => Err(unsupported(e.span, "not an array")),
                },
                None => Err(unsupported(
                    e.span,
                    "`read_file` can only be assigned to a character array natively",
                )),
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
                    return Err(CErr::Trap(d));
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

    // ----- calls -------------------------------------------------------------

    /// Call a user function or procedure. Arguments are evaluated left to
    /// right into slots, then copied to the outgoing area. Arrays are passed
    /// by reference (pointer and lengths); they are read-only in the callee.
    fn call_user(
        &mut self,
        idx: usize,
        args: &'p [Expr],
        span: Span,
        dest: Option<ArrRef>,
    ) -> CR<Option<Called>> {
        self.ensure_fn(idx, true)?;
        let params = self.funcs[idx].params.clone();
        let result = self.funcs[idx].result.clone();
        let is_procedure = self.funcs[idx].ast.result.is_none();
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
        for (k, (arg, pty)) in args.iter().zip(&params).enumerate() {
            match pty {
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
                Ty::A(pe, pdims) => {
                    if !self.is_array(arg)? {
                        return Err(unsupported(
                            arg.span,
                            format!("argument {} of `{fname}` must be an array", k + 1),
                        ));
                    }
                    let mut r = self.arr(arg)?;
                    if r.elem != *pe || r.dims.len() != pdims.len() {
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
                            self.copy_array(&r, &copy, arg.span, StoreMode::Declare)?;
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
                }
            }
        }
        let mut out = None;
        if let Some(Ty::A(elem, dims)) = &result {
            let dest = match dest {
                Some(d) => d,
                None => {
                    let fixed: Vec<u64> = dims
                        .iter()
                        .map(|d| match d {
                            Dim::Fixed(n) => *n,
                            Dim::Dynamic => 0,
                        })
                        .collect();
                    self.temp_array(*elem, &fixed, span)?
                }
            };
            let t = self.temp();
            self.addr_of(Rax, dest.base);
            self.a.store(W64, t.mem(0), Rax);
            words.push(Word::Slot(t));
            out = Some(Called::Array(dest));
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
            self.a
                .store_imm(W64, Mem::Symbol(self.rt.call_line, 0), span.line as i32);
        }
        self.a.call(self.funcs[idx].label);
        self.f.callee_stack = self.f.callee_stack.max(self.funcs[idx].stack);
        if let Some(Ty::S(s)) = result {
            out = Some(Called::Scalar(s));
        }
        Ok(out)
    }

    fn arg_is_global(&self, arg: &Expr) -> bool {
        let base = match &arg.kind {
            ExprKind::Name(n) => n,
            ExprKind::Index { base, .. } => base,
            _ => return false,
        };
        self.lookup(&base.norm).is_some_and(|v| v.global)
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
            ExprKind::Name(n) => match self.var(n)?.var {
                Var::Scalar(sc, loc) => {
                    self.a.load(W64, Rax, loc.mem(0));
                    Ok(Val::of(sc))
                }
                Var::Array(_) => Err(unsupported(e.span, "an array can't be used here")),
            },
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
                self.load_elem(Rax, r.elem, Mem::Base(Rax, 0));
                Ok(Val::of(r.elem))
            }
            ExprKind::Call { callee, args } => self.call_expr(callee, args, e.span),
            ExprKind::Restarts(ctx) => {
                let counter = self
                    .f
                    .contexts
                    .iter()
                    .rev()
                    .find(|c| c.name == ctx.norm)
                    .map(|c| c.counter)
                    .ok_or_else(|| unsupported(ctx.span, "not an enclosing context"))?;
                self.a.load(W64, Rax, counter.mem(0));
                Ok(Val::of(Sc::Int))
            }
            ExprKind::Length { base, used } => self.length(base, *used, e.span),
            ExprKind::Unary { op, operand } => self.unary(*op, operand, e.span),
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs, e.span),
            ExprKind::Str(_) => Err(unsupported(e.span, "text can't be used here")),
            // Rejected before compiling (`reject_unsupported`).
            ExprKind::Null
            | ExprKind::Field { .. }
            | ExprKind::Element { .. }
            | ExprKind::MethodCall { .. }
            | ExprKind::RecordLit { .. }
            | ExprKind::IsNull { .. }
            | ExprKind::Otherwise { .. } => Err(unsupported(
                e.span,
                "records, choices, and nullable values are not supported natively yet",
            )),
        }
    }

    fn length(&mut self, base: &'p Expr, used: bool, span: Span) -> CR<Val> {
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
                let stub = self.fail_stub("L1009", span, "arithmetic overflow", vec![]);
                self.a.neg(W64, Rax);
                self.a.jcc(Cond::O, stub);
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
                    Value::Array(vec![]),
                    Value::Array(vec![]),
                    span,
                ));
            }
            let r = self.expr(rhs)?;
            return Err(self.sample_error(op, Value::Array(vec![]), r.sc.sample(r.lit), span));
        }
        let l = self.expr(lhs)?;
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        self.binary_rest(op, Some((l, t)), rhs, span)
    }

    /// The error the VM reports for `op` on these values.
    fn sample_error(&self, op: BinOp, l: Value, r: Value, span: Span) -> CErr {
        let e = if matches!(op, BinOp::And | BinOp::Or) {
            Interp::bits_op(op, l, r, span)
        } else {
            Interp::binary(op, l, r, span)
        };
        match e {
            Err(d) => CErr::Trap(d),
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
            return Err(self.sample_error(op, l.sc.sample(l.lit), Value::Array(vec![]), span));
        }
        let r = self.expr(rhs)?;
        let (ls, rs) = (l.sc.sample(l.lit), r.sc.sample(r.lit));
        let result = if matches!(op, BinOp::And | BinOp::Or) {
            Interp::bits_op(op, ls, rs, span)
        } else {
            Interp::binary(op, ls, rs, span)
        };
        let result = result.map_err(CErr::Trap)?;
        let rsc = Sc::of(&result).ok_or_else(|| unsupported(span, "unexpected array result"))?;
        self.a.mov_rr(W64, Rcx, Rax);
        self.a.load(W64, Rax, t.mem(0));
        match (l.sc, r.sc) {
            (Sc::Int, Sc::Int) => self.int_op(op, span),
            (Sc::Char, Sc::Char) | (Sc::Bool, Sc::Bool) => self.compare(op, false),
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

    /// rax = rax `op` rcx on whole numbers, stopping on overflow (L1009) and
    /// division by zero (L1002).
    fn int_op(&mut self, op: BinOp, span: Span) {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let stub = self.fail_stub("L1009", span, "arithmetic overflow", vec![]);
                match op {
                    BinOp::Add => self.a.alu_rr(Alu::Add, W64, Rax, Rcx),
                    BinOp::Sub => self.a.alu_rr(Alu::Sub, W64, Rax, Rcx),
                    _ => self.a.imul_rr(W64, Rax, Rcx),
                }
                self.a.jcc(Cond::O, stub);
            }
            BinOp::Div => {
                let zero = self.fail_stub("L1002", span, "division by zero", vec![]);
                let overflow = self.fail_stub("L1009", span, "arithmetic overflow", vec![]);
                let ok = self.a.new_label();
                self.a.test_rr(W64, Rcx, Rcx);
                self.a.jcc(Cond::E, zero);
                self.a.cmp_ri(W64, Rcx, -1);
                self.a.jcc(Cond::Ne, ok);
                self.imm(Rdx, i64::MIN);
                self.a.cmp_rr(W64, Rax, Rdx);
                self.a.jcc(Cond::E, overflow);
                self.a.bind(ok);
                self.a.cqo();
                self.a.idiv(W64, Rcx);
            }
            BinOp::Rem | BinOp::Mod => {
                let zero = self.fail_stub("L1002", span, "division by zero", vec![]);
                let (ok, done, same_sign) =
                    (self.a.new_label(), self.a.new_label(), self.a.new_label());
                self.a.test_rr(W64, Rcx, Rcx);
                self.a.jcc(Cond::E, zero);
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

    fn call_expr(&mut self, callee: &Name, args: &'p [Expr], span: Span) -> CR<Val> {
        if let Some(&idx) = self.fn_index.get(&callee.norm) {
            return match self.call_user(idx, args, span, None)? {
                Some(Called::Scalar(s)) => Ok(Val::of(s)),
                Some(Called::Array(_)) => Err(unsupported(span, "an array can't be used here")),
                None => Err(unsupported(
                    span,
                    format!("procedure `{}` has no value", callee.text),
                )),
            };
        }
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
        let vals = self.builtin_args(args)?;
        let expected = |what: &str, a: &Arg| {
            trap(
                "L1010",
                span,
                format!("expected {what}, found a {}", a.kind()),
            )
        };
        match name {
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
                    Arg::A => Value::Array(vec![]),
                };
                Interp::less(&sample(&vals[0]), &sample(&vals[1]), span).map_err(CErr::Trap)?;
                let (Arg::S(a, ta), Arg::S(_, tb)) = (&vals[0], &vals[1]) else {
                    unreachable!("less accepts scalars only")
                };
                let less = if a.sc == Sc::Int { Cond::L } else { Cond::B };
                let keep = self.a.new_label();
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
                a => Err(expected("a bit pattern", a)),
            },
            "absolute_value" => match &vals[0] {
                Arg::S(v, t) if v.sc == Sc::Int => {
                    let t = *t;
                    let stub = self.fail_stub("L1009", span, "overflow", vec![]);
                    let done = self.a.new_label();
                    self.a.load(W64, Rax, t.mem(0));
                    self.a.test_rr(W64, Rax, Rax);
                    self.a.jcc(Cond::Ns, done);
                    self.a.neg(W64, Rax);
                    self.a.jcc(Cond::O, stub);
                    self.a.bind(done);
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

/// What a call produced.
enum Called {
    Scalar(Sc),
    Array(ArrRef),
}

fn params_dims(ty: &Ty) -> usize {
    match ty {
        Ty::S(_) => 0,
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

/// Does `e` mention the name `norm` anywhere?
fn mentions(e: &Expr, norm: &str) -> bool {
    match &e.kind {
        ExprKind::Name(n) => n.norm == norm,
        ExprKind::Index { base, indices } => {
            base.norm == norm || indices.iter().any(|i| mentions(i, norm))
        }
        ExprKind::Call { args, .. } => args.iter().any(|a| mentions(a, norm)),
        ExprKind::Length { base, .. } => mentions(base, norm),
        ExprKind::Unary { operand, .. } => mentions(operand, norm),
        ExprKind::Binary { lhs, rhs, .. } => mentions(lhs, norm) || mentions(rhs, norm),
        _ => false,
    }
}

/// Does any statement assign to `norm` (or an element of it)?
fn assigns(stmts: &[Stmt], norm: &str) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Assign { target, .. } => match &target.kind {
            ExprKind::Name(n) => n.norm == norm,
            ExprKind::Index { base, .. } => base.norm == norm,
            _ => false,
        },
        StmtKind::Context { arms, default, .. } => {
            arms.iter().any(|a| assigns(&a.body.stmts, norm))
                || default.as_ref().is_some_and(|d| assigns(&d.stmts, norm))
        }
        _ => false,
    })
}

/// Does any statement call a user procedure (which may change module-level
/// values)?
fn calls_procedure(stmts: &[Stmt], index: &HashMap<String, usize>, funcs: &[FnEntry]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Call(Expr {
            kind: ExprKind::Call { callee, .. },
            ..
        }) => index
            .get(&callee.norm)
            .is_some_and(|&i| funcs[i].ast.result.is_none()),
        StmtKind::Context { arms, default, .. } => {
            arms.iter()
                .any(|a| calls_procedure(&a.body.stmts, index, funcs))
                || default
                    .as_ref()
                    .is_some_and(|d| calls_procedure(&d.stmts, index, funcs))
        }
        _ => false,
    })
}
