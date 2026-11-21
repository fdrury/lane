//! Lane IR and its virtual machine (stage 0).
//!
//! The compiler turns the checked syntax tree into a flat list of simple
//! instructions (the Lane IR). Every name is resolved to a numbered slot at
//! compile time, so running a program never looks names up. Contexts become
//! jumps: `restart` jumps back to the context's arms, `leave` jumps past its
//! end. The same IR is the input for the planned native back ends.
//!
//! Semantics are shared with the tree-walking interpreter (`interp.rs`)
//! through its value helpers, and the tests run every program on both
//! engines and compare the results.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;

use crate::ast::*;
use crate::builtins::Method;
use crate::collections::{self, Collection, Spec};
use crate::diag::Diagnostic;
use crate::interp::{
    bits_width, field_ref, label_matches, mask, navigate_mut, program_types, rt, Interp,
    RecordInfo, RecordValue, Step, Value, R,
};
use crate::names;
use crate::process::{self, Process};
use crate::span::Span;

mod probes;

const MAX_INDICES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Local(u32),
    Global(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Builtin {
    ReadFile,
    FileLength,
    CharacterCode,
    CharacterFromCode,
    Minimum,
    Maximum,
    ToBits(u8),
    ToCount,
    ToByte,
    AbsoluteValue,
    /// A process built-in: its position in `process::NAMES`.
    Process(u8),
}

impl Builtin {
    fn from_name(name: &str) -> Option<Builtin> {
        Some(match name {
            "read_file" => Builtin::ReadFile,
            "file_length" => Builtin::FileLength,
            "character_code" => Builtin::CharacterCode,
            "character_from_code" => Builtin::CharacterFromCode,
            "minimum" => Builtin::Minimum,
            "maximum" => Builtin::Maximum,
            "to_bits8" => Builtin::ToBits(8),
            "to_bits16" => Builtin::ToBits(16),
            "to_bits32" => Builtin::ToBits(32),
            "to_bits64" => Builtin::ToBits(64),
            "to_count" => Builtin::ToCount,
            "to_byte" => Builtin::ToByte,
            "absolute_value" => Builtin::AbsoluteValue,
            _ => Builtin::Process(process::NAMES.iter().position(|n| *n == name)? as u8),
        })
    }
}

/// How a declaration stores its starting value.
#[derive(Debug, Clone, Copy)]
struct DeclInfo {
    /// Number of array sizes on the stack below the value (0 or 1).
    sizes: u8,
    /// A text literal padded to the declared size (R21).
    pad_text: bool,
    /// Bit width from a `__bitsN` name.
    bits: Option<u8>,
    /// A named text type (R95): (array depth, characters).
    text: Option<(u8, u32)>,
}

/// One bracket of a view (R84): an index, a range to the end, or a range
/// with a length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CutKind {
    Index,
    All,
    Count,
}

/// One step of a path: `n` indices (popped from the stack), or a field.
#[derive(Debug, Clone)]
enum PStep {
    Index(usize),
    Field(String),
}

/// One Lane IR instruction.
#[derive(Debug, Clone)]
enum Op {
    /// Drop the top value (`null := f(...);`).
    Pop,
    /// Pop a value; push whether it is `null`.
    IsNull,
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
    /// Pop a value; push whether a label of the set matches (`on`).
    Match(u32),
    Const(u32),
    Load(Slot),
    Store(Slot),
    /// Overwrite a slot without assignment checks (internal temporaries).
    Set(Slot),
    Declare(Slot, DeclInfo),
    /// Pop `n` indices, push a copy of that element.
    LoadIndex(Slot, u8),
    /// Pop the value, then `n` indices, and store the element.
    StoreIndex(Slot, u8),
    /// Pop `n` indices; push `.length` (false) or `.size()` (true).
    LengthOf(Slot, u8, bool),
    /// Pop an array value; push `.length` or `.size()`.
    LengthTop(bool),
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
    Call(u32, u8),
    CallBuiltin(Builtin, u8),
    Return,
    ReturnValue,
    /// Pop a condition; if false, raise the numbered contract failure.
    Check(u32),
    /// Pop the expected length; check the parameter in the slot has that
    /// many elements at the given depth (R75).
    CheckParamLen(u32, u8),
    /// Raise a fixed run-time error (e.g. decimals in stage 0).
    Fail(u32),
    /// Fit the parameter in the slot to a named text type: (slot, array
    /// depth, characters).
    FitText(u32, u8, u32),
    /// A single character in the parameter slot becomes a text of one
    /// (a `name__text[]` parameter, R21).
    CharAsText(u32),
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
    /// Pop an array or collection; push the items a for-each visits.
    Items,
    /// Pop the values of `holes[id]`'s holes (in order); push the text
    /// they make (LN-253).
    Holes(u32),
    /// Pop a number; push it converted by `conversions[id]` (R25).
    Convert(u32),
    /// Pop a value; push it back after checking it against the range
    /// `ranges[id]` (R22, L1020).
    RangeCheck(u32),
    /// `--audit-checks`: the value on top fits 64 bits, as the ranges
    /// proved (`Ir::audits`).
    Audit(u32),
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
    /// Pop the value of an `on`; count which label of label set `set`
    /// matched, for `on` probe `n`: (n, set).
    CovOn(u32, u32),
    /// The next instruction is inserted check `n`.
    CovSite(u32),
}

struct Failure {
    code: &'static str,
    message: String,
    /// Add "called from line N" using the current call site.
    with_call_site: bool,
}

struct FuncInfo {
    name: String,
    entry: u32,
    slots: u32,
    params: u8,
    is_procedure: bool,
    /// Whether it gives a value (every function; a procedure with a unit).
    gives: bool,
    span: Span,
}

/// A compiled program: code, constants, and function table.
pub struct Ir {
    code: Vec<Op>,
    spans: Vec<Span>,
    consts: Vec<Value>,
    failures: Vec<Failure>,
    funcs: Vec<FuncInfo>,
    func_index: HashMap<String, u32>,
    records: Vec<Rc<RecordInfo>>,
    /// For each record literal: the field index of each listed field.
    layouts: Vec<Vec<usize>>,
    paths: Vec<Vec<PStep>>,
    /// For each view read in place through a path: the path, and the span
    /// of the array expression (for errors while following the path).
    views: Vec<(u32, Span)>,
    /// The brackets of each view (R84), in order.
    shapes: Vec<Vec<CutKind>>,
    /// The labels of each `on` branch.
    label_sets: Vec<Vec<OnLabel>>,
    /// The kind of each collection made by `MakeCollection`.
    specs: Vec<Spec>,
    /// Each unit conversion: `num`, `add`, `den`, the rounding, and the
    /// units, for messages (`ExprKind::Convert`).
    conversions: Vec<(i64, i64, i64, Rounding, String, String)>,
    /// Each range check: low, high, and the destination, for messages
    /// (`ExprKind::RangeCheck`), and for an audited one its proof.
    ranges: Vec<(i64, i64, String, Option<String>)>,
    /// `--audit-checks`: the proof of each overflow check the ranges left
    /// out natively (`Op::Audit`).
    audits: Vec<String>,
    /// Each text literal with holes: its parts (`None` for a hole) and
    /// the length it is padded to as a value (`None`: written exactly).
    holes: Vec<(Vec<Option<String>>, Option<usize>)>,
    globals: u32,
    /// Code that initializes the globals; ends with `Return`.
    init_entry: u32,
}

impl Ir {
    pub fn instruction_count(&self) -> usize {
        self.code.len()
    }
}

// ---------------------------------------------------------------------------
// Compiler: syntax tree to Lane IR, resolving every name to a slot.
// ---------------------------------------------------------------------------

struct ContextLabel {
    name: String,
    /// Where `restart` jumps: increments the restart counter, then
    /// re-checks the arms (or moves to the next item).
    restart: u32,
    /// Local slot holding `.restarts()` (R77).
    counter: u32,
    leaves: Vec<usize>,
}

struct Compiler {
    /// `--audit-checks`: the ranges' proofs, to audit each overflow check
    /// left out natively.
    audit: Option<crate::ranges::Report>,
    ir: Ir,
    global_slots: HashMap<String, u32>,
    scopes: Vec<HashMap<String, u32>>,
    next_local: u32,
    contexts: Vec<ContextLabel>,
    /// For `return` in the function being compiled: (result slot, ensures).
    ensures: Option<(Option<u32>, Vec<Expr>, String)>,
    /// The function's result name, visible only inside `ensures`.
    result_name: Option<String>,
    record_index: HashMap<String, u32>,
    record_decls: HashMap<String, RecordDecl>,
    members: HashMap<String, Value>,
    /// Named text types and their sizes (R95).
    texts: HashMap<String, usize>,
    /// Coverage model and state, when compiling for `lane taste`.
    cov: Option<probes::Cover>,
    /// Record types by name, for the fields a set's order names (R103).
    record_infos: HashMap<String, Rc<RecordInfo>>,
}

pub fn compile(program: &Program) -> Ir {
    compile_with(program, None).0
}

/// Compile with coverage probes, for `lane taste`; also gives the
/// coverage model, whose items the probes number.
pub fn compile_covered(program: &Program) -> (Ir, crate::taster::Model) {
    let (ir, cov) = compile_with(program, Some(probes::Cover::default()));
    (ir, cov.expect("coverage").model)
}

