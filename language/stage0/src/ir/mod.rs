//! Lane IR: the one typed, linear intermediate representation that every
//! engine consumes (design notes 13.11, LN-322).
//!
//! `lower.rs` produces it once from the checked, typed tree (`typed.rs`),
//! after every lowering decision; the VM (`vm.rs`) runs it, native code
//! generation (`native/codegen.rs`) compiles it, and Taster
//! (`taster/`) adds its probes to it. `print.rs` writes it out
//! (`lane ir <file> --main <procedure>`).
//!
//! **Form.** A program is one flat list of instructions (`Op`), with a
//! span, a static type and a template ID per instruction, and side tables
//! for what an instruction names (constants, paths, view shapes, label
//! sets, collection kinds, conversions, range checks, text holes,
//! failures). It is **stack code**: every instruction pops a fixed number
//! of values (its operands, pushed by the instructions before it, in
//! order) and pushes at most one, and every value is used exactly once.
//! So the same list is also a list of *triples*: an instruction's
//! operands are the instructions that pushed them, recovered in one pass
//! (`Program::operands`), which is how native code generation selects a
//! template for a whole expression. Every name is a numbered slot; control
//! flow is jumps to instruction numbers.
//!
//! **Decisions recorded.** Each run-time check an instruction carries is
//! a `Site` with its decision: kept, or omitted with the proof (and
//! audited by `--audit-checks`). Statements are recorded as ranges of
//! instructions (`StmtMark`), for listings, coverage and native code.
//!
//! **Templates.** An instruction's template ID is (opcode, machine type)
//! (LN-154): the machine type is that of the value the template works on
//! (`Program::template`).

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::{BinOp, Name, OnLabel, OrderSpec, Rounding};
use crate::builtins::Method;
use crate::collections::Spec;
use crate::span::Span;
use crate::taster::CheckKind;
use crate::types::Type;
use crate::value::{RecordInfo, Value};

mod analysis;
mod lower;
mod print;
pub(crate) mod read;

pub use lower::{lower, lower_covered};
#[cfg(test)]
pub use print::print;
pub use print::{builtin_name, print_with, type_text};
pub use read::{read, Read};

pub use crate::builtins::Id as Builtin;

/// The checker allows no more dimensions (L0870).
pub const MAX_INDICES: usize = crate::limits::MAX_DIMENSIONS;

/// Where a named value lives: a local of the running function, or a
/// module-level value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Local(u32),
    Global(u32),
}

/// How a declaration stores its starting value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeclInfo {
    /// Number of array sizes on the stack below the value (0 or 1).
    pub sizes: u8,
    /// Text whose capacity is the declared size (LN-195).
    pub as_text: bool,
    /// Bit width from a `__bitsN` name.
    pub bits: Option<u8>,
    /// A named text type (R95): (array depth, characters).
    pub text: Option<(u8, u32)>,
}

/// One bracket of a view (R84): an index, a range to the end, or a range
/// with a length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutKind {
    Index,
    All,
    Count,
}

/// One step of a path: `n` indices (popped from the stack), or a field:
/// its name, and its position in every record type that has a field of
/// that name, from the field's symbol (`typed.rs`), so running
/// never compares names (LN-358).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PStep {
    Index(usize),
    Field(String, Option<u32>),
}

/// One instruction.
#[derive(Debug, Clone)]
pub enum Op {
    /// Drop the top value (`null := f(...);`).
    Pop,
    /// Pop a value; push whether it is `null` (`true`: whether it isn't).
    IsNull(bool),
    /// Push the first position, 0 (R99).
    First,
    /// Pop a length; push the last position, one less (R99).
    Last,
    /// Pop the field values of a record literal (in the literal's order)
    /// and push the record: (record type, layout).
    MakeRecord(u32, u32),
    /// Pop a starting value (and size), fit it like a declaration, push it.
    Fit(DeclInfo),
    /// Pop the path's indices; push a copy of the value at the path from
    /// the slot.
    LoadPath(Slot, u32),
    /// Pop the path's indices, then a value; push the value at the path
    /// inside that value.
    PathTop(u32),
    /// Pop the path's indices, then the value; store it at the path.
    StorePath(Slot, u32),
    Const(u32),
    Load(Slot),
    Store(Slot),
    /// Overwrite a slot without assignment checks (internal temporaries).
    Set(Slot),
    Declare(Slot, DeclInfo),
    /// Pop a view; the constant in the slot holds it for the rest of its
    /// block (LN-1103). `Some(n)`: the block may write the viewed array
    /// while the constant is in scope, so the view is copied, into
    /// storage of `n` elements, the capacity of what is viewed. `None`:
    /// nothing writes it, so the view is read in place and nothing is
    /// copied.
    DeclareView(Slot, Option<u64>),
    /// Pop `n` indices, push a copy of that element.
    LoadIndex(Slot, u8),
    /// Pop the value, then `n` indices, and store the element.
    StoreIndex(Slot, u8),
    /// Pop `n` indices; push `.capacity()` (false) or `.used()` (true).
    LengthOf(Slot, u8, bool),
    /// Pop an array value; push `.capacity()` or `.used()`.
    LengthTop(bool),
    /// Pop an array value; push the length of its dimension `k` (1 or
    /// more), without indexing a row (LN-430, LN-433).
    LengthDim(u8),
    /// Pop an array value; push it with its dimensions in the order of
    /// `orders[k]` (LN-475): dimension `j` of the result is the array's
    /// `orders[k][j]`. A transpose: a view with its steps swapped natively.
    Transpose(u32),
    Binary(BinOp),
    Negate,
    Not,
    /// `and`/`or`: if the left condition decides, jump to the target with
    /// it on the stack; otherwise fall through to evaluate the right side.
    LogicStart(BinOp, u32),
    LogicEnd(BinOp),
    Jump(u32),
    JumpIfFalse(u32),
    JumpIfTrue(u32),
    /// Build an array from `n` values.
    MakeList(u32),
    /// Pop the fill value and `n` sizes; push the filled array.
    MakeFill(u8),
    /// Pop the fill value, then a place's value; push an array of the
    /// place's sizes filled with it (R113).
    FillLike,
    /// Pop a list's value, then a place's value; push the list fitted to
    /// the place's sizes (R113).
    FitLike,
    /// Pop the arguments; call the numbered function (`true`: written as
    /// a method of its first argument, R85).
    Call(u32, u8, bool),
    CallBuiltin(Builtin, u8),
    /// The VM's own forms of `Binary`, `Negate` and `CallBuiltin` where
    /// the instruction's type is 128 bits (LN-1582): the VM puts them in
    /// its copy of the code when it loads it (`vm::quickened`), so the
    /// 64-bit forms ask no question of width as they run. Never lowered,
    /// printed, read, or compiled.
    WideBinary(BinOp),
    WideNegate,
    WideConvert(u32),
    WideProductConvert(u32),
    WideBuiltin(Builtin, u8),
    Return,
    ReturnValue,
    /// Pop a condition; if false, raise the numbered contract failure.
    Check(u32),
    /// A recursive routine's entry in a development build (R5, LN-065):
    /// pop its measures (the cycle's `measures` of them, LN-773); raise
    /// failure `n` if one is below 0, `n + 1` if a routine of the same
    /// cycle called it and they aren't smaller than that caller's, in
    /// order (the first smaller, or equal and the next smaller, and so
    /// on), `n + 2` if more calls of the cycle are already running than
    /// its depth allows (`Program::cycles`). Then this call's measures are
    /// the cycle's, and one more call of it runs, until this routine
    /// returns. (cycle, n)
    RecursionEnter(u32, u32),
    /// Pop the expected length; check the parameter in the slot has that
    /// many elements at the given depth (R75).
    CheckParamLen(u32, u8),
    /// Raise a fixed run-time error (e.g. decimals in stage 0).
    Fail(u32),
    /// Fit the parameter in the slot to a named text type: (slot, array
    /// depth, characters).
    FitText(u32, u8, u32),
    /// A single character in the parameter slot becomes a text of one
    /// (`true`: a `name__text[]` parameter, R21), or an array of one (a
    /// `name__character[]` parameter).
    CharAsText(u32, bool),
    /// Reached the end of a function without `return`.
    FallOff(u32),
    /// Pop `n` items, then the capacity; push a new collection of the
    /// numbered kind holding them (R92).
    MakeCollection(u32, u32),
    /// Pop a collection, then the capacity; push a new collection of the
    /// numbered kind with a copy of its items.
    CopyCollection(u32),
    /// Pop a key; push the map's value for it, or null.
    MapLoad(Slot),
    /// Pop a key, then a value; insert or update the key in the map.
    MapStore(Slot),
    /// Pop the arguments; run a language-provided method on the value in
    /// the slot, read in place; push the result.
    MethodAt(Slot, Method, u8),
    /// Pop the arguments; change the collection in the slot in place:
    /// `q := q.add(item);` (R92).
    MethodInPlace(Slot, Method, u8),
    /// Pop the arguments, then the receiver; push the method's result.
    MethodTop(Method, u8),
    /// Pop the brackets of view shape `shapes[id]`; push a view of the
    /// array in the slot (R84).
    ViewAt(Slot, u32),
    /// Pop the brackets of a view shape, then an array; push a view.
    ViewTop(u32),
    /// Pop the brackets of a view shape (the second number), then the
    /// indices of view `views[id]`'s path; push a view of the array at the
    /// path from the slot, read in place.
    ViewPath(Slot, u32, u32),
    /// Like `ViewPath`, from a value popped after the path's indices.
    ViewPathTop(u32, u32),
    /// Pop the brackets of a view shape (the second number), the indices
    /// of path `paths[id]`, then a value; write the value into that view
    /// of the array at the path from the slot (R84, R113).
    ViewStore(Slot, u32, u32),
    /// Pop the values of `holes[id]`'s holes (in order); push the text
    /// they make (LN-253).
    Holes(u32),
    /// Pop a number; push it converted by `conversions[id]` (R25).
    Convert(u32),
    /// Pop two numbers; push their product converted by
    /// `conversions[id]`, one operation exact inside (a fixed-point
    /// product, LN-1746, `semantics::product_convert`): only the result
    /// must fit, 64 bits or 128 as the instruction's type is.
    ProductConvert(u32),
    /// Pop a value; push it back after checking it against the range
    /// `ranges[id]` (R22, L1020).
    RangeCheck(u32),
    /// A context's restart counter (local slot) starts at 0, then jump to
    /// the context's arms (R77).
    CounterReset(u32, u32),
    /// `restart` lands here: the counter (local slot) counts one more.
    CounterStep(u32),
    /// Pop the array or collection a for-each walks; its items (in order,
    /// R92) go to the local slot. With `true`, the body may change the
    /// original, so the walk must see a copy taken now (the VM's items
    /// always are one).
    EachStart(u32, bool),
    /// Push whether the for-each's items (first local) have one at the
    /// position its counter (second) holds (R76).
    EachTest(u32, u32),
    /// The for-each's item (third local) is the item of the items (first)
    /// at the counter's position (second).
    EachItem(u32, u32, u32),
    /// Pop the value an `on` chooses by (R81) into the local slot.
    OnValue(u32),
    /// Jump to the target if the label set (one label) matches the `on`
    /// value in the local slot.
    OnTest(u32, u32, u32),
    // Coverage probes (`probes.rs`, `lane taste`): each counts, or reads
    // the flag on top of the stack, and changes nothing else.
    /// Statement `n` runs.
    CovStmt(u32),
    /// Function entry `n`.
    CovEntry(u32),
    /// Condition `n` (numbered across all decisions) has the value on top.
    CovCond(u32),
    /// Decision `n` has the outcome on top.
    CovDecide(u32),
    /// For-each branch point `n`: "next item?" on top.
    CovForEach(u32),
    /// Count which label of label set `set` the `on` value in the local
    /// slot matched, for `on` probe `n`: (n, set, slot).
    CovOn(u32, u32, u32),
    /// The next instruction is inserted check `n`.
    CovSite(u32),
}

impl Op {
    /// Is this a coverage probe (it only counts)?
    pub fn is_probe(&self) -> bool {
        matches!(
            self,
            Op::CovStmt(_)
                | Op::CovEntry(_)
                | Op::CovCond(_)
                | Op::CovDecide(_)
                | Op::CovForEach(_)
                | Op::CovOn(..)
                | Op::CovSite(_)
        )
    }