fn compile_with(program: &Program, cov: Option<probes::Cover>) -> (Ir, Option<probes::Cover>) {
    let types = program_types(program);
    let record_infos = types.records;
    let mut c = Compiler {
        ir: Ir {
            code: Vec::new(),
            spans: Vec::new(),
            consts: Vec::new(),
            failures: Vec::new(),
            funcs: Vec::new(),
            func_index: HashMap::new(),
            records: Vec::new(),
            layouts: Vec::new(),
            paths: Vec::new(),
            views: Vec::new(),
            shapes: Vec::new(),
            label_sets: Vec::new(),
            specs: Vec::new(),
            conversions: Vec::new(),
            ranges: Vec::new(),
            audits: Vec::new(),
            holes: Vec::new(),
            globals: 0,
            init_entry: 0,
        },
        global_slots: HashMap::new(),
        scopes: Vec::new(),
        next_local: 0,
        contexts: Vec::new(),
        ensures: None,
        result_name: None,
        record_index: HashMap::new(),
        record_decls: HashMap::new(),
        members: types.members,
        texts: types.texts,
        cov,
        record_infos: record_infos.clone(),
        audit: crate::ranges::audit().then(|| program.ranges.clone()),
    };
    for item in &program.items {
        if let Item::Record(r) = item {
            c.record_index
                .insert(r.name.norm.clone(), c.ir.records.len() as u32);
            c.ir.records.push(record_infos[&r.name.norm].clone());
            c.record_decls.insert(r.name.norm.clone(), r.clone());
        }
    }
    // Function table first, so calls can refer to functions defined later.
    for item in &program.items {
        if let Item::Function(f) = item {
            let index = c.ir.funcs.len() as u32;
            c.ir.func_index.insert(f.name.norm.clone(), index);
            c.ir.funcs.push(FuncInfo {
                name: f.name.text.clone(),
                entry: 0,
                slots: 0,
                params: f.params.len() as u8,
                is_procedure: f.is_procedure,
                gives: f.result.is_some(),
                span: f.name.span,
            });
        }
    }
    // Global initialization code.
    c.ir.init_entry = c.ir.code.len() as u32;
    for item in &program.items {
        if let Item::Decl(d) = item {
            let slot = c.ir.globals;
            c.ir.globals += 1;
            c.cov_global(d);
            c.decl(d, Slot::Global(slot));
            c.global_slots.insert(d.name.norm.clone(), slot);
        }
    }
    c.emit(Op::Return, Span::default());
    // Functions.
    for item in &program.items {
        if let Item::Function(f) = item {
            c.function(f);
        }
    }
    (c.ir, c.cov)
}

impl Compiler {
    /// `--audit-checks`: after an arithmetic whose overflow check the
    /// ranges left out natively, check that its value fits 64 bits.
    fn audit_fits(&mut self, span: Span) {
        let Some(proofs) = &self.audit else { return };
        if let Some(proof) = proofs.proof(span, crate::ranges::Obligation::Fits) {
            self.ir.audits.push(proof.to_string());
            let id = (self.ir.audits.len() - 1) as u32;
            self.emit_plain(Op::Audit(id), span);
        }
    }

    fn emit(&mut self, op: Op, span: Span) -> usize {
        if self.cov.is_some() {
            self.cov_site(&op, span);
        }
        self.emit_plain(op, span)
    }

    fn here(&self) -> u32 {
        self.ir.code.len() as u32
    }

    fn patch(&mut self, at: usize, target: u32) {
        match &mut self.ir.code[at] {
            Op::Jump(t) | Op::JumpIfFalse(t) | Op::JumpIfTrue(t) | Op::LogicStart(_, t) => {
                *t = target
            }
            _ => unreachable!("patching a non-jump"),
        }
    }

    fn constant(&mut self, v: Value, span: Span) {
        let i = self.ir.consts.len() as u32;
        self.ir.consts.push(v);
        self.emit(Op::Const(i), span);
    }

    fn failure(&mut self, code: &'static str, message: String, with_call_site: bool) -> u32 {
        self.ir.failures.push(Failure {
            code,
            message,
            with_call_site,
        });
        (self.ir.failures.len() - 1) as u32
    }

    fn declare_local(&mut self, norm: &str) -> u32 {
        let slot = self.next_local;
        self.next_local += 1;
        self.scopes
            .last_mut()
            .expect("scope")
            .insert(norm.to_string(), slot);
        slot
    }

    fn resolve(&self, norm: &str) -> Slot {
        for scope in self.scopes.iter().rev() {
            if let Some(&s) = scope.get(norm) {
                return Slot::Local(s);
            }
        }
        // The checker has already verified that every name is declared.
        Slot::Global(*self.global_slots.get(norm).expect("checked name"))
    }

    fn function(&mut self, f: &Function) {
        let index = self.ir.func_index[&f.name.norm] as usize;
        self.ir.funcs[index].entry = self.here();
        self.cov_entry(f);
        self.scopes = vec![HashMap::new()];
        self.next_local = 0;
        for p in &f.params {
            self.declare_local(&p.name.norm);
        }
        // A single character passed as text is a text of one (R21).
        for (k, p) in f.params.iter().enumerate() {
            if collections::is_text_param(&p.name.norm, p.dims.len()) {
                self.emit(Op::CharAsText(k as u32), p.name.span);
            }
        }
        // R75: exact-size array parameters are checked on entry.
        for (k, p) in f.params.iter().enumerate() {
            for (depth, d) in p.dims.iter().enumerate() {
                if let Some(d) = d {
                    self.expr(d);
                    self.emit(Op::CheckParamLen(k as u32, depth as u8), p.name.span);
                }
            }
        }
        // A named text type's parameter holds text of its size (R95).
        for (k, p) in f.params.iter().enumerate() {
            if let Some(fit) = self.text_fit(&p.name.norm, p.dims.len()) {
                self.emit(Op::FitText(k as u32, fit.0, fit.1), p.name.span);
            }
        }
        // Preconditions, checked on entry (stage 0; proven later).
        self.cov_quiet(true);
        for c in &f.requires {
            self.expr(c);
            let msg = format!("precondition of `{}` failed at the call", f.name.text);
            let id = self.failure("L1013", msg, true);
            self.emit(Op::Check(id), c.span);
        }
        self.cov_quiet(false);
        // Postconditions see the result under its own name.
        self.ensures = if f.ensures.is_empty() {
            None
        } else {
            let slot = f.result.as_ref().map(|r| {
                self.scopes.push(HashMap::new());
                let s = self.declare_local(&r.norm);
                self.scopes.pop();
                s
            });
            Some((slot, f.ensures.clone(), f.name.text.clone()))
        };
        self.result_name = f.result.as_ref().map(|r| r.norm.clone());
        self.block(&f.body);
        let id = self.failure(
            "L0504",
            format!("`{}` ended without `return`", f.name.text),
            false,
        );
        self.emit(Op::FallOff(id), f.body.close);
        self.ir.funcs[index].slots = self.next_local;
        self.ensures = None;
    }

    /// Emit postcondition checks before a return. The returned value (if
    /// any) is on the stack.
    fn emit_ensures(&mut self, has_value: bool, span: Span) {
        let Some((slot, ensures, fname)) = self.ensures.clone() else {
            return;
        };
        if let (true, Some(slot)) = (has_value, slot) {
            self.emit(Op::Set(Slot::Local(slot)), span);
        }
        let mut scope = HashMap::new();
        if let (Some(slot), Some(name)) = (slot, self.result_name.clone()) {
            scope.insert(name, slot);
        }
        self.scopes.push(scope);
        self.cov_quiet(true);
        for c in &ensures {
            self.expr(c);
            let id = self.failure("L1014", format!("postcondition of `{fname}` failed"), true);
            self.emit(Op::Check(id), c.span);
        }
        self.cov_quiet(false);
        self.scopes.pop();
        if let (true, Some(slot)) = (has_value, slot) {
            self.emit(Op::Load(Slot::Local(slot)), span);
        }
    }

    fn block(&mut self, b: &Block) {
        self.scopes.push(HashMap::new());
        for s in &b.stmts {
            self.stmt(s);
        }
        self.scopes.pop();
    }

    /// The collection a value name holds, with a set's order (R103),
    /// numbered for `MakeCollection`.
    fn spec(&mut self, norm: &str, order: &Option<OrderSpec>) -> Option<u32> {
        let spec = collections::spec_with_order(norm, order, &self.texts, &self.record_infos)?;
        self.ir.specs.push(spec);
        Some((self.ir.specs.len() - 1) as u32)
    }

    /// A named text type's fit for a value name with `depth` array sizes.
    fn text_fit(&self, norm: &str, depth: usize) -> Option<(u8, u32)> {
        collections::text_size(norm, &self.texts).map(|n| (depth as u8, n as u32))
    }

    /// Push a collection's starting value: its capacity, then its items
    /// or the collection it copies (R92).
    fn collection_value(&mut self, spec: u32, dims: &[Expr], init: &Init, span: Span) {
        self.expr(&dims[0]);
        match init {
            Init::List { items, .. } => {
                for item in items {
                    if let Init::Expr(e) = item {
                        self.expr(e);
                    }
                }
                self.emit(Op::MakeCollection(spec, items.len() as u32), span);
            }
            Init::Expr(e) => {
                self.expr(e);
                self.emit(Op::CopyCollection(spec), span);
            }
            Init::Fill { span, .. } => {
                let id = self.failure(
                    "L0820",
                    "a collection starts empty (`{}`) or with a list of items".into(),
                    false,
                );
                self.emit(Op::Fail(id), *span);
            }
        }
    }

    fn decl(&mut self, d: &Decl, slot: Slot) {
        if let Some(spec) = self.spec(&d.name.norm, &d.order) {
            self.collection_value(spec, &d.dims, d.value(), d.span);
            let info = DeclInfo {
                sizes: 0,
                pad_text: false,
                bits: None,
                text: None,
            };
            self.emit(Op::Declare(slot, info), d.span);
            return;
        }
        let mut info = DeclInfo {
            sizes: 0,
            pad_text: false,
            bits: bits_width(&d.name.norm),
            text: self.text_fit(&d.name.norm, d.dims.len()),
        };
        match d.value() {
            Init::Fill { value, span } => {
                for dim in &d.dims {
                    self.expr(dim);
                }
                self.expr(value);
                self.emit(Op::MakeFill(d.dims.len() as u8), *span);
            }
            init @ Init::List { .. } => self.init_list(init, &d.dims),
            Init::Expr(e) => {
                if let Some(first) = d.dims.first() {
                    self.expr(first);
                    info.sizes = 1;
                    // Declared text is padded from any text (R21, R97).
                    info.pad_text = matches!(
                        e.kind,
                        ExprKind::Str(_) | ExprKind::Holes { .. } | ExprKind::View { .. }
                    ) || (d.dims.len() == 1 && names::is_text_unit(&d.name.norm));
                }
                self.expr(e);
            }
        }
        self.emit(Op::Declare(slot, info), d.span);
    }