    /// The jump target, if this instruction can jump.
    pub fn target(&self) -> Option<u32> {
        match self {
            Op::Jump(t)
            | Op::JumpIfFalse(t)
            | Op::JumpIfTrue(t)
            | Op::LogicStart(_, t)
            | Op::CounterReset(_, t)
            | Op::OnTest(_, _, t) => Some(*t),
            _ => None,
        }
    }
}

/// A fixed failure an instruction raises.
#[derive(Debug, Clone)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
    /// Add "called from line N" using the current call site.
    pub with_call_site: bool,
}

/// A function or procedure.
#[derive(Debug, Clone)]
pub struct FuncInfo {
    pub name: String,
    pub entry: u32,
    /// One past its last instruction.
    pub end: u32,
    pub slots: u32,
    pub params: u8,
    pub is_procedure: bool,
    /// Whether it gives a value (every function; a procedure with a unit).
    pub gives: bool,
    pub span: Span,
    /// Each local slot: its parameters first.
    pub locals: Vec<SlotInfo>,
    /// Its name, whose unit gives a record or nullable result its type.
    pub fname: Name,
    /// Its result, as `ensures` names it.
    pub result: Option<Name>,
    /// It has `requires` or `ensures`: a failed one names the call's line.
    pub has_contracts: bool,
    pub has_ensures: bool,
    /// Where its body starts, after the entry checks and preconditions.
    pub body: u32,
    /// For each parameter: may it be passed a view with steps of its own
    /// (a block or a column, R84)? Then it takes a step per dimension
    /// (`native/codegen/views.rs`). Found for all calls before any
    /// function is compiled, since each is compiled once (R75).
    pub strided: Vec<bool>,
    /// Its static type: what it returns (`Void` for nothing).
    pub ty: Type,
    /// A whole-number result's declared range (R22).
    pub result_range: Option<(i128, i128)>,
    /// The cycle of routines it is in, if it recurses (R5, LN-065): an
    /// index into `Program::cycles`.
    pub cycle: Option<u32>,
}

/// Routines that call each other, directly or through others (R5,
/// LN-065, `recursion.rs`): at most `depth` calls of them nested below
/// the first, so at most `depth + 1` of their frames at once.
#[derive(Debug, Clone)]
pub struct Cycle {
    /// The routines, as indices into `Program::funcs`.
    pub members: Vec<u32>,
    /// The stated depth, `-- recursion <= N;`.
    pub depth: u64,
    /// How many measures each routine states, compared in order (LN-773).
    pub measures: u32,
}

/// A named value's slot: its name (whose unit gives its type, R1), its
/// static type, and what its declaration says.
#[derive(Debug, Clone)]
pub struct SlotInfo {
    pub name: Name,
    pub ty: Type,
    /// Each array size: its value, when it is a constant (a parameter's
    /// `[]` has none).
    pub dims: Vec<Option<i128>>,
    /// Where each size is written.
    pub dim_spans: Vec<Span>,
    /// Declared with no value (R112): never read before it is assigned.
    pub no_value: bool,
    /// A whole-number constant's value.
    pub konst: Option<i128>,
    /// A set's own order (R103).
    pub order: Option<OrderSpec>,
    /// A whole number's range, declared or calculated (R22, R98): of the
    /// value, or of each element of an array. Every store into the slot is
    /// checked or proved to keep it (5.2a), so a certificate may claim it
    /// (`proofcheck.rs`).
    pub range: Option<(i128, i128)>,
}

impl SlotInfo {
    /// A slot the lowering makes for itself (a counter, an `on` value).
    pub fn internal(text: &str, ty: Type) -> SlotInfo {
        SlotInfo {
            name: Name {
                text: text.to_string(),
                norm: text.to_ascii_lowercase(),
                span: Span::default(),
                id: crate::ast::NodeId::NONE,
            },
            ty,
            dims: Vec::new(),
            dim_spans: Vec::new(),
            no_value: false,
            konst: None,
            order: None,
            range: None,
        }
    }
}

/// A record type (R79): its name and each field's name and array sizes.
#[derive(Debug, Clone)]
pub struct RecordType {
    pub name: Name,
    pub fields: Vec<(Name, Vec<Option<u64>>)>,
    /// Each field that holds whole numbers beyond 64 bits (LN-1403,
    /// LN-1940), and their width: its range goes beyond 64 bits, which its
    /// name doesn't say.
    pub wide: Vec<Option<crate::types::Width>>,
}

/// What became of a run-time check (R100): emitted, or left out because
/// the ranges (or the types) prove it never fails, with the proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Kept,
    /// Left out by every engine that can leave it out (native code).
    Omitted(String),
    /// Left out, but evaluated by the VM under `--audit-checks`.
    Audited(String),
}

/// A run-time check an instruction carries (certification.md 4.1).
#[derive(Debug, Clone)]
pub struct Site {
    pub at: u32,
    pub kind: CheckKind,
    /// The error code it stops with.
    pub code: &'static str,
    pub decision: Decision,
}

/// A statement: the instructions `start..end` compile it.
#[derive(Debug, Clone)]
pub struct StmtMark {
    pub start: u32,
    pub end: u32,
    pub span: Span,
    pub what: &'static str,
}

/// Each unit conversion: `num`, `add`, `den`, the rounding, the units
/// (for messages), and a float's change of width (LN-620).
pub type Conversion = (
    i64,
    i64,
    i64,
    Rounding,
    String,
    String,
    Option<crate::floats::Width>,
);
/// Each range check: low, high, the destination (for messages), for an
/// audited one its proof, and the N of a fixed-point destination's delta
/// 1/N (0: a whole number, LN-108).
pub type RangeSpec = (
    crate::semantics::Huge,
    crate::semantics::Huge,
    String,
    Option<String>,
    u64,
);
/// Each text literal with holes: its parts (`None` for a hole) and the
/// capacity of the text it gives (`None`: its length, LN-195), and the N
/// of each hole's fixed-point delta 1/N (0: not fixed point, LN-108).
pub type HoleSpec = (Vec<Option<String>>, Option<usize>, Vec<u64>);

/// A lowered program.
pub struct Program {
    pub code: Vec<Op>,
    pub spans: Vec<Span>,
    /// The static type of the value each instruction gives (`Void` if it
    /// gives none), as an index into `type_table`.
    pub types: Vec<u32>,
    pub type_table: Vec<Type>,
    pub consts: Vec<Value>,
    pub failures: Vec<Failure>,
    pub funcs: Vec<FuncInfo>,
    pub func_index: HashMap<String, u32>,
    pub records: Vec<Rc<RecordInfo>>,
    /// For each record literal: the field index of each listed field.
    pub layouts: Vec<Vec<usize>>,
    pub paths: Vec<Vec<PStep>>,
    /// For each path, the span of the expression each step ends.
    pub path_spans: Vec<Vec<Span>>,
    /// For each view read in place through a path: the path, and the span
    /// of the array expression (for errors while following the path).
    pub views: Vec<(u32, Span)>,
    /// The brackets of each view (R84), in order.
    pub shapes: Vec<Vec<CutKind>>,
    /// The order of each `Transpose`'s dimensions (LN-475).
    pub orders: Vec<Vec<u8>>,
    /// The labels of each `on` branch.
    pub label_sets: Vec<Vec<OnLabel>>,
    /// The kind of each collection made by `MakeCollection`.
    pub specs: Vec<Spec>,
    pub conversions: Vec<Conversion>,
    pub ranges: Vec<RangeSpec>,
    pub holes: Vec<HoleSpec>,
    /// Each text literal with holes' formats (LN-484), one per hole, by
    /// the literal's position in `holes`: `None` for a hole with none.
    pub hole_plans: Vec<Vec<Option<crate::formats::Plan>>>,
    pub globals: u32,
    /// Each module-level value.
    pub global_names: Vec<SlotInfo>,
    /// Every record type, in declaration order.
    pub record_types: Vec<RecordType>,
    /// Every choice (R80): its name and members, in order.
    pub choices: Vec<(Name, Vec<Name>)>,
    /// Every named text type (R95) and its length.
    pub text_types: Vec<(Name, u32)>,
    /// The cycles of routines that recurse (R5, LN-065).
    pub cycles: Vec<Cycle>,
    /// Code that initializes the globals; ends with `Return`.
    pub init_entry: u32,
    pub init_end: u32,
    /// Every run-time check, in instruction order.
    pub sites: Vec<Site>,
    /// Every statement, in instruction order of its start.
    pub stmts: Vec<StmtMark>,
    /// Every block of statements: the instructions `start..end`, and the
    /// statement it is part of (its mark; `u32::MAX` for a function's
    /// body), in order of their start.
    pub blocks: Vec<(u32, u32, u32)>,
    /// The brackets of views the ranges prove inside their dimensions
    /// (R100), by the view's position and the bracket: why its start (or
    /// index) and its length can't be outside.
    pub view_proofs: HashMap<(Span, usize), (Option<String>, Option<String>)>,
    /// What the lowering left out because it can never run (R100), in
    /// instruction order: recorded before instruction `at`.
    pub omitted: Vec<Omission>,
    /// Every context, by where a `restart` of it jumps: what timing
    /// analysis needs to find its loops (`timing.rs`), in the order the
    /// contexts end.
    pub loops: Vec<LoopMark>,
    /// The units whose floats are binary32 (LN-620), from the recipes:
    /// what a float slot's name means to native code.
    pub widths: crate::floats::Widths,
}

/// What the IR text says besides the program (`print.rs`, `read.rs`):
/// where it starts, the exit code of each member of its status, the
/// source files its spans number, and the target it was checked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// The main procedure, as `--main` or the bakery names it (R45).
    pub start: String,
    /// The exit code of each member of the main procedure's status, in
    /// member order (R122); `None` when it gives nothing.
    pub exit_codes: Option<Vec<u8>>,
    /// Each source file's path, numbered as spans number them.
    pub files: Vec<String>,
    /// The target the program was checked for (LN-524): its name, its
    /// system, and its stack in KiB (L0888).
    pub target: Option<(String, crate::native::target::Target, u64)>,
}

impl Header {
    /// A header for one file and a start, with no status and no target
    /// (tests).
    pub fn simple(file: &str, start: &str) -> Header {
        Header {
            start: start.to_string(),
            exit_codes: None,
            files: vec![file.to_string()],
            target: None,
        }
    }
}

/// A context's instructions, for timing analysis (section 4.2 of the
/// concurrency proposal): it is a loop when a jump inside it goes back to
/// `restart` or `top`.
#[derive(Debug, Clone)]
pub struct LoopMark {
    /// The context's name, as written (a name the lowering made starts
    /// with `#`).
    pub name: Name,
    /// Where a `restart` jumps: the counter's step, or `top` when the
    /// context has no counter.
    pub restart: u32,
    /// Where its arms (or a for-each's test) start.
    pub top: u32,
    /// One past its last instruction.
    pub end: u32,
    /// A for-each's items (its local slot), given by the `EachStart`
    /// before `restart`.
    pub items: Option<u32>,
}

/// Code left out because it can never run (R100): a restart counter
/// nothing reads, the compare of an `on`'s last branch, the stop at the
/// end of a function every path of which returns.
#[derive(Debug, Clone)]
pub struct Omission {
    pub at: u32,
    pub what: &'static str,
    pub span: Span,
    pub reason: String,
}

impl Program {
    pub fn ty(&self, at: u32) -> &Type {
        &self.type_table[self.types[at as usize] as usize]
    }

    /// Where the program first holds a whole number wider than `w`
    /// (LN-1940), and how wide it is: an instruction's value, a slot, a
    /// record's field. A target that holds whole numbers only up to `w`
    /// refuses the program there.
    pub fn wider_than(&self, w: crate::types::Width) -> Option<(Span, crate::types::Width)> {
        let beyond = |t: &Type| crate::typed::wide_width(t).filter(|v| *v > w);
        for at in 0..self.code.len() {
            if let Some(v) = beyond(self.ty(at as u32)) {
                return Some((self.spans[at], v));
            }
        }
        let slots = self
            .global_names
            .iter()
            .chain(self.funcs.iter().flat_map(|f| f.locals.iter()));
        for s in slots {
            if let Some(v) = beyond(&s.ty) {
                return Some((s.name.span, v));
            }
        }
        for r in &self.record_types {
            for (k, f) in r.wide.iter().enumerate() {
                if let Some(v) = f.filter(|v| *v > w) {
                    return Some((r.fields.get(k).map_or(r.name.span, |f| f.0.span), v));
                }
            }
        }
        None
    }