    /// Push the starting value of record field `norm` (with array sizes
    /// `dims`), fitted as a declaration would be.
    fn field_value(&mut self, norm: &str, dims: &[Expr], init: &Init, span: Span) {
        let mut info = DeclInfo {
            sizes: 0,
            pad_text: false,
            bits: bits_width(norm),
            text: self.text_fit(norm, dims.len()),
        };
        match init {
            Init::Fill { value, span } => {
                for dim in dims {
                    self.expr(dim);
                }
                self.expr(value);
                self.emit(Op::MakeFill(dims.len() as u8), *span);
            }
            Init::List { .. } => self.init_list(init, dims),
            Init::Expr(e) => {
                if let Some(first) = dims.first() {
                    self.expr(first);
                    info.sizes = 1;
                    info.pad_text = matches!(
                        e.kind,
                        ExprKind::Str(_) | ExprKind::Holes { .. } | ExprKind::View { .. }
                    );
                }
                self.expr(e);
            }
        }
        self.emit(Op::Fit(info), span);
    }

    /// Compile the indices of a path expression (`a[i].b.c[j]`) from the
    /// root outward, recording its steps. Returns the variable it starts
    /// from, or `None` after pushing the computed value it starts from.
    fn path_parts(&mut self, e: &Expr, steps: &mut Vec<PStep>) -> Option<Slot> {
        match &e.kind {
            ExprKind::Name(n) if !self.members.contains_key(&n.norm) => Some(self.resolve(&n.norm)),
            ExprKind::Index { base, indices } => {
                for i in indices {
                    self.expr(i);
                }
                steps.push(PStep::Index(indices.len()));
                Some(self.resolve(&base.norm))
            }
            ExprKind::Field { base, field } => {
                let root = self.path_parts(base, steps);
                steps.push(PStep::Field(field.norm.clone()));
                root
            }
            ExprKind::Element { base, indices } => {
                let root = self.path_parts(base, steps);
                for i in indices {
                    self.expr(i);
                }
                steps.push(PStep::Index(indices.len()));
                root
            }
            _ => {
                self.expr(e);
                None
            }
        }
    }

    /// Push a view's brackets in order (R84) and give its shape's number.
    fn view_brackets(&mut self, e: &Expr) -> u32 {
        let ExprKind::View {
            start,
            length,
            rest,
            ..
        } = &e.kind
        else {
            unreachable!("a view")
        };
        self.expr(start);
        let mut shape = vec![match length {
            Some(l) => {
                self.expr(l);
                CutKind::Count
            }
            None => CutKind::All,
        }];
        for part in rest {
            self.expr(&part.start);
            shape.push(match &part.length {
                None => CutKind::Index,
                Some(None) => CutKind::All,
                Some(Some(l)) => {
                    self.expr(l);
                    CutKind::Count
                }
            });
        }
        self.ir.shapes.push(shape);
        (self.ir.shapes.len() - 1) as u32
    }

    /// `view := value;` (R84, R113), with the value on the stack: the
    /// path's indices and the view's brackets, then the store.
    fn view_store(&mut self, target: &Expr) {
        let ExprKind::View { base, .. } = &target.kind else {
            unreachable!("a view")
        };
        let mut steps = Vec::new();
        let slot = self
            .path_parts(base, &mut steps)
            .expect("checked assignment target");
        let id = self.add_path(steps);
        let shape = self.view_brackets(target);
        self.emit(Op::ViewStore(slot, id, shape), target.span);
    }

    fn add_path(&mut self, steps: Vec<PStep>) -> u32 {
        self.ir.paths.push(steps);
        (self.ir.paths.len() - 1) as u32
    }

    /// Push the value `grid := { all 0 };` or `row := { a, b, };` stores
    /// (R113): the place's value now, then the fill value or the list,
    /// fitted to the place's sizes as a declaration fits it.
    fn list_value(&mut self, target: &Expr, init: &Init, span: Span) {
        self.expr(target);
        match init {
            Init::Fill { value, span } => {
                self.expr(value);
                self.emit(Op::FillLike, *span);
            }
            _ => {
                self.init_list(init, &[]);
                self.emit(Op::FitLike, span);
            }
        }
    }