    /// The number of values instruction `at` pops, and whether it pushes
    /// one. `LogicStart` leaves its left operand for `LogicEnd`.
    pub fn effect(&self, at: u32) -> (usize, bool) {
        let path_indices = |p: u32| -> usize {
            self.paths[p as usize]
                .iter()
                .map(|s| match s {
                    PStep::Index(n) => *n,
                    PStep::Field(..) => 0,
                })
                .sum()
        };
        let brackets = |s: u32| -> usize {
            self.shapes[s as usize]
                .iter()
                .map(|k| if *k == CutKind::Count { 2 } else { 1 })
                .sum()
        };
        match &self.code[at as usize] {
            Op::Pop => (1, false),
            Op::IsNull(_)
            | Op::Not
            | Op::Negate
            | Op::WideNegate
            | Op::Convert(_)
            | Op::WideConvert(_)
            | Op::RangeCheck(_) => (1, true),
            Op::First => (0, true),
            Op::Last => (1, true),
            Op::MakeRecord(_, layout) => (self.layouts[*layout as usize].len(), true),
            Op::Fit(info) => (1 + info.sizes as usize, true),
            Op::LoadPath(_, p) => (path_indices(*p), true),
            Op::PathTop(p) => (path_indices(*p) + 1, true),
            Op::StorePath(_, p) => (path_indices(*p) + 1, false),
            Op::Const(_) | Op::Load(_) => (0, true),
            Op::Store(_) | Op::Set(_) => (1, false),
            Op::Declare(_, info) => (1 + info.sizes as usize, false),
            Op::DeclareView(..) => (1, false),
            Op::LoadIndex(_, n) => (*n as usize, true),
            Op::StoreIndex(_, n) => (*n as usize + 1, false),
            Op::LengthOf(_, n, _) => (*n as usize, true),
            Op::LengthTop(_) | Op::LengthDim(_) | Op::Transpose(_) => (1, true),
            Op::Binary(_)
            | Op::WideBinary(_)
            | Op::ProductConvert(_)
            | Op::WideProductConvert(_) => (2, true),
            Op::LogicStart(..) => (0, false),
            Op::LogicEnd(_) => (2, true),
            Op::Jump(_) => (0, false),
            Op::JumpIfFalse(_) | Op::JumpIfTrue(_) => (1, false),
            Op::MakeList(n) => (*n as usize, true),
            Op::MakeFill(n) => (*n as usize + 1, true),
            Op::FillLike | Op::FitLike => (2, true),
            Op::Call(f, argc, _) => (*argc as usize, self.funcs[*f as usize].gives),
            Op::CallBuiltin(b, argc) | Op::WideBuiltin(b, argc) => {
                (*argc as usize, builtin_gives(*b))
            }
            Op::Return => (0, false),
            Op::ReturnValue => (1, false),
            Op::Check(_) => (1, false),
            Op::RecursionEnter(c, _) => (self.cycles[*c as usize].measures as usize, false),
            Op::CheckParamLen(..) => (1, false),
            // A failure stands for the value it never gives.
            Op::Fail(_) => (0, true),
            Op::FallOff(_) => (0, false),
            Op::FitText(..) | Op::CharAsText(..) => (0, false),
            Op::MakeCollection(_, n) => (*n as usize + 1, true),
            Op::CopyCollection(_) => (2, true),
            Op::MapLoad(_) => (1, true),
            Op::MapStore(_) => (2, false),
            Op::MethodAt(_, _, argc) => (*argc as usize, true),
            Op::MethodInPlace(_, _, argc) => (*argc as usize, false),
            Op::MethodTop(_, argc) => (*argc as usize + 1, true),
            Op::ViewAt(_, s) => (brackets(*s), true),
            Op::ViewTop(s) => (brackets(*s) + 1, true),
            Op::ViewPath(_, v, s) => (path_indices(self.views[*v as usize].0) + brackets(*s), true),
            Op::ViewPathTop(v, s) => (
                path_indices(self.views[*v as usize].0) + brackets(*s) + 1,
                true,
            ),
            Op::ViewStore(_, p, s) => (path_indices(*p) + brackets(*s) + 1, false),
            Op::Holes(id) => (
                self.holes[*id as usize]
                    .0
                    .iter()
                    .filter(|t| t.is_none())
                    .count(),
                true,
            ),
            Op::CounterReset(..) | Op::CounterStep(_) => (0, false),
            Op::EachStart(..) => (1, false),
            Op::EachTest(..) => (0, true),
            Op::EachItem(..) => (0, false),
            Op::OnValue(_) => (1, false),
            Op::OnTest(..) => (0, false),
            Op::CovOn(..)
            | Op::CovStmt(_)
            | Op::CovEntry(_)
            | Op::CovCond(_)
            | Op::CovDecide(_)
            | Op::CovForEach(_)
            | Op::CovSite(_) => (0, false),
        }
    }

    /// For every instruction in `start..end`, the instructions that pushed
    /// its operands, in the order pushed (the triples view of the stack
    /// code). The code between jumps is straight-line stack code, and
    /// every jump leaves the stack as deep as at its target, so one pass
    /// in order finds them.
    pub fn operands(&self, start: u32, end: u32) -> Vec<Vec<u32>> {
        let mut out = vec![Vec::new(); (end - start) as usize];
        let mut stack: Vec<u32> = Vec::new();
        for at in start..end {
            let (pops, pushes) = self.effect(at);
            let from = stack.len().saturating_sub(pops);
            out[(at - start) as usize] = stack.split_off(from);
            if pushes {
                stack.push(at);
            }
        }
        out
    }

    /// Check the code is well-formed stack code: no instruction pops more
    /// than is pushed, every jump stays inside its function and leaves the
    /// stack as deep as every other way to its target, and every statement
    /// starts and ends with an empty stack.
    pub fn validate(&self) -> Result<(), String> {
        let ranges = std::iter::once((self.init_entry, self.init_end))
            .chain(self.funcs.iter().map(|f| (f.entry, f.end)));
        for (start, end) in ranges {
            let mut at_target: HashMap<u32, usize> = HashMap::new();
            let mut depth: Option<usize> = Some(0);
            for at in start..end {
                let here = match (depth, at_target.get(&at)) {
                    (Some(d), Some(&t)) if d != t => {
                        return Err(format!("{at}: depth {d} falling in, {t} jumping in"))
                    }
                    (Some(d), _) => d,
                    (None, Some(&t)) => t,
                    (None, None) => 0,
                };
                let op = &self.code[at as usize];
                let (pops, pushes) = self.effect(at);
                if pops > here {
                    return Err(format!("{at}: pops {pops} of {here}"));
                }
                let after = here - pops + usize::from(pushes);
                if let Some(t) = op.target() {
                    if !(start..end).contains(&t) {
                        return Err(format!("{at}: jumps out of its function to {t}"));
                    }
                    let d = match op {
                        Op::LogicStart(..) => here,
                        _ => after,
                    };
                    if let Some(&old) = at_target.get(&t) {
                        if old != d {
                            return Err(format!("{at}: jumps to {t} with depth {d}, not {old}"));
                        }
                    }
                    at_target.insert(t, d);
                }
                // A failure is an expression, not the end of a block: it
                // stands for the value it never gives (`effect`), and the
                // code that would use that value follows it, as `operands`
                // and native code read it. That code is never run but is
                // still checked to be well-formed (LN-753).
                depth = match op {
                    Op::Jump(_)
                    | Op::CounterReset(..)
                    | Op::Return
                    | Op::ReturnValue
                    | Op::FallOff(_) => None,
                    _ => Some(after),
                };
            }
        }
        for s in &self.stmts {
            if s.start > s.end {
                return Err(format!("statement at {:?} ends before it starts", s.span));
            }
        }
        Ok(())
    }

    /// The program as every engine but Taster's VM sees it: each
    /// instruction that isn't a coverage probe, with its span, its type,
    /// the checks it carries and their decisions, and its jump target
    /// renumbered as if there were no probes, one line each; then each
    /// function's entry, body and end, renumbered too. Taster's program
    /// (`lower_covered`) gives the same lines as `lower`'s: coverage is
    /// measured on exactly the instructions native code compiles.
    pub fn without_probes(&self) -> Vec<String> {
        let mut at = Vec::with_capacity(self.code.len() + 1);
        let mut k = 0u32;
        for op in &self.code {
            at.push(k);
            if !op.is_probe() {
                k += 1;
            }
        }
        at.push(k);
        let renumber = |t: u32| at[t as usize];
        let mut lines = Vec::new();
        let mut site = 0;
        for (i, op) in self.code.iter().enumerate() {
            let checks: Vec<String> = std::iter::from_fn(|| {
                let s = self.sites.get(site).filter(|s| s.at as usize == i)?;
                site += 1;
                Some(format!("{} {} {:?}", s.code, s.kind.name(), s.decision))
            })
            .collect();
            if op.is_probe() {
                continue;
            }
            let mut op = op.clone();
            match &mut op {
                Op::Jump(t)
                | Op::JumpIfFalse(t)
                | Op::JumpIfTrue(t)
                | Op::LogicStart(_, t)
                | Op::CounterReset(_, t)
                | Op::OnTest(_, _, t) => *t = renumber(*t),
                _ => {}
            }
            lines.push(format!(
                "{op:?} @{:?} : {:?} {checks:?}",
                self.spans[i],
                self.ty(i as u32)
            ));
        }
        for f in &self.funcs {
            lines.push(format!(
                "{} {} {} {}",
                f.name,
                renumber(f.entry),
                renumber(f.body),
                renumber(f.end)
            ));
        }
        lines
    }

    /// The template of instruction `at`: its opcode and the machine type
    /// it is chosen by (LN-154).
    pub fn template(&self, at: u32, operands: &[u32]) -> (&'static str, String) {
        let op = &self.code[at as usize];
        let first = operands.first().map(|&o| self.ty(o));
        let last = operands.last().map(|&o| self.ty(o));
        let ty = match op {
            // An operator's template is chosen by what it works on (a
            // comparison's result is always a flag): 128 bits if either
            // operand is (LN-1403).
            Op::Binary(_) if matches!(last, Some(Type::Wide(_))) => match (first, last) {
                (Some(Type::Wide(a)), Some(Type::Wide(b))) if a > b => first,
                _ => last,
            },
            Op::Binary(_) | Op::LogicEnd(_) => first,
            // A store's by what it stores: the value comes first ...
            Op::StorePath(..) | Op::MapStore(_) | Op::ViewStore(..) => first,
            // ... or last.
            Op::Store(_)
            | Op::Set(_)
            | Op::Declare(..)
            | Op::DeclareView(..)
            | Op::StoreIndex(..)
            | Op::ReturnValue
            | Op::EachStart(..)
            | Op::OnValue(_)
            | Op::Pop
            | Op::JumpIfFalse(_)
            | Op::JumpIfTrue(_)
            | Op::Check(_)
            | Op::RecursionEnter(..) => last,
            _ => None,
        };
        (opcode(op), machine_type(ty.unwrap_or(self.ty(at))))
    }
}

/// Does a built-in give a value?
pub fn builtin_gives(b: Builtin) -> bool {
    match b {
        Builtin::Process(k) => !matches!(
            crate::process::NAMES[k as usize],
            "write_output" | "write_error" | "close_file"
        ),
        Builtin::Task(k) => !matches!(
            crate::builtins::TASK_BUILTINS[k as usize],
            "publish" | "send" | "run_until" | "raise" | "overrun" | "watch" | "write_device"
        ),
        _ => true,
    }
}