    /// Push the value of a list initializer for an array with sizes `dims`.
    /// Each item is fitted to the sizes below its level, as the tree-walker
    /// does: text rows are padded with spaces, other arrays must match.
    fn init_list(&mut self, init: &Init, dims: &[Expr]) {
        match init {
            Init::List { items, open, .. } => {
                let inner = dims.get(1..).unwrap_or(&[]);
                for item in items {
                    self.init_list(item, inner);
                }
                self.emit(Op::MakeList(items.len() as u32), *open);
            }
            Init::Expr(e) => match dims.first() {
                Some(size) => {
                    self.expr(size);
                    self.expr(e);
                    let info = DeclInfo {
                        sizes: 1,
                        pad_text: matches!(e.kind, ExprKind::Str(_) | ExprKind::Holes { .. }),
                        bits: None,
                        text: None,
                    };
                    self.emit(Op::Fit(info), e.span);
                }
                None => self.expr(e),
            },
            Init::Fill { value, span } => {
                // Nested fill inside a list is not produced by the parser
                // for well-formed programs; treat it as a single value.
                self.expr(value);
                self.emit(Op::MakeFill(0), *span);
            }
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        self.cov_statement(s);
        match &s.kind {
            StmtKind::Decl(d) => {
                // The initializer is compiled before the name exists.
                let slot = self.next_local;
                self.next_local += 1;
                self.decl(d, Slot::Local(slot));
                self.scopes
                    .last_mut()
                    .expect("scope")
                    .insert(d.name.norm.clone(), slot);
            }
            StmtKind::Assign { target, value }
                if crate::builtins::in_place_method(target, value).is_some() =>
            {
                // `q := q.add(item);` changes `q` in place (R92).
                let (x, m, args) =
                    crate::builtins::in_place_method(target, value).expect("checked");
                for a in args {
                    self.expr(a);
                }
                let slot = self.resolve(&x.norm);
                self.emit(Op::MethodInPlace(slot, m, args.len() as u8), value.span);
            }
            StmtKind::Assign { target, value } => {
                match &target.kind {
                    ExprKind::Index { base, indices } if self.is_collection(&base.norm) => {
                        // `m[key] := value;` (R92): the value, then the key.
                        self.expr(value);
                        self.expr(&indices[0]);
                        let slot = self.resolve(&base.norm);
                        self.emit(Op::MapStore(slot), target.span);
                    }
                    ExprKind::Name(n) => {
                        self.expr(value);
                        let slot = self.resolve(&n.norm);
                        self.emit(Op::Store(slot), target.span);
                    }
                    ExprKind::View { .. } => {
                        self.expr(value);
                        self.view_store(target);
                    }
                    ExprKind::Index { base, indices } => {
                        for i in indices {
                            self.expr(i);
                        }
                        self.expr(value);
                        let slot = self.resolve(&base.norm);
                        self.emit(Op::StoreIndex(slot, indices.len() as u8), target.span);
                    }
                    _ => {
                        // A field or an element of a field: the value, then
                        // the path's indices (as the tree-walker does).
                        self.expr(value);
                        let mut steps = Vec::new();
                        let slot = self
                            .path_parts(target, &mut steps)
                            .expect("checked assignment target");
                        let id = self.add_path(steps);
                        self.emit(Op::StorePath(slot, id), target.span);
                    }
                }
            }
            StmtKind::AssignList { target, init } => match &target.kind {
                ExprKind::Name(n) => {
                    self.list_value(target, init, s.span);
                    let slot = self.resolve(&n.norm);
                    self.emit(Op::Store(slot), target.span);
                }
                ExprKind::View { .. } => {
                    self.list_value(target, init, s.span);
                    self.view_store(target);
                }
                ExprKind::Index { base, indices } => {
                    // A row: the indices, the value, then the store.
                    for i in indices {
                        self.expr(i);
                    }
                    self.list_value(target, init, s.span);
                    let slot = self.resolve(&base.norm);
                    self.emit(Op::StoreIndex(slot, indices.len() as u8), target.span);
                }
                _ => {
                    // An array field: the value, then the path's indices.
                    self.list_value(target, init, s.span);
                    let mut steps = Vec::new();
                    let slot = self
                        .path_parts(target, &mut steps)
                        .expect("checked assignment target");
                    let id = self.add_path(steps);
                    self.emit(Op::StorePath(slot, id), target.span);
                }
            },
            StmtKind::Discard(e) => {
                self.expr(e);
                self.emit(Op::Pop, s.span);
            }
            StmtKind::On {
                name,
                value,
                branches,
                ..
            } => {
                // Layout:
                //     counter := 0; jump top
                //   restart: counter := counter + 1
                //   top: temp := value
                //     for each branch: if temp matches: body (jump end)
                //     fail (no branch: impossible once checked)
                //   end:
                let counter = self.next_local;
                let temp = self.next_local + 1;
                self.next_local += 2;
                self.constant(Value::Int(0), s.span);
                self.emit(Op::Set(Slot::Local(counter)), s.span);
                let to_top = self.emit(Op::Jump(0), s.span);
                let restart = self.here();
                self.emit(Op::Load(Slot::Local(counter)), s.span);
                self.constant(Value::Int(1), s.span);
                self.emit_plain(Op::Binary(BinOp::Add), s.span);
                self.emit(Op::Set(Slot::Local(counter)), s.span);
                let top = self.here();
                self.patch(to_top, top);
                self.contexts.push(ContextLabel {
                    name: name.norm.clone(),
                    restart,
                    counter,
                    leaves: Vec::new(),
                });
                self.expr(value);
                self.emit(Op::Set(Slot::Local(temp)), value.span);
                let bp = self.cov_on(s, name, branches);
                let mut to_end = Vec::new();
                for (k, b) in branches.iter().enumerate() {
                    self.ir.label_sets.push(b.labels.clone());
                    let set = (self.ir.label_sets.len() - 1) as u32;
                    self.emit(Op::Load(Slot::Local(temp)), value.span);
                    self.emit(Op::Match(set), value.span);
                    let skip = self.emit(Op::JumpIfFalse(0), value.span);
                    self.cov_on_branch(bp, k, set, temp, value.span);
                    self.block(&b.body);
                    to_end.push(self.emit(Op::Jump(0), b.body.close));
                    let next = self.here();
                    self.patch(skip, next);
                }
                let id = self.failure("L1005", "no branch of `on` matches".into(), false);
                self.emit(Op::Fail(id), value.span);
                let end = self.here();
                let label = self.contexts.pop().expect("context");
                for at in label.leaves.into_iter().chain(to_end) {
                    self.patch(at, end);
                }
            }
            StmtKind::Call(e) => {
                if let ExprKind::Call { callee, args } = &e.kind {
                    self.call(callee, args, e.span);
                }
            }
            StmtKind::Return { value: v, cond } => {
                // `return ... if cond;` returns only when the condition holds.
                let skip = cond.as_ref().map(|c| {
                    self.cov_condition(c, || crate::taster::DecisionKind::Guard {
                        verb: "return",
                        context: None,
                    });
                    self.emit(Op::JumpIfFalse(0), s.span)
                });
                match v {
                    Some(e) => {
                        self.expr(e);
                        self.emit_ensures(true, s.span);
                        self.emit(Op::ReturnValue, s.span);
                    }
                    None => {
                        self.emit_ensures(false, s.span);
                        self.emit(Op::Return, s.span);
                    }
                }
                if let Some(at) = skip {
                    let next = self.here();
                    self.patch(at, next);
                }
            }
            StmtKind::Leave { target, cond } | StmtKind::Restart { target, cond } => {
                let is_leave = matches!(s.kind, StmtKind::Leave { .. });
                if let Some(c) = cond {
                    self.cov_condition(c, || crate::taster::DecisionKind::Guard {
                        verb: if is_leave { "leave" } else { "restart" },
                        context: Some(target.text.clone()),
                    });
                }
                let at = match cond {
                    Some(_) => self.emit(Op::JumpIfTrue(0), s.span),
                    None => self.emit(Op::Jump(0), s.span),
                };
                let label = self
                    .contexts
                    .iter_mut()
                    .rev()
                    .find(|l| l.name == target.norm)
                    .expect("checked context target");
                if is_leave {
                    label.leaves.push(at);
                } else {
                    let restart = label.restart;
                    self.patch(at, restart);
                }
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                ..
            } => {
                // Layout:
                //     counter := 0; [array := ...]; jump top
                //   restart: counter := counter + 1
                //   top: arms (or: if counter < length, item := array[counter]) ...
                //   end:
                let counter = self.next_local;
                self.next_local += 1;
                let array = each.as_ref().map(|fe| {
                    let slot = self.next_local;
                    self.next_local += 1;
                    self.expr(&fe.array);
                    // A collection's items, in order (R92).
                    self.emit(Op::Items, fe.array.span);
                    self.emit(Op::Set(Slot::Local(slot)), fe.array.span);
                    slot
                });
                self.constant(Value::Int(0), s.span);
                self.emit(Op::Set(Slot::Local(counter)), s.span);
                let to_top = self.emit(Op::Jump(0), s.span);
                let restart = self.here();
                self.emit(Op::Load(Slot::Local(counter)), s.span);
                self.constant(Value::Int(1), s.span);
                self.emit_plain(Op::Binary(BinOp::Add), s.span);
                self.emit(Op::Set(Slot::Local(counter)), s.span);
                let top = self.here();
                self.patch(to_top, top);
                self.contexts.push(ContextLabel {
                    name: name.norm.clone(),
                    restart,
                    counter,
                    leaves: Vec::new(),
                });
                let mut to_end = Vec::new();
                if let (Some(fe), Some(array)) = (each, array) {
                    // R76: stop when the items run out; otherwise bind the item.
                    let arr = Slot::Local(array);
                    self.emit(Op::Load(Slot::Local(counter)), fe.item.span);
                    self.emit(Op::LengthOf(arr, 0, false), fe.item.span);
                    self.emit(Op::Binary(BinOp::Lt), fe.item.span);
                    self.cov_for_each(name, s.span);
                    to_end.push(self.emit(Op::JumpIfFalse(0), fe.item.span));
                    self.emit(Op::Load(Slot::Local(counter)), fe.item.span);
                    self.emit_plain(Op::LoadIndex(arr, 1), fe.item.span);
                    let item = self.next_local;
                    self.next_local += 1;
                    self.emit(Op::Set(Slot::Local(item)), fe.item.span);
                    let mut scope = HashMap::new();
                    scope.insert(fe.item.norm.clone(), item);
                    self.scopes.push(scope);
                    if let Some(d) = default {
                        self.block(d);
                        to_end.push(self.emit(Op::Jump(0), d.close));
                    }
                    self.scopes.pop();
                } else {
                    for (k, arm) in arms.iter().enumerate() {
                        self.cov_condition(&arm.cond, || crate::taster::DecisionKind::Arm {
                            context: name.text.clone(),
                            index: k,
                        });
                        let skip = self.emit(Op::JumpIfFalse(0), arm.cond.span);
                        self.block(&arm.body);
                        to_end.push(self.emit(Op::Jump(0), arm.body.close));
                        let next = self.here();
                        self.patch(skip, next);
                    }
                    if let Some(d) = default {
                        self.block(d);
                    }
                }
                let end = self.here();
                let label = self.contexts.pop().expect("context");
                for at in label.leaves.into_iter().chain(to_end) {
                    self.patch(at, end);
                }
            }
        }
    }

    fn call(&mut self, callee: &Name, args: &[Expr], span: Span) {
        self.call_on(None, callee, args, span);
    }

    /// Does the name hold a collection (by its unit)?
    fn is_collection(&self, norm: &str) -> bool {
        names::collection_of(norm).is_some()
    }

    /// A language-provided method (collections and text). A receiver that
    /// is a plain name is read in place, not copied; otherwise the receiver
    /// is evaluated first, then the arguments.
    fn method(&mut self, receiver: &Expr, m: Method, args: &[Expr], span: Span) {
        let at = match &receiver.kind {
            ExprKind::Name(n) if !self.members.contains_key(&n.norm) => Some(self.resolve(&n.norm)),
            _ => {
                self.expr(receiver);
                None
            }
        };
        for a in args {
            self.expr(a);
        }
        let op = match at {
            Some(slot) => Op::MethodAt(slot, m, args.len() as u8),
            None => Op::MethodTop(m, args.len() as u8),
        };
        self.emit(op, span);
    }

    /// A call, or with `receiver` the method call `receiver.f(args)`,
    /// which means `f(receiver, args)` (R85).
    fn call_on(&mut self, receiver: Option<&Expr>, callee: &Name, args: &[Expr], span: Span) {
        if let Some(r) = receiver {
            self.expr(r);
        }
        let process = receiver.is_none() && process::NAMES.contains(&callee.norm.as_str());
        for a in args {
            match &a.kind {
                // Text with holes is written exactly (LN-253).
                ExprKind::Holes { parts, .. } if process => self.holes(parts, None, a.span),
                _ => self.expr(a),
            }
        }
        let argc = args.len() + usize::from(receiver.is_some());
        if let (Some(b), None) = (Builtin::from_name(&callee.norm), receiver) {
            self.emit(Op::CallBuiltin(b, args.len() as u8), span);
            if b == Builtin::AbsoluteValue {
                self.audit_fits(span);
            }
        } else {
            let f = self.ir.func_index[&callee.norm];
            self.emit(Op::Call(f, argc as u8), span);
        }
    }

    /// Push a text literal with holes (LN-253): each hole's value, then
    /// `Op::Holes` formats them, padded to `cap` if given.
    fn holes(&mut self, parts: &[HolePart], cap: Option<usize>, span: Span) {
        let mut texts = Vec::new();
        for p in parts {
            match p {
                HolePart::Text(t) => texts.push(Some(t.clone())),
                HolePart::Value(v) => {
                    self.expr(v);
                    texts.push(None);
                }
            }
        }
        self.ir.holes.push((texts, cap));
        let id = (self.ir.holes.len() - 1) as u32;
        self.emit(Op::Holes(id), span);
    }

    fn expr(&mut self, e: &Expr) {
        if self.cov.is_some() && self.cov_value(e) {
            return;
        }
        match &e.kind {
            ExprKind::Holes { parts, cap } => self.holes(parts, *cap, e.span),
            ExprKind::Convert {
                value,
                num,
                add,
                den,
                rounding,
                from,
                to,
            } => {
                self.expr(value);
                self.ir
                    .conversions
                    .push((*num, *add, *den, *rounding, from.clone(), to.clone()));
                let id = (self.ir.conversions.len() - 1) as u32;
                self.emit(Op::Convert(id), e.span);
                self.audit_fits(e.span);
            }
            ExprKind::RangeCheck {
                value,
                low,
                high,
                dest,
                audit,
            } => {
                self.expr(value);
                self.ir
                    .ranges
                    .push((*low, *high, dest.clone(), audit.clone()));
                let id = (self.ir.ranges.len() - 1) as u32;
                self.emit(Op::RangeCheck(id), e.span);
            }
            ExprKind::Int(s) => match s.parse::<i128>() {
                Ok(v) => self.constant(Value::Int(v), e.span),
                Err(_) => {
                    let id = self.failure("L1009", "number too large".into(), false);
                    self.emit(Op::Fail(id), e.span);
                }
            },
            ExprKind::Bits(v) => self.constant(
                Value::Bits {
                    value: *v,
                    width: 0,
                },
                e.span,
            ),
            ExprKind::Bool(b) => self.constant(Value::Bool(*b), e.span),
            ExprKind::Decimal(_) => {
                let id = self.failure(
                    "L1012",
                    "decimal numbers are not supported by the stage 0 interpreter yet".into(),
                    false,
                );
                self.emit(Op::Fail(id), e.span);
            }
            ExprKind::Str(s) => {
                let bytes: Vec<Value> = s.bytes().map(Value::Char).collect();
                let v = if bytes.len() == 1 {
                    bytes.into_iter().next().unwrap()
                } else {
                    Value::array(bytes)
                };
                self.constant(v, e.span);
            }
            ExprKind::Name(n) => {
                if let Some(v) = self.members.get(&n.norm).cloned() {
                    self.constant(v, e.span);
                } else {
                    let slot = self.resolve(&n.norm);
                    self.emit(Op::Load(slot), e.span);
                }
            }
            ExprKind::Null => self.constant(Value::Null, e.span),
            ExprKind::Field { .. } | ExprKind::Element { .. } => {
                let mut steps = Vec::new();
                let root = self.path_parts(e, &mut steps);
                let id = self.add_path(steps);
                match root {
                    Some(slot) => self.emit(Op::LoadPath(slot, id), e.span),
                    None => self.emit(Op::PathTop(id), e.span),
                };
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => match Method::find(&method.norm) {
                Some(m) => self.method(receiver, m, args, e.span),
                None => self.call_on(Some(receiver), method, args, e.span),
            },
            ExprKind::View { base, .. } => {
                // An array read through a variable (`line__text`, a row
                // `grid[1]`, a field) is read in place, not copied first,
                // so a view costs only its window (R84). Indices are
                // evaluated first, then the brackets, and the path is
                // followed last, as in the tree-walker.
                let op = match &base.kind {
                    ExprKind::Name(n) if !self.members.contains_key(&n.norm) => {
                        Some(Op::ViewAt(self.resolve(&n.norm), 0))
                    }
                    ExprKind::Index { base: b, .. } if self.is_collection(&b.norm) => None,
                    ExprKind::Index { .. } | ExprKind::Field { .. } | ExprKind::Element { .. } => {
                        let mut steps = Vec::new();
                        let root = self.path_parts(base, &mut steps);
                        let path = self.add_path(steps);
                        self.ir.views.push((path, base.span));
                        let id = (self.ir.views.len() - 1) as u32;
                        Some(match root {
                            Some(slot) => Op::ViewPath(slot, id, 0),
                            None => Op::ViewPathTop(id, 0),
                        })
                    }
                    _ => None,
                };
                if op.is_none() {
                    self.expr(base);
                }
                let shape = self.view_brackets(e);
                let op = match op {
                    Some(Op::ViewAt(slot, _)) => Op::ViewAt(slot, shape),
                    Some(Op::ViewPath(slot, id, _)) => Op::ViewPath(slot, id, shape),
                    Some(Op::ViewPathTop(id, _)) => Op::ViewPathTop(id, shape),
                    _ => Op::ViewTop(shape),
                };
                self.emit(op, e.span);
            }
            ExprKind::RecordLit { ty, fields, .. } => {
                let decl = self.record_decls[&ty.norm].clone();
                let mut layout = Vec::new();
                for f in fields {
                    let k = decl
                        .fields
                        .iter()
                        .position(|d| d.name.norm == f.name.norm)
                        .expect("checked field");
                    layout.push(k);
                    self.field_value(&f.name.norm, &decl.fields[k].dims, &f.init, f.span);
                }
                self.ir.layouts.push(layout);
                let layout = (self.ir.layouts.len() - 1) as u32;
                let record = self.record_index[&ty.norm];
                self.emit(Op::MakeRecord(record, layout), e.span);
            }
            ExprKind::IsNull { value, negated } => {
                self.expr(value);
                self.emit(Op::IsNull, e.span);
                if *negated {
                    self.emit(Op::Not, e.span);
                }
            }
            // R99: the first position.
            ExprKind::First => self.constant(Value::Int(0), e.span),
            // R99: the last position, the length of what is indexed less one.
            ExprKind::Last { length } => {
                self.expr(length);
                self.constant(Value::Int(1), e.span);
                self.emit_plain(Op::Binary(BinOp::Sub), e.span);
            }
            ExprKind::Index { base, indices } if self.is_collection(&base.norm) => {
                // `m[key]`: the value, or null (R92).
                self.expr(&indices[0]);
                let slot = self.resolve(&base.norm);
                self.emit(Op::MapLoad(slot), e.span);
            }
            ExprKind::Index { base, indices } => {
                for i in indices {
                    self.expr(i);
                }
                let slot = self.resolve(&base.norm);
                self.emit(Op::LoadIndex(slot, indices.len() as u8), e.span);
            }
            ExprKind::Length { base, used } => match &base.kind {
                ExprKind::Name(n) => {
                    let slot = self.resolve(&n.norm);
                    self.emit(Op::LengthOf(slot, 0, *used), e.span);
                }
                ExprKind::Index { base: arr, indices } => {
                    for i in indices {
                        self.expr(i);
                    }
                    let slot = self.resolve(&arr.norm);
                    self.emit(Op::LengthOf(slot, indices.len() as u8, *used), e.span);
                }
                _ => {
                    self.expr(base);
                    self.emit(Op::LengthTop(*used), e.span);
                }
            },
            ExprKind::Call { callee, args } => self.call(callee, args, e.span),
            ExprKind::Restarts(ctx) => {
                let counter = self
                    .contexts
                    .iter()
                    .rev()
                    .find(|l| l.name == ctx.norm)
                    .expect("checked context")
                    .counter;
                self.emit(Op::Load(Slot::Local(counter)), e.span);
            }
            ExprKind::Unary { op, operand } => {
                self.expr(operand);
                let op = match op {
                    UnOp::Neg => Op::Negate,
                    UnOp::Not => Op::Not,
                };
                self.emit(op, e.span);
                self.audit_fits(e.span);
            }
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    self.expr(lhs);
                    let start = self.emit(Op::LogicStart(*op, 0), e.span);
                    self.expr(rhs);
                    self.emit(Op::LogicEnd(*op), e.span);
                    let end = self.here();
                    self.patch(start, end);
                } else {
                    self.expr(lhs);
                    self.expr(rhs);
                    self.emit(Op::Binary(*op), e.span);
                    self.audit_fits(e.span);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Virtual machine
// ---------------------------------------------------------------------------

struct Frame {
    func: u32,
    return_pc: u32,
    base: usize,
    call_span: Span,
}

pub struct Vm<'a> {
    ir: &'a Ir,
    stack: Vec<Value>,
    locals: Vec<Value>,
    globals: Vec<Value>,
    frames: Vec<Frame>,
    base_dir: PathBuf,
    out: &'a mut dyn Write,
    /// Coverage counts, for a program compiled with `compile_covered`.
    cov: Option<Box<crate::taster::Hits>>,
    /// Arguments, standard input and error, and the exit status.
    pub process: Process<'a>,
}

impl<'a> Vm<'a> {
    pub fn new(ir: &'a Ir, base_dir: PathBuf, out: &'a mut dyn Write) -> Self {
        Vm {
            ir,
            stack: Vec::with_capacity(256),
            locals: Vec::with_capacity(1024),
            globals: vec![Value::Int(0); ir.globals as usize],
            frames: Vec::new(),
            base_dir,
            out,
            cov: None,
            process: Process::real(Vec::new()),
        }
    }

    /// Initialize globals, then run the named entry procedure.
    pub fn run_entry(&mut self, entry: &str) -> R<()> {
        self.run(self.ir.init_entry, None)?;
        let norm = entry.to_ascii_lowercase();
        let Some(&index) = self.ir.func_index.get(&norm) else {
            return Err(rt(
                "L0623",
                Span::default(),
                format!("no procedure `{entry}` to start at"),
            ));
        };
        let f = &self.ir.funcs[index as usize];
        if !f.is_procedure || f.params != 0 {
            return Err(rt(
                "L0623",
                f.span,
                format!("the entry point must be `procedure {entry}(void)`"),
            ));
        }
        let gives = f.gives;
        self.run(f.entry, Some(index))?;
        let _ = self.out.flush();
        // The start's result is a member of its status choice, which
        // leaves the process as that member's exit code (R37, R122).
        if gives {
            if let Value::Choice { index, .. } = self.pop() {
                self.process.set_status(index);
            }
        }
        Ok(())
    }

    fn slot_mut(&mut self, slot: Slot) -> &mut Value {
        match slot {
            Slot::Local(i) => {
                let base = self.frames.last().map_or(0, |f| f.base);
                &mut self.locals[base + i as usize]
            }
            Slot::Global(i) => &mut self.globals[i as usize],
        }
    }

    fn slot_ref(&self, slot: Slot) -> &Value {
        match slot {
            Slot::Local(i) => {
                let base = self.frames.last().map_or(0, |f| f.base);
                &self.locals[base + i as usize]
            }
            Slot::Global(i) => &self.globals[i as usize],
        }
    }

    fn pop(&mut self) -> Value {
        self.stack.pop().expect("stack underflow")
    }

    /// Pop `n` indices into a fixed buffer (no allocation).
    fn pop_indices(&mut self, n: u8, span: Span) -> R<([i128; MAX_INDICES], usize)> {
        let n = n as usize;
        if n > MAX_INDICES {
            return Err(rt("L1010", span, "too many array dimensions for stage 0"));
        }
        let mut idx = [0i128; MAX_INDICES];
        for k in (0..n).rev() {
            idx[k] = match self.pop() {
                Value::Int(i) => i,
                // A choice member indexes an array declared with its choice
                // (R102) by its position.
                Value::Choice { index, .. } => index as i128,
                v => {
                    return Err(rt(
                        "L1010",
                        span,
                        format!("expected a number, found a {}", v.kind()),
                    ))
                }
            };
        }
        Ok((idx, n))
    }

    fn push_frame(&mut self, func: u32, return_pc: u32, argc: usize, call_span: Span) {
        let info = &self.ir.funcs[func as usize];
        let base = self.locals.len();
        self.locals
            .resize(base + info.slots.max(argc as u32) as usize, Value::Int(0));
        let args_start = self.stack.len() - argc;
        for (k, v) in self.stack.drain(args_start..).enumerate() {
            self.locals[base + k] = v;
        }
        self.frames.push(Frame {
            func,
            return_pc,
            base,
            call_span,
        });
    }

    /// Run from `pc` until the frame that starts here returns.
    fn run(&mut self, start: u32, func: Option<u32>) -> R<()> {
        let depth = self.frames.len();
        if let Some(f) = func {
            self.push_frame(f, u32::MAX, 0, Span::default());
        }
        let mut pc = start as usize;
        loop {
            let span = self.ir.spans[pc];
            let op = &self.ir.code[pc];
            pc += 1;
            match op {
                Op::Const(i) => {
                    let v = self.ir.consts[*i as usize].clone();
                    self.stack.push(v);
                }
                Op::Load(slot) => {
                    let v = self.slot_ref(*slot).clone();
                    self.stack.push(v);
                }
                Op::Store(slot) => {
                    let v = self.pop();
                    let target = self.slot_mut(*slot);
                    match (&*target, &v) {
                        // Fast paths: same kind of scalar, nothing to check.
                        (Value::Int(_), Value::Int(_))
                        | (Value::Bool(_), Value::Bool(_))
                        | (Value::Char(_), Value::Char(_)) => *target = v,
                        (Value::Bits { width: a, .. }, Value::Bits { width: b, .. }) if a == b => {
                            *target = v
                        }
                        _ => Interp::store_into(target, v, span)?,
                    }
                }
                Op::Set(slot) => {
                    let v = self.pop();
                    *self.slot_mut(*slot) = v;
                }
                Op::Fit(info) => {
                    let v = self.fit(*info, span)?;
                    self.stack.push(v);
                }
                Op::Pop => {
                    self.pop();
                }
                Op::IsNull => {
                    let v = self.pop();
                    self.stack.push(Value::Bool(v == Value::Null));
                }
                Op::MakeRecord(record, layout) => {
                    let info = self.ir.records[*record as usize].clone();
                    let layout = &self.ir.layouts[*layout as usize];
                    let start = self.stack.len() - layout.len();
                    let mut fields = vec![Value::Null; info.fields.len()];
                    for (k, v) in layout.iter().zip(self.stack.drain(start..)) {
                        fields[*k] = v.kept();
                    }
                    self.stack
                        .push(Value::Record(Rc::new(RecordValue { info, fields })));
                }
                Op::LoadPath(slot, path) => {
                    let steps = &self.ir.paths[*path as usize];
                    let idx = self.pop_path_indices(steps, span)?;
                    let v = walk(self.slot_ref(*slot), steps, &idx, span)?.clone();
                    self.stack.push(v);
                }
                Op::PathTop(path) => {
                    let steps = &self.ir.paths[*path as usize];
                    let idx = self.pop_path_indices(steps, span)?;
                    let base = self.pop();
                    let v = walk(&base, steps, &idx, span)?.clone();
                    self.stack.push(v);
                }
                Op::StorePath(slot, path) => {
                    let steps = &self.ir.paths[*path as usize];
                    let idx = self.pop_path_indices(steps, span)?;
                    let v = self.pop();
                    let target = walk_mut(self.slot_mut(*slot), steps, &idx, span)?;
                    Interp::store_into(target, v, span)?;
                }
                Op::Match(set) => {
                    let v = self.pop();
                    let matched = self.ir.label_sets[*set as usize]
                        .iter()
                        .any(|l| label_matches(l, &v));
                    self.stack.push(Value::Bool(matched));
                }
                Op::Declare(slot, info) => {
                    let v = self.fit(*info, span)?;
                    *self.slot_mut(*slot) = v;
                }
                Op::LoadIndex(slot, n) => {
                    let (idx, k) = self.pop_indices(*n, span)?;
                    let v = Interp::index_into(self.slot_ref(*slot), &idx[..k], span)?.clone();
                    self.stack.push(v);
                }
                Op::StoreIndex(slot, n) => {
                    let v = self.pop();
                    let (idx, k) = self.pop_indices(*n, span)?;
                    let mut target = self.slot_mut(*slot);
                    for &i in &idx[..k] {
                        match target {
                            Value::Array(items) => {
                                if i < 0 || i as usize >= items.len() {
                                    return Err(rt(
                                        "L1001",
                                        span,
                                        crate::interp::outside(i, items.len()),
                                    ));
                                }
                                target = &mut items.make_mut()[i as usize];
                            }
                            _ => {
                                return Err(rt(
                                    "L1010",
                                    span,
                                    "indexing something that is not an array",
                                ))
                            }
                        }
                    }
                    Interp::store_into(target, v, span)?;
                }
                Op::LengthOf(slot, n, used) => {
                    let (idx, k) = self.pop_indices(*n, span)?;
                    let v = Interp::index_into(self.slot_ref(*slot), &idx[..k], span)?;
                    let len = length(v, *used, span)?;
                    self.stack.push(Value::Int(len));
                }
                Op::LengthTop(used) => {
                    let v = self.pop();
                    let len = length(&v, *used, span)?;
                    self.stack.push(Value::Int(len));
                }
                Op::Binary(op) => {
                    let r = self.pop();
                    let l = self.pop();
                    let v = match fast_binary(*op, &l, &r) {
                        Some(v) => v,
                        None => Interp::binary(*op, l, r, span)?,
                    };
                    self.stack.push(v);
                }
                Op::Negate => match self.pop() {
                    Value::Int(i) => self.stack.push(Value::Int(-i)),
                    v => {
                        return Err(rt(
                            "L1010",
                            span,
                            format!("invalid operand: a {}", v.kind()),
                        ))
                    }
                },
                Op::Not => match self.pop() {
                    Value::Bool(b) => self.stack.push(Value::Bool(!b)),
                    Value::Bits { value, width } if width != 0 => self.stack.push(Value::Bits {
                        value: !value & mask(width),
                        width,
                    }),
                    v => {
                        return Err(rt(
                            "L1010",
                            span,
                            format!("invalid operand: a {}", v.kind()),
                        ))
                    }
                },
                Op::LogicStart(op, end) => {
                    if let Some(Value::Bool(l)) = self.stack.last() {
                        // Conditions stop early (like Ada's `and then` / `or else`).
                        if (*op == BinOp::And && !*l) || (*op == BinOp::Or && *l) {
                            pc = *end as usize;
                        }
                    }
                }
                Op::LogicEnd(op) => {
                    let r = self.pop();
                    let l = self.pop();
                    match l {
                        Value::Bool(_) => match r {
                            Value::Bool(b) => self.stack.push(Value::Bool(b)),
                            v => {
                                return Err(rt(
                                    "L1010",
                                    span,
                                    format!("expected a condition, found a {}", v.kind()),
                                ))
                            }
                        },
                        l => self.stack.push(Interp::bits_op(*op, l, r, span)?),
                    }
                }
                Op::Jump(t) => pc = *t as usize,
                Op::JumpIfFalse(t) | Op::JumpIfTrue(t) => {
                    let want = matches!(op, Op::JumpIfTrue(_));
                    match self.pop() {
                        Value::Bool(b) => {
                            if b == want {
                                pc = *t as usize;
                            }
                        }
                        v => {
                            return Err(rt(
                                "L1010",
                                span,
                                format!("expected a condition, found a {}", v.kind()),
                            ))
                        }
                    }
                }
                Op::MakeList(n) => {
                    let start = self.stack.len() - *n as usize;
                    let items: Vec<Value> = self.stack.drain(start..).map(Value::kept).collect();
                    self.stack.push(Value::array(items));
                }
                Op::MakeFill(n) => {
                    let v = self.pop();
                    let mut sizes = vec![0usize; *n as usize];
                    for k in (0..*n as usize).rev() {
                        sizes[k] = match self.pop() {
                            Value::Int(i) if i > 0 => i as usize,
                            _ => return Err(rt("L0615", span, "array size must be positive")),
                        };
                    }
                    self.stack.push(Interp::filled(&v, &sizes));
                }
                Op::FillLike => {
                    let fill = self.pop();
                    let place = self.pop();
                    self.stack.push(Interp::filled_like(&place, &fill, span)?);
                }
                Op::FitLike => {
                    let list = self.pop();
                    let place = self.pop();
                    self.stack.push(Interp::fitted_like(&place, list, span)?);
                }
                Op::Call(f, argc) => {
                    let f = *f;
                    let entry = self.ir.funcs[f as usize].entry;
                    self.push_frame(f, pc as u32, *argc as usize, span);
                    pc = entry as usize;
                }
                Op::CallBuiltin(b, argc) => {
                    if let Some(v) = self.builtin(*b, *argc as usize, span)? {
                        self.stack.push(v);
                    }
                }
                Op::Return | Op::ReturnValue => {
                    if self.frames.len() == depth {
                        // The end of the global initialization code.
                        return Ok(());
                    }
                    let frame = self.frames.pop().expect("frame");
                    self.locals.truncate(frame.base);
                    if func.is_some() && self.frames.len() == depth {
                        return Ok(());
                    }
                    pc = frame.return_pc as usize;
                }
                Op::Check(id) => {
                    let ok = match self.pop() {
                        Value::Bool(b) => b,
                        v => {
                            return Err(rt(
                                "L1010",
                                span,
                                format!("expected a condition, found a {}", v.kind()),
                            ))
                        }
                    };
                    if !ok {
                        return Err(self.failure(*id, span));
                    }
                }
                Op::CheckParamLen(slot, depth) => {
                    let want = match self.pop() {
                        Value::Int(n) => n,
                        _ => -1,
                    };
                    let mut at = self.slot_ref(Slot::Local(*slot));
                    for _ in 0..*depth {
                        if let Value::Array(items) = at {
                            if let Some(first) = items.first() {
                                at = first;
                            }
                        }
                    }
                    let got = match at {
                        Value::Array(items) => items.len() as i128,
                        _ => -1,
                    };
                    if got != want {
                        let caller = self.frames.last().map_or(span, |f| f.call_span);
                        return Err(rt(
                            "L1011",
                            caller,
                            format!("a parameter needs {want} elements but the argument has {got}"),
                        ));
                    }
                }
                Op::Fail(id) | Op::FallOff(id) => return Err(self.failure(*id, span)),
                Op::CharAsText(slot) => {
                    let slot = self.slot_mut(Slot::Local(*slot));
                    if matches!(slot, Value::Char(_)) {
                        let v = std::mem::replace(slot, Value::Null);
                        *slot = collections::char_as_text(v);
                    }
                }
                Op::FitText(slot, depth, n) => {
                    let caller = self.frames.last().map_or(span, |f| f.call_span);
                    let slot = self.slot_mut(Slot::Local(*slot));
                    let v = std::mem::replace(slot, Value::Null);
                    *slot = collections::fit_text_at(v, *depth as usize, *n as usize, caller)?;
                }
                Op::MakeCollection(spec, n) => {
                    let start = self.stack.len() - *n as usize;
                    let items: Vec<Value> = self.stack.drain(start..).collect();
                    let mut c = self.new_collection(*spec, span)?;
                    for item in items {
                        c.add(item, span)?;
                    }
                    self.stack.push(Value::Collection(Rc::new(c)));
                }
                Op::CopyCollection(spec) => {
                    let v = self.pop();
                    let c = self.new_collection(*spec, span)?;
                    let mut target = Value::Collection(Rc::new(c));
                    Interp::store_into(&mut target, v, span)?;
                    self.stack.push(target);
                }
                Op::MapLoad(slot) => {
                    let key = self.pop();
                    let v = match self.slot_ref(*slot) {
                        Value::Collection(c) => c.get(key, span)?,
                        other => {
                            return Err(rt(
                                "L1010",
                                span,
                                format!("indexing a {} with a key", other.kind()),
                            ))
                        }
                    };
                    self.stack.push(v);
                }
                Op::MapStore(slot) => {
                    let key = self.pop();
                    let v = self.pop();
                    match self.slot_mut(*slot) {
                        Value::Collection(c) => Rc::make_mut(c).set(key, v, span)?,
                        other => {
                            return Err(rt(
                                "L1010",
                                span,
                                format!("indexing a {} with a key", other.kind()),
                            ))
                        }
                    }
                }
                Op::MethodAt(slot, m, argc) => {
                    let start = self.stack.len() - *argc as usize;
                    let args: Vec<Value> = self.stack.drain(start..).collect();
                    let v = collections::read(*m, self.slot_ref(*slot), &args, span)?;
                    self.stack.push(v);
                }
                Op::MethodInPlace(slot, m, argc) => {
                    let start = self.stack.len() - *argc as usize;
                    let args: Vec<Value> = self.stack.drain(start..).collect();
                    collections::in_place(*m, self.slot_mut(*slot), args, span)?;
                }
                Op::MethodTop(m, argc) => {
                    let start = self.stack.len() - *argc as usize;
                    let args: Vec<Value> = self.stack.drain(start..).collect();
                    let receiver = self.pop();
                    let v = collections::read(*m, &receiver, &args, span)?;
                    self.stack.push(v);
                }
                Op::ViewAt(slot, shape) => {
                    let cuts = self.view_bounds(*shape, span)?;
                    let v = view_of(self.slot_ref(*slot), &cuts, span)?;
                    self.stack.push(v);
                }
                Op::ViewTop(shape) => {
                    let cuts = self.view_bounds(*shape, span)?;
                    let base = self.pop();
                    let v = view_of(&base, &cuts, span)?;
                    self.stack.push(v);
                }
                Op::ViewPath(slot, id, shape) => {
                    let cuts = self.view_bounds(*shape, span)?;
                    let (path, base_span) = self.ir.views[*id as usize];
                    let steps = &self.ir.paths[path as usize];
                    let idx = self.pop_path_indices(steps, base_span)?;
                    let array = walk(self.slot_ref(*slot), steps, &idx, base_span)?;
                    let v = view_of(array, &cuts, span)?;
                    self.stack.push(v);
                }
                Op::ViewPathTop(id, shape) => {
                    let cuts = self.view_bounds(*shape, span)?;
                    let (path, base_span) = self.ir.views[*id as usize];
                    let steps = &self.ir.paths[path as usize];
                    let idx = self.pop_path_indices(steps, base_span)?;
                    let base = self.pop();
                    let array = walk(&base, steps, &idx, base_span)?;
                    let v = view_of(array, &cuts, span)?;
                    self.stack.push(v);
                }
                Op::ViewStore(slot, path, shape) => {
                    let cuts = self.view_bounds(*shape, span)?;
                    let steps = &self.ir.paths[*path as usize];
                    let idx = self.pop_path_indices(steps, span)?;
                    let v = self.pop();
                    let array = walk_mut(self.slot_mut(*slot), steps, &idx, span)?;
                    let sels = collections::view_cuts(array, &cuts, span)?;
                    collections::view_write(array, &sels, v, span)?;
                }
                Op::Items => {
                    let v = self.pop();
                    let items = collections::items_of(v, span)?;
                    self.stack.push(Value::Array(items));
                }
                Op::Holes(id) => {
                    let (texts, cap) = &self.ir.holes[*id as usize];
                    let n = texts.iter().filter(|t| t.is_none()).count();
                    let values = self.stack.split_off(self.stack.len() - n);
                    let texts: Vec<Option<&str>> = texts.iter().map(|t| t.as_deref()).collect();
                    let v = collections::holes_text(&texts, values, *cap);
                    self.stack.push(v);
                }
                Op::Convert(id) => {
                    let (num, add, den, rounding, from, to) = &self.ir.conversions[*id as usize];
                    let v = self.pop();
                    let v = Interp::convert(v, *num, *add, *den, *rounding, from, to, span)?;
                    self.stack.push(v);
                }
                Op::RangeCheck(id) => {
                    let (low, high, dest, audit) = &self.ir.ranges[*id as usize];
                    let v = self.pop();
                    let v = match (Interp::range_check(v, *low, *high, dest, span), audit) {
                        (Err(d), Some(proof)) => {
                            return Err(crate::ranges::audit_error("range", proof, &d))
                        }
                        (r, _) => r?,
                    };
                    self.stack.push(v);
                }
                Op::Audit(id) => {
                    // `--audit-checks`: an overflow check left out natively
                    // (R100) must hold here too: the value fits 64 bits.
                    if let Some(Value::Int(n)) = self.stack.last() {
                        if i64::try_from(*n).is_err() {
                            let d = crate::interp::rt(
                                "L1009",
                                span,
                                format!("{n} doesn't fit 64 bits"),
                            );
                            return Err(crate::ranges::audit_error(
                                "overflow",
                                &self.ir.audits[*id as usize],
                                &d,
                            ));
                        }
                    }
                }
                Op::CovStmt(_)
                | Op::CovEntry(_)
                | Op::CovCond(_)
                | Op::CovDecide(_)
                | Op::CovForEach(_)
                | Op::CovOn(..)
                | Op::CovSite(_) => self.probe(op),
            }
        }
    }

    /// Pop a declaration's starting value (and its size, if `info` says
    /// so) and fit it: pad text, check the size, size bit patterns.
    fn fit(&mut self, info: DeclInfo, span: Span) -> R<Value> {
        let mut v = self.pop();
        if info.sizes == 1 {
            let size = match self.pop() {
                Value::Int(n) => n as usize,
                other => {
                    return Err(rt(
                        "L1010",
                        span,
                        format!("array size must be a number, found a {}", other.kind()),
                    ))
                }
            };
            if let Value::Array(items) = &mut v {
                // A text literal or a view of text is padded (R21, R84).
                if info.pad_text && items.iter().all(|x| matches!(x, Value::Char(_))) {
                    if items.len() > size {
                        return Err(rt("L0620", span, "text is longer than the array"));
                    }
                    items.resize(size, Value::Char(b' '));
                } else if items.len() != size {
                    return Err(rt(
                        "L1011",
                        span,
                        format!("{} items can't initialize an array of {size}", items.len()),
                    ));
                }
            } else if info.pad_text {
                // A one-character literal declared as text.
                let mut items = vec![v];
                items.resize(size, Value::Char(b' '));
                v = Value::array(items);
            }
        }
        if let Some(w) = info.bits {
            v = Interp::size_bits(v, w, span)?;
        }
        if let Some((depth, n)) = info.text {
            v = collections::fit_text_at(v, depth as usize, n as usize, span)?;
        }
        Ok(v.kept())
    }

    /// A new, empty collection: pop its capacity.
    fn new_collection(&mut self, spec: u32, span: Span) -> R<Collection> {
        match self.pop() {
            Value::Int(n) if n > 0 => Ok(Collection::new(
                self.ir.specs[spec as usize].clone(),
                n as usize,
            )),
            _ => Err(rt("L0615", span, "a capacity must be positive")),
        }
    }

    /// Pop a view's brackets (R84), pushed in order, as its shape says.
    fn view_bounds(&mut self, shape: u32, span: Span) -> R<Vec<collections::Cut>> {
        let int = |v: Value| match v {
            Value::Int(i) => Ok(i),
            v => Err(rt(
                "L1010",
                span,
                format!("expected a number, found a {}", v.kind()),
            )),
        };
        let kinds = &self.ir.shapes[shape as usize];
        let mut cuts = vec![collections::Cut::Index(0); kinds.len()];
        for k in (0..kinds.len()).rev() {
            cuts[k] = match kinds[k] {
                CutKind::Index => collections::Cut::Index(int(self.pop())?),
                CutKind::All => collections::Cut::Range(int(self.pop())?, None),
                CutKind::Count => {
                    let length = int(self.pop())?;
                    collections::Cut::Range(int(self.pop())?, Some(length))
                }
            };
        }
        Ok(cuts)
    }

    /// Pop the indices of a path (pushed root first).
    fn pop_path_indices(&mut self, steps: &[PStep], span: Span) -> R<Vec<i128>> {
        let n: usize = steps
            .iter()
            .map(|s| match s {
                PStep::Index(n) => *n,
                PStep::Field(_) => 0,
            })
            .sum();
        let mut idx = vec![0i128; n];
        for k in (0..n).rev() {
            idx[k] = match self.pop() {
                Value::Int(i) => i,
                Value::Choice { index, .. } => index as i128,
                v => {
                    return Err(rt(
                        "L1010",
                        span,
                        format!("expected a number, found a {}", v.kind()),
                    ))
                }
            };
        }
        Ok(idx)
    }

    fn failure(&self, id: u32, span: Span) -> Diagnostic {
        let f = &self.ir.failures[id as usize];
        let d = rt(f.code, span, f.message.clone());
        match (f.with_call_site, self.frames.last()) {
            (true, Some(frame)) => {
                let _ = frame.func;
                d.with_help(format!("called from line {}", frame.call_span.line))
            }
            _ => d,
        }
    }

    /// Run a built-in whose `argc` arguments are on top of the stack.
    fn builtin(&mut self, b: Builtin, argc: usize, span: Span) -> R<Option<Value>> {
        let start = self.stack.len() - argc;
        let mut k = start;
        let stack = &mut self.stack;
        let mut next = || {
            let v = std::mem::replace(&mut stack[k], Value::Int(0));
            k += 1;
            v
        };
        let int = |v: Value| -> R<i128> {
            match v {
                Value::Int(i) => Ok(i),
                v => Err(rt(
                    "L1010",
                    span,
                    format!("expected a number, found a {}", v.kind()),
                )),
            }
        };
        let a0 = if argc > 0 { Some(next()) } else { None };
        let a1 = if argc > 1 { Some(next()) } else { None };
        self.stack.truncate(start);
        let mut args = a0.into_iter().chain(a1);
        if let Builtin::Process(k) = b {
            let ir = self.ir;
            let find = |name: &str| {
                ir.records
                    .iter()
                    .find(|r| r.name.eq_ignore_ascii_case(name))
                    .cloned()
            };
            let name = process::NAMES[k as usize];
            return self
                .process
                .call(name, args.collect(), self.out, &find, span);
        }
        let mut next = || args.next().expect("checked argument count");
        match b {
            Builtin::ReadFile | Builtin::FileLength => {
                let path = next().display();
                let full = self.base_dir.join(&path);
                let bytes = std::fs::read(&full).map_err(|e| {
                    rt(
                        "L1008",
                        span,
                        format!("cannot read `{}`: {e}", full.display()),
                    )
                })?;
                if let Some(pos) = bytes.iter().position(|b| !b.is_ascii()) {
                    return Err(rt(
                        "L1008",
                        span,
                        format!("`{path}` is not ASCII (byte {pos})"),
                    ));
                }
                if b == Builtin::FileLength {
                    return Ok(Some(Value::Int(bytes.len() as i128)));
                }
                Ok(Some(Value::array(
                    bytes.into_iter().map(Value::Char).collect(),
                )))
            }
            Builtin::CharacterCode => match next() {
                Value::Char(c) => Ok(Some(Value::Int(c as i128))),
                v => Err(rt(
                    "L1010",
                    span,
                    format!("expected a character, found a {}", v.kind()),
                )),
            },
            Builtin::CharacterFromCode => {
                let n = int(next())?;
                collections::character_from_code(n, span).map(Some)
            }
            Builtin::Minimum | Builtin::Maximum => {
                let a = next();
                let c = next();
                let less = Interp::less(&a, &c, span)?;
                Ok(Some(if (b == Builtin::Minimum) == less {
                    a
                } else {
                    c
                }))
            }
            Builtin::ToBits(width) => {
                let n = int(next())?;
                if n < 0 || (n as u128) > mask(width) as u128 {
                    return Err(rt(
                        "L1017",
                        span,
                        format!("{n} does not fit in {width} bits"),
                    ));
                }
                Ok(Some(Value::Bits {
                    value: n as u64,
                    width,
                }))
            }
            Builtin::ToByte => crate::interp::to_byte(next(), span).map(Some),
            Builtin::ToCount => match next() {
                Value::Bits { value, .. } => Ok(Some(Value::Int(value as i128))),
                // A whole number in any unit: the same number, as a count.
                Value::Int(n) => Ok(Some(Value::Int(n))),
                v => Err(rt(
                    "L1010",
                    span,
                    format!("expected a bit pattern or a number, found a {}", v.kind()),
                )),
            },
            Builtin::AbsoluteValue => {
                let a = int(next())?;
                a.checked_abs()
                    .map(|v| Some(Value::Int(v)))
                    .ok_or_else(|| rt("L1009", span, "overflow"))
            }
            Builtin::Process(_) => unreachable!("run above"),
        }
    }
}

/// Follow a path's steps into `v`, taking indices from `idx` in order.
fn walk<'v>(mut v: &'v Value, steps: &[PStep], idx: &[i128], span: Span) -> R<&'v Value> {
    let mut k = 0;
    for s in steps {
        match s {
            PStep::Index(n) => {
                v = Interp::index_into(v, &idx[k..k + n], span)?;
                k += n;
            }
            PStep::Field(f) => v = field_ref(v, f, span)?,
        }
    }
    Ok(v)
}

/// The view `cuts` takes of `array` (R84), checked when it is made.
fn view_of(array: &Value, cuts: &[collections::Cut], span: Span) -> R<Value> {
    let sels = collections::view_cuts(array, cuts, span)?;
    Ok(collections::view_read(array, &sels))
}

/// `walk`, for writing.
fn walk_mut<'v>(v: &'v mut Value, steps: &[PStep], idx: &[i128], span: Span) -> R<&'v mut Value> {
    let mut path = Vec::new();
    let mut k = 0;
    for s in steps {
        match s {
            PStep::Index(n) => {
                for &i in &idx[k..k + n] {
                    path.push(Step::Index(i));
                }
                k += n;
            }
            PStep::Field(f) => path.push(Step::Field(f.clone())),
        }
    }
    navigate_mut(v, &path, span)
}