/// The opcode's name, as printed.
pub fn opcode(op: &Op) -> &'static str {
    match op {
        Op::Pop => "pop",
        Op::IsNull(false) => "is_null",
        Op::IsNull(true) => "is_not_null",
        Op::First => "first",
        Op::Last => "last",
        Op::MakeRecord(..) => "record",
        Op::Fit(_) => "fit",
        Op::LoadPath(..) => "load_path",
        Op::PathTop(_) => "path",
        Op::StorePath(..) => "store_path",
        Op::Const(_) => "const",
        Op::Load(_) => "load",
        Op::Store(_) => "store",
        Op::Set(_) => "set",
        Op::Declare(..) => "declare",
        Op::DeclareView(..) => "declare_view",
        Op::LoadIndex(..) => "load_index",
        Op::StoreIndex(..) => "store_index",
        Op::LengthOf(_, _, false) | Op::LengthTop(false) | Op::LengthDim(_) => "length",
        Op::Transpose(_) => "transpose",
        Op::LengthOf(_, _, true) | Op::LengthTop(true) => "size",
        Op::Binary(op) | Op::WideBinary(op) => binop_name(*op),
        Op::Negate | Op::WideNegate => "neg",
        Op::Not => "not",
        Op::LogicStart(BinOp::And, _) => "and_then",
        Op::LogicStart(..) => "or_else",
        Op::LogicEnd(BinOp::And) => "and",
        Op::LogicEnd(_) => "or",
        Op::Jump(_) => "jump",
        Op::JumpIfFalse(_) => "jump_if_false",
        Op::JumpIfTrue(_) => "jump_if_true",
        Op::MakeList(_) => "list",
        Op::MakeFill(_) => "fill",
        Op::FillLike => "fill_like",
        Op::FitLike => "fit_like",
        Op::Call(..) => "call",
        Op::CallBuiltin(..) | Op::WideBuiltin(..) => "builtin",
        Op::Return => "return",
        Op::ReturnValue => "return_value",
        Op::Check(_) => "check",
        Op::RecursionEnter(..) => "recursion_enter",
        Op::CheckParamLen(..) => "check_param_length",
        Op::Fail(_) => "fail",
        Op::FitText(..) => "fit_text_param",
        Op::CharAsText(..) => "char_as_text",
        Op::FallOff(_) => "fall_off",
        Op::MakeCollection(..) => "collection",
        Op::CopyCollection(_) => "copy_collection",
        Op::MapLoad(_) => "map_load",
        Op::MapStore(_) => "map_store",
        Op::MethodAt(..) => "method",
        Op::MethodInPlace(..) => "method_in_place",
        Op::MethodTop(..) => "method",
        Op::ViewAt(..) | Op::ViewTop(_) | Op::ViewPath(..) | Op::ViewPathTop(..) => "view",
        Op::ViewStore(..) => "store_view",
        Op::Holes(_) => "holes",
        Op::Convert(_) | Op::WideConvert(_) => "convert",
        Op::ProductConvert(_) | Op::WideProductConvert(_) => "product_convert",
        Op::RangeCheck(_) => "range_check",
        Op::CounterReset(..) => "counter_reset",
        Op::CounterStep(_) => "counter_step",
        Op::EachStart(..) => "each_start",
        Op::EachTest(..) => "each_test",
        Op::EachItem(..) => "each_item",
        Op::OnValue(_) => "on_value",
        Op::OnTest(..) => "on_test",
        Op::CovStmt(_) => "probe_statement",
        Op::CovEntry(_) => "probe_entry",
        Op::CovCond(_) => "probe_condition",
        Op::CovDecide(_) => "probe_decision",
        Op::CovForEach(_) => "probe_for_each",
        Op::CovOn(..) => "probe_on",
        Op::CovSite(_) => "probe_check",
    }
}

fn binop_name(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "add",
        BinOp::Sub => "sub",
        BinOp::Mul => "mul",
        BinOp::Div(_) => "div",
        BinOp::Rem => "rem",
        BinOp::Mod => "mod",
        BinOp::Eq => "eq",
        BinOp::Ne => "ne",
        BinOp::Lt => "lt",
        BinOp::Le => "le",
        BinOp::Gt => "gt",
        BinOp::Ge => "ge",
        BinOp::And => "bit_and",
        BinOp::Or => "bit_or",
        BinOp::Xor => "xor",
        BinOp::WrapAdd => "wrap_add",
        BinOp::WrapSub => "wrap_sub",
        BinOp::WrapMul => "wrap_mul",
        BinOp::ShiftLeft => "shl",
        BinOp::ShiftRight => "shr",
        BinOp::RotateLeft => "rotl",
        BinOp::RotateRight => "rotr",
    }
}

/// The machine type of a static type: how it is held (design notes 4.8,
/// `native/README.md`).
pub fn machine_type(t: &Type) -> String {
    match t {
        Type::Whole => "i64".into(),
        // Two words or four, kept in memory (LN-1403, LN-1940).
        Type::Wide(w) => format!("i{w}"),
        Type::Float => "f64".into(),
        // Held as the binary64 value equal to it, computed at binary32
        // (LN-620).
        Type::Float32 => "f32".into(),
        Type::Character => "char".into(),
        Type::Flag => "flag".into(),
        Type::Bits(0) => "bits".into(),
        Type::Bits(w) => format!("bits{w}"),
        Type::Byte => "byte".into(),
        Type::Choice(_) => "choice".into(),
        Type::Record(_) => "record".into(),
        Type::Nullable(t) => format!("nullable.{}", machine_type(t)),
        Type::Array(e, _) => format!("array.{}", machine_type(e)),
        Type::Text(_) => "text".into(),
        Type::Collection(c) => c.kind.word().to_string(),
        // A connection is held as its number in the running system's
        // table of connections (`tasks.rs`).
        Type::Connection(k, _) => k.word().to_string(),
        Type::Null => "null".into(),
        Type::Void => "void".into(),
        Type::Unknown => "?".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::Op;
    use crate::types::Type;

    /// Every project program (the Advent of Code days, the coreutils, the
    /// showcase examples, and their modules), lowered.
    fn project_programs() -> Vec<(PathBuf, crate::ast::Program)> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../projects");
        let mut files = Vec::new();
        for dir in [
            "advent-of-code/2015",
            "advent-of-code/2016",
            "advent-of-code/common",
            "coreutils",
            "coreutils/common",
            "examples/ring-buffer-crc",
            "examples/state-machine",
            "examples/project-euler",
            "examples/rosetta-code",
            "examples/benchmarks-game",
        ] {
            // A project published apart (absent here) is skipped.
            let top = dir.split('/').next().unwrap_or(dir);
            if crate::test_projects::project_dir(top).is_none() {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(root.join(dir)) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "lane") {
                    files.push(p);
                }
            }
        }
        files.sort();
        files
            .into_iter()
            .map(|path| {
                let source = std::fs::read_to_string(&path).unwrap();
                let loaded = crate::project::load(&path, &source).unwrap();
                (path, loaded.program)
            })
            .collect()
    }

    /// The IR of every project program is well-formed stack code, and
    /// every value an instruction gives has a static type.
    #[test]
    fn every_project_program_lowers_to_typed_stack_code() {
        let programs = project_programs();
        if crate::test_projects::all_present(&crate::test_projects::PROJECTS) {
            assert!(programs.len() > 50, "{} programs", programs.len());
        }
        for (path, program) in programs {
            let ir = super::lower(&program);
            if let Err(e) = ir.validate() {
                panic!("{}: {e}", path.display());
            }
            for at in 0..ir.code.len() as u32 {
                let (_, pushes) = ir.effect(at);
                if pushes && *ir.ty(at) == Type::Unknown {
                    panic!(
                        "{}: instruction {at} ({:?}, line {}) has no type",
                        path.display(),
                        ir.code[at as usize],
                        ir.spans[at as usize].line
                    );
                }
            }
        }
    }

    /// Taster's probes are instructions added to the IR and nothing else:
    /// without them, the program Taster runs is exactly the one `lane run`
    /// runs and `lane build` compiles (LN-159), so its coverage is of
    /// those instructions.
    #[test]
    fn taster_measures_the_instructions_native_code_compiles() {
        for (path, program) in project_programs() {
            let plain = super::lower(&program).without_probes();
            let (covered, model) = super::lower_covered(&program);
            assert!(
                covered.code.iter().any(|op| op.is_probe()),
                "{}: no probes",
                path.display()
            );
            assert!(!model.statements.is_empty() || model.entries.is_empty());
            let covered = covered.without_probes();
            if let Some(k) =
                (0..plain.len().max(covered.len())).find(|&k| plain.get(k) != covered.get(k))
            {
                panic!(
                    "{}: instruction {k} differs:\n  plain:   {:?}\n  covered: {:?}",
                    path.display(),
                    plain.get(k),
                    covered.get(k)
                );
            }
        }
    }

    /// The header of a project program's IR text: its first procedure
    /// with no parameters starts it (`None`: a module, with none).
    fn header_of(path: &std::path::Path, program: &crate::ast::Program) -> Option<super::Header> {
        let f = program.items.iter().find_map(|i| match i {
            crate::ast::Item::Function(f)
                if f.is_procedure
                    && f.params.is_empty()
                    && crate::start::find(program, &f.name.text).is_ok() =>
            {
                Some(f)
            }
            _ => None,
        })?;
        Some(super::Header {
            start: f.name.text.clone(),
            exit_codes: crate::start::exit_codes(program, f),
            files: vec![path.display().to_string()],
            target: Some((
                "windows-x86-64".into(),
                crate::native::target::Target::WindowsX64,
                20416,
            )),
        })
    }

    /// The IR text of every project program reads back as the program
    /// printed, item for item (LN-1129), and printing it again gives the
    /// same text.
    #[test]
    fn every_project_program_reads_back_from_its_ir_text() {
        let mut read = 0;
        for (path, program) in project_programs() {
            let Some(header) = header_of(&path, &program) else {
                continue;
            };
            let ir = super::lower(&program);
            let back = super::read::round_trip(&ir, &header);
            assert_eq!(
                super::print_with(&back.program, &back.header),
                super::print_with(&ir, &header),
                "{}",
                path.display()
            );
            read += 1;
        }
        if crate::test_projects::all_present(&crate::test_projects::PROJECTS) {
            assert!(read > 50, "{read} programs");
        }
    }

    /// `--keep-checks` (LN-1129): every run-time check is kept and none
    /// is audited, no view bracket is proved, and the range checks the
    /// ranges proved are in the code, kept; the IR still reads back.
    #[test]
    fn keep_checks_keeps_every_check() {
        let (mut kept_more, mut programs) = (0, 0);
        for (path, program) in project_programs() {
            let Some(header) = header_of(&path, &program) else {
                continue;
            };
            let plain = super::lower(&program);
            let source = std::fs::read_to_string(&path).unwrap();
            crate::ranges::set_keep_checks_here(true);
            let loaded = crate::project::load(&path, &source).unwrap();
            let kept = super::lower(&loaded.program);
            crate::ranges::set_keep_checks_here(false);
            assert!(
                kept.sites
                    .iter()
                    .all(|s| s.decision == super::Decision::Kept),
                "{}",
                path.display()
            );
            assert!(kept.ranges.iter().all(|r| r.3.is_none()));
            assert!(kept.view_proofs.is_empty());
            let checks = |ir: &super::Program| ir.sites.len();
            assert!(checks(&kept) >= checks(&plain), "{}", path.display());
            if plain
                .sites
                .iter()
                .any(|s| s.decision != super::Decision::Kept)
                || checks(&kept) > checks(&plain)
            {
                kept_more += 1;
            }
            super::read::round_trip(&kept, &header);
            programs += 1;
        }
        if programs > 0 {
            assert!(kept_more > 0, "no program had a check left out to keep");
        }
    }

    /// Every instruction's operands are recovered from the stack code, and
    /// the printer names them.
    #[test]
    fn the_printer_shows_operands_types_templates_and_checks() {
        let src =
            "procedure main(void) {\n    variable total__count_i range ? := 1__count_i;\n    \
                   total__count_i := total__count_i + 1__count_i;\n    return;\n} end main;\n";
        let (program, diags) = crate::front_end_with(src, &[]);
        assert!(diags.is_empty(), "{diags:?}");
        let ir = super::lower(&program);
        let text = super::print(&ir, "main.lane", "main");
        assert!(text.contains("procedure main  (start)"), "{text}");
        assert!(text.contains("add %"), "{text}");
        assert!(text.contains("[add/i64]"), "{text}");
        assert!(text.contains("{L1009 overflow "), "{text}");
        assert!(text.contains("; 3:5 assignment"), "{text}");
        let main = &ir.funcs[0];
        let operands = ir.operands(main.entry, main.end);
        let add = (main.entry..main.end)
            .find(|&k| matches!(ir.code[k as usize], Op::Binary(_)))
            .unwrap();
        assert_eq!(operands[(add - main.entry) as usize].len(), 2);
    }
}