/// `.length` (fixed size) or `.size()` (used length of padded text).
fn length(v: &Value, used: bool, span: Span) -> R<i128> {
    if let Value::Collection(c) = v {
        // R58: the capacity, or how many items are in it now.
        return Ok(if used { c.len() } else { c.capacity } as i128);
    }
    let Value::Array(items) = v else {
        return Err(rt("L1010", span, "`.length` needs an array"));
    };
    if !used {
        return Ok(items.len() as i128);
    }
    if items.iter().any(|v| !matches!(v, Value::Char(_))) {
        return Err(rt("L1010", span, "`.size()` is for text; use `.length`"));
    }
    let mut n = items.len();
    while n > 0 && items[n - 1] == Value::Char(b' ') {
        n -= 1;
    }
    Ok(n as i128)
}

/// Common operations on plain values, without the general checks. Returns
/// `None` when the general path is needed (errors, mixed kinds, literals).
#[inline]
fn fast_binary(op: BinOp, l: &Value, r: &Value) -> Option<Value> {
    match (l, r) {
        (Value::Int(a), Value::Int(b)) => {
            let (a, b) = (*a, *b);
            Some(match op {
                BinOp::Add => Value::Int(a.checked_add(b)?),
                BinOp::Sub => Value::Int(a.checked_sub(b)?),
                BinOp::Mul => Value::Int(a.checked_mul(b)?),
                BinOp::Lt => Value::Bool(a < b),
                BinOp::Le => Value::Bool(a <= b),
                BinOp::Gt => Value::Bool(a > b),
                BinOp::Ge => Value::Bool(a >= b),
                BinOp::Eq => Value::Bool(a == b),
                BinOp::Ne => Value::Bool(a != b),
                _ => return None,
            })
        }
        (
            Value::Bits {
                value: a,
                width: wa,
            },
            Value::Bits {
                value: b,
                width: wb,
            },
        ) if wa == wb && *wa != 0 => {
            let (a, b, w) = (*a, *b, *wa);
            let m = mask(w);
            Some(Value::Bits {
                value: match op {
                    BinOp::WrapAdd => a.wrapping_add(b) & m,
                    BinOp::WrapSub => a.wrapping_sub(b) & m,
                    BinOp::WrapMul => a.wrapping_mul(b) & m,
                    BinOp::And => a & b,
                    BinOp::Or => a | b,
                    BinOp::Xor => a ^ b,
                    _ => return None,
                },
                width: w,
            })
        }
        (Value::Char(a), Value::Char(b)) => Some(Value::Bool(match op {
            BinOp::Eq => a == b,
            BinOp::Ne => a != b,
            BinOp::Lt => a < b,
            BinOp::Le => a <= b,
            BinOp::Gt => a > b,
            BinOp::Ge => a >= b,
            _ => return None,
        })),
        _ => None,
    }
}
