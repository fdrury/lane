//! Code generation from the Lane IR to Thumb-2: one template per
//! instruction, read from the IR's stack code.
//!
//! **Values.** The IR's operand stack is kept in the frame: each depth of
//! the stack has a home of 8 bytes, and every instruction that gives a
//! scalar works in r0:r1 (and r2:r3 for a second operand) and stores its
//! result in its depth's home. A constant, and a scalar slot read whole,
//! wait as what they are until an instruction uses them, so `x + 1`
//! loads `x` once and the constant into a register; at every jump and
//! every place jumped to, each waiting value goes to its home, so every
//! path into a place finds the stack the same. An aggregate (an array, a
//! record, text) is never copied onto the stack: its entry names where
//! it is (the frame, static memory, or behind a parameter's pointer).
//!
//! **Numbers.** Every whole number is 64 bits, two's complement, in a
//! register pair (low word in the even register), as on every engine
//! (LN-350): `adds`/`adcs` and `subs`/`sbcs` with the overflow flag for
//! `+` and `-`, and the runtime's `mul64` and `sdivmod64` for `*`, `/`,
//! `rem` and `mod`. Flags, characters, bit patterns, bytes and choices
//! are the same pair with the high word 0; in memory (arrays and records)
//! each takes its natural width.
//!
//! **Frames.** `push {r3-r11, lr}`, then the frame below it, whose size
//! is patched once the routine is compiled; r11 points at the frame's
//! bottom for the whole routine. Arguments follow AAPCS: the first four
//! words in r0 to r3 (a 64-bit value in an even pair), the rest on the
//! stack, 8-byte aligned; a scalar result in r0:r1, a record or array
//! result through a pointer in r0. An array is passed as its address and
//! its lengths, a record or text as its address: Lane parameters are
//! read-only, so nothing is copied.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::asm::*;
use super::data::Data;
use super::runtime::{self, Rt};
use crate::ast::{BinOp, Rounding};
use crate::diag::{render_human, Diagnostic};
use crate::ir::{self, CutKind, Decision, Op, PStep, Program, Slot};
use crate::span::Span;
use crate::types::{Dim, Type};
use crate::value::Value;

#[path = "kernel.rs"]
pub mod kernel;
#[path = "text.rs"]
mod text;

/// A code generation error: a build error with its diagnostic.
pub type G<T> = Result<T, Diagnostic>;

/// The diagnostic for what this back end doesn't compile yet (L1300).
pub fn unsupported(span: Span, what: impl Into<String>) -> Diagnostic {
    Diagnostic::error(
        "L1300",
        span,
        format!(
            "the cortex-m4 back end doesn't compile {} yet",
            what.into()
        ),
    )
    .with_help("`lane run` runs every stage 0 program, and `lane build` for an x86-64 target covers more; the Cortex-M target compiles a subset that grows (LN-2000)")
}

/// A scalar's machine type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sc {
    I64,
    Flag,
    Char,
    Bits(u8),
    Choice,
    /// A binary32 float: its bits in the low word (LN-2004).
    F32,
}

impl Sc {
    /// Bytes in an array or a record.
    pub fn size(self) -> u32 {
        match self {
            Sc::I64 => 8,
            Sc::Flag | Sc::Char => 1,
            Sc::Bits(8) => 1,
            Sc::Bits(16) => 2,
            Sc::Bits(32) | Sc::Choice | Sc::F32 => 4,
            Sc::Bits(_) => 8,
        }
    }
}

/// How a value is laid out in memory.
#[derive(Clone, Debug, PartialEq)]
pub enum Lay {
    Sc(Sc),
    /// Elements in row-major order.
    Arr(Box<Lay>, Vec<u64>),
    /// Its length (a 32-bit word), 4 bytes of padding, then its
    /// characters.
    Text(u64),
    Rec(Rc<RecLay>),
    /// A nullable value: the value (a scalar in 8 bytes, or a record),
    /// then a presence byte (1 present, 0 null) in a double word of its
    /// own. A null one is all zeros.
    Null(Box<Lay>),
}

/// Where a nullable value's presence byte is: after its value.
fn presence_at(inner: &Lay) -> u64 {
    match inner {
        Lay::Sc(_) => 8,
        l => align8(l.size()),
    }
}

#[derive(Debug, PartialEq)]
pub struct RecLay {
    pub name: String,
    pub fields: Vec<(String, u32, Lay)>,
    pub size: u32,
}

fn align8(n: u64) -> u64 {
    n.div_ceil(8) * 8
}

impl Lay {
    pub fn size(&self) -> u64 {
        match self {
            Lay::Sc(s) => s.size() as u64,
            Lay::Arr(e, dims) => dims.iter().product::<u64>() * e.size(),
            Lay::Text(cap) => 8 + align8(*cap),
            Lay::Rec(r) => r.size as u64,
            Lay::Null(b) => presence_at(b) + 8,
        }
    }

    fn align(&self) -> u64 {
        match self {
            Lay::Sc(s) => s.size() as u64,
            Lay::Arr(e, _) => e.align(),
            _ => 8,
        }
    }
}

/// Where an aggregate is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// At this offset in the frame.
    Frame(u32),
    /// Static memory: a symbol and an offset.
    Static(u32, u32),
    /// Behind the pointer in this frame word, plus an offset.
    Ptr(u32, u32),
}

/// One value of the IR's operand stack, as compiled so far.
#[derive(Clone, Debug)]
enum V {
    /// A scalar constant.
    Imm(i64, Sc),
    /// A scalar slot, read whole, not yet loaded.
    Slot(Slot, Sc),
    /// A scalar in its depth's home.
    Home(Sc),
    /// An aggregate where it is, with its layout.
    Agg(Place, Lay),
    /// An array parameter (or a view of one): the frame word holding its
    /// address, then its lengths, one word each; its element and rank.
    Dyn(u32, Lay, usize),
    /// A text parameter: its block's address and capacity, in a frame
    /// double word.
    DynText(u32),
    /// Text literal in read-only data: its block's symbol and length.
    Str(u32, u64),
    /// Text with holes, written part by part where `write_output` takes
    /// it: its holes' values.
    Holes(u32, Vec<V>),
    /// What a failure stands for: never used, since it never returns.
    Never,
    /// `null`, before it is stored.
    Null,
    /// `{ all := v }` stored into a view (`Op::FillLike` of a view, then
    /// `Op::ViewStore`): the frame double word holding `v`.
    Fill(u32, Sc),
}

/// Where a slot lives.
#[derive(Clone, Debug)]
enum SlotLoc {
    /// A scalar in 8 bytes.
    Sc(Place, Sc),
    /// An aggregate.
    Agg(Place, Lay),
    /// An array parameter: the frame word of its address and lengths.
    Dyn(u32, Lay, usize),
    /// A text parameter.
    DynText(u32),
    /// A record parameter: the frame word of its address.
    RecPtr(u32, Lay),
}

/// A word of an argument list, for AAPCS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    W32,
    W64,
}

/// Where an argument word goes: a register (the even one of a pair for a
/// 64-bit value), or an offset in the stack arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArgLoc {
    Reg(u8),
    Stack(u32),
}

/// AAPCS's base procedure call standard for words and double words:
/// r0 to r3 in order, a double word in an even pair, and once a value
/// goes to the stack, every later one does, each aligned to its size.
fn assign(items: &[Item]) -> (Vec<ArgLoc>, u32) {
    let mut ncrn = 0u8;
    let mut nsaa = 0u32;
    let mut out = Vec::new();
    for it in items {
        match it {
            Item::W32 => {
                if ncrn < 4 {
                    out.push(ArgLoc::Reg(ncrn));
                    ncrn += 1;
                } else {
                    out.push(ArgLoc::Stack(nsaa));
                    nsaa += 4;
                }
            }
            Item::W64 => {
                if ncrn % 2 == 1 {
                    ncrn += 1;
                }
                if ncrn + 1 < 4 || ncrn == 2 {
                    out.push(ArgLoc::Reg(ncrn));
                    ncrn += 2;
                } else {
                    ncrn = 4;
                    nsaa = nsaa.div_ceil(8) * 8;
                    out.push(ArgLoc::Stack(nsaa));
                    nsaa += 8;
                }
            }
        }
    }
    (out, nsaa.div_ceil(8) * 8)
}

/// A failure path, placed after the routine's code.
struct Stub {
    label: Label,
    record: u32,
    /// What goes in r2:r3 and r4:r5 first.
    args: Vec<StubArg>,
    /// A bounds failure: the records for an empty array and for a
    /// position before first (`record` is the one past last).
    bounds: Option<[u32; 2]>,
}

#[derive(Clone, Copy)]
enum StubArg {
    /// Argument 0 is r0:r1 at the jump (kept in r6:r7 by the check).
    A0FromR6,
    /// Argument 1 is in r8:r9 at the jump.
    A1FromR8,
    /// Argument 0 is the calling line, in this frame word.
    Line(u32),
    /// Argument 2 is the word in this frame word (unsigned).
    Word2(u32),
}

pub struct FnInfo {
    pub label: Label,
    /// Each parameter's words, for AAPCS.
    items: Vec<Vec<Item>>,
    /// A result through a pointer: its layout.
    agg_result: Option<Lay>,
    pub frame: u32,
    pub callees: Vec<usize>,
    /// A failure in it names the line it was called from.
    needs_line: bool,
}

/// The state of the routine being compiled.
#[derive(Default)]
struct FnState {
    frame: u32,
    slots: Vec<Option<SlotLoc>>,
    homes: Vec<u32>,
    stack: Vec<V>,
    labels: HashMap<u32, Label>,
    depth_at: HashMap<u32, usize>,
    stubs: Vec<Stub>,
    reachable: bool,
    epilogue: Option<Label>,
    result_ptr: Option<u32>,
    out_area: u32,
    calls: Vec<usize>,
    /// The frame word holding the line this routine was called from.
    line_slot: Option<u32>,
    /// A recursive routine's cycle state to put back when it returns:
    /// the frame words saving the outer measures, the cycle's static
    /// state, and how many measures (`Op::RecursionEnter`).
    recursion: Option<(u32, u32, usize)>,
}

pub struct Gen<'a> {
    pub ir: &'a Program,
    pub a: Asm,
    pub d: Data,
    pub rt: Rt,
    files: Vec<(String, String)>,
    pub funcs: Vec<FnInfo>,
    globals: HashMap<u32, SlotLoc>,
    sites: HashMap<u32, Vec<usize>>,
    members: HashMap<String, u32>,
    records: HashMap<String, Rc<RecLay>>,
    f: FnState,
    records_written: HashMap<Vec<u8>, u32>,
    pub uses_fpu: bool,
    current: Option<usize>,
    /// The instruction being compiled.
    at: u32,
    pub init_frame: u32,
    pub init_calls: Vec<usize>,
    /// The checks the instruction being compiled asked about, and
    /// whether it was compiled (not unreachable): every kept check of a
    /// compiled instruction must have been asked about, so none is left
    /// out unseen.
    asked: std::cell::RefCell<HashSet<String>>,
    compiled: bool,
    /// A word of static memory: the line of the call being made, which
    /// the routine called copies into its frame (`called from line N`).
    call_line: u32,
    /// Each recursion cycle's static state: the calls of it running (a
    /// word, then a spare one), then its measures, two words each.
    cycle_state: HashMap<u32, u32>,
    /// Every failure path left in the code, as the x86-64 listing traces
    /// them: a check's stub, and a statement that stops each time it runs
    /// (LN-2009, `--checks none`).
    pub trace: crate::native::listing::Trace,
    /// The length of the view just made, when it has one dimension and
    /// its brackets are known when compiling and inside its array.
    known_view_len: Option<u64>,
    /// The text routines (`text.rs`), once a method needs them.
    text_rt: Option<(Label, Label)>,
    /// Oven, when the program has tasks (`kernel.rs`, LN-2005).
    pub kern: Option<kernel::Kern>,
}

const FP: Reg = R11;

fn is_scalar_type(t: &Type) -> Option<Sc> {
    Some(match t {
        Type::Whole => Sc::I64,
        Type::Flag => Sc::Flag,
        Type::Character => Sc::Char,
        Type::Bits(0) => Sc::Bits(64),
        Type::Bits(w) => Sc::Bits(*w),
        Type::Byte => Sc::Bits(8),
        Type::Choice(_) => Sc::Choice,
        Type::Float32 => Sc::F32,
        _ => return None,
    })
}

impl<'a> Gen<'a> {
    pub fn new(ir: &'a Program, files: Vec<(String, String)>) -> Gen<'a> {
        let mut a = Asm::new();
        let mut d = Data::default();
        let rt = Rt::emit(&mut a, &mut d);
        let call_line = d.bss(4, 4);
        let mut members = HashMap::new();
        for (_, ms) in &ir.choices {
            for (k, m) in ms.iter().enumerate() {
                members.insert(m.norm.clone(), k as u32);
            }
        }
        let mut sites: HashMap<u32, Vec<usize>> = HashMap::new();
        for (k, s) in ir.sites.iter().enumerate() {
            sites.entry(s.at).or_default().push(k);
        }
        Gen {
            ir,
            a,
            d,
            rt,
            files,
            funcs: Vec::new(),
            globals: HashMap::new(),
            sites,
            members,
            records: HashMap::new(),
            f: FnState::default(),
            records_written: HashMap::new(),
            uses_fpu: false,
            current: None,
            at: 0,
            init_frame: 0,
            init_calls: Vec::new(),
            asked: Default::default(),
            compiled: false,
            call_line,
            cycle_state: HashMap::new(),
            trace: Default::default(),
            known_view_len: None,
            text_rt: None,
            kern: None,
        }
    }

    fn sp(&self, at: u32) -> Span {
        self.ir.spans[at as usize]
    }

    /// Whether instruction `at`'s check of `kind` is kept (R100).
    fn kept(&self, at: u32, code: &str) -> bool {
        self.asked.borrow_mut().insert(code.to_string());
        match self.sites.get(&at) {
            None => true,
            Some(list) => list.iter().any(|&k| {
                let s = &self.ir.sites[k];
                s.code == code && s.decision == Decision::Kept
            }),
        }
    }

    /// Every check of instruction `at` is its template's own.
    fn asked_all(&self, at: u32) {
        for &k in self.sites.get(&at).map(Vec::as_slice).unwrap_or(&[]) {
            self.asked
                .borrow_mut()
                .insert(self.ir.sites[k].code.to_string());
        }
    }

    /// The `n`th site of instruction `at` with this code, kept or not.
    fn kept_nth(&self, at: u32, code: &str, n: usize) -> bool {
        self.asked.borrow_mut().insert(code.to_string());
        match self.sites.get(&at) {
            None => true,
            Some(list) => {
                let of: Vec<_> = list
                    .iter()
                    .filter(|&&k| self.ir.sites[k].code == code)
                    .collect();
                match of.get(n) {
                    Some(&&k) => self.ir.sites[k].decision == Decision::Kept,
                    None => of.is_empty(),
                }
            }
        }
    }

    // ----- layouts -----

    fn record_lay(&mut self, name: &str, span: Span) -> G<Rc<RecLay>> {
        if let Some(r) = self.records.get(name) {
            return Ok(r.clone());
        }
        let Some(rt) = self.ir.record_types.iter().find(|r| r.name.norm == name) else {
            return Err(unsupported(span, format!("the record `{name}`")));
        };
        if rt.wide.iter().any(|w| w.is_some()) {
            return Err(unsupported(span, "a record with 128-bit fields"));
        }
        let mut fields = Vec::new();
        let mut off = 0u64;
        for (fname, dims) in &rt.fields {
            let elem = self.lay_of_name(&fname.norm, fname.span)?;
            let lay = if dims.is_empty() {
                elem
            } else {
                let mut ds = Vec::new();
                for d in dims {
                    match d {
                        Some(n) => ds.push(*n),
                        None => return Err(unsupported(span, "a record field of unknown size")),
                    }
                }
                match elem {
                    Lay::Text(_) if ds.len() == 1 => Lay::Text(ds[0]),
                    e => Lay::Arr(Box::new(e), ds),
                }
            };
            let al = lay.align();
            off = off.div_ceil(al) * al;
            fields.push((fname.norm.clone(), off as u32, lay.clone()));
            off += lay.size();
        }
        let r = Rc::new(RecLay {
            name: name.to_string(),
            fields,
            size: align8(off.max(8)) as u32,
        });
        self.records.insert(name.to_string(), r.clone());
        Ok(r)
    }

    /// What a field's name says its element is.
    fn lay_of_name(&mut self, norm: &str, span: Span) -> G<Lay> {
        let unit = crate::names::unit(norm).unwrap_or("");
        if self.ir.record_types.iter().any(|r| r.name.norm == unit) {
            return Ok(Lay::Rec(self.record_lay(unit, span)?));
        }
        if self.ir.choices.iter().any(|(n, _)| n.norm == unit) {
            return Ok(Lay::Sc(Sc::Choice));
        }
        if let Some(base) = crate::names::nullable_base(unit) {
            // A nullable field (`x__count_i_n`): what its base unit holds.
            let name = norm.split_once("__").map_or("", |(n, _)| n);
            return match self.lay_of_name(&format!("{name}__{base}"), span)? {
                inner @ (Lay::Sc(_) | Lay::Rec(_)) => Ok(Lay::Null(Box::new(inner))),
                _ => Err(unsupported(span, "a nullable array or text")),
            };
        }
        Ok(Lay::Sc(match unit {
            "flag" => Sc::Flag,
            "character" => Sc::Char,
            "text" => return Ok(Lay::Text(0)),
            "bits8" | "byte" => Sc::Bits(8),
            "bits16" => Sc::Bits(16),
            "bits32" => Sc::Bits(32),
            "bits64" => Sc::Bits(64),
            u if u.ends_with("_i") || u.ends_with("_q") || u.is_empty() => Sc::I64,
            _ if self.ir.widths.of_name(norm) == Some(crate::floats::Width::B32) => Sc::F32,
            _ => return Err(unsupported(span, format!("a value named `{norm}`"))),
        }))
    }

    /// The layout of a value of static type `t`.
    fn lay_of(&mut self, t: &Type, span: Span) -> G<Lay> {
        if let Some(s) = is_scalar_type(t) {
            return Ok(Lay::Sc(s));
        }
        match t {
            Type::Record(r) => Ok(Lay::Rec(self.record_lay(r, span)?)),
            Type::Text(Dim::Fixed(n)) => Ok(Lay::Text(*n)),
            Type::Array(e, dims) => {
                let elem = self.lay_of(e, span)?;
                let mut ds = Vec::new();
                for d in dims {
                    match d {
                        Dim::Fixed(n) => ds.push(*n),
                        Dim::Dynamic => {
                            return Err(unsupported(
                                span,
                                "an array of a size known only when running",
                            ))
                        }
                    }
                }
                if matches!(elem, Lay::Text(_)) {
                    return Err(unsupported(span, "an array of texts"));
                }
                Ok(Lay::Arr(Box::new(elem), ds))
            }
            Type::Float | Type::Float32 => Err(unsupported(span, "floats")),
            Type::Wide(w) => Err(unsupported(span, format!("{w}-bit whole numbers"))),
            Type::Nullable(t) => match self.lay_of(t, span)? {
                inner @ (Lay::Sc(_) | Lay::Rec(_)) => Ok(Lay::Null(Box::new(inner))),
                _ => Err(unsupported(span, "a nullable array or text")),
            },
            Type::Collection(_) => Err(unsupported(span, "collections")),
            other => Err(unsupported(span, format!("a value of type {other:?}"))),
        }
    }

    /// A slot's layout, from its declared sizes where its type has none.
    fn slot_lay(&mut self, info: &ir::SlotInfo) -> G<Lay> {
        let span = info.name.span;
        match &info.ty {
            Type::Array(e, dims) if dims.iter().any(|d| *d == Dim::Dynamic) => {
                let mut ds = Vec::new();
                for (k, d) in dims.iter().enumerate() {
                    match (d, info.dims.get(k).copied().flatten()) {
                        (Dim::Fixed(n), _) => ds.push(*n),
                        (Dim::Dynamic, Some(n)) if n > 0 => ds.push(n as u64),
                        _ => {
                            return Err(unsupported(
                                span,
                                "an array of a size known only when running",
                            ))
                        }
                    }
                }
                let elem = self.lay_of(e, span)?;
                Ok(Lay::Arr(Box::new(elem), ds))
            }
            Type::Text(Dim::Dynamic) => match info.dims.first().copied().flatten() {
                Some(n) => Ok(Lay::Text(n as u64)),
                None => Err(unsupported(span, "text of a size known only when running")),
            },
            t => self.lay_of(t, span),
        }
    }

    // ----- frame -----

    fn alloc(&mut self, size: u64, align: u64) -> u32 {
        let al = align.max(4) as u32;
        let at = self.f.frame.div_ceil(al) * al;
        self.f.frame = at + size.max(4) as u32;
        at
    }

    fn home(&mut self, depth: usize) -> u32 {
        while self.f.homes.len() <= depth {
            let h = self.alloc(8, 8);
            self.f.homes.push(h);
        }
        self.f.homes[depth]
    }

    // ----- records (failures) -----

    fn record(&mut self, d: &Diagnostic) -> u32 {
        let (file, source) = self
            .files
            .get(d.span.file as usize)
            .or(self.files.first())
            .map_or(("", ""), |(f, s)| (f.as_str(), s.as_str()));
        let text = render_human(d, file, source);
        let bytes = runtime::encode_record(&text);
        if let Some(&s) = self.records_written.get(&bytes) {
            return s;
        }
        let s = self.d.rodata(&bytes, 1);
        self.records_written.insert(bytes, s);
        s
    }

    fn stub(&mut self, d: &Diagnostic, args: Vec<StubArg>) -> Label {
        self.trace.stubs.push((0, d.code, d.span));
        let record = self.record(d);
        let label = self.a.new_label();
        self.f.stubs.push(Stub {
            label,
            record,
            args,
            bounds: None,
        });
        label
    }

    /// A bounds failure (L1001), as `value::outside` words it: argument 0
    /// the position, argument 1 its dimension's length; the stub picks
    /// the message.
    fn bounds_stub(&mut self, span: Span, dim: Option<usize>) -> Label {
        self.trace.stubs.push((0, "L1001", span));
        let within = crate::value::in_dimension(dim);
        let p0 = "\u{1}p0\u{1}";
        let past = self.record(&Diagnostic::error(
            "L1001",
            span,
            format!("{p0} is past last (\u{1}p1\u{1}){within}"),
        ));
        let empty = self.record(&Diagnostic::error(
            "L1001",
            span,
            format!("{p0} is outside an empty array{within}"),
        ));
        let before = self.record(&Diagnostic::error(
            "L1001",
            span,
            format!("{p0} is before first{within}"),
        ));
        let label = self.a.new_label();
        self.f.stubs.push(Stub {
            label,
            record: past,
            args: vec![StubArg::A0FromR6, StubArg::A1FromR8],
            bounds: Some([empty, before]),
        });
        label
    }

    fn fail_now(&mut self, d: &Diagnostic) {
        self.trace.stops.push((d.code, d.span));
        let rec = self.record(d);
        self.a.data_address(R0, rec, 0);
        self.a.bl(self.rt.fail);
    }

    fn emit_stubs(&mut self) {
        for s in std::mem::take(&mut self.f.stubs) {
            self.a.bind(s.label);
            for arg in &s.args {
                match arg {
                    StubArg::A0FromR6 => {
                        self.a.mov(R2, R6);
                        self.a.mov(R3, R7);
                    }
                    StubArg::Line(w) => {
                        self.a.ldr(R2, FP, *w as i64);
                        self.a.movw(R3, 0);
                    }
                    StubArg::A1FromR8 => {
                        self.a.mov(R4, R8);
                        self.a.mov(R5, R9);
                    }
                    StubArg::Word2(w) => {
                        self.a.ldr(R0, FP, *w as i64);
                        self.a.movw(R1, 0);
                        self.a.data_address(R12, self.rt.arg2, 0);
                        self.a.str(R0, R12, 0);
                        self.a.str(R1, R12, 4);
                    }
                }
            }
            if let Some([empty, before]) = s.bounds {
                // r2:r3 the position, r4:r5 the length: before first,
                // then an empty array, then past last (with the last
                // position as argument 1).
                let (not_before, not_empty) = (self.a.new_label(), self.a.new_label());
                self.a.cmp_imm(R3, 0);
                self.a.bcond(Cond::Ge, not_before);
                self.a.data_address(R0, before, 0);
                self.a.bl(self.rt.fail);
                self.a.bind(not_before);
                self.a.alu(Alu::Orr, true, R0, R4, R5);
                self.a.bcond(Cond::Ne, not_empty);
                self.a.data_address(R0, empty, 0);
                self.a.bl(self.rt.fail);
                self.a.bind(not_empty);
                self.a.alu_imm(Alu::Sub, true, R4, R4, 1);
                self.a.alu_imm(Alu::Sbc, false, R5, R5, 0);
                self.a.data_address(R0, s.record, 0);
                self.a.bl(self.rt.fail);
            } else {
                self.a.data_address(R0, s.record, 0);
                self.a.bl(self.rt.fail);
            }
        }
    }

    // ----- loading and storing scalars -----

    /// The address of `p` (plus `extra`) in `rd`.
    fn addr(&mut self, rd: Reg, p: Place, extra: i64) {
        match p {
            Place::Frame(off) => self.a.add_const(rd, FP, off as i64 + extra),
            Place::Static(s, off) => self.a.data_address(rd, s, off as i64 + extra),
            Place::Ptr(w, off) => {
                self.a.ldr(rd, FP, w as i64);
                self.a.add_const(rd, rd, off as i64 + extra);
            }
        }
    }

    /// Load a scalar of 8 bytes (a slot or a home) from `p` into lo:hi.
    fn load8(&mut self, lo: Reg, hi: Reg, p: Place) {
        match p {
            Place::Frame(off) => {
                self.a.ldr(lo, FP, off as i64);
                self.a.ldr(hi, FP, off as i64 + 4);
            }
            _ => {
                self.addr(R10, p, 0);
                self.a.ldr(lo, R10, 0);
                self.a.ldr(hi, R10, 4);
            }
        }
    }

    fn store8(&mut self, lo: Reg, hi: Reg, p: Place) {
        match p {
            Place::Frame(off) => {
                self.a.str(lo, FP, off as i64);
                self.a.str(hi, FP, off as i64 + 4);
            }
            _ => {
                self.addr(R10, p, 0);
                self.a.str(lo, R10, 0);
                self.a.str(hi, R10, 4);
            }
        }
    }

    /// Load an element of type `sc` at `[base, #off]` into lo:hi.
    fn load_elem(&mut self, sc: Sc, lo: Reg, hi: Reg, base: Reg, off: i64) {
        match sc.size() {
            8 => {
                self.a.ldr(lo, base, off);
                self.a.ldr(hi, base, off + 4);
                return;
            }
            4 => self.a.ldr(lo, base, off),
            2 => self.a.mem(true, Size::H, lo, base, off),
            _ => self.a.mem(true, Size::B, lo, base, off),
        }
        self.a.movw(hi, 0);
    }

    fn store_elem(&mut self, sc: Sc, lo: Reg, hi: Reg, base: Reg, off: i64) {
        match sc.size() {
            8 => {
                self.a.str(lo, base, off);
                self.a.str(hi, base, off + 4);
            }
            4 => self.a.str(lo, base, off),
            2 => self.a.mem(false, Size::H, lo, base, off),
            _ => self.a.mem(false, Size::B, lo, base, off),
        }
    }

    fn slot_loc(&mut self, s: Slot, span: Span) -> G<SlotLoc> {
        match s {
            Slot::Local(k) => self
                .f
                .slots
                .get(k as usize)
                .cloned()
                .flatten()
                .ok_or_else(|| unsupported(span, "a value used before its storage is known")),
            Slot::Global(k) => match self.globals.get(&k) {
                Some(l) => Ok(l.clone()),
                None => {
                    let info = &self.ir.global_names[k as usize];
                    let lay = self.slot_lay(&info.clone())?;
                    let loc = match lay {
                        Lay::Sc(sc) => {
                            let sym = self.d.bss(8, 8);
                            SlotLoc::Sc(Place::Static(sym, 0), sc)
                        }
                        lay => {
                            let sym = self.d.bss(lay.size() as u32, 8);
                            SlotLoc::Agg(Place::Static(sym, 0), lay)
                        }
                    };
                    self.globals.insert(k, loc.clone());
                    Ok(loc)
                }
            },
        }
    }

    /// Put a scalar value in lo:hi.
    fn load(&mut self, v: &V, depth: usize, lo: Reg, hi: Reg, span: Span) -> G<()> {
        match v {
            V::Imm(x, _) => {
                self.a.mov32(lo, *x as u32);
                self.a.mov32(hi, (*x >> 32) as u32);
            }
            V::Slot(s, _) => match self.slot_loc(*s, span)? {
                SlotLoc::Sc(p, _) => self.load8(lo, hi, p),
                _ => return Err(unsupported(span, "this value here")),
            },
            V::Home(_) => {
                let h = self.home(depth);
                self.load8(lo, hi, Place::Frame(h));
            }
            // A nullable value used as a value is known present (R82, the
            // checker proves it): its value, with no check.
            V::Agg(p, Lay::Null(inner)) if matches!(**inner, Lay::Sc(_)) => self.load8(lo, hi, *p),
            V::Never => {}
            _ => {
                return Err(unsupported(
                    span,
                    "an array, record or text where a single value is used",
                ))
            }
        }
        Ok(())
    }

    fn sc_of_v(v: &V) -> Option<Sc> {
        match v {
            V::Imm(_, s) | V::Slot(_, s) | V::Home(s) => Some(*s),
            V::Agg(_, Lay::Null(inner)) => match **inner {
                Lay::Sc(s) => Some(s),
                _ => None,
            },
            _ => None,
        }
    }

    /// Store `v` (at depth `d`) into `p` of layout `lay`: a scalar into a
    /// nullable place is its value and the presence byte; anything else
    /// is `store_agg`'s.
    fn store_into(&mut self, v: &V, d: usize, p: Place, lay: &Lay, span: Span, at: u32) -> G<()> {
        if let Lay::Null(inner) = lay {
            if matches!(**inner, Lay::Sc(_)) && matches!(v, V::Imm(..) | V::Slot(..) | V::Home(_)) {
                self.load(v, d, R0, R1, span)?;
                self.store8(R0, R1, p);
                self.set_present(p, inner);
                return Ok(());
            }
        }
        self.store_agg(v, p, lay, span, at)
    }

    /// The presence byte of a nullable value at `p` set.
    fn set_present(&mut self, p: Place, inner: &Lay) {
        self.addr(R0, p, 0);
        self.a.movw(R1, 1);
        self.a
            .mem(false, Size::B, R1, R0, presence_at(inner) as i64);
    }

    /// Pop the top value: (it, its depth).
    fn pop(&mut self) -> (V, usize) {
        let v = self.f.stack.pop().unwrap_or(V::Never);
        (v, self.f.stack.len())
    }

    /// Pop a scalar into lo:hi.
    fn pop_into(&mut self, lo: Reg, hi: Reg, span: Span) -> G<Sc> {
        let (v, d) = self.pop();
        self.load(&v, d, lo, hi, span)?;
        Ok(Self::sc_of_v(&v).unwrap_or(Sc::I64))
    }

    /// Push the scalar in r0:r1 to its home.
    fn push_r0(&mut self, sc: Sc) {
        let d = self.f.stack.len();
        let h = self.home(d);
        self.store8(R0, R1, Place::Frame(h));
        self.f.stack.push(V::Home(sc));
    }

    /// Every waiting value to its home, before a jump or a place jumped
    /// to.
    fn flush(&mut self, span: Span) -> G<()> {
        for d in 0..self.f.stack.len() {
            let v = self.f.stack[d].clone();
            match v {
                V::Imm(..) | V::Slot(..) => {
                    let sc = Self::sc_of_v(&v).unwrap();
                    self.load(&v, d, R0, R1, span)?;
                    let h = self.home(d);
                    self.store8(R0, R1, Place::Frame(h));
                    self.f.stack[d] = V::Home(sc);
                }
                V::Home(_) | V::Never => {}
                _ => {
                    return Err(unsupported(
                        span,
                        "an array, record or text value kept across a branch",
                    ))
                }
            }
        }
        Ok(())
    }

    fn label_at(&mut self, at: u32) -> Label {
        if let Some(&l) = self.f.labels.get(&at) {
            return l;
        }
        let l = self.a.new_label();
        self.f.labels.insert(at, l);
        l
    }

    // ----- routines -----

    /// The words a parameter of slot type `t` takes.
    fn param_items(&mut self, info: &ir::SlotInfo) -> G<Vec<Item>> {
        let span = info.name.span;
        Ok(match &info.ty {
            t if is_scalar_type(t).is_some() => vec![Item::W64],
            Type::Array(_, dims) => vec![Item::W32; 1 + dims.len()],
            Type::Text(_) => vec![Item::W32, Item::W32],
            Type::Record(_) => vec![Item::W32],
            Type::Nullable(_) => {
                self.lay_of(&info.ty, span)?;
                vec![Item::W32]
            }
            Type::Connection(..) => vec![Item::W64],
            t => {
                self.lay_of(t, span)?;
                return Err(unsupported(span, "this parameter"));
            }
        })
    }

    pub fn declare_funcs(&mut self) -> G<()> {
        for k in 0..self.ir.funcs.len() {
            let f = &self.ir.funcs[k];
            let label = self.a.new_label();
            self.a.name_label(label, &f.name.replace(':', "."));
            let needs_line = (f.entry..f.end).any(|at| match self.ir.code[at as usize] {
                Op::Check(id) | Op::Fail(id) | Op::FallOff(id) => {
                    self.ir.failures[id as usize].with_call_site
                }
                Op::RecursionEnter(_, first) => {
                    (first..first + 3).any(|id| self.ir.failures[id as usize].with_call_site)
                }
                _ => false,
            });
            let mut items = Vec::new();
            for p in 0..f.params as usize {
                let info = f.locals[p].clone();
                items.push(self.param_items(&info).unwrap_or_default());
            }
            let agg_result = match &f.ty {
                Type::Void => None,
                t if is_scalar_type(t).is_some() => None,
                t => self.lay_of(&t.clone(), f.span).ok(),
            };
            self.funcs.push(FnInfo {
                label,
                items,
                agg_result,
                frame: 0,
                callees: Vec::new(),
                needs_line,
            });
        }
        Ok(())
    }

    /// Compile the routine `index` (or the initialisation code with
    /// `None`) at `label`.
    pub fn compile(&mut self, index: Option<usize>, label: Label) -> G<()> {
        self.current = index;
        let (start, end, body_span) = match index {
            Some(k) => {
                let f = &self.ir.funcs[k];
                (f.entry, f.end, f.span)
            }
            None => (self.ir.init_entry, self.ir.init_end, Span::default()),
        };
        self.f = FnState::default();
        self.f.reachable = true;
        // Jump targets, and the depth of the stack at each.
        self.depths(start, end);
        self.a.bind(label);
        self.a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]);
        self.a.mov(R10, SP);
        let frame_at = self.a.imm32_later(R12);
        self.a.alu(Alu::Sub, false, SP, SP, R12);
        self.a.mov(FP, SP);
        let epilogue = self.a.new_label();
        self.f.epilogue = Some(epilogue);
        if let Some(k) = index {
            self.prologue_params(k)?;
            if self.funcs[k].needs_line {
                let w = self.alloc(4, 4);
                self.a.data_address(R12, self.call_line, 0);
                self.a.ldr(R12, R12, 0);
                self.a.str(R12, FP, w as i64);
                self.f.line_slot = Some(w);
            }
        }
        let mut at = start;
        while at < end {
            at = self.op(at, end)?;
        }
        // The epilogue: sp back to the saved registers, and return.
        self.a.bind(epilogue);
        if let Some((saved, state, count)) = self.f.recursion {
            // One call of the cycle fewer, and the caller's measures back
            // (r0:r1, the result, are left alone).
            self.a.data_address(R12, state, 0);
            self.a.ldr(R2, R12, 0);
            self.a.alu_imm(Alu::Sub, false, R2, R2, 1);
            self.a.str(R2, R12, 0);
            for k in 0..count as i64 {
                self.a.ldr(R2, FP, saved as i64 + 8 * k);
                self.a.ldr(R3, FP, saved as i64 + 8 * k + 4);
                self.a.str(R2, R12, 8 + 8 * k);
                self.a.str(R3, R12, 12 + 8 * k);
            }
        }
        let frame_at2 = self.a.imm32_later(R12);
        self.a.alu(Alu::Add, false, SP, FP, R12);
        self.a.pop(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, PC]);
        self.emit_stubs();
        let frame = (self.f.frame.div_ceil(8) * 8).max(8);
        self.a.patch_imm32(frame_at, frame);
        self.a.patch_imm32(frame_at2, frame);
        let _ = body_span;
        if let Some(k) = index {
            self.funcs[k].frame = frame + 40 + self.f.out_area;
            self.funcs[k].callees = std::mem::take(&mut self.f.calls);
        } else {
            self.init_frame = frame + 40 + self.f.out_area;
            self.init_calls = std::mem::take(&mut self.f.calls);
        }
        Ok(())
    }

    fn depths(&mut self, start: u32, end: u32) {
        let mut depth = 0usize;
        let mut live = true;
        for at in start..end {
            if let Some(&d) = self.f.depth_at.get(&at) {
                depth = d;
                live = true;
            }
            let _ = live;
            let op = &self.ir.code[at as usize];
            let (pops, pushes) = self.ir.effect(at);
            let here = depth;
            let after = here.saturating_sub(pops) + usize::from(pushes);
            if let Some(t) = op.target() {
                let d = match op {
                    Op::LogicStart(..) => here,
                    _ => after,
                };
                self.f.depth_at.insert(t, d);
                if !self.f.labels.contains_key(&t) {
                    let l = self.a.new_label();
                    self.f.labels.insert(t, l);
                }
            }
            depth = after;
            if matches!(
                op,
                Op::Jump(_) | Op::Return | Op::ReturnValue | Op::FallOff(_)
            ) {
                live = false;
            }
        }
    }

    /// Store the incoming arguments into the parameters' slots.
    fn prologue_params(&mut self, k: usize) -> G<()> {
        let f = &self.ir.funcs[k];
        let nparams = f.params as usize;
        self.f.slots = vec![None; f.locals.len().max(f.slots as usize)];
        let mut items: Vec<Item> = Vec::new();
        if self.funcs[k].agg_result.is_some() {
            items.push(Item::W32);
        }
        let first_param = items.len();
        let mut starts = Vec::new();
        for p in 0..nparams {
            starts.push(items.len());
            if self.funcs[k].items[p].is_empty() {
                let info = f.locals[p].clone();
                self.param_items(&info)?;
            }
            items.extend(self.funcs[k].items[p].clone());
        }
        let _ = first_param;
        let (locs, _) = assign(&items);
        let word = |g: &mut Gen, item: usize, dst: u32| {
            let words = if items[item] == Item::W64 { 2 } else { 1 };
            match locs[item] {
                ArgLoc::Reg(r) => {
                    for w in 0..words {
                        g.a.str(Reg(r + w), FP, dst as i64 + 4 * w as i64);
                    }
                }
                ArgLoc::Stack(s) => {
                    for w in 0..words {
                        g.a.ldr(R12, R10, 40 + s as i64 + 4 * w as i64);
                        g.a.str(R12, FP, dst as i64 + 4 * w as i64);
                    }
                }
            }
        };
        if self.funcs[k].agg_result.is_some() {
            let at = self.alloc(4, 4);
            self.f.result_ptr = Some(at);
            word(self, 0, at);
        }
        for p in 0..nparams {
            let info = self.ir.funcs[k].locals[p].clone();
            let span = info.name.span;
            // A double word takes 8 bytes, a word 4.
            let bytes: u64 = self.funcs[k].items[p]
                .iter()
                .map(|i| if *i == Item::W64 { 8 } else { 4 })
                .sum();
            let at = self.alloc(bytes, 8);
            let mut off = at;
            for (j, item) in self.funcs[k].items[p].clone().iter().enumerate() {
                word(self, starts[p] + j, off);
                off += if *item == Item::W64 { 8 } else { 4 };
            }
            let loc = match &info.ty {
                t if is_scalar_type(t).is_some() => {
                    SlotLoc::Sc(Place::Frame(at), is_scalar_type(t).unwrap())
                }
                Type::Connection(..) => SlotLoc::Sc(Place::Frame(at), Sc::I64),
                Type::Array(e, dims) => {
                    let elem = self.lay_of(e, span)?;
                    SlotLoc::Dyn(at, elem, dims.len())
                }
                Type::Text(_) => SlotLoc::DynText(at),
                Type::Record(r) => SlotLoc::RecPtr(at, Lay::Rec(self.record_lay(r, span)?)),
                Type::Nullable(_) => SlotLoc::RecPtr(at, self.lay_of(&info.ty, span)?),
                _ => return Err(unsupported(span, "this parameter")),
            };
            self.f.slots[p] = Some(loc);
        }
        Ok(())
    }

    /// Storage for a local slot, the first time it is declared.
    fn local(&mut self, k: u32, span: Span) -> G<SlotLoc> {
        if let Some(Some(l)) = self.f.slots.get(k as usize) {
            return Ok(l.clone());
        }
        let info = match self.current {
            Some(f) => self.ir.funcs[f].locals.get(k as usize).cloned(),
            None => None,
        };
        let Some(info) = info else {
            return Err(unsupported(span, "a local of the initialisation code"));
        };
        let lay = self.slot_lay(&info)?;
        let loc = match lay {
            Lay::Sc(sc) => SlotLoc::Sc(Place::Frame(self.alloc(8, 8)), sc),
            lay => {
                let at = self.alloc(lay.size(), 8);
                SlotLoc::Agg(Place::Frame(at), lay)
            }
        };
        if self.f.slots.len() <= k as usize {
            self.f.slots.resize(k as usize + 1, None);
        }
        self.f.slots[k as usize] = Some(loc.clone());
        Ok(loc)
    }

    fn slot_storage(&mut self, s: Slot, span: Span) -> G<SlotLoc> {
        match s {
            Slot::Local(k) => self.local(k, span),
            Slot::Global(_) => self.slot_loc(s, span),
        }
    }

    // ----- instructions -----

    /// Compile instruction `at`; the next to compile. A kept run-time
    /// check its template didn't ask about is refused, never dropped.
    fn op(&mut self, at: u32, end: u32) -> G<u32> {
        self.asked.borrow_mut().clear();
        self.compiled = false;
        let next = self.op_inner(at, end)?;
        if self.compiled {
            for &k in self.sites.get(&at).map(Vec::as_slice).unwrap_or(&[]) {
                let s = &self.ir.sites[k];
                if s.decision == Decision::Kept && !self.asked.borrow().contains(s.code) {
                    return Err(unsupported(
                        self.sp(at),
                        format!("keeping the run-time check {} here", s.code),
                    ));
                }
            }
        }
        Ok(next)
    }

    fn op_inner(&mut self, at: u32, end: u32) -> G<u32> {
        let span = self.sp(at);
        if let Some(&l) = self.f.labels.get(&at) {
            if self.f.reachable {
                self.flush(span)?;
            }
            let depth = self.f.depth_at.get(&at).copied().unwrap_or(0);
            if !self.f.reachable {
                self.f.stack = vec![V::Home(Sc::I64); depth];
            } else {
                // Everything is home: the types are kept.
                self.f.stack.truncate(depth);
                while self.f.stack.len() < depth {
                    self.f.stack.push(V::Home(Sc::I64));
                }
            }
            self.a.bind(l);
            self.f.reachable = true;
        }
        if !self.f.reachable {
            return Ok(at + 1);
        }
        self.compiled = true;
        self.at = at;
        let op = self.ir.code[at as usize].clone();
        let ty = self.ir.ty(at).clone();
        match op {
            Op::CovStmt(_)
            | Op::CovEntry(_)
            | Op::CovCond(_)
            | Op::CovDecide(_)
            | Op::CovForEach(_)
            | Op::CovOn(..)
            | Op::CovSite(_) => {}
            Op::Pop => {
                self.pop();
            }
            Op::First => self.f.stack.push(V::Imm(0, Sc::I64)),
            Op::Last => {
                let (v, d) = self.pop();
                if let V::Imm(n, _) = v {
                    self.f.stack.push(V::Imm(n - 1, Sc::I64));
                } else {
                    self.load(&v, d, R0, R1, span)?;
                    self.a.alu_imm(Alu::Sub, true, R0, R0, 1);
                    self.a.alu_imm(Alu::Sbc, false, R1, R1, 0);
                    self.push_r0(Sc::I64);
                }
            }
            Op::Const(k) => {
                let v = self.ir.consts[k as usize].clone();
                self.constant(&v, &ty, span)?;
            }
            Op::Load(s) => {
                // A whole-number constant is its value: sizes written with
                // one stay known when compiling.
                let info = match (s, self.current) {
                    (Slot::Global(g), _) => self.ir.global_names.get(g as usize),
                    (Slot::Local(l), Some(f)) => self.ir.funcs[f].locals.get(l as usize),
                    _ => None,
                };
                let known = info
                    .filter(|i| is_scalar_type(&i.ty) == Some(Sc::I64))
                    .and_then(|i| i.konst)
                    .and_then(|k| i64::try_from(k).ok());
                if let Some(k) = known {
                    self.f.stack.push(V::Imm(k, Sc::I64));
                    return Ok(at + 1);
                }
                let loc = self.slot_storage(s, span)?;
                self.f.stack.push(match loc {
                    SlotLoc::Sc(_, sc) => V::Slot(s, sc),
                    SlotLoc::Agg(p, lay) => V::Agg(p, lay),
                    SlotLoc::Dyn(w, e, n) => V::Dyn(w, e, n),
                    SlotLoc::DynText(w) => V::DynText(w),
                    SlotLoc::RecPtr(w, lay) => V::Agg(Place::Ptr(w, 0), lay),
                });
            }
            Op::Store(s) | Op::Set(s) => self.store_slot(s, span, at)?,
            Op::Declare(s, info) => {
                if info.sizes == 1 {
                    // The size under the value: a text's capacity or an
                    // array's length, which the slot's layout has.
                    let v = self.f.stack.pop().unwrap_or(V::Never);
                    let (size, _) = self.pop();
                    let loc = self.slot_storage(s, span)?;
                    self.check_size(&size, &v, &loc, info.as_text, span)?;
                    self.f.stack.push(v);
                }
                if info.text.is_some() {
                    return Err(unsupported(span, "named text types"));
                }
                self.store_slot(s, span, at)?;
            }
            Op::Fit(info) => {
                if info.text.is_some() || (info.sizes == 0 && info.as_text) {
                    return Err(unsupported(span, "this fitting of a value"));
                }
                if info.sizes == 1 {
                    // A value fitted to a size (`value::fit_into_text`, the
                    // VM's `fit`): every size and length here is known when
                    // compiling, so the check is decided now (L1011).
                    let v = self.f.stack.pop().unwrap_or(V::Never);
                    let (size, _) = self.pop();
                    self.asked.borrow_mut().insert("L1011".to_string());
                    let V::Imm(size, _) = size else {
                        return Err(unsupported(span, "a size known only when running"));
                    };
                    if info.as_text {
                        // Text gets the capacity: a copy of that layout.
                        let ok = match &v {
                            V::Str(..) => true,
                            V::Agg(_, Lay::Text(n)) => *n as i64 <= size,
                            _ => false,
                        };
                        if !ok || !(0..=1 << 20).contains(&size) {
                            return Err(unsupported(span, "this fitting of a value"));
                        }
                        let lay = Lay::Text(size as u64);
                        let p = self.make_place(&lay);
                        self.store_agg(&v, p, &lay, span, at)?;
                        self.f.stack.push(V::Agg(p, lay));
                    } else {
                        let V::Agg(_, Lay::Arr(_, dims)) = &v else {
                            return Err(unsupported(span, "this fitting of a value"));
                        };
                        if dims[0] as i64 != size {
                            let d = Diagnostic::error(
                                "L1011",
                                span,
                                format!("{} items can't initialize an array of {size}", dims[0]),
                            );
                            self.fail_now(&d);
                            self.f.reachable = false;
                        }
                        self.f.stack.push(v);
                    }
                }
            }
            Op::Binary(b) => self.binary(b, at, &ty, span)?,
            Op::Negate => {
                if let Some(V::Imm(x, Sc::I64)) = self.f.stack.last() {
                    if let Some(v) = x.checked_neg() {
                        self.f.stack.pop();
                        self.f.stack.push(V::Imm(v, Sc::I64));
                        return Ok(at + 1);
                    }
                }
                let sc = self.pop_into(R0, R1, span)?;
                if sc == Sc::F32 {
                    // The sign bit, as IEEE negation does: a finite value
                    // stays finite, so the kept L1009 can never stop.
                    self.kept(at, "L1009");
                    self.a.mov32(R12, 0x8000_0000);
                    self.a.alu(Alu::Eor, false, R0, R0, R12);
                    self.push_r0(Sc::F32);
                    return Ok(at + 1);
                }
                if sc != Sc::I64 {
                    return Err(unsupported(span, "this negation"));
                }
                if self.kept(at, "L1009") {
                    let stub = self.stub(
                        &Diagnostic::error(
                            "L1009",
                            span,
                            crate::semantics::Fault::Overflow.message(),
                        ),
                        vec![],
                    );
                    self.a.alu_imm(Alu::Rsb, true, R0, R0, 0);
                    self.a.movw(R12, 0);
                    self.a.alu(Alu::Sbc, true, R1, R12, R1);
                    self.a.bcond(Cond::Vs, stub);
                } else {
                    runtime::negate64(&mut self.a, R0, R1);
                }
                self.push_r0(Sc::I64);
            }
            Op::Not => {
                let sc = self.pop_into(R0, R1, span)?;
                match sc {
                    Sc::Flag => self.a.alu_imm(Alu::Eor, false, R0, R0, 1),
                    Sc::Bits(w) => {
                        self.a.mvn(R0, R0);
                        self.a.mvn(R1, R1);
                        self.mask_bits(w);
                    }
                    _ => return Err(unsupported(span, "`not` on this value")),
                }
                self.push_r0(sc);
            }
            Op::LogicStart(op, target) => {
                // Bit patterns don't stop early: `and` and `or` are per bit,
                // at `LogicEnd` (as the VM does).
                let top = self.f.stack.last().and_then(Self::sc_of_v);
                if matches!(top, Some(Sc::Bits(_))) {
                    return Ok(at + 1);
                }
                self.flush(span)?;
                let d = self.f.stack.len() - 1;
                let h = self.home(d);
                self.a.ldr(R0, FP, h as i64);
                self.a.cmp_imm(R0, 0);
                let l = self.label_at(target);
                match op {
                    BinOp::And => self.a.bcond(Cond::Eq, l),
                    BinOp::Or => self.a.bcond(Cond::Ne, l),
                    _ => return Err(unsupported(span, "this condition")),
                }
            }
            Op::LogicEnd(op) => {
                let left = is_scalar_type(&ty);
                if let Some(Sc::Bits(w)) = left {
                    let (r, rd) = self.pop();
                    let (l, ld) = self.pop();
                    self.load(&l, ld, R0, R1, span)?;
                    self.load(&r, rd, R2, R3, span)?;
                    self.bits_op(op, w, span)?;
                    self.push_r0(Sc::Bits(w));
                    return Ok(at + 1);
                }
                // The right side is the result.
                let sc = self.pop_into(R0, R1, span)?;
                self.pop();
                self.push_r0(sc);
            }
            Op::Jump(t) => {
                self.flush(span)?;
                let l = self.label_at(t);
                self.a.b(l);
                self.f.reachable = false;
            }
            Op::JumpIfFalse(t) | Op::JumpIfTrue(t) => {
                let cond = self.pop_cond(span)?;
                self.flush(span)?;
                let l = self.label_at(t);
                let c = if matches!(op, Op::JumpIfTrue(_)) {
                    cond
                } else {
                    cond.invert()
                };
                self.a.bcond(c, l);
            }
            Op::MakeFill(n) => self.make_fill(n, at, &ty, span)?,
            Op::FillLike => {
                // `{ all := v }` stored where an array is (R113): an array
                // of its sizes, each element `v`.
                let (fill, fd) = self.pop();
                let (place, _) = self.pop();
                let (e, dims) = match place {
                    V::Agg(_, Lay::Arr(e, dims)) => (e, dims),
                    // A view, whose lengths are known only when running:
                    // the value, kept for the store into the view (any
                    // other use of it is refused).
                    V::Dyn(_, Lay::Sc(sc), _) if !matches!(sc, Sc::Bits(_)) => {
                        self.load(&fill, fd, R0, R1, span)?;
                        let off = self.alloc(8, 8);
                        self.store8(R0, R1, Place::Frame(off));
                        self.f.stack.push(V::Fill(off, sc));
                        return Ok(at + 1);
                    }
                    _ => {
                        return Err(unsupported(
                            span,
                            "`fill like` of a view or an array parameter",
                        ))
                    }
                };
                let Lay::Sc(sc) = *e else {
                    let lay = Lay::Arr(e.clone(), dims.clone());
                    let p = self.make_place(&lay);
                    let count: u64 = dims.iter().product();
                    self.fill_copies(p, &e, count, &fill, span)?;
                    self.f.stack.push(V::Agg(p, lay));
                    return Ok(at + 1);
                };
                let lay = Lay::Arr(e, dims.clone());
                let p = self.make_place(&lay);
                let count: u64 = dims.iter().product();
                if count > 0 {
                    self.load(&fill, fd, R0, R1, span)?;
                    self.addr(R2, p, 0);
                    self.a.mov32(R3, count as u32);
                    let top = self.a.new_label();
                    self.a.bind(top);
                    self.store_elem(sc, R0, R1, R2, 0);
                    self.a.addw(R2, R2, sc.size() as u16);
                    self.a.alu_imm(Alu::Sub, true, R3, R3, 1);
                    self.a.bcond(Cond::Ne, top);
                }
                self.f.stack.push(V::Agg(p, lay));
            }
            Op::MakeList(n) => self.make_list(n, &ty, span)?,
            Op::MakeRecord(r, layout) => self.make_record(r, layout, span)?,
            Op::LoadIndex(s, n) => self.load_index(s, n, at, span)?,
            Op::StoreIndex(s, n) => self.store_index(s, n, at, span)?,
            Op::LengthOf(s, n, used) => {
                let loc = self.slot_storage(s, span)?;
                let mut idx = Vec::new();
                for _ in 0..n {
                    idx.push(self.pop());
                }
                for (v, d) in idx.iter().rev() {
                    self.load(v, *d, R0, R1, span)?;
                }
                match loc {
                    SlotLoc::Agg(_, Lay::Arr(_, dims)) if (n as usize) < dims.len() => {
                        self.f.stack.push(V::Imm(dims[n as usize] as i64, Sc::I64))
                    }
                    SlotLoc::Agg(_, Lay::Text(cap)) if n == 0 && !used => {
                        self.f.stack.push(V::Imm(cap as i64, Sc::I64))
                    }
                    SlotLoc::Agg(p, Lay::Text(_)) if n == 0 => {
                        self.addr(R2, p, 0);
                        self.a.ldr(R0, R2, 0);
                        self.a.movw(R1, 0);
                        self.push_r0(Sc::I64);
                    }
                    SlotLoc::DynText(w) if n == 0 && !used => {
                        self.a.ldr(R0, FP, w as i64 + 4);
                        self.a.movw(R1, 0);
                        self.push_r0(Sc::I64);
                    }
                    SlotLoc::Dyn(w, _, rank) if (n as usize) < rank => {
                        self.a.ldr(R0, FP, w as i64 + 4 + 4 * n as i64);
                        self.a.movw(R1, 0);
                        self.push_r0(Sc::I64);
                    }
                    SlotLoc::DynText(w) if n == 0 => {
                        self.a.ldr(R2, FP, w as i64);
                        self.a.ldr(R0, R2, 0);
                        self.a.movw(R1, 0);
                        self.push_r0(Sc::I64);
                    }
                    _ => return Err(unsupported(span, "this length")),
                }
            }
            Op::LengthTop(used) => {
                let (v, _) = self.pop();
                match v {
                    V::Agg(_, Lay::Text(cap)) if !used => {
                        self.f.stack.push(V::Imm(cap as i64, Sc::I64))
                    }
                    V::Agg(p, Lay::Text(_)) => {
                        self.addr(R2, p, 0);
                        self.a.ldr(R0, R2, 0);
                        self.a.movw(R1, 0);
                        self.push_r0(Sc::I64);
                    }
                    V::Agg(_, Lay::Arr(_, dims)) => {
                        self.f.stack.push(V::Imm(dims[0] as i64, Sc::I64))
                    }
                    V::Str(_, n) => self.f.stack.push(V::Imm(n as i64, Sc::I64)),
                    V::Dyn(w, _, _) => {
                        self.a.ldr(R0, FP, w as i64 + 4);
                        self.a.movw(R1, 0);
                        self.push_r0(Sc::I64);
                    }
                    _ => return Err(unsupported(span, "this length")),
                }
            }
            Op::LengthDim(k) => {
                let (v, _) = self.pop();
                let k = k as usize;
                match v {
                    V::Agg(_, Lay::Arr(_, dims)) if k < dims.len() => {
                        self.f.stack.push(V::Imm(dims[k] as i64, Sc::I64))
                    }
                    V::Dyn(w, _, rank) if k < rank as usize => {
                        self.a.ldr(R0, FP, w as i64 + 4 + 4 * k as i64);
                        self.a.movw(R1, 0);
                        self.push_r0(Sc::I64);
                    }
                    _ => return Err(unsupported(span, "this length")),
                }
            }
            Op::Call(f, argc, _) => self.call(f as usize, argc as usize, at, span)?,
            Op::CallBuiltin(b, argc) => self.builtin(b, argc as usize, at, &ty, span)?,
            Op::MethodAt(slot, crate::builtins::Method::Dropped, 0) if self.kern.is_some() => {
                self.k_dropped(slot, span)?
            }
            // A character passed for a text parameter is made a text of
            // one by the caller (`call`), so the parameter is text already.
            // An array of one character isn't built that way: refused.
            Op::CharAsText(_, true) => {}
            Op::MethodAt(s, m, _) => self.text_method(Some(s), m, &ty, span)?,
            Op::MethodTop(m, _) => self.text_method(None, m, &ty, span)?,
            Op::Return => {
                let l = self.f.epilogue.unwrap();
                self.a.b(l);
                self.f.reachable = false;
            }
            Op::ReturnValue => {
                let (v, d) = self.pop();
                let result = self.current.and_then(|f| self.funcs[f].agg_result.clone());
                match (&v, self.f.result_ptr) {
                    (_, Some(rp)) if matches!(result, Some(Lay::Null(_))) => {
                        let lay = result.unwrap();
                        self.store_into(&v, d, Place::Ptr(rp, 0), &lay, span, at)?;
                    }
                    (V::Agg(p, lay), Some(rp)) => {
                        let size = lay.size();
                        self.a.ldr(R0, FP, rp as i64);
                        self.addr(R1, *p, 0);
                        self.a.mov32(R2, size as u32);
                        self.a.bl(self.rt.copy);
                    }
                    _ => self.load(&v, d, R0, R1, span)?,
                }
                let l = self.f.epilogue.unwrap();
                self.a.b(l);
                self.f.reachable = false;
            }
            Op::RecursionEnter(cycle, first) => self.recursion_enter(cycle, first, at, span)?,
            Op::ViewAt(slot, shape) => {
                let base = match self.slot_storage(slot, span)? {
                    SlotLoc::Agg(p, lay) => V::Agg(p, lay),
                    SlotLoc::Dyn(w, e, n) => V::Dyn(w, e, n),
                    SlotLoc::DynText(w) => V::DynText(w),
                    _ => return Err(unsupported(span, "a view of this value")),
                };
                self.view(Some(base), shape, at, span)?;
            }
            // The array is under the brackets.
            Op::ViewTop(shape) => self.view(None, shape, at, span)?,
            Op::ViewPath(slot, v, shape) => {
                self.view_made(None, shape, at, span, true, Some((Some(slot), v)))?
            }
            Op::ViewPathTop(v, shape) => {
                self.view_made(None, shape, at, span, true, Some((None, v)))?
            }
            Op::ViewStore(slot, path, shape) => self.view_store(slot, path, shape, at, span)?,
            Op::DeclareView(slot, copy) => {
                let (v, _) = self.pop();
                let V::Dyn(w, e, rank) = v else {
                    return Err(unsupported(span, "this view constant"));
                };
                let Slot::Local(k) = slot else {
                    return Err(unsupported(span, "a module-level view constant"));
                };
                let loc = match copy {
                    None => SlotLoc::Dyn(w, e, rank),
                    Some(cap) => {
                        // The block may write the viewed array: the view's
                        // elements copied now, as the VM's value is.
                        if rank != 1 {
                            return Err(unsupported(
                                span,
                                "a copied view of more than one dimension",
                            ));
                        }
                        let size = e.size();
                        let store = self.alloc(cap.max(1) * size, 8);
                        let block = self.alloc(8, 4);
                        self.addr(R0, Place::Frame(store), 0);
                        self.a.str(R0, FP, block as i64);
                        self.a.ldr(R1, FP, w as i64);
                        self.a.ldr(R2, FP, w as i64 + 4);
                        self.a.str(R2, FP, block as i64 + 4);
                        self.a.mov32(R3, size as u32);
                        self.a.mul(R2, R2, R3);
                        self.a.bl(self.rt.copy);
                        SlotLoc::Dyn(block, e, 1)
                    }
                };
                if self.f.slots.len() <= k as usize {
                    self.f.slots.resize(k as usize + 1, None);
                }
                self.f.slots[k as usize] = Some(loc);
            }
            Op::IsNull(not) => {
                // `is null` (false) or `is not null` (true): the presence
                // byte of a nullable value; anything else is known.
                let (v, _) = self.pop();
                match v {
                    V::Agg(p, Lay::Null(inner)) => {
                        let off = presence_at(&inner) as i64;
                        self.addr(R12, p, 0);
                        self.a.mem(true, Size::B, R0, R12, off);
                        if !not {
                            self.a.alu_imm(Alu::Eor, false, R0, R0, 1);
                        }
                        self.a.movw(R1, 0);
                        self.push_r0(Sc::Flag);
                    }
                    V::Never => self.f.stack.push(V::Never),
                    V::Null => self.f.stack.push(V::Imm(i64::from(!not), Sc::Flag)),
                    _ => self.f.stack.push(V::Imm(i64::from(not), Sc::Flag)),
                }
            }
            Op::Check(id) => {
                // The instruction is the check: whatever its site's code.
                self.asked_all(at);
                let cond = self.pop_cond(span)?;
                let fl = self.ir.failures[id as usize].clone();
                let mut d = Diagnostic::error(fl.code, span, fl.message.clone());
                let mut args = vec![];
                if fl.with_call_site {
                    let Some(w) = self.f.line_slot else {
                        return Err(unsupported(span, "a contract checked at a call"));
                    };
                    d = d.with_help("called from line \u{1}d0\u{1}");
                    args.push(StubArg::Line(w));
                }
                let stub = self.stub(&d, args);
                self.a.bcond(cond.invert(), stub);
            }
            Op::Fail(id) | Op::FallOff(id) => {
                let fl = self.ir.failures[id as usize].clone();
                let mut d = Diagnostic::error(fl.code, span, fl.message.clone());
                if fl.with_call_site {
                    let Some(w) = self.f.line_slot else {
                        return Err(unsupported(span, "a failure that names its call"));
                    };
                    d = d.with_help("called from line \u{1}d0\u{1}");
                    self.a.ldr(R2, FP, w as i64);
                    self.a.movw(R3, 0);
                }
                self.fail_now(&d);
                if matches!(op, Op::Fail(_)) {
                    self.f.stack.push(V::Never);
                }
                self.f.reachable = false;
            }
            Op::CheckParamLen(slot, depth) => {
                let (v, d) = self.pop();
                self.load(&v, d, R2, R3, span)?;
                match self.f.slots.get(slot as usize).cloned().flatten() {
                    Some(SlotLoc::Dyn(w, _, rank)) if (depth as usize) < rank => {
                        self.a.ldr(R0, FP, w as i64 + 4 + 4 * depth as i64);
                        self.a.cmp(R0, R2);
                        let msg = format!(
                            "the array has \u{1}d1\u{1} elements, and its parameter `{}` asks for \u{1}d0\u{1}",
                            self.ir.funcs[self.current.unwrap()].locals[slot as usize].name.text
                        );
                        let _ = msg;
                        return Err(unsupported(
                            span,
                            "a parameter's length checked when called",
                        ));
                    }
                    _ => {
                        return Err(unsupported(
                            span,
                            "a parameter's length checked when called",
                        ))
                    }
                }
            }
            Op::Holes(id) => {
                let (parts, cap, dens) = self.ir.holes[id as usize].clone();
                if cap.is_some() {
                    return Err(unsupported(span, "text with holes kept as a value"));
                }
                // A fixed-point value shows as its exact decimal through
                // the runtime's `out_fixed`, whose remainder times 10
                // must fit 64 bits.
                if dens.iter().any(|&d| d == 1 || d > 1 << 59) {
                    return Err(unsupported(
                        span,
                        "a fixed-point value in a hole at this delta",
                    ));
                }
                // A format that changes nothing (`format exact {}`) shows
                // what a plain hole does; any other isn't built.
                let plain = |p: &crate::formats::Plan| {
                    p.base == 10
                        && p.places.is_none()
                        && p.rounding.is_none()
                        && !p.grouped
                        && !p.sign_always
                        && p.width == 0
                        && p.align.is_none()
                        && p.digits <= 1
                        && p.convert.is_none()
                };
                if self.ir.hole_plans[id as usize]
                    .iter()
                    .any(|p| p.as_ref().is_some_and(|p| !plain(p)))
                {
                    return Err(unsupported(span, "a hole with a named format"));
                }
                let n = parts.iter().filter(|p| p.is_none()).count();
                let start = self.f.stack.len() - n;
                let values = self.f.stack.split_off(start);
                // The next instruction must write it.
                let next = self.next_real(at + 1, end);
                if !matches!(self.ir.code.get(next as usize), Some(Op::CallBuiltin(b, 1)) if ir::builtin_name(*b) == "write_output")
                {
                    return Err(unsupported(span, "text with holes kept as a value"));
                }
                self.f.stack.push(V::Holes(id, values));
            }
            Op::RangeCheck(id) => {
                let (low, high, dest, audit, den) = self.ir.ranges[id as usize].clone();
                let (low, high) = (low.clamp_i128(), high.clamp_i128());
                if audit.is_some() {
                    // `--checks all`: a check the ranges proved stays out
                    // of native code, as on x86-64 (the VM audits it).
                    self.asked.borrow_mut().insert("L1020".to_string());
                    return Ok(at + 1);
                }
                let (v, d) = self.pop();
                if den == 1 || den > 1 << 59 {
                    return Err(unsupported(span, "a fixed-point range check at this delta"));
                }
                match &v {
                    // `null` passes (`operators::range_check`).
                    V::Null => {
                        self.asked.borrow_mut().insert("L1020".to_string());
                        self.f.stack.push(v);
                    }
                    // A nullable value: checked when present, and still
                    // nullable after.
                    V::Agg(p, Lay::Null(inner)) if matches!(**inner, Lay::Sc(_)) => {
                        if self.kept(at, "L1020") {
                            let skip = self.a.new_label();
                            self.addr(R12, *p, 0);
                            self.a
                                .mem(true, Size::B, R0, R12, presence_at(inner) as i64);
                            self.a.cmp_imm(R0, 0);
                            self.a.bcond(Cond::Eq, skip);
                            self.load(&v, d, R0, R1, span)?;
                            self.range_check(low, high, &dest, den, span);
                            self.a.bind(skip);
                        }
                        self.f.stack.push(v);
                    }
                    _ => {
                        let sc = Self::sc_of_v(&v).unwrap_or(Sc::I64);
                        self.load(&v, d, R0, R1, span)?;
                        if self.kept(at, "L1020") {
                            self.range_check(low, high, &dest, den, span);
                        }
                        self.push_r0(sc);
                    }
                }
            }
            Op::CounterReset(c, t) => {
                let loc = self.local(c, span)?;
                if let SlotLoc::Sc(p, _) = loc {
                    self.a.movw(R0, 0);
                    self.a.movw(R1, 0);
                    self.store8(R0, R1, p);
                }
                self.flush(span)?;
                let l = self.label_at(t);
                self.a.b(l);
                self.f.reachable = false;
            }
            Op::CounterStep(c) => {
                let loc = self.local(c, span)?;
                if let SlotLoc::Sc(p, _) = loc {
                    self.load8(R0, R1, p);
                    self.a.alu_imm(Alu::Add, true, R0, R0, 1);
                    self.a.alu_imm(Alu::Adc, false, R1, R1, 0);
                    self.store8(R0, R1, p);
                }
            }
            Op::OnValue(s) => {
                let loc = self.local(s, span)?;
                match loc {
                    SlotLoc::Sc(p, _) => {
                        self.pop_into(R0, R1, span)?;
                        self.store8(R0, R1, p);
                    }
                    SlotLoc::Agg(p, lay @ Lay::Null(_)) => {
                        let (v, d) = self.pop();
                        self.store_into(&v, d, p, &lay, span, at)?;
                    }
                    _ => return Err(unsupported(span, "`on` over this value")),
                }
            }
            Op::OnTest(s, set, t) => {
                let label = self.ir.label_sets[set as usize][0].clone();
                let loc = self.local(s, span)?;
                // Waiting values to their homes first: that uses r0 and r1.
                self.flush(span)?;
                let k = match &label {
                    crate::ast::OnLabel::Member(n) => match self.members.get(&n.norm) {
                        Some(&k) => k,
                        None => return Err(unsupported(span, "this `on` label")),
                    },
                    crate::ast::OnLabel::Null(_) | crate::ast::OnLabel::NotNull(_) => {
                        // `null` or `not null`: the presence byte.
                        let SlotLoc::Agg(p, Lay::Null(inner)) = loc else {
                            return Err(unsupported(span, "`on` over this value"));
                        };
                        self.addr(R12, p, 0);
                        self.a
                            .mem(true, Size::B, R0, R12, presence_at(&inner) as i64);
                        self.a.cmp_imm(R0, 0);
                        let l = self.label_at(t);
                        let null = matches!(label, crate::ast::OnLabel::Null(_));
                        self.a.bcond(if null { Cond::Eq } else { Cond::Ne }, l);
                        return Ok(at + 1);
                    }
                };
                if let SlotLoc::Sc(p, _) = loc {
                    self.load8(R0, R1, p);
                }
                self.a.mov32(R2, k);
                self.a.cmp(R0, R2);
                let l = self.label_at(t);
                self.a.bcond(Cond::Eq, l);
            }
            Op::EachStart(items, copy) => {
                let (v, _) = self.pop();
                let mut loc = match v {
                    V::Agg(p, lay @ (Lay::Arr(..) | Lay::Text(_))) => SlotLoc::Agg(p, lay),
                    V::Dyn(w, e, 1) => SlotLoc::Dyn(w, e, 1),
                    V::DynText(w) => SlotLoc::DynText(w),
                    _ => return Err(unsupported(span, "a for-each over this")),
                };
                if copy {
                    // The body changes the array: walk a copy, as the VM does.
                    let SlotLoc::Agg(p, lay) = loc else {
                        return Err(unsupported(
                            span,
                            "a for-each over a parameter its body changes",
                        ));
                    };
                    let at = self.alloc(lay.size(), 8);
                    self.addr(R0, Place::Frame(at), 0);
                    self.addr(R1, p, 0);
                    self.a.mov32(R2, lay.size() as u32);
                    self.a.bl(self.rt.copy);
                    loc = SlotLoc::Agg(Place::Frame(at), lay);
                }
                if self.f.slots.len() <= items as usize {
                    self.f.slots.resize(items as usize + 1, None);
                }
                self.f.slots[items as usize] = Some(loc);
            }
            Op::EachTest(items, c) => {
                let counter = self.local(c, span)?;
                let SlotLoc::Sc(cp, _) = counter else {
                    return Err(unsupported(span, "this for-each"));
                };
                self.load8(R0, R1, cp);
                match self.f.slots.get(items as usize).cloned().flatten() {
                    Some(SlotLoc::Agg(_, Lay::Arr(_, dims))) => self.a.mov32(R2, dims[0] as u32),
                    Some(SlotLoc::Agg(p, Lay::Text(_))) => {
                        self.addr(R2, p, 0);
                        self.a.ldr(R2, R2, 0);
                    }
                    Some(SlotLoc::DynText(w)) => {
                        self.a.ldr(R2, FP, w as i64);
                        self.a.ldr(R2, R2, 0);
                    }
                    Some(SlotLoc::Dyn(w, _, _)) => self.a.ldr(R2, FP, w as i64 + 4),
                    _ => return Err(unsupported(span, "this for-each")),
                }
                // counter < length (both fit 32 bits and are not negative).
                self.a.cmp(R0, R2);
                self.a.movw(R0, 1);
                self.a.it(Cond::Ge);
                self.a.movw(R0, 0);
                self.a.movw(R1, 0);
                self.push_r0(Sc::Flag);
            }
            Op::EachItem(items, c, item) => {
                let counter = self.local(c, span)?;
                let SlotLoc::Sc(cp, _) = counter else {
                    return Err(unsupported(span, "this for-each"));
                };
                self.load8(R0, R1, cp);
                let (base, elem) = match self.f.slots.get(items as usize).cloned().flatten() {
                    Some(SlotLoc::Agg(p, Lay::Arr(e, dims))) => {
                        self.addr(R2, p, 0);
                        if dims.len() == 1 {
                            (R2, *e)
                        } else {
                            (R2, Lay::Arr(e, dims[1..].to_vec()))
                        }
                    }
                    Some(SlotLoc::Agg(p, Lay::Text(_))) => {
                        self.addr(R2, p, 8);
                        (R2, Lay::Sc(Sc::Char))
                    }
                    Some(SlotLoc::DynText(w)) => {
                        self.a.ldr(R2, FP, w as i64);
                        self.a.addw(R2, R2, 8);
                        (R2, Lay::Sc(Sc::Char))
                    }
                    Some(SlotLoc::Dyn(w, e, 1)) => {
                        self.a.ldr(R2, FP, w as i64);
                        (R2, e)
                    }
                    _ => return Err(unsupported(span, "a for-each over this")),
                };
                let size = elem.size();
                self.a.mov32(R3, size as u32);
                self.a.mla(R2, R0, R3, base);
                match elem {
                    Lay::Sc(sc) => {
                        self.load_elem(sc, R0, R1, R2, 0);
                        let loc = self.local(item, span)?;
                        let SlotLoc::Sc(p, _) = loc else {
                            return Err(unsupported(span, "this for-each"));
                        };
                        self.store8(R0, R1, p);
                    }
                    Lay::Arr(..) | Lay::Rec(_) | Lay::Null(_) => {
                        let loc = self.local(item, span)?;
                        let SlotLoc::Agg(p, lay) = loc else {
                            return Err(unsupported(span, "this for-each"));
                        };
                        if lay.size() != size {
                            return Err(unsupported(span, "this for-each"));
                        }
                        self.a.mov(R1, R2);
                        self.addr(R0, p, 0);
                        self.a.mov32(R2, size as u32);
                        self.a.bl(self.rt.copy);
                    }
                    Lay::Text(_) => return Err(unsupported(span, "a for-each over texts")),
                }
            }
            Op::LoadPath(s, p) => self.load_path(s, p, span)?,
            Op::PathTop(p) => self.path_top(p, at, span)?,
            Op::StorePath(s, p) => self.store_path(s, p, at, span)?,
            Op::Convert(id) => self.convert(id, at, span)?,
            Op::ProductConvert(id) => self.product_convert(id, at, span)?,
            other => {
                return Err(unsupported(span, format!("`{}`", op_name(&other))));
            }
        }
        if matches!(self.ir.code[at as usize], Op::Fail(_)) {
            self.f.reachable = false;
        }
        Ok(at + 1)
    }

    fn next_real(&self, mut at: u32, end: u32) -> u32 {
        while at < end && self.ir.code[at as usize].is_probe() {
            at += 1;
        }
        at
    }

    fn constant(&mut self, v: &Value, ty: &Type, span: Span) -> G<()> {
        let push = match v {
            Value::Int(i) => V::Imm(*i, Sc::I64),
            Value::Bool(b) => V::Imm(*b as i64, Sc::Flag),
            Value::Char(c) => V::Imm(*c as i64, Sc::Char),
            Value::Bits { value, width } => V::Imm(
                *value as i64,
                Sc::Bits(if *width == 0 { 64 } else { *width }),
            ),
            Value::Choice { index, .. } => V::Imm(*index as i64, Sc::Choice),
            Value::Array(items) if matches!(ty, Type::Text(_)) || items.is_text() => {
                let bytes: Vec<u8> = items
                    .iter()
                    .map(|v| if let Value::Char(c) = v { *c } else { b' ' })
                    .collect();
                let mut block = (bytes.len() as u32).to_le_bytes().to_vec();
                block.extend_from_slice(&[0; 4]);
                block.extend_from_slice(&bytes);
                let s = self.d.rodata(&block, 8);
                V::Str(s, bytes.len() as u64)
            }
            Value::Array(_) => {
                let lay = self.lay_of(ty, span)?;
                let mut bytes = Vec::new();
                const_bytes(v, &lay, &mut bytes)
                    .ok_or_else(|| unsupported(span, "this constant array"))?;
                let s = self.d.rodata(&bytes, 8);
                V::Agg(Place::Static(s, 0), lay)
            }
            Value::Wide(_) => return Err(unsupported(span, "128-bit whole numbers")),
            Value::Huge(_) => return Err(unsupported(span, "256-bit whole numbers")),
            Value::Float32(x) => V::Imm(i64::from(x.to_bits()), Sc::F32),
            Value::Float(_) => return Err(unsupported(span, "binary64 floats")),
            Value::Null => V::Null,
            _ => return Err(unsupported(span, "this constant")),
        };
        self.f.stack.push(push);
        Ok(())
    }

    /// A declaration's size against its value, as the VM's `fit` checks
    /// it (L1011).
    fn check_size(&mut self, size: &V, v: &V, loc: &SlotLoc, as_text: bool, span: Span) -> G<()> {
        // Every size here is known when compiling: the check is decided
        // now, failing where the VM would, or refused.
        self.asked.borrow_mut().insert("L1011".to_string());
        let size = match size {
            V::Imm(n, _) => *n,
            _ => return Err(unsupported(span, "a size known only when running")),
        };
        match (v, loc) {
            (V::Str(_, n), SlotLoc::Agg(_, Lay::Text(cap))) if as_text => {
                if *n > *cap || size as u64 != *cap {
                    let d = Diagnostic::error(
                        "L1011",
                        span,
                        format!("text of {n} characters doesn't fit in a text of {size}"),
                    )
                    .with_help("text longer than where it is stored is never cut (LN-232)");
                    self.fail_now(&d);
                    self.f.reachable = false;
                }
                Ok(())
            }
            (V::Agg(_, Lay::Arr(_, dims)), _) if !as_text => {
                if dims[0] as i64 != size {
                    let d = Diagnostic::error(
                        "L1011",
                        span,
                        format!("{} items can't initialize an array of {size}", dims[0]),
                    );
                    self.fail_now(&d);
                    self.f.reachable = false;
                }
                Ok(())
            }
            // An array whose length is known only when running (a
            // parameter, a view, a result): its length word.
            (V::Dyn(w, e, 1), SlotLoc::Agg(_, Lay::Arr(e2, dims)))
                if !as_text && dims.len() == 1 && **e2 == *e =>
            {
                let stub = self.stub(
                    &Diagnostic::error(
                        "L1011",
                        span,
                        format!("\u{1}d0\u{1} items can't initialize an array of {size}"),
                    ),
                    vec![StubArg::A0FromR6],
                );
                self.a.ldr(R6, FP, *w as i64 + 4);
                self.a.movw(R7, 0);
                self.a.mov32(R0, size as u32);
                self.a.cmp(R6, R0);
                self.a.bcond(Cond::Ne, stub);
                Ok(())
            }
            // A character is a text of one (R21, the VM's `fit`).
            (v, SlotLoc::Agg(_, Lay::Text(cap)))
                if as_text && Self::sc_of_v(v) == Some(Sc::Char) =>
            {
                if size < 1 || size as u64 != *cap {
                    let d = Diagnostic::error(
                        "L1011",
                        span,
                        format!("text of 1 characters doesn't fit in a text of {size}"),
                    )
                    .with_help("text longer than where it is stored is never cut (LN-232)");
                    self.fail_now(&d);
                    self.f.reachable = false;
                }
                Ok(())
            }
            _ => Err(unsupported(span, "this declaration")),
        }
    }

    /// Pop a value into a slot (a declaration, an assignment).
    fn store_slot(&mut self, s: Slot, span: Span, at: u32) -> G<()> {
        let loc = self.slot_storage(s, span)?;
        let (v, d) = self.pop();
        if matches!(v, V::Never) {
            return Ok(());
        }
        match loc {
            SlotLoc::Sc(p, _) => {
                self.load(&v, d, R0, R1, span)?;
                self.store8(R0, R1, p);
            }
            SlotLoc::Agg(p, lay) => self.store_into(&v, d, p, &lay, span, at)?,
            _ => return Err(unsupported(span, "a store to a parameter")),
        }
        Ok(())
    }

    /// Copy aggregate `v` into `p` of layout `lay`.
    fn store_agg(&mut self, v: &V, p: Place, lay: &Lay, span: Span, _at: u32) -> G<()> {
        // Each form below has its sizes known when compiling (L1011 is
        // decided now), or is refused.
        self.asked.borrow_mut().insert("L1011".to_string());
        match (v, lay) {
            (V::Agg(src, l), _) if l == lay => {
                if *src == p {
                    return Ok(());
                }
                self.addr(R0, p, 0);
                self.addr(R1, *src, 0);
                self.a.mov32(R2, lay.size() as u32);
                self.a.bl(self.rt.copy);
            }
            (V::Agg(src, Lay::Text(n)), Lay::Text(cap)) if n <= cap => {
                // Text into text of a capacity at least its own: the
                // length and the characters.
                self.addr(R0, p, 0);
                self.addr(R1, *src, 0);
                self.a.mov32(R2, 8 + *n as u32);
                self.a.bl(self.rt.copy);
            }
            (V::Str(s, n), Lay::Text(cap)) => {
                if n > cap {
                    let d = Diagnostic::error(
                        "L1011",
                        span,
                        format!("text of {n} characters doesn't fit in a text of {cap}"),
                    )
                    .with_help("text longer than where it is stored is never cut (LN-232)");
                    self.fail_now(&d);
                    self.f.reachable = false;
                    return Ok(());
                }
                self.addr(R0, p, 0);
                self.a.data_address(R1, *s, 0);
                self.a.mov32(R2, 8 + *n as u32);
                self.a.bl(self.rt.copy);
            }
            (V::Null, Lay::Null(_)) => {
                // Null is all zeros (the x86-64 layout's canonical bytes).
                let size = lay.size();
                if size > 1024 {
                    return Err(unsupported(span, "`null` stored in a large record"));
                }
                self.addr(R0, p, 0);
                self.a.movw(R1, 0);
                for off in (0..size).step_by(4) {
                    self.a.str(R1, R0, off as i64);
                }
            }
            (V::Agg(src, l), Lay::Null(inner)) if **inner == *l => {
                // A record into a nullable record: copied, then present.
                self.addr(R0, p, 0);
                self.addr(R1, *src, 0);
                self.a.mov32(R2, l.size() as u32);
                self.a.bl(self.rt.copy);
                self.set_present(p, inner);
            }
            (V::Agg(_, Lay::Arr(e1, d1)), Lay::Arr(e2, d2))
                if e1 == e2 && d1.len() == d2.len() && d1[0] != d2[0] && d1[1..] == d2[1..] =>
            {
                // An array of another length: the VM's `store_into` stops.
                let d = Diagnostic::error(
                    "L1011",
                    span,
                    format!("cannot store {} items into an array of {}", d1[0], d2[0]),
                )
                .with_help("an array is stored whole, from an array of its length");
                self.fail_now(&d);
                self.f.reachable = false;
            }
            (V::Str(_, n), Lay::Arr(e, dims))
                if **e == Lay::Sc(Sc::Char) && dims.len() == 1 && dims[0] != *n =>
            {
                // Text into a character array of another length.
                let d = Diagnostic::error(
                    "L1011",
                    span,
                    format!("cannot store {n} items into an array of {}", dims[0]),
                )
                .with_help("an array is stored whole, from an array of its length");
                self.fail_now(&d);
                self.f.reachable = false;
            }
            (V::Str(s, n), Lay::Arr(e, dims))
                if **e == Lay::Sc(Sc::Char) && dims.len() == 1 && dims[0] == *n =>
            {
                self.addr(R0, p, 0);
                self.a.data_address(R1, *s, 8);
                self.a.mov32(R2, *n as u32);
                self.a.bl(self.rt.copy);
            }
            // An array of a length known only when running, checked
            // (the VM's `store_into`), then copied.
            (V::Dyn(w, e, 1), Lay::Arr(e2, dims)) if dims.len() == 1 && **e2 == *e => {
                let n = dims[0];
                let stub = self.stub(
                    &Diagnostic::error(
                        "L1011",
                        span,
                        format!("cannot store \u{1}d0\u{1} items into an array of {n}"),
                    )
                    .with_help("an array is stored whole, from an array of its length"),
                    vec![StubArg::A0FromR6],
                );
                self.a.ldr(R6, FP, *w as i64 + 4);
                self.a.movw(R7, 0);
                self.a.mov32(R0, n as u32);
                self.a.cmp(R6, R0);
                self.a.bcond(Cond::Ne, stub);
                self.addr(R0, p, 0);
                self.a.ldr(R1, FP, *w as i64);
                self.a.mov32(R2, (n * e.size()) as u32);
                self.a.bl(self.rt.copy);
            }
            // A character stored in text is a text of one (R21).
            (V::Imm(_, Sc::Char) | V::Slot(_, Sc::Char), Lay::Text(cap)) => {
                if *cap < 1 {
                    let d = Diagnostic::error(
                        "L1011",
                        span,
                        "text of 1 characters doesn't fit in a text of 0",
                    )
                    .with_help("text longer than where it is stored is never cut (LN-232)");
                    self.fail_now(&d);
                    self.f.reachable = false;
                    return Ok(());
                }
                self.load(v, 0, R0, R1, span)?;
                self.addr(R12, p, 0);
                self.a.mem(false, Size::B, R0, R12, 8);
                self.a.movw(R0, 1);
                self.a.str(R0, R12, 0);
            }
            _ => return Err(unsupported(span, "storing this value")),
        }
        Ok(())
    }

    /// Pop a condition: compare it with 0, and give the condition that
    /// means true.
    fn pop_cond(&mut self, span: Span) -> G<Cond> {
        let (v, d) = self.pop();
        self.load(&v, d, R0, R1, span)?;
        self.a.cmp_imm(R0, 0);
        Ok(Cond::Ne)
    }

    fn mask_bits(&mut self, w: u8) {
        match w {
            8 => {
                self.a.alu_imm(Alu::And, false, R0, R0, 0xFF);
                self.a.movw(R1, 0);
            }
            16 => {
                self.a.shift_imm(Shift::Lsl, false, R0, R0, 16);
                self.a.shift_imm(Shift::Lsr, false, R0, R0, 16);
                self.a.movw(R1, 0);
            }
            32 => self.a.movw(R1, 0),
            _ => {}
        }
    }

    /// r0:r1 against `low..=high` (R22), stopping with the VM's message
    /// (L1020); the value is kept in r0:r1.
    /// A fixed-point value (`den` above 0) and its bounds show as decimals
    /// (LN-108): the stub's argument 1 is the delta's block for
    /// `out_fixed`, in r8.
    fn range_check(&mut self, low: i128, high: i128, dest: &str, den: u64, span: Span) {
        let stub = if den > 0 {
            let show = |k: i128| crate::fixed::show(k, den);
            let msg = format!(
                "\u{1}f0\u{1} is outside the range {} to {} of {dest}",
                show(low),
                show(high)
            );
            let mut block = Vec::with_capacity(16);
            block.extend_from_slice(&den.to_le_bytes());
            block.extend_from_slice(&crate::fixed::places(den).to_le_bytes());
            block.extend_from_slice(&0u32.to_le_bytes());
            let sym = self.d.rodata(&block, 8);
            self.a.data_address(R8, sym, 0);
            self.stub(
                &Diagnostic::error("L1020", span, msg),
                vec![StubArg::A0FromR6, StubArg::A1FromR8],
            )
        } else {
            let msg = format!("\u{1}d0\u{1} is outside the range {low} to {high} of {dest}");
            self.stub(
                &Diagnostic::error("L1020", span, msg),
                vec![StubArg::A0FromR6],
            )
        };
        self.a.mov(R6, R0);
        self.a.mov(R7, R1);
        if let Ok(l) = i64::try_from(low) {
            // value - low < 0: subs/sbcs, then lt.
            self.a.mov32(R2, l as u32);
            self.a.mov32(R3, (l >> 32) as u32);
            self.a.cmp(R0, R2);
            self.a.alu(Alu::Sbc, true, R12, R1, R3);
            self.a.bcond(Cond::Lt, stub);
        }
        if let Ok(h) = i64::try_from(high) {
            // high - value < 0.
            self.a.mov32(R2, h as u32);
            self.a.mov32(R3, (h >> 32) as u32);
            self.a.cmp(R2, R0);
            self.a.alu(Alu::Sbc, true, R12, R3, R1);
            self.a.bcond(Cond::Lt, stub);
        }
    }

    /// A recursive routine's entry (`Op::RecursionEnter`, R5, LN-065), as
    /// the VM checks it: each measure at least 0 (failure `first`), the
    /// measures smaller in order than the running call's when one of the
    /// cycle runs (`first + 1`: the first that differs decides, all equal
    /// fails), and no more calls running than the stated depth
    /// (`first + 2`). Then this call's measures are the cycle's, the
    /// outer ones wait in the frame, and one more call runs, until the
    /// epilogue puts them back.
    fn recursion_enter(&mut self, cycle: u32, first: u32, at: u32, span: Span) -> G<()> {
        self.asked_all(at);
        let count = self.ir.cycles[cycle as usize].measures as usize;
        let depth = self.ir.cycles[cycle as usize].depth;
        let mut words = Vec::new();
        for (v, d) in self.pop_n(count) {
            if Self::sc_of_v(&v).is_some_and(|sc| sc != Sc::I64) {
                return Err(unsupported(span, "a measure that isn't a whole number"));
            }
            self.load(&v, d, R0, R1, span)?;
            let w = self.alloc(8, 8);
            self.store8(R0, R1, Place::Frame(w));
            words.push(w);
        }
        let state = match self.cycle_state.get(&cycle) {
            Some(&s) => s,
            None => {
                let s = self.d.bss(8 + 8 * count as u32, 8);
                self.cycle_state.insert(cycle, s);
                s
            }
        };
        let mut stubs = Vec::new();
        for k in 0..3 {
            let fl = self.ir.failures[(first + k) as usize].clone();
            let mut d = Diagnostic::error(fl.code, span, fl.message.clone());
            let mut args = vec![];
            if fl.with_call_site {
                let Some(w) = self.f.line_slot else {
                    return Err(unsupported(span, "a recursion check that names its call"));
                };
                d = d.with_help("called from line \u{1}d0\u{1}");
                args.push(StubArg::Line(w));
            }
            stubs.push(self.stub(&d, args));
        }
        for &w in &words {
            self.a.ldr(R1, FP, w as i64 + 4);
            self.a.cmp_imm(R1, 0);
            self.a.bcond(Cond::Lt, stubs[0]);
        }
        let (first_call, smaller) = (self.a.new_label(), self.a.new_label());
        self.a.data_address(R6, state, 0);
        self.a.ldr(R3, R6, 0);
        self.a.cmp_imm(R3, 0);
        self.a.bcond(Cond::Eq, first_call);
        for (k, &w) in words.iter().enumerate() {
            let k = k as i64;
            self.load8(R0, R1, Place::Frame(w));
            self.a.ldr(R4, R6, 8 + 8 * k);
            self.a.ldr(R5, R6, 12 + 8 * k);
            // this < outer: smaller, and the rest don't matter.
            self.a.cmp(R0, R4);
            self.a.alu(Alu::Sbc, true, R12, R1, R5);
            self.a.bcond(Cond::Lt, smaller);
            // outer < this: larger.
            self.a.cmp(R4, R0);
            self.a.alu(Alu::Sbc, true, R12, R5, R1);
            self.a.bcond(Cond::Lt, stubs[1]);
        }
        self.a.b(stubs[1]);
        self.a.bind(smaller);
        if depth < u64::from(u32::MAX) {
            // The calls running (before this one) above the depth: unsigned.
            self.a.mov32(R2, depth as u32);
            self.a.cmp(R3, R2);
            self.a.bcond(Cond::Hi, stubs[2]);
        }
        self.a.bind(first_call);
        let saved = self.alloc(8 * count as u64, 8);
        for (k, &w) in words.iter().enumerate() {
            let k = k as i64;
            self.a.ldr(R0, R6, 8 + 8 * k);
            self.a.ldr(R1, R6, 12 + 8 * k);
            self.a.str(R0, FP, saved as i64 + 8 * k);
            self.a.str(R1, FP, saved as i64 + 8 * k + 4);
            self.load8(R0, R1, Place::Frame(w));
            self.a.str(R0, R6, 8 + 8 * k);
            self.a.str(R1, R6, 12 + 8 * k);
        }
        self.a.alu_imm(Alu::Add, false, R3, R3, 1);
        self.a.str(R3, R6, 0);
        self.f.recursion = Some((saved, state, count));
        Ok(())
    }

    /// A view of `base` (R84) by view shape `shape`, its brackets on the
    /// stack: pushed as an array parameter is held, the address of its
    /// first element and its lengths in a frame block. Only views whose
    /// elements are next to each other are built: indices, then one range,
    /// then whole dimensions from `first`. The VM's checks (L1001, in the
    /// VM's order and words) are kept when any of the view's are.
    /// A store into a view of a local array (`xs[a .. b] := ...`, the
    /// VM's `view_write`): a fill of every element, or an array of the
    /// view's length copied in (L1011 when the lengths differ).
    fn view_store(&mut self, slot: Slot, path: u32, shape: u32, at: u32, span: Span) -> G<()> {
        if !self.ir.paths[path as usize].is_empty() {
            return Err(unsupported(span, "a store into a view along a path"));
        }
        let base = match self.slot_storage(slot, span)? {
            SlotLoc::Agg(p, lay @ Lay::Arr(..)) => V::Agg(p, lay),
            _ => return Err(unsupported(span, "a store into a view of this array")),
        };
        self.view_made(Some(base), shape, at, span, false, None)?;
        let known_len = self.known_view_len;
        let (view, _) = self.pop();
        let (v, _) = self.pop();
        let V::Dyn(w, elem, rank) = view else {
            return Err(unsupported(span, "a store into this view"));
        };
        match v {
            V::Fill(off, sc) if elem == Lay::Sc(sc) => {
                self.a.ldr(R3, FP, w as i64 + 4);
                for k in 1..rank {
                    self.a.ldr(R12, FP, (w + 4 + 4 * k as u32) as i64);
                    self.a.mul(R3, R3, R12);
                }
                self.load8(R0, R1, Place::Frame(off));
                self.a.ldr(R2, FP, w as i64);
                let (top, done) = (self.a.new_label(), self.a.new_label());
                self.a.cmp_imm(R3, 0);
                self.a.bcond(Cond::Eq, done);
                self.a.bind(top);
                self.store_elem(sc, R0, R1, R2, 0);
                self.a.addw(R2, R2, sc.size() as u16);
                self.a.alu_imm(Alu::Sub, true, R3, R3, 1);
                self.a.bcond(Cond::Ne, top);
                self.a.bind(done);
            }
            V::Agg(src, Lay::Arr(e, dims))
                if rank == 1
                    && dims.len() == 1
                    && *e == elem
                    && matches!(elem, Lay::Sc(sc) if sc != Sc::Char) =>
            {
                self.asked.borrow_mut().insert("L1011".to_string());
                let n = dims[0];
                // A view of a length known when compiling, the array's:
                // nothing to check.
                if known_len != Some(n) {
                    let stub = self.stub(
                        &Diagnostic::error(
                            "L1011",
                            span,
                            format!("cannot store {n} items into an array of \u{1}d0\u{1}"),
                        )
                        .with_help("an array is stored whole, from an array of its length"),
                        vec![StubArg::A0FromR6],
                    );
                    self.a.ldr(R6, FP, w as i64 + 4);
                    self.a.movw(R7, 0);
                    self.a.mov32(R0, n as u32);
                    self.a.cmp(R6, R0);
                    self.a.bcond(Cond::Ne, stub);
                }
                self.a.ldr(R0, FP, w as i64);
                self.addr(R1, src, 0);
                self.a.mov32(R2, (n * e.size()) as u32);
                self.a.bl(self.rt.copy);
            }
            _ => return Err(unsupported(span, "storing this value into a view")),
        }
        Ok(())
    }

    fn view(&mut self, base: Option<V>, shape: u32, at: u32, span: Span) -> G<()> {
        self.view_made(base, shape, at, span, true, None)
    }

    /// The array a view through a path reads (`Op::ViewPath`, from a slot,
    /// or `Op::ViewPathTop`, from the value under the path's indices):
    /// where the path ends, held by a frame word.
    fn path_base(&mut self, slot: Option<Slot>, view: u32, at: u32, span: Span) -> G<V> {
        // The path's own failures name the array expression, as the VM's
        // do (`Op::ViewPath`).
        let (p, base_span) = self.ir.views[view as usize];
        let span_of_view = span;
        let span = base_span;
        let lay = match slot {
            Some(s) => self.path(s, p, at, span)?,
            None => {
                let steps = self.ir.paths[p as usize].clone();
                let nidx: usize = steps
                    .iter()
                    .map(|s| match s {
                        PStep::Index(n) => *n,
                        PStep::Field(..) => 0,
                    })
                    .sum();
                let idx = self.pop_n(nidx);
                let (base, _) = self.pop();
                let V::Agg(pl, lay) = base else {
                    return Err(unsupported(span, "a view through a path into this value"));
                };
                self.addr(R10, pl, 0);
                self.walk(steps, idx, lay, at, span)?
            }
        };
        if !matches!(lay, Lay::Arr(..) | Lay::Text(_)) {
            return Err(unsupported(span_of_view, "a view of this value"));
        }
        let w = self.alloc(4, 4);
        self.a.str(R10, FP, w as i64);
        Ok(V::Agg(Place::Ptr(w, 0), lay))
    }

    /// The elements of a gapped view (`view_made`), r4 the offset in
    /// bytes of its first, copied in order into a buffer the size of the
    /// whole array, an odometer over the view's dimensions; pushed as an
    /// array parameter is held.
    #[allow(clippy::too_many_arguments)]
    fn copy_gapped_view(
        &mut self,
        base: &V,
        elem: &Lay,
        dims: &[Len],
        kinds: &[CutKind],
        strides: &[u64],
        lens: &[u32],
        span: Span,
    ) -> G<()> {
        let mut total = elem.size();
        for d in dims {
            match d {
                Len::K(n) => total *= n,
                Len::Word(_) => {
                    return Err(unsupported(
                        span,
                        "a view with gaps of an array whose size is known only when running",
                    ))
                }
            }
        }
        if total > 64 * 1024 {
            return Err(unsupported(span, "a view with gaps of an array this large"));
        }
        let buf = self.alloc(total, 8);
        // Each dimension the view keeps: its stride, and its length (a
        // frame word, or known).
        let mut out: Vec<(u64, Len)> = Vec::new();
        for (k, d) in dims.iter().enumerate() {
            match kinds.get(k) {
                Some(CutKind::Index) => {}
                Some(_) => out.push((strides[k], Len::Word(lens[k]))),
                None => out.push((strides[k], *d)),
            }
        }
        let src = self.alloc(4, 4);
        let dst = self.alloc(4, 4);
        let counters: Vec<u32> = out.iter().map(|_| self.alloc(4, 4)).collect();
        match base {
            V::Agg(p, _) => self.addr(R10, *p, 0),
            V::Dyn(w, ..) => self.a.ldr(R10, FP, *w as i64),
            _ => return Err(unsupported(span, "a view of this value")),
        }
        self.a.alu(Alu::Add, false, R10, R10, R4);
        self.a.str(R10, FP, src as i64);
        self.addr(R0, Place::Frame(buf), 0);
        self.a.str(R0, FP, dst as i64);
        let done = self.a.new_label();
        self.a.movw(R1, 0);
        for (j, (_, l)) in out.iter().enumerate() {
            self.a.str(R1, FP, counters[j] as i64);
            if let Len::Word(w) = l {
                self.a.ldr(R0, FP, *w as i64);
                self.a.cmp_imm(R0, 0);
                self.a.bcond(Cond::Eq, done);
            } else if *l == Len::K(0) {
                self.a.b(done);
            }
        }
        let top = self.a.new_label();
        self.a.bind(top);
        self.a.ldr(R1, FP, src as i64);
        for (j, (stride, _)) in out.iter().enumerate() {
            self.a.ldr(R0, FP, counters[j] as i64);
            self.a.mov32(R12, *stride as u32);
            self.a.mla(R1, R0, R12, R1);
        }
        self.a.ldr(R0, FP, dst as i64);
        self.a.mov32(R2, elem.size() as u32);
        self.a.bl(self.rt.copy);
        self.a.ldr(R0, FP, dst as i64);
        self.a.add_const(R0, R0, elem.size() as i64);
        self.a.str(R0, FP, dst as i64);
        // The odometer: the last dimension first.
        for j in (0..out.len()).rev() {
            self.a.ldr(R0, FP, counters[j] as i64);
            self.a.addw(R0, R0, 1);
            match out[j].1 {
                Len::Word(w) => self.a.ldr(R1, FP, w as i64),
                Len::K(n) => self.a.mov32(R1, n as u32),
            }
            self.a.cmp(R0, R1);
            let wrap = self.a.new_label();
            self.a.bcond(Cond::Cs, wrap);
            self.a.str(R0, FP, counters[j] as i64);
            self.a.b(top);
            self.a.bind(wrap);
            self.a.movw(R0, 0);
            self.a.str(R0, FP, counters[j] as i64);
        }
        self.a.bind(done);
        let block = self.alloc(4 * (1 + out.len() as u64), 4);
        self.addr(R0, Place::Frame(buf), 0);
        self.a.str(R0, FP, block as i64);
        for (j, (_, l)) in out.iter().enumerate() {
            match l {
                Len::Word(w) => self.a.ldr(R0, FP, *w as i64),
                Len::K(n) => self.a.mov32(R0, *n as u32),
            }
            self.a.str(R0, FP, block as i64 + 4 + 4 * j as i64);
        }
        self.known_view_len = None;
        self.f.stack.push(V::Dyn(block, elem.clone(), out.len()));
        Ok(())
    }

    /// A view (`view`), or one to store into (`copy_ok` false: it must be
    /// read in place, as `view_store` writes through it).
    fn view_made(
        &mut self,
        base: Option<V>,
        shape: u32,
        at: u32,
        span: Span,
        copy_ok: bool,
        path: Option<(Option<Slot>, u32)>,
    ) -> G<()> {
        let kinds = self.ir.shapes[shape as usize].clone();
        let n_cuts = kinds.len();
        // The brackets' values, first bracket first: (start or index,
        // length).
        let mut cuts: Vec<(CutKind, (V, usize), Option<(V, usize)>)> = Vec::new();
        for &kind in kinds.iter().rev() {
            if kind == CutKind::Count {
                let len = self.pop();
                let start = self.pop();
                cuts.push((kind, start, Some(len)));
            } else {
                let v = self.pop();
                cuts.push((kind, v, None));
            }
        }
        cuts.reverse();
        // The array (popped after the brackets, which stay in their homes
        // until loaded: nothing is pushed meanwhile).
        let base = match (base, path) {
            (Some(b), _) => b,
            (None, Some((slot, p))) => self.path_base(slot, p, at, span)?,
            (None, None) => self.pop().0,
        };
        // A view of text is of its characters in use, as the VM's text
        // is an array of them (R84): the characters' address and the
        // count, an array parameter's block.
        let base = match base {
            V::Agg(_, Lay::Text(_)) | V::DynText(_) | V::Str(..) => {
                let block = self.alloc(8, 4);
                match &base {
                    V::Agg(p, _) => self.addr(R12, *p, 0),
                    V::DynText(w) => self.a.ldr(R12, FP, *w as i64),
                    V::Str(s, _) => self.a.data_address(R12, *s, 0),
                    _ => unreachable!("text"),
                }
                self.a.ldr(R10, R12, 0);
                self.a.str(R10, FP, block as i64 + 4);
                self.a.addw(R12, R12, 8);
                self.a.str(R12, FP, block as i64);
                V::Dyn(block, Lay::Sc(Sc::Char), 1)
            }
            b => b,
        };
        let (elem, dims): (Lay, Vec<Len>) = match &base {
            V::Agg(_, Lay::Arr(e, ds)) => ((**e).clone(), ds.iter().map(|&n| Len::K(n)).collect()),
            V::Dyn(w, e, rank) => (
                e.clone(),
                (0..*rank)
                    .map(|k| Len::Word(w + 4 + 4 * k as u32))
                    .collect(),
            ),
            _ => return Err(unsupported(span, "a view of this value")),
        };
        if n_cuts > dims.len() {
            return Err(unsupported(
                span,
                "a view with more brackets than dimensions",
            ));
        }
        let Some(r) = kinds.iter().position(|k| *k != CutKind::Index) else {
            return Err(unsupported(span, "a view of one element"));
        };
        // Whole dimensions after the range, from `first`, keep the
        // elements next to each other: the view is read in place. Any
        // other bracket after the range leaves gaps: the view is copied
        // into a buffer of its own, as the VM's view keeps the elements it
        // was made with (LN-1103), which a store into a view can't use.
        let gapped = cuts[r + 1..]
            .iter()
            .any(|(kind, (v, _), _)| *kind != CutKind::All || !matches!(v, V::Imm(0, _)));
        if gapped && !copy_ok {
            return Err(unsupported(
                span,
                "a store into a view whose elements aren't next to each other",
            ));
        }
        // Each dimension's stride in bytes: known when compiling, or,
        // past a length known only when running (a parameter of more than
        // one dimension), worked out into a frame word.
        let mut stride = Len::K(elem.size());
        let mut strides = vec![Len::K(0); dims.len()];
        for k in (0..dims.len()).rev() {
            strides[k] = stride;
            if k > 0 {
                stride = match (stride, dims[k]) {
                    (Len::K(s), Len::K(n)) => Len::K(s * n),
                    (s, n) => {
                        let w = self.alloc(4, 4);
                        for (l, reg) in [(s, R0), (n, R1)] {
                            match l {
                                Len::K(x) => self.a.mov32(reg, x as u32),
                                Len::Word(at) => self.a.ldr(reg, FP, at as i64),
                            }
                        }
                        self.a.mul(R0, R0, R1);
                        self.a.str(R0, FP, w as i64);
                        Len::Word(w)
                    }
                };
            }
        }
        let stride_into = |g: &mut Gen, k: usize| match strides[k] {
            Len::K(s) => g.a.mov32(R12, s as u32),
            Len::Word(w) => g.a.ldr(R12, FP, w as i64),
        };
        self.asked.borrow_mut().insert("L1001".to_string());
        // A view whose brackets and dimensions are all known when
        // compiling is checked then: one inside its array needs no code
        // (as x86-64 folds it), so a proven build accepts it (LN-2009).
        let known: Option<u64> = {
            let mut length = None;
            let mut fine = true;
            let checked = if gapped { n_cuts } else { r + 1 };
            for (k, (kind, (v, _), len)) in cuts.iter().enumerate().take(checked) {
                let (Len::K(n), V::Imm(s, _)) = (&dims[k], v) else {
                    fine = false;
                    break;
                };
                let (n, s) = (*n as i128, *s as i128);
                if *kind == CutKind::Index {
                    fine &= 0 <= s && s < n;
                    continue;
                }
                let l = match len {
                    Some((V::Imm(l, _), _)) => *l as i128,
                    Some(_) => {
                        fine = false;
                        break;
                    }
                    None => n - s,
                };
                fine &= 0 <= s && s <= n && 0 <= l && n - s - l >= 0;
                length = Some(l as u64);
            }
            if fine {
                length
            } else {
                None
            }
        };
        self.known_view_len = known.filter(|_| dims.len() - r == 1);
        // Each bracket is checked unless the ranges prove it (the IR's
        // view proofs, below), as x86-64 decides: the instruction's own
        // L1001 site is a path's index for a view through a path, not
        // the brackets'.
        let check = known.is_none();
        let len_into = |g: &mut Gen, l: &Len, lo: Reg, hi: Reg| {
            match l {
                Len::K(n) => g.a.mov32(lo, *n as u32),
                Len::Word(w) => g.a.ldr(lo, FP, *w as i64),
            }
            g.a.movw(hi, 0);
        };
        // r4: the offset in bytes of the first element. A gapped view
        // keeps each range's length in a frame word.
        let lens: Vec<u32> = if gapped {
            (0..n_cuts).map(|_| self.alloc(4, 4)).collect()
        } else {
            Vec::new()
        };
        self.a.movw(R4, 0);
        for (k, (kind, (v, d), len)) in cuts.iter().enumerate() {
            if k > r && !gapped {
                break;
            }
            let dim = crate::value::dimension(k, n_cuts);
            let within = crate::value::in_dimension(dim);
            // A bracket the ranges prove inside its dimension (R100, the
            // IR's view proofs): its start (or index), its length.
            let (start_proved, length_proved) = self
                .ir
                .view_proofs
                .get(&(span, k))
                .map_or((false, false), |(s, l)| (s.is_some(), l.is_some()));
            let check_start = check && !start_proved;
            let check_length = check && !length_proved;
            self.load(v, *d, R0, R1, span)?;
            if *kind == CutKind::Index {
                if check_start {
                    len_into(self, &dims[k], R8, R9);
                    let stub = self.bounds_stub(span, dim);
                    self.a.mov(R6, R0);
                    self.a.mov(R7, R1);
                    self.a.cmp(R0, R8);
                    self.a.alu(Alu::Sbc, true, R12, R1, R9);
                    self.a.bcond(Cond::Cs, stub);
                }
                stride_into(self, k);
                self.a.mla(R4, R0, R12, R4);
                continue;
            }
            // The range: its start in r0:r1, its length to r2:r3.
            if let Some((lv, ld)) = len {
                self.load(lv, *ld, R2, R3, span)?;
            }
            len_into(self, &dims[k], R8, R9);
            let p0 = "\u{1}p0\u{1}";
            if check_start {
                let before = self.stub(
                    &Diagnostic::error(
                        "L1001",
                        span,
                        format!("a view starts at {p0}, before first{within}"),
                    ),
                    vec![StubArg::A0FromR6],
                );
                self.a.mov(R6, R0);
                self.a.mov(R7, R1);
                self.a.cmp_imm(R1, 0);
                self.a.bcond(Cond::Lt, before);
                // past last: the length less the start below zero, with
                // last (the length less one) as argument 1.
                let empty = |g: &mut Gen| {
                    g.stub(
                        &Diagnostic::error(
                            "L1001",
                            span,
                            format!("a view starts at {p0}, in an empty array{within}"),
                        ),
                        vec![StubArg::A0FromR6],
                    )
                };
                let past = |g: &mut Gen| {
                    g.stub(
                        &Diagnostic::error(
                            "L1001",
                            span,
                            format!("a view starts at {p0}, past last (\u{1}p1\u{1}){within}"),
                        ),
                        vec![StubArg::A0FromR6, StubArg::A1FromR8],
                    )
                };
                // A length known only when running picks the VM's message
                // then: an empty array, or past last.
                let (past, if_empty) = match dims[k] {
                    Len::K(0) => (empty(self), None),
                    Len::K(_) => (past(self), None),
                    Len::Word(_) => (past(self), Some(empty(self))),
                };
                self.a.cmp(R8, R0);
                self.a.alu(Alu::Sbc, true, R12, R9, R1);
                let fine = self.a.new_label();
                self.a.bcond(Cond::Ge, fine);
                if let Some(e) = if_empty {
                    self.a.alu(Alu::Orr, true, R12, R8, R9);
                    self.a.bcond(Cond::Eq, e);
                }
                self.a.alu_imm(Alu::Sub, true, R8, R8, 1);
                self.a.alu_imm(Alu::Sbc, false, R9, R9, 0);
                self.a.b(past);
                self.a.bind(fine);
            }
            if check_length {
                if len.is_some() {
                    let (n_text, mut args) = match dims[k] {
                        Len::K(n) => (n.to_string(), vec![]),
                        Len::Word(w) => ("\u{1}d2\u{1}".to_string(), vec![StubArg::Word2(w)]),
                    };
                    args.extend([StubArg::A0FromR6, StubArg::A1FromR8]);
                    let long = self.stub(
                        &Diagnostic::error(
                            "L1001",
                            span,
                            format!("the view from {p0}, \u{1}d1\u{1} long, goes past the end of an array of {n_text}{within}"),
                        ),
                        args,
                    );
                    // r6:r7 the start (argument 0), r8:r9 the length
                    // (argument 1); below 0, or above the dimension less
                    // the start.
                    self.a.mov(R6, R0);
                    self.a.mov(R7, R1);
                    self.a.mov(R8, R2);
                    self.a.mov(R9, R3);
                    self.a.cmp_imm(R3, 0);
                    self.a.bcond(Cond::Lt, long);
                    match dims[k] {
                        Len::K(n) => self.a.mov32(R12, n as u32),
                        Len::Word(w) => self.a.ldr(R12, FP, w as i64),
                    }
                    self.a.alu(Alu::Sub, true, R12, R12, R0);
                    self.a.movw(R5, 0);
                    self.a.alu(Alu::Sbc, false, R5, R5, R1);
                    // (n - start) - length below zero.
                    self.a.cmp(R12, R2);
                    self.a.alu(Alu::Sbc, true, R5, R5, R3);
                    self.a.bcond(Cond::Lt, long);
                }
            }
            if len.is_none() {
                // To the end: the dimension less the start.
                len_into(self, &dims[k], R2, R3);
                self.a.alu(Alu::Sub, false, R2, R2, R0);
            }
            if gapped {
                self.a.str(R2, FP, lens[k] as i64);
            }
            stride_into(self, k);
            self.a.mla(R4, R0, R12, R4);
        }
        if gapped {
            let known: Option<Vec<u64>> = strides
                .iter()
                .map(|s| match s {
                    Len::K(n) => Some(*n),
                    Len::Word(_) => None,
                })
                .collect();
            let Some(strides) = known else {
                return Err(unsupported(
                    span,
                    "a view with gaps of an array whose size is known only when running",
                ));
            };
            return self.copy_gapped_view(&base, &elem, &dims, &kinds, &strides, &lens, span);
        }
        // The block: the first element's address, then each length.
        let rank_out = dims.len() - r;
        let block = self.alloc(4 * (1 + rank_out as u64), 4);
        // The array's address last: loading a value may use r10.
        match &base {
            V::Agg(p, _) => self.addr(R10, *p, 0),
            V::Dyn(w, ..) => self.a.ldr(R10, FP, *w as i64),
            _ => {}
        }
        self.a.alu(Alu::Add, false, R10, R10, R4);
        self.a.str(R10, FP, block as i64);
        self.a.str(R2, FP, block as i64 + 4);
        for (j, l) in dims[r + 1..].iter().enumerate() {
            len_into(self, l, R0, R1);
            self.a.str(R0, FP, block as i64 + 8 + 4 * j as i64);
        }
        self.f.stack.push(V::Dyn(block, elem, rank_out));
        Ok(())
    }

    fn overflow_stub(&mut self, span: Span) -> Label {
        self.stub(
            &Diagnostic::error("L1009", span, crate::semantics::Fault::Overflow.message()),
            vec![],
        )
    }

    /// `==` or `!=` on two records of one type, two texts, or two arrays
    /// of one layout (`operators::equal`): field by field, text by its
    /// characters in use (LN-233), a nullable field null on both sides or
    /// present and equal. The flag is pushed.
    fn equal_whole(&mut self, eq: bool, l: &V, r: &V, span: Span) -> G<()> {
        let lay_of = |v: &V| match v {
            V::Agg(_, lay) => Some(lay.clone()),
            V::Str(..) | V::DynText(_) => Some(Lay::Text(0)),
            _ => None,
        };
        let (Some(ll), Some(rl)) = (lay_of(l), lay_of(r)) else {
            return Err(unsupported(span, "comparing these values"));
        };
        let same = match (&ll, &rl) {
            (Lay::Text(_), Lay::Text(_)) => true,
            (Lay::Rec(a), Lay::Rec(b)) => a.name == b.name,
            (Lay::Arr(..), Lay::Arr(..)) => ll == rl,
            _ => false,
        };
        let mut steps = Vec::new();
        if !same || !eq_plan(&ll, 0, &mut steps) {
            return Err(unsupported(span, "comparing these values"));
        }
        for (v, reg) in [(l, R4), (r, R5)] {
            match v {
                V::Agg(p, _) => self.addr(reg, *p, 0),
                V::Str(s, _) => self.a.data_address(reg, *s, 0),
                V::DynText(w) => self.a.ldr(reg, FP, *w as i64),
                _ => unreachable!("checked above"),
            }
        }
        let (fail, done) = (self.a.new_label(), self.a.new_label());
        self.emit_eq_steps(&steps, fail);
        self.a.movw(R0, eq as u16);
        self.a.b(done);
        self.a.bind(fail);
        self.a.movw(R0, !eq as u16);
        self.a.bind(done);
        self.a.movw(R1, 0);
        self.push_r0(Sc::Flag);
        Ok(())
    }

    /// The comparisons of `eq_plan`, on the values at r4 and r5: a
    /// difference jumps to `fail`.
    fn emit_eq_steps(&mut self, steps: &[EqStep], fail: Label) {
        for st in steps {
            match st {
                EqStep::Bytes(off, n) => {
                    self.a.add_const(R0, R4, *off as i64);
                    self.a.add_const(R1, R5, *off as i64);
                    self.a.mov32(R2, *n as u32);
                    self.a.bl(self.rt.memeq);
                    self.a.cmp_imm(R0, 0);
                    self.a.bcond(Cond::Eq, fail);
                }
                EqStep::Text(off) => {
                    self.a.add_const(R0, R4, *off as i64);
                    self.a.add_const(R1, R5, *off as i64);
                    self.a.ldr(R2, R0, 0);
                    self.a.ldr(R3, R1, 0);
                    self.a.cmp(R2, R3);
                    self.a.bcond(Cond::Ne, fail);
                    self.a.addw(R0, R0, 8);
                    self.a.addw(R1, R1, 8);
                    self.a.bl(self.rt.memeq);
                    self.a.cmp_imm(R0, 0);
                    self.a.bcond(Cond::Eq, fail);
                }
                EqStep::Null(poff, inner) => {
                    let skip = self.a.new_label();
                    self.a.add_const(R0, R4, *poff as i64);
                    self.a.add_const(R1, R5, *poff as i64);
                    self.a.mem(true, Size::B, R0, R0, 0);
                    self.a.mem(true, Size::B, R1, R1, 0);
                    self.a.cmp(R0, R1);
                    self.a.bcond(Cond::Ne, fail);
                    self.a.cmp_imm(R0, 0);
                    self.a.bcond(Cond::Eq, skip);
                    self.emit_eq_steps(inner, fail);
                    self.a.bind(skip);
                }
            }
        }
    }

    fn binary(&mut self, b: BinOp, at: u32, ty: &Type, span: Span) -> G<()> {
        let (r, rd) = self.pop();
        let (l, ld) = self.pop();
        // Two known whole numbers: the result is known too (sizes written
        // as arithmetic on constants stay known). One that would fail is
        // left to the code, which reports it when it runs.
        if let (V::Imm(x, Sc::I64), V::Imm(y, Sc::I64)) = (&l, &r) {
            if is_scalar_type(ty) == Some(Sc::I64) {
                if let Some(Ok(v)) = crate::semantics::binary(b, *x, *y) {
                    self.f.stack.push(V::Imm(v, Sc::I64));
                    return Ok(());
                }
            }
        }
        let lsc = Self::sc_of_v(&l).unwrap_or(Sc::I64);
        let rsc = Self::sc_of_v(&r).unwrap_or(Sc::I64);
        // A nullable scalar used as a value is known present: a scalar.
        let whole = |v: &V| match v {
            V::Agg(_, Lay::Null(inner)) => !matches!(**inner, Lay::Sc(_)),
            _ => matches!(v, V::Agg(..) | V::Str(..) | V::Dyn(..) | V::DynText(..)),
        };
        if (whole(&l) || whole(&r)) && matches!(b, BinOp::Eq | BinOp::Ne) {
            return self.equal_whole(b == BinOp::Eq, &l, &r, span);
        }
        if whole(&l) || whole(&r) {
            return Err(unsupported(
                span,
                format!("`{}` on arrays, records or text", b.symbol()),
            ));
        }
        self.load(&l, ld, R0, R1, span)?;
        self.load(&r, rd, R2, R3, span)?;
        if lsc == Sc::F32 || rsc == Sc::F32 {
            return self.float_binary(b, at, span);
        }
        let bits = match (lsc, rsc) {
            (Sc::Bits(w), _) | (_, Sc::Bits(w)) => Some(w),
            _ => None,
        };
        let result_sc = is_scalar_type(ty).unwrap_or(Sc::I64);
        match b {
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let unsigned = bits.is_some();
                let cond = match b {
                    BinOp::Eq | BinOp::Ne => {
                        self.a.cmp(R1, R3);
                        self.a.it(Cond::Eq);
                        self.a.cmp(R0, R2);
                        if b == BinOp::Eq {
                            Cond::Eq
                        } else {
                            Cond::Ne
                        }
                    }
                    BinOp::Lt | BinOp::Ge => {
                        self.a.cmp(R0, R2);
                        self.a.alu(Alu::Sbc, true, R12, R1, R3);
                        match (b == BinOp::Lt, unsigned) {
                            (true, false) => Cond::Lt,
                            (false, false) => Cond::Ge,
                            (true, true) => Cond::Cc,
                            (false, true) => Cond::Cs,
                        }
                    }
                    _ => {
                        // a > b is b < a; a <= b is b >= a.
                        self.a.cmp(R2, R0);
                        self.a.alu(Alu::Sbc, true, R12, R3, R1);
                        match (b == BinOp::Gt, unsigned) {
                            (true, false) => Cond::Lt,
                            (false, false) => Cond::Ge,
                            (true, true) => Cond::Cc,
                            (false, true) => Cond::Cs,
                        }
                    }
                };
                self.a.movw(R0, 0);
                self.a.it(cond);
                self.a.movw(R0, 1);
                self.a.movw(R1, 0);
                self.push_r0(Sc::Flag);
                return Ok(());
            }
            _ => {}
        }
        if let Some(w) = bits {
            let shift = matches!(
                b,
                BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
            );
            if shift && self.kept(at, "L1015") {
                // A negative count stops (L1015), with the VM's message.
                let d = Diagnostic::error("L1015", span, "shift amount \u{1}d0\u{1} is negative");
                let stub = self.stub(&d, vec![StubArg::A0FromR6]);
                self.a.mov(R6, R2);
                self.a.mov(R7, R3);
                self.a.cmp_imm(R3, 0);
                self.a.bcond(Cond::Lt, stub);
            }
            self.bits_op(b, w, span)?;
            self.push_r0(Sc::Bits(w));
            return Ok(());
        }
        if lsc != Sc::I64 || rsc != Sc::I64 {
            return Err(unsupported(
                span,
                format!("`{}` on these values", b.symbol()),
            ));
        }
        let check = self.kept(at, "L1009");
        match b {
            BinOp::Add | BinOp::Sub => {
                let op = if b == BinOp::Add {
                    (Alu::Add, Alu::Adc)
                } else {
                    (Alu::Sub, Alu::Sbc)
                };
                self.a.alu(op.0, true, R0, R0, R2);
                self.a.alu(op.1, check, R1, R1, R3);
                if check {
                    let stub = self.overflow_stub(span);
                    self.a.bcond(Cond::Vs, stub);
                }
            }
            BinOp::Mul => {
                self.a.bl(self.rt.mul64);
                if check {
                    let stub = self.overflow_stub(span);
                    self.a.cmp_imm(R2, 0);
                    self.a.bcond(Cond::Ne, stub);
                }
            }
            BinOp::Div(rounding) => self.divide(Some(rounding), at, span)?,
            BinOp::Rem | BinOp::Mod => {
                self.divide(None, at, span)?;
                self.a.mov(R0, R2);
                self.a.mov(R1, R3);
                if b == BinOp::Mod {
                    // r != 0 and r's sign differs from the divisor's: r + d.
                    let done = self.a.new_label();
                    self.a.alu(Alu::Orr, true, R12, R0, R1);
                    self.a.bcond(Cond::Eq, done);
                    self.a.alu(Alu::Eor, true, R12, R1, R5);
                    self.a.bcond(Cond::Pl, done);
                    self.a.alu(Alu::Add, true, R0, R0, R4);
                    self.a.alu(Alu::Adc, false, R1, R1, R5);
                    self.a.bind(done);
                }
            }
            _ => {
                return Err(unsupported(
                    span,
                    format!("`{}` on whole numbers", b.symbol()),
                ))
            }
        }
        self.push_r0(result_sc);
        Ok(())
    }

    /// r0:r1 / r2:r3: with `Some(rounding)` the quotient rounded so in
    /// r0:r1, with `None` the remainder (toward zero) in r2:r3. The
    /// divisor is kept in r4:r5 and the dividend in r6:r7.
    fn divide(&mut self, rounding: Option<Rounding>, at: u32, span: Span) -> G<()> {
        self.a.mov(R4, R2);
        self.a.mov(R5, R3);
        self.a.mov(R6, R0);
        self.a.mov(R7, R1);
        if self.kept(at, "L1002") {
            let stub = self.stub(
                &Diagnostic::error(
                    "L1002",
                    span,
                    crate::semantics::Fault::DivideByZero.message(),
                ),
                vec![],
            );
            self.a.alu(Alu::Orr, true, R12, R2, R3);
            self.a.bcond(Cond::Eq, stub);
        }
        let skip = self.a.new_label();
        if rounding.is_some() && self.kept(at, "L1009") {
            // MIN / -1 is the one quotient that doesn't fit.
            let stub = self.overflow_stub(span);
            self.a.alu(Alu::And, false, R12, R2, R3);
            self.a.cmn_imm(R12, 1);
            self.a.bcond(Cond::Ne, skip);
            self.a.cmp_imm(R0, 0);
            self.a.bcond(Cond::Ne, skip);
            self.a.mov32(R12, 0x8000_0000);
            self.a.cmp(R1, R12);
            self.a.bcond(Cond::Eq, stub);
        } else if rounding.is_none() {
            // MIN rem -1 is 0, which the unsigned division gives.
        }
        self.a.bind(skip);
        self.a.bl(self.rt.sdivmod64);
        let Some(rounding) = rounding else {
            return Ok(());
        };
        // q in r0:r1, r in r2:r3, d in r4:r5, n in r6:r7.
        let done = self.a.new_label();
        let up = self.a.new_label();
        let down = self.a.new_label();
        match rounding {
            Rounding::Exact | Rounding::TowardZero => {}
            Rounding::TowardNegative | Rounding::TowardPositive | Rounding::AwayFromZero => {
                self.a.alu(Alu::Orr, true, R12, R2, R3);
                self.a.bcond(Cond::Eq, done);
                // signs differ (n ^ d negative): the exact quotient is
                // below zero.
                self.a.alu(Alu::Eor, true, R12, R7, R5);
                match rounding {
                    Rounding::TowardNegative => {
                        self.a.bcond(Cond::Mi, down);
                    }
                    Rounding::TowardPositive => {
                        self.a.bcond(Cond::Pl, up);
                    }
                    _ => {
                        self.a.bcond(Cond::Mi, down);
                        self.a.b(up);
                    }
                }
                self.a.b(done);
            }
            Rounding::NearestEven => {
                // Compare 2|r| with |d|.
                self.a.alu(Alu::Orr, true, R12, R2, R3);
                self.a.bcond(Cond::Eq, done);
                self.a.push(&[R0, R1]);
                self.a.mov(R0, R2);
                self.a.mov(R1, R3);
                let p1 = self.a.new_label();
                self.a.cmp_imm(R1, 0);
                self.a.bcond(Cond::Ge, p1);
                runtime::negate64(&mut self.a, R0, R1);
                self.a.bind(p1);
                self.a.alu(Alu::Add, true, R0, R0, R0);
                self.a.alu(Alu::Adc, false, R1, R1, R1);
                self.a.mov(R2, R4);
                self.a.mov(R3, R5);
                let p2 = self.a.new_label();
                self.a.cmp_imm(R3, 0);
                self.a.bcond(Cond::Ge, p2);
                runtime::negate64(&mut self.a, R2, R3);
                self.a.bind(p2);
                // 2|r| - |d|, unsigned: below (borrow), equal, or above.
                let (above, equal) = (self.a.new_label(), self.a.new_label());
                self.a.cmp(R1, R3);
                self.a.it(Cond::Eq);
                self.a.cmp(R0, R2);
                self.a.pop(&[R0, R1]);
                self.a.bcond(Cond::Hi, above);
                self.a.bcond(Cond::Eq, equal);
                self.a.b(done);
                self.a.bind(equal);
                // A tie: away from zero only if q is odd.
                self.a.alu_imm(Alu::And, true, R12, R0, 1);
                self.a.bcond(Cond::Eq, done);
                self.a.bind(above);
                self.a.alu(Alu::Eor, true, R12, R7, R5);
                self.a.bcond(Cond::Mi, down);
                self.a.b(up);
            }
        }
        self.a.bind(up);
        if !matches!(
            rounding,
            Rounding::Exact | Rounding::TowardZero | Rounding::TowardNegative
        ) {
            self.a.alu_imm(Alu::Add, true, R0, R0, 1);
            self.a.alu_imm(Alu::Adc, false, R1, R1, 0);
            self.a.b(done);
        }
        self.a.bind(down);
        if !matches!(
            rounding,
            Rounding::Exact | Rounding::TowardZero | Rounding::TowardPositive
        ) {
            self.a.alu_imm(Alu::Sub, true, R0, R0, 1);
            self.a.alu_imm(Alu::Sbc, false, R1, R1, 0);
        }
        self.a.bind(done);
        Ok(())
    }

    /// A binary32 operation on r0 and r2 (FPv4-SP, s0 and s1), as
    /// `floats::binary32` and the VM's comparisons define it: every value
    /// is finite, so no comparison is unordered; a result that isn't
    /// finite is an overflow (L1009), and a divisor of zero (either sign)
    /// is L1002, each where the IR keeps the check.
    fn float_binary(&mut self, b: BinOp, at: u32, span: Span) -> G<()> {
        self.uses_fpu = true;
        self.a.vmov_to_s(0, R0);
        self.a.vmov_to_s(1, R2);
        let cond = match b {
            BinOp::Eq => Some(Cond::Eq),
            BinOp::Ne => Some(Cond::Ne),
            BinOp::Lt => Some(Cond::Mi),
            BinOp::Le => Some(Cond::Ls),
            BinOp::Gt => Some(Cond::Gt),
            BinOp::Ge => Some(Cond::Ge),
            _ => None,
        };
        if let Some(c) = cond {
            self.a.vcmp(0, 1);
            self.a.vmrs_flags();
            self.a.movw(R0, 0);
            self.a.it(c);
            self.a.movw(R0, 1);
            self.a.movw(R1, 0);
            self.push_r0(Sc::Flag);
            return Ok(());
        }
        let op = match b {
            BinOp::Add => Vop::Add,
            BinOp::Sub => Vop::Sub,
            BinOp::Mul => Vop::Mul,
            BinOp::Div(_) => Vop::Div,
            _ => return Err(unsupported(span, format!("`{}` on floats", b.symbol()))),
        };
        if op == Vop::Div && self.kept(at, "L1002") {
            // Zero of either sign: every bit but the sign is 0.
            let f = crate::semantics::Fault::DivideByZero;
            let stub = self.stub(&Diagnostic::error(f.code(), span, f.message()), vec![]);
            self.a.shift_imm(Shift::Lsl, true, R12, R2, 1);
            self.a.bcond(Cond::Eq, stub);
        }
        self.a.vop(op, 0, 0, 1);
        self.a.vmov_from_s(R0, 0);
        if self.kept(at, "L1009") {
            // Infinite (or not a number): the exponent field all ones.
            let f = crate::semantics::Fault::Overflow;
            let stub = self.stub(&Diagnostic::error(f.code(), span, f.message()), vec![]);
            self.a.shift_imm(Shift::Lsl, false, R12, R0, 1);
            self.a.mov32(R1, 0xFF00_0000);
            self.a.cmp(R12, R1);
            self.a.bcond(Cond::Cs, stub);
        }
        self.a.movw(R1, 0);
        self.push_r0(Sc::F32);
        Ok(())
    }

    /// A shift count in r2:r3 (not below 0) as one byte in r2: 255 when
    /// it doesn't fit.
    fn clamp_count(&mut self) {
        self.a.cmp_imm(R3, 0);
        self.a.it(Cond::Ne);
        self.a.movw(R2, 255);
        self.a.cmp_imm(R2, 255);
        self.a.it(Cond::Hi);
        self.a.movw(R2, 255);
    }

    /// `lo:hi <<= c` for c of 0 to 255 in register `c`; r12 is changed.
    /// Each register shift by 32 or more gives 0, and so does one by a
    /// negative amount, read as its low byte (224 to 255).
    fn shl64(&mut self, lo: Reg, hi: Reg, c: Reg) {
        self.a.shift_reg(Shift::Lsl, false, hi, hi, c);
        self.a.movw(R12, 32);
        self.a.alu(Alu::Sub, false, R12, R12, c);
        self.a.shift_reg(Shift::Lsr, false, R12, lo, R12);
        self.a.alu(Alu::Orr, false, hi, hi, R12);
        self.a.alu_imm(Alu::Sub, false, R12, c, 32);
        self.a.shift_reg(Shift::Lsl, false, R12, lo, R12);
        self.a.alu(Alu::Orr, false, hi, hi, R12);
        self.a.shift_reg(Shift::Lsl, false, lo, lo, c);
    }

    /// `lo:hi >>= c` (logical), as `shl64`.
    fn shr64(&mut self, lo: Reg, hi: Reg, c: Reg) {
        self.a.shift_reg(Shift::Lsr, false, lo, lo, c);
        self.a.movw(R12, 32);
        self.a.alu(Alu::Sub, false, R12, R12, c);
        self.a.shift_reg(Shift::Lsl, false, R12, hi, R12);
        self.a.alu(Alu::Orr, false, lo, lo, R12);
        self.a.alu_imm(Alu::Sub, false, R12, c, 32);
        self.a.shift_reg(Shift::Lsr, false, R12, hi, R12);
        self.a.alu(Alu::Orr, false, lo, lo, R12);
        self.a.shift_reg(Shift::Lsr, false, hi, hi, c);
    }

    /// A bit-pattern operation on r0:r1 and r2:r3 of width `w`.
    fn bits_op(&mut self, b: BinOp, w: u8, span: Span) -> G<()> {
        match b {
            BinOp::And => {
                self.a.alu(Alu::And, false, R0, R0, R2);
                self.a.alu(Alu::And, false, R1, R1, R3);
            }
            BinOp::Or => {
                self.a.alu(Alu::Orr, false, R0, R0, R2);
                self.a.alu(Alu::Orr, false, R1, R1, R3);
            }
            BinOp::Xor => {
                self.a.alu(Alu::Eor, false, R0, R0, R2);
                self.a.alu(Alu::Eor, false, R1, R1, R3);
            }
            BinOp::WrapAdd => {
                self.a.alu(Alu::Add, true, R0, R0, R2);
                self.a.alu(Alu::Adc, false, R1, R1, R3);
                self.mask_bits(w);
            }
            BinOp::WrapSub => {
                self.a.alu(Alu::Sub, true, R0, R0, R2);
                self.a.alu(Alu::Sbc, false, R1, R1, R3);
                self.mask_bits(w);
            }
            BinOp::WrapMul => {
                // The low 64 bits of the product.
                self.a.mul(R12, R0, R3);
                self.a.mla(R12, R1, R2, R12);
                self.a.umull(R0, R1, R0, R2);
                self.a.alu(Alu::Add, false, R1, R1, R12);
                self.mask_bits(w);
            }
            BinOp::ShiftLeft | BinOp::ShiftRight => {
                // As `operators::shifted`: a count of the width or more
                // gives 0. A register shift by 32 to 255 gives 0 too, so a
                // count past 255 (or with a high word) becomes 255.
                self.clamp_count();
                if b == BinOp::ShiftLeft {
                    self.shl64(R0, R1, R2);
                } else {
                    self.shr64(R0, R1, R2);
                }
                self.mask_bits(w);
            }
            BinOp::RotateLeft | BinOp::RotateRight => {
                // By the count mod the width (a power of two): the low
                // bits of the low word. Then (a << n) | (a >> (w - n)),
                // where a shift by w gives 0, so n = 0 gives a.
                self.a.alu_imm(Alu::And, false, R2, R2, w - 1);
                self.a.mov(R4, R0);
                self.a.mov(R5, R1);
                self.a.movw(R3, u16::from(w));
                self.a.alu(Alu::Sub, false, R3, R3, R2);
                if b == BinOp::RotateLeft {
                    self.shl64(R0, R1, R2);
                    self.shr64(R4, R5, R3);
                } else {
                    self.shr64(R0, R1, R2);
                    self.shl64(R4, R5, R3);
                }
                self.a.alu(Alu::Orr, false, R0, R0, R4);
                self.a.alu(Alu::Orr, false, R1, R1, R5);
                self.mask_bits(w);
            }
            _ => {
                return Err(unsupported(
                    span,
                    format!("`{}` on bit patterns", b.symbol()),
                ))
            }
        }
        Ok(())
    }

    /// A unit conversion: `(x * num + add) / den`, rounded (R25). Built
    /// for the common exact case of a whole factor (den 1, add 0): a
    /// checked multiplication.
    /// A fixed-point product converted where it is stored, rounded once
    /// (`Op::ProductConvert`, LN-1746): the runtime's `product64`, for a
    /// factor of 1 or -1 (a change of delta that divides).
    fn product_convert(&mut self, id: u32, at: u32, span: Span) -> G<()> {
        let (num, add, den, rounding, from, to, width) = self.ir.conversions[id as usize].clone();
        let (r, rd) = self.pop();
        let (l, ld) = self.pop();
        let scalar = |v: &V| matches!(Self::sc_of_v(v), Some(Sc::I64));
        if width.is_some() || !scalar(&l) || !scalar(&r) {
            return Err(unsupported(span, "a product converted of these values"));
        }
        if !(num == 1 || num == -1) || den <= 0 {
            return Err(unsupported(
                span,
                "a product converted by a factor above one",
            ));
        }
        self.load(&l, ld, R0, R1, span)?;
        self.load(&r, rd, R2, R3, span)?;
        let mode: u32 = match rounding {
            Rounding::Exact | Rounding::TowardZero => 0,
            Rounding::TowardNegative => 1,
            Rounding::TowardPositive => 2,
            Rounding::AwayFromZero => 3,
            Rounding::NearestEven => 4,
        };
        let mut block = Vec::with_capacity(32);
        block.extend_from_slice(&num.to_le_bytes());
        block.extend_from_slice(&add.to_le_bytes());
        block.extend_from_slice(&den.to_le_bytes());
        block.extend_from_slice(&mode.to_le_bytes());
        block.extend_from_slice(&0u32.to_le_bytes());
        let sym = self.d.rodata(&block, 8);
        self.a.data_address(R12, sym, 0);
        self.a.bl(self.rt.product64);
        if self.kept(at, "L1009") {
            let stub = self.stub(
                &Diagnostic::error(
                    "L1009",
                    span,
                    format!("arithmetic overflow converting {from} to {to}"),
                ),
                vec![],
            );
            self.a.cmp_imm(R3, 0);
            self.a.bcond(Cond::Ne, stub);
        }
        self.push_r0(Sc::I64);
        Ok(())
    }

    fn convert(&mut self, id: u32, at: u32, span: Span) -> G<()> {
        let (num, add, den, rounding, from, to, width) = self.ir.conversions[id as usize].clone();
        if width.is_some() {
            return Err(unsupported(span, "floats"));
        }
        if matches!(self.ir.ty(at), Type::Nullable(_)) {
            // A null value converts to null (`operators::convert`).
            return Err(unsupported(
                span,
                "a conversion of a value that may be null",
            ));
        }
        let sc = self.pop_into(R0, R1, span)?;
        if den == 1 && add == 0 {
            if num != 1 {
                self.a.mov32(R2, num as u32);
                self.a.mov32(R3, (num >> 32) as u32);
                self.a.bl(self.rt.mul64);
                if self.kept(at, "L1009") {
                    let stub = self.stub(
                        &Diagnostic::error(
                            "L1009",
                            span,
                            format!("arithmetic overflow converting {from} to {to}"),
                        ),
                        vec![],
                    );
                    self.a.cmp_imm(R2, 0);
                    self.a.bcond(Cond::Ne, stub);
                }
            }
            self.push_r0(sc);
            return Ok(());
        }
        if den <= 0 {
            return Err(unsupported(span, "a unit conversion by a factor below one"));
        }
        // `(x * num + add) / den`, exact in 128 bits and rounded once
        // (`semantics::convert`): the runtime's `convert64`.
        let mode: u32 = match rounding {
            Rounding::Exact | Rounding::TowardZero => 0,
            Rounding::TowardNegative => 1,
            Rounding::TowardPositive => 2,
            Rounding::AwayFromZero => 3,
            Rounding::NearestEven => 4,
        };
        let mut block = Vec::with_capacity(32);
        block.extend_from_slice(&num.to_le_bytes());
        block.extend_from_slice(&add.to_le_bytes());
        block.extend_from_slice(&den.to_le_bytes());
        block.extend_from_slice(&mode.to_le_bytes());
        block.extend_from_slice(&0u32.to_le_bytes());
        let sym = self.d.rodata(&block, 8);
        self.a.data_address(R2, sym, 0);
        self.a.bl(self.rt.convert64);
        if self.kept(at, "L1009") {
            let stub = self.stub(
                &Diagnostic::error(
                    "L1009",
                    span,
                    format!("arithmetic overflow converting {from} to {to}"),
                ),
                vec![],
            );
            self.a.cmp_imm(R3, 0);
            self.a.bcond(Cond::Ne, stub);
        }
        self.push_r0(sc);
        Ok(())
    }

    // ----- arrays and records -----

    /// The index values of `n` brackets, popped: (value, depth) in order.
    fn pop_n(&mut self, n: usize) -> Vec<(V, usize)> {
        let mut out = Vec::new();
        for _ in 0..n {
            out.push(self.pop());
        }
        out.reverse();
        out
    }

    /// The address of the element at `idx` of an array in r10, checking
    /// each index against its dimension (L1001, as the IR keeps it).
    /// `lens`: each dimension's length, constant or in a frame word.
    fn element(
        &mut self,
        idx: &[(V, usize)],
        lens: &[Len],
        elem_size: u64,
        rank: usize,
        at: u32,
        span: Span,
    ) -> G<()> {
        // r10 = base already; r8:r9 accumulate the element number.
        self.a.movw(R4, 0);
        for (k, (v, d)) in idx.iter().enumerate() {
            self.load(v, *d, R0, R1, span)?;
            match lens[k] {
                Len::K(n) => self.a.mov32(R8, n as u32),
                Len::Word(w) => self.a.ldr(R8, FP, w as i64),
            }
            self.a.movw(R9, 0);
            if self.kept_nth(at, "L1001", k) {
                let dim = crate::value::dimension(k, rank);
                let stub = self.bounds_stub(span, dim);
                self.a.mov(R6, R0);
                self.a.mov(R7, R1);
                // Unsigned: a negative index is above any length.
                self.a.cmp(R0, R8);
                self.a.alu(Alu::Sbc, true, R12, R1, R9);
                self.a.bcond(Cond::Cs, stub);
            }
            // element = element * len + index
            self.a.mla(R4, R4, R8, R0);
        }
        // The remaining dimensions of a row.
        let mut row = elem_size;
        for l in &lens[idx.len()..] {
            match l {
                Len::K(n) => row *= n,
                Len::Word(_) => return Err(unsupported(span, "a row of an array parameter")),
            }
        }
        self.a.mov32(R12, row as u32);
        self.a.mla(R10, R4, R12, R10);
        Ok(())
    }

    /// An array's base in r10, its lengths, its element layout and rank.
    fn array_of(&mut self, loc: &SlotLoc, span: Span) -> G<(Vec<Len>, Lay)> {
        match loc {
            SlotLoc::Agg(p, Lay::Arr(e, dims)) => {
                self.addr(R10, *p, 0);
                Ok((dims.iter().map(|&n| Len::K(n)).collect(), (**e).clone()))
            }
            SlotLoc::Agg(p, Lay::Text(cap)) => {
                // A text indexed: its characters in use.
                self.addr(R10, *p, 0);
                let w = self.alloc(4, 4);
                self.a.ldr(R0, R10, 0);
                self.a.str(R0, FP, w as i64);
                self.a.addw(R10, R10, 8);
                let _ = cap;
                Ok((vec![Len::Word(w)], Lay::Sc(Sc::Char)))
            }
            SlotLoc::Dyn(w, e, rank) => {
                self.a.ldr(R10, FP, *w as i64);
                Ok((
                    (0..*rank)
                        .map(|k| Len::Word(w + 4 + 4 * k as u32))
                        .collect(),
                    e.clone(),
                ))
            }
            SlotLoc::DynText(w) => {
                self.a.ldr(R10, FP, *w as i64);
                let lw = self.alloc(4, 4);
                self.a.ldr(R0, R10, 0);
                self.a.str(R0, FP, lw as i64);
                self.a.addw(R10, R10, 8);
                Ok((vec![Len::Word(lw)], Lay::Sc(Sc::Char)))
            }
            _ => Err(unsupported(span, "indexing this value")),
        }
    }

    fn load_index(&mut self, s: Slot, n: u8, at: u32, span: Span) -> G<()> {
        let idx = self.pop_n(n as usize);
        let loc = self.slot_storage(s, span)?;
        let (lens, elem) = self.array_of(&loc, span)?;
        let rank = lens.len();
        self.element(&idx, &lens, elem.size(), rank, at, span)?;
        if (n as usize) < rank {
            // A row: an array of the rest, in place. Kept in a frame word
            // as a pointer.
            let (Lay::Sc(_) | Lay::Rec(_)) = elem else {
                return Err(unsupported(span, "a row of this array"));
            };
            let w = self.alloc(4, 4);
            self.a.str(R10, FP, w as i64);
            let dims: Vec<u64> = lens[n as usize..]
                .iter()
                .map(|l| match l {
                    Len::K(k) => Ok(*k),
                    Len::Word(_) => Err(unsupported(span, "a row of an array parameter")),
                })
                .collect::<G<_>>()?;
            self.f
                .stack
                .push(V::Agg(Place::Ptr(w, 0), Lay::Arr(Box::new(elem), dims)));
            return Ok(());
        }
        match elem {
            Lay::Sc(sc) => {
                self.load_elem(sc, R0, R1, R10, 0);
                self.push_r0(sc);
            }
            lay => {
                let w = self.alloc(4, 4);
                self.a.str(R10, FP, w as i64);
                self.f.stack.push(V::Agg(Place::Ptr(w, 0), lay));
            }
        }
        Ok(())
    }

    fn store_index(&mut self, s: Slot, n: u8, at: u32, span: Span) -> G<()> {
        let (v, vd) = self.pop();
        let idx = self.pop_n(n as usize);
        let loc = self.slot_storage(s, span)?;
        if matches!(loc, SlotLoc::Dyn(..) | SlotLoc::DynText(_)) {
            return Err(unsupported(span, "a store into a parameter"));
        }
        let (lens, elem) = self.array_of(&loc, span)?;
        let rank = lens.len();
        if (n as usize) < rank {
            // A whole row (`grid[i] := row`): stored as an array of the
            // remaining dimensions, each known when compiling.
            let mut rest = Vec::new();
            for l in &lens[n as usize..] {
                match l {
                    Len::K(k) => rest.push(*k),
                    Len::Word(_) => return Err(unsupported(span, "a row of an array parameter")),
                }
            }
            self.element(&idx, &lens, elem.size(), rank, at, span)?;
            let w = self.alloc(4, 4);
            self.a.str(R10, FP, w as i64);
            let lay = Lay::Arr(Box::new(elem), rest);
            return self.store_agg(&v, Place::Ptr(w, 0), &lay, span, at);
        }
        self.element(&idx, &lens, elem.size(), rank, at, span)?;
        match elem {
            Lay::Sc(sc) => {
                self.a.mov(R5, R10);
                self.load(&v, vd, R0, R1, span)?;
                self.store_elem(sc, R0, R1, R5, 0);
            }
            lay => {
                let w = self.alloc(4, 4);
                self.a.str(R10, FP, w as i64);
                self.store_agg(&v, Place::Ptr(w, 0), &lay, span, at)?;
            }
        }
        Ok(())
    }

    /// Storage for an aggregate the instruction at `at` makes: the slot
    /// the next instruction declares or stores into, when its layout is
    /// the same, or else a temporary in the frame.
    fn make_place(&mut self, lay: &Lay) -> Place {
        let at = self.alloc(lay.size(), 8);
        Place::Frame(at)
    }

    fn make_fill(&mut self, n: u8, at: u32, ty: &Type, span: Span) -> G<()> {
        let (fill, fd) = self.pop();
        let sizes = self.pop_n(n as usize);
        let mut dims = Vec::new();
        for (s, _) in &sizes {
            match s {
                V::Imm(k, _) if *k > 0 => dims.push(*k as u64),
                _ => {
                    return Err(unsupported(
                        span,
                        "an array of a size known only when running",
                    ))
                }
            }
        }
        let elem = match ty {
            Type::Array(e, _) => self.lay_of(e, span)?,
            _ => return Err(unsupported(span, "this fill")),
        };
        let Lay::Sc(sc) = elem else {
            // A record, or text that fits: each element a copy.
            let lay = Lay::Arr(Box::new(elem.clone()), dims.clone());
            let p = self.make_place(&lay);
            let count: u64 = dims.iter().product();
            self.fill_copies(p, &elem, count, &fill, span)?;
            self.f.stack.push(V::Agg(p, lay));
            return Ok(());
        };
        let lay = Lay::Arr(Box::new(elem), dims.clone());
        let p = self.make_place(&lay);
        let count: u64 = dims.iter().product();
        self.load(&fill, fd, R0, R1, span)?;
        self.addr(R2, p, 0);
        self.a.mov32(R3, count as u32);
        let top = self.a.new_label();
        self.a.bind(top);
        self.store_elem(sc, R0, R1, R2, 0);
        self.a.addw(R2, R2, sc.size() as u16);
        self.a.alu_imm(Alu::Sub, true, R3, R3, 1);
        self.a.bcond(Cond::Ne, top);
        let _ = at;
        self.f.stack.push(V::Agg(p, lay));
        Ok(())
    }

    /// `count` elements of layout `elem` from `p` on, each a copy of
    /// `fill`: a record of that layout, or text no longer than the
    /// elements' capacity.
    fn fill_copies(&mut self, p: Place, elem: &Lay, count: u64, fill: &V, span: Span) -> G<()> {
        let bytes = match (fill, elem) {
            (V::Agg(_, l), Lay::Rec(_)) if l == elem => elem.size(),
            (V::Str(_, n), Lay::Text(cap)) if n <= cap => 8 + n,
            (V::Agg(_, Lay::Text(n)), Lay::Text(cap)) if n <= cap => 8 + n,
            _ => return Err(unsupported(span, "an array of records or texts filled")),
        };
        if count == 0 {
            return Ok(());
        }
        self.addr(R4, p, 0);
        self.a.mov32(R5, count as u32);
        let top = self.a.new_label();
        self.a.bind(top);
        self.a.mov(R0, R4);
        match fill {
            V::Str(s, _) => self.a.data_address(R1, *s, 0),
            V::Agg(src, _) => self.addr(R1, *src, 0),
            _ => unreachable!("checked above"),
        }
        self.a.mov32(R2, bytes as u32);
        self.a.bl(self.rt.copy);
        self.a.add_const(R4, R4, elem.size() as i64);
        self.a.alu_imm(Alu::Sub, true, R5, R5, 1);
        self.a.bcond(Cond::Ne, top);
        Ok(())
    }

    fn make_list(&mut self, n: u32, ty: &Type, span: Span) -> G<()> {
        let items = self.pop_n(n as usize);
        // Each item is an element, or a row of the dimensions after the
        // first (`{ {1, 2}, {3, 4} }`).
        let (elem, rest) = match ty {
            Type::Array(e, dims) => {
                let elem = self.lay_of(e, span)?;
                let mut rest = Vec::new();
                for d in dims.iter().skip(1) {
                    match d {
                        Dim::Fixed(k) => rest.push(*k),
                        Dim::Dynamic => {
                            return Err(unsupported(span, "a list of rows of unknown length"))
                        }
                    }
                }
                (elem, rest)
            }
            _ => return Err(unsupported(span, "this list")),
        };
        let item = if rest.is_empty() {
            elem.clone()
        } else {
            Lay::Arr(Box::new(elem.clone()), rest.clone())
        };
        let mut dims = vec![n as u64];
        dims.extend_from_slice(&rest);
        let lay = Lay::Arr(Box::new(elem.clone()), dims);
        let p = self.make_place(&lay);
        let size = item.size();
        for (k, (v, d)) in items.iter().enumerate() {
            match &item {
                Lay::Sc(sc) => {
                    self.load(v, *d, R0, R1, span)?;
                    self.addr(R2, p, k as i64 * size as i64);
                    self.store_elem(*sc, R0, R1, R2, 0);
                }
                _ => {
                    let Place::Frame(base) = p else {
                        unreachable!()
                    };
                    let dst = Place::Frame(base + (k as u64 * size) as u32);
                    self.store_agg(v, dst, &item, span, 0)?;
                }
            }
        }
        self.f.stack.push(V::Agg(p, lay));
        Ok(())
    }

    fn make_record(&mut self, r: u32, layout: u32, span: Span) -> G<()> {
        let info = self.ir.records[r as usize].clone();
        let order = self.ir.layouts[layout as usize].clone();
        let rl = self.record_lay(&info.name.to_ascii_lowercase(), span)?;
        let lay = Lay::Rec(rl.clone());
        let items = self.pop_n(order.len());
        let p = self.make_place(&lay);
        let Place::Frame(base) = p else {
            unreachable!()
        };
        for (k, (v, d)) in order.iter().zip(items.iter()) {
            let (_, off, flay) = rl.fields[*k].clone();
            match flay {
                Lay::Sc(sc) => {
                    self.load(&v.clone(), *d, R0, R1, span)?;
                    self.a.add_const(R2, FP, (base + off) as i64);
                    self.store_elem(sc, R0, R1, R2, 0);
                }
                lay => self.store_agg(&v.clone(), Place::Frame(base + off), &lay, span, 0)?,
            }
        }
        self.f.stack.push(V::Agg(p, lay));
        Ok(())
    }

    /// Follow a path from a slot: the address of what it names in r10,
    /// and its layout.
    fn path(&mut self, s: Slot, p: u32, at: u32, span: Span) -> G<Lay> {
        let steps = self.ir.paths[p as usize].clone();
        let nidx: usize = steps
            .iter()
            .map(|s| match s {
                PStep::Index(n) => *n,
                PStep::Field(..) => 0,
            })
            .sum();
        let idx = self.pop_n(nidx);
        let loc = self.slot_storage(s, span)?;
        let lay = match &loc {
            SlotLoc::Agg(pl, lay) => {
                self.addr(R10, *pl, 0);
                lay.clone()
            }
            SlotLoc::RecPtr(w, lay) => {
                self.a.ldr(R10, FP, *w as i64);
                lay.clone()
            }
            _ => return Err(unsupported(span, "this path")),
        };
        self.walk(steps, idx, lay, at, span)
    }

    /// A path's steps from the aggregate at r10 of layout `lay`: r10 ends
    /// at the place it names, whose layout is returned.
    fn walk(
        &mut self,
        steps: Vec<PStep>,
        idx: Vec<(V, usize)>,
        mut lay: Lay,
        at: u32,
        span: Span,
    ) -> G<Lay> {
        let mut idx = idx.into_iter();
        let mut site = 0usize;
        for st in steps {
            match st {
                PStep::Field(name, _) => {
                    let Lay::Rec(r) = &lay else {
                        return Err(unsupported(span, "this path"));
                    };
                    let Some((_, off, fl)) = r.fields.iter().find(|f| f.0 == name).cloned() else {
                        return Err(unsupported(span, format!("the field `{name}`")));
                    };
                    self.a.add_const(R10, R10, off as i64);
                    lay = fl;
                }
                PStep::Index(n) => {
                    let Lay::Arr(e, dims) = lay.clone() else {
                        return Err(unsupported(span, "indexing this value"));
                    };
                    let these: Vec<(V, usize)> = (0..n).filter_map(|_| idx.next()).collect();
                    // Keep r10 (the base) across the index loads.
                    let rank = dims.len();
                    let lens: Vec<Len> = dims.iter().map(|&k| Len::K(k)).collect();
                    let saved_site = site;
                    let _ = saved_site;
                    self.element_at_sites(&these, &lens, e.size(), rank, at, site, span)?;
                    site += n;
                    lay = if n < rank {
                        Lay::Arr(e, dims[n..].to_vec())
                    } else {
                        *e
                    };
                }
            }
        }
        Ok(lay)
    }

    #[allow(clippy::too_many_arguments)]
    fn element_at_sites(
        &mut self,
        idx: &[(V, usize)],
        lens: &[Len],
        elem_size: u64,
        rank: usize,
        at: u32,
        first_site: usize,
        span: Span,
    ) -> G<()> {
        self.a.movw(R4, 0);
        for (k, (v, d)) in idx.iter().enumerate() {
            self.load(v, *d, R0, R1, span)?;
            match lens[k] {
                Len::K(n) => self.a.mov32(R8, n as u32),
                Len::Word(w) => self.a.ldr(R8, FP, w as i64),
            }
            self.a.movw(R9, 0);
            if self.kept_nth(at, "L1001", first_site + k) {
                let dim = crate::value::dimension(k, rank);
                let stub = self.bounds_stub(span, dim);
                self.a.mov(R6, R0);
                self.a.mov(R7, R1);
                self.a.cmp(R0, R8);
                self.a.alu(Alu::Sbc, true, R12, R1, R9);
                self.a.bcond(Cond::Cs, stub);
            }
            self.a.mla(R4, R4, R8, R0);
        }
        let mut row = elem_size;
        for l in &lens[idx.len()..] {
            if let Len::K(n) = l {
                row *= n;
            }
        }
        self.a.mov32(R12, row as u32);
        self.a.mla(R10, R4, R12, R10);
        Ok(())
    }

    fn load_path(&mut self, s: Slot, p: u32, span: Span) -> G<()> {
        let at = self.cur_at(span);
        let lay = self.path(s, p, at, span)?;
        match lay {
            Lay::Sc(sc) => {
                self.load_elem(sc, R0, R1, R10, 0);
                self.push_r0(sc);
            }
            lay => {
                let w = self.alloc(4, 4);
                self.a.str(R10, FP, w as i64);
                self.f.stack.push(V::Agg(Place::Ptr(w, 0), lay));
            }
        }
        Ok(())
    }

    /// A path into a value on the stack (`Op::PathTop`): the value under
    /// the path's indices.
    fn path_top(&mut self, p: u32, at: u32, span: Span) -> G<()> {
        let steps = self.ir.paths[p as usize].clone();
        let nidx: usize = steps
            .iter()
            .map(|s| match s {
                PStep::Index(n) => *n,
                PStep::Field(..) => 0,
            })
            .sum();
        let idx = self.pop_n(nidx);
        let (base, _) = self.pop();
        let V::Agg(pl, lay) = base else {
            return Err(unsupported(span, "a path into this value"));
        };
        if idx.iter().any(|(v, _)| matches!(v, V::Agg(..))) {
            return Err(unsupported(span, "a path into this value"));
        }
        self.addr(R10, pl, 0);
        match self.walk(steps, idx, lay, at, span)? {
            Lay::Sc(sc) => {
                self.load_elem(sc, R0, R1, R10, 0);
                self.push_r0(sc);
            }
            lay => {
                let w = self.alloc(4, 4);
                self.a.str(R10, FP, w as i64);
                self.f.stack.push(V::Agg(Place::Ptr(w, 0), lay));
            }
        }
        Ok(())
    }

    fn store_path(&mut self, s: Slot, p: u32, at: u32, span: Span) -> G<()> {
        // The path's indices are on top, the value under them.
        let lay = self.path(s, p, at, span)?;
        let (value, vdepth) = self.pop();
        match lay {
            Lay::Sc(sc) => {
                self.a.mov(R5, R10);
                self.load(&value, vdepth, R0, R1, span)?;
                self.store_elem(sc, R0, R1, R5, 0);
            }
            lay => {
                // An aggregate, or a value or `null` for a nullable field.
                let w = self.alloc(4, 4);
                self.a.str(R10, FP, w as i64);
                self.store_into(&value, vdepth, Place::Ptr(w, 0), &lay, span, at)?;
            }
        }
        Ok(())
    }

    fn cur_at(&self, _span: Span) -> u32 {
        self.at
    }

    // ----- calls -----

    fn call(&mut self, f: usize, argc: usize, at: u32, span: Span) -> G<()> {
        let args = self.pop_n(argc);
        let info = &self.ir.funcs[f];
        let gives = info.gives;
        let fty = info.ty.clone();
        let mut items: Vec<Item> = Vec::new();
        let agg = self.funcs[f].agg_result.clone();
        if agg.is_none() && gives && is_scalar_type(&fty).is_none() {
            return Err(unsupported(
                span,
                format!(
                    "calling `{}`, whose result this back end can't hold",
                    info.name
                ),
            ));
        }
        let mut result_place = None;
        if let Some(lay) = &agg {
            items.push(Item::W32);
            result_place = Some(self.make_place(lay));
        }
        for p in 0..argc {
            if self.funcs[f].items[p].is_empty() {
                return Err(unsupported(
                    span,
                    format!("calling `{}`", self.ir.funcs[f].name),
                ));
            }
            items.extend(self.funcs[f].items[p].clone());
        }
        let (locs, stack_bytes) = assign(&items);
        self.f.out_area = self.f.out_area.max(stack_bytes);
        // The words of each argument, in order: (value source).
        let mut words: Vec<WordSrc> = Vec::new();
        if let Some(p) = result_place {
            words.push(WordSrc::Addr(p));
        }
        for (k, (v, d)) in args.iter().enumerate() {
            let want = self.funcs[f].items[k].clone();
            match (v, want.as_slice()) {
                (V::Imm(..) | V::Slot(..) | V::Home(_), [Item::W64]) => {
                    words.push(WordSrc::Scalar(v.clone(), *d))
                }
                (V::Agg(p, Lay::Arr(_, dims)), ws) if ws.len() == 1 + dims.len() => {
                    words.push(WordSrc::Addr(*p));
                    for &n in dims {
                        words.push(WordSrc::K(n as u32));
                    }
                }
                (V::Dyn(w, _, rank), ws) if ws.len() == 1 + rank => {
                    for j in 0..=*rank {
                        words.push(WordSrc::Frame(w + 4 * j as u32));
                    }
                }
                (V::Agg(p, Lay::Rec(_) | Lay::Null(_)), [Item::W32]) => {
                    words.push(WordSrc::Addr(*p))
                }
                (V::Agg(_, Lay::Null(inner)), [Item::W64]) if matches!(**inner, Lay::Sc(_)) => {
                    words.push(WordSrc::Scalar(v.clone(), *d))
                }
                (V::Imm(..) | V::Slot(..) | V::Home(_) | V::Null, [Item::W32])
                    if matches!(self.ir.funcs[f].locals[k].ty, Type::Nullable(_)) =>
                {
                    // A value or `null` for a nullable parameter: a
                    // temporary of its layout, passed by address.
                    let ty = self.ir.funcs[f].locals[k].ty.clone();
                    let lay = self.lay_of(&ty, span)?;
                    let p = self.make_place(&lay);
                    self.store_into(v, *d, p, &lay, span, at)?;
                    words.push(WordSrc::Addr(p));
                }
                (V::Agg(p, Lay::Text(cap)), [Item::W32, Item::W32]) => {
                    words.push(WordSrc::Addr(*p));
                    words.push(WordSrc::K(*cap as u32));
                }
                (V::Str(s, n), [Item::W32, Item::W32]) => {
                    words.push(WordSrc::Addr(Place::Static(*s, 0)));
                    words.push(WordSrc::K(*n as u32));
                }
                (V::DynText(w), [Item::W32, Item::W32]) => {
                    words.push(WordSrc::Frame(*w));
                    words.push(WordSrc::Frame(w + 4));
                }
                // A character for a text parameter is a text of one
                // (R21): a temporary of capacity 1.
                (
                    V::Imm(_, Sc::Char) | V::Slot(_, Sc::Char) | V::Home(Sc::Char),
                    [Item::W32, Item::W32],
                ) => {
                    let p = self.make_place(&Lay::Text(1));
                    self.load(v, *d, R0, R1, span)?;
                    self.addr(R12, p, 0);
                    self.a.mem(false, Size::B, R0, R12, 8);
                    self.a.movw(R0, 1);
                    self.a.str(R0, R12, 0);
                    words.push(WordSrc::Addr(p));
                    words.push(WordSrc::K(1));
                }
                _ => {
                    return Err(unsupported(
                        span,
                        format!("this argument to `{}`", self.ir.funcs[f].name),
                    ))
                }
            }
        }
        // Stack arguments first (they may use r0 to r3 as scratch), then
        // the registers.
        if stack_bytes > 0 {
            self.a.subw(SP, SP, stack_bytes as u16);
        }
        let mut reg_words = Vec::new();
        for (k, w) in words.iter().enumerate() {
            match locs[k] {
                ArgLoc::Stack(s) => {
                    self.word_into(w, R0, R1, span)?;
                    self.a.str(R0, SP, s as i64);
                    if items[k] == Item::W64 {
                        self.a.str(R1, SP, s as i64 + 4);
                    }
                }
                ArgLoc::Reg(r) => reg_words.push((k, r)),
            }
        }
        // Registers from the last to the first, through r4:r5.
        for &(k, r) in reg_words.iter().rev() {
            self.word_into(&words[k], R4, R5, span)?;
            self.a.mov(Reg(r), R4);
            if items[k] == Item::W64 {
                self.a.mov(Reg(r + 1), R5);
            }
            // Keep earlier registers: we fill from the last, and loading
            // a later word uses only r4, r5, r10 and r12.
        }
        if self.funcs[f].needs_line {
            // The calling line, for the routine to copy (r12 and lr are
            // free here: the arguments are in place, and `bl` sets lr).
            self.a.data_address(R12, self.call_line, 0);
            self.a.mov32(LR, span.line);
            self.a.str(LR, R12, 0);
        }
        self.a.bl(self.funcs[f].label);
        if stack_bytes > 0 {
            self.a.addw(SP, SP, stack_bytes as u16);
        }
        self.f.calls.push(f);
        let _ = at;
        if gives {
            match result_place {
                Some(p) => self.f.stack.push(V::Agg(p, agg.unwrap())),
                None => self.push_r0(is_scalar_type(&fty).unwrap()),
            }
        }
        Ok(())
    }

    /// Put an argument word in lo (and hi for a scalar), using only lo,
    /// hi, r10 and r12.
    fn word_into(&mut self, w: &WordSrc, lo: Reg, hi: Reg, span: Span) -> G<()> {
        match w {
            WordSrc::Scalar(v, d) => match v {
                V::Imm(x, _) => {
                    self.a.mov32(lo, *x as u32);
                    self.a.mov32(hi, (*x >> 32) as u32);
                }
                V::Slot(s, _) => match self.slot_loc(*s, span)? {
                    SlotLoc::Sc(p, _) => self.load8(lo, hi, p),
                    _ => return Err(unsupported(span, "this argument")),
                },
                V::Home(_) => {
                    let h = self.home(*d);
                    self.load8(lo, hi, Place::Frame(h));
                }
                V::Agg(p, Lay::Null(_)) => self.load8(lo, hi, *p),
                _ => return Err(unsupported(span, "this argument")),
            },
            WordSrc::Addr(p) => self.addr(lo, *p, 0),
            WordSrc::K(k) => self.a.mov32(lo, *k),
            WordSrc::Frame(w) => self.a.ldr(lo, FP, *w as i64),
        }
        Ok(())
    }

    // ----- built-ins -----

    fn builtin(&mut self, b: ir::Builtin, argc: usize, at: u32, ty: &Type, span: Span) -> G<()> {
        if let ir::Builtin::Task(k) = b {
            return self.k_builtin(k, argc, at, span);
        }
        let name = ir::builtin_name(b);
        let name = name.as_str();
        match (name, argc) {
            ("write_output", 1) => {
                let (v, d) = self.pop();
                self.write_text(&v, d, span)?;
            }
            ("minimum" | "maximum", 2) => {
                let sc = is_scalar_type(ty).unwrap_or(Sc::I64);
                if sc == Sc::F32 {
                    return Err(unsupported(span, format!("`{name}` of floats")));
                }
                let (r, rd) = self.pop();
                let (l, ld) = self.pop();
                self.load(&l, ld, R0, R1, span)?;
                self.load(&r, rd, R2, R3, span)?;
                // r < l (for minimum, take r) ...
                self.a.cmp(R2, R0);
                self.a.alu(Alu::Sbc, true, R12, R3, R1);
                let keep = self.a.new_label();
                self.a.bcond(
                    if name == "minimum" {
                        Cond::Ge
                    } else {
                        Cond::Lt
                    },
                    keep,
                );
                self.a.mov(R0, R2);
                self.a.mov(R1, R3);
                self.a.bind(keep);
                self.push_r0(sc);
            }
            ("absolute_value", 1) => {
                let sc = self.pop_into(R0, R1, span)?;
                if sc == Sc::F32 {
                    // The sign bit cleared: never a fault.
                    self.a.shift_imm(Shift::Lsl, false, R0, R0, 1);
                    self.a.shift_imm(Shift::Lsr, false, R0, R0, 1);
                    self.push_r0(Sc::F32);
                    return Ok(());
                }
                if sc != Sc::I64 {
                    return Err(unsupported(span, "`absolute_value` of this value"));
                }
                let done = self.a.new_label();
                self.a.cmp_imm(R1, 0);
                self.a.bcond(Cond::Ge, done);
                if self.kept(at, "L1009") {
                    let stub = self.overflow_stub(span);
                    self.a.alu_imm(Alu::Rsb, true, R0, R0, 0);
                    self.a.movw(R12, 0);
                    self.a.alu(Alu::Sbc, true, R1, R12, R1);
                    self.a.bcond(Cond::Vs, stub);
                } else {
                    runtime::negate64(&mut self.a, R0, R1);
                }
                self.a.bind(done);
                self.push_r0(Sc::I64);
            }
            ("square_root", 1) => {
                // `floats::square_root32`: below zero stops (the sign set
                // on anything but a zero); `vsqrt` rounds to nearest, and
                // -0.0 is its own root, as IEEE 754 and the VM say.
                let sc = self.pop_into(R0, R1, span)?;
                if sc != Sc::F32 {
                    return Err(unsupported(span, "`square_root` of this value"));
                }
                self.uses_fpu = true;
                let f = crate::semantics::Fault::NegativeRoot;
                if self.kept(at, f.code()) {
                    let stub = self.stub(&Diagnostic::error(f.code(), span, f.message()), vec![]);
                    let fine = self.a.new_label();
                    self.a.cmp_imm(R0, 0);
                    self.a.bcond(Cond::Ge, fine);
                    self.a.shift_imm(Shift::Lsl, true, R12, R0, 1);
                    self.a.bcond(Cond::Ne, stub);
                    self.a.bind(fine);
                }
                self.a.vmov_to_s(0, R0);
                self.a.vsqrt(0, 0);
                self.a.vmov_from_s(R0, 0);
                self.a.movw(R1, 0);
                self.push_r0(Sc::F32);
            }
            // `on compare(a, b)` (R20): 0 above, 1 overlap, 2 below, the
            // members of `compare_outcome` in order.
            ("compare", 2) => {
                let (r, rd) = self.pop();
                let (l, ld) = self.pop();
                let float =
                    Self::sc_of_v(&l) == Some(Sc::F32) || Self::sc_of_v(&r) == Some(Sc::F32);
                self.load(&l, ld, R0, R1, span)?;
                self.load(&r, rd, R2, R3, span)?;
                let done = self.a.new_label();
                if float {
                    // Both finite (a non-finite value stopped where it was
                    // made), so `vcmp` never answers "unordered".
                    self.uses_fpu = true;
                    self.a.vmov_to_s(0, R0);
                    self.a.vmov_to_s(1, R2);
                    self.a.vcmp(0, 1);
                    self.a.vmrs_flags();
                    self.a.movw(R0, 1);
                    self.a.bcond(Cond::Eq, done);
                    self.a.movw(R0, 0);
                    self.a.bcond(Cond::Gt, done);
                    self.a.movw(R0, 2);
                } else {
                    let unequal = self.a.new_label();
                    self.a.alu(Alu::Eor, false, R12, R0, R2);
                    self.a.cmp_imm(R12, 0);
                    self.a.bcond(Cond::Ne, unequal);
                    self.a.cmp(R1, R3);
                    self.a.bcond(Cond::Ne, unequal);
                    self.a.movw(R0, 1);
                    self.a.b(done);
                    self.a.bind(unequal);
                    // r - l, as a pair: below zero when l is above.
                    self.a.cmp(R2, R0);
                    self.a.alu(Alu::Sbc, true, R12, R3, R1);
                    self.a.movw(R0, 0);
                    self.a.bcond(Cond::Lt, done);
                    self.a.movw(R0, 2);
                }
                self.a.bind(done);
                self.a.movw(R1, 0);
                self.push_r0(Sc::Choice);
            }
            // A binary32 rounded to a whole number by one of the five
            // methods (R25, `floats::to_whole`): the runtime's
            // `f32_whole`, which says when the value is past 64 bits.
            (
                ""
                | "round_toward_zero"
                | "round_toward_negative"
                | "round_toward_positive"
                | "round_away_from_zero"
                | "round_nearest_even",
                1,
            ) => {
                let sc = self.pop_into(R0, R1, span)?;
                if sc != Sc::F32 {
                    return Err(unsupported(span, format!("`{name}` of this value")));
                }
                let mode = match name {
                    "round_toward_negative" => 1,
                    "round_toward_positive" => 2,
                    "round_away_from_zero" => 3,
                    "round_nearest_even" => 4,
                    _ => 0,
                };
                self.a.movw(R2, mode);
                let f = self.rt.f32_whole;
                self.a.bl(f);
                if self.kept(at, "L1009") {
                    let stub = self.overflow_stub(span);
                    self.a.cmp_imm(R3, 0);
                    self.a.bcond(Cond::Ne, stub);
                }
                self.push_r0(Sc::I64);
            }
            ("character_code", 1) => {
                self.pop_into(R0, R1, span)?;
                self.push_r0(Sc::I64);
            }
            ("to_count", 1) => {
                let sc = self.pop_into(R0, R1, span)?;
                if sc == Sc::Bits(64) && self.kept(at, "L1009") {
                    let stub = self.overflow_stub(span);
                    self.a.cmp_imm(R1, 0);
                    self.a.bcond(Cond::Lt, stub);
                }
                self.push_r0(Sc::I64);
            }
            ("to_bits8" | "to_bits16" | "to_bits32" | "to_bits64" | "to_byte", 1) => {
                let w = match name {
                    "to_bits8" | "to_byte" => 8,
                    "to_bits16" => 16,
                    "to_bits32" => 32,
                    _ => 64,
                };
                let (v, d) = self.pop();
                let from = Self::sc_of_v(&v).unwrap_or(Sc::I64);
                self.load(&v, d, R0, R1, span)?;
                if from == Sc::I64 && self.kept(at, "L1017") {
                    // A whole number must fit the pattern: 0 to 2^w - 1,
                    // with the VM's message (`builtins::to_byte`, `ToBits`).
                    let msg = if name == "to_byte" {
                        "\u{1}d0\u{1} does not fit in a byte".to_string()
                    } else {
                        format!("\u{1}d0\u{1} does not fit in {w} bits")
                    };
                    let stub = self.stub(
                        &Diagnostic::error("L1017", span, msg),
                        vec![StubArg::A0FromR6],
                    );
                    self.a.mov(R6, R0);
                    self.a.mov(R7, R1);
                    self.a.cmp_imm(R1, 0);
                    self.a.bcond(Cond::Lt, stub);
                    if w < 64 {
                        self.a.bcond(Cond::Ne, stub);
                    }
                    if w < 32 {
                        self.a.shift_imm(Shift::Lsr, true, R12, R0, w as u8);
                        self.a.bcond(Cond::Ne, stub);
                    }
                }
                if from == Sc::I64 && self.kept(at, "L1009") {
                    // A whole number must fit the pattern: 0 to 2^w - 1.
                    return Err(unsupported(span, format!("`{name}` of a whole number")));
                }
                self.mask_bits(w);
                self.push_r0(Sc::Bits(w));
            }
            _ => return Err(unsupported(span, format!("the built-in `{name}`"))),
        }
        Ok(())
    }

    /// `write_output` of a text value.
    fn write_text(&mut self, v: &V, depth: usize, span: Span) -> G<()> {
        match v {
            V::Str(s, n) => {
                self.a.data_address(R0, *s, 8);
                self.a.mov32(R1, *n as u32);
                self.a.bl(self.rt.out_bytes);
            }
            V::Holes(id, values) => {
                let (parts, _, dens) = self.ir.holes[*id as usize].clone();
                let base = self.f.stack.len();
                let mut dens = dens.into_iter();
                let mut values = values.iter().enumerate();
                for part in parts {
                    match part {
                        Some(t) => {
                            if t.is_empty() {
                                continue;
                            }
                            let s = self.d.string(t.as_bytes());
                            self.a.data_address(R0, s, 0);
                            self.a.mov32(R1, t.len() as u32);
                            self.a.bl(self.rt.out_bytes);
                        }
                        None => {
                            let (k, v) = values.next().unwrap();
                            let den = dens.next().unwrap_or(0);
                            if den > 1 {
                                if !matches!(v, V::Imm(..) | V::Slot(..) | V::Home(_)) {
                                    return Err(unsupported(
                                        span,
                                        "a fixed-point value in a hole that may be null",
                                    ));
                                }
                                self.load(v, base + k, R0, R1, span)?;
                                let mut block = Vec::with_capacity(16);
                                block.extend_from_slice(&den.to_le_bytes());
                                block.extend_from_slice(&crate::fixed::places(den).to_le_bytes());
                                block.extend_from_slice(&0u32.to_le_bytes());
                                let sym = self.d.rodata(&block, 8);
                                self.a.data_address(R2, sym, 0);
                                self.a.bl(self.rt.out_fixed);
                            } else {
                                self.write_value(v, base + k, span)?;
                            }
                        }
                    }
                }
            }
            V::Agg(..) | V::DynText(_) | V::Dyn(..) => self.write_value(v, depth, span)?,
            _ => self.write_value(v, depth, span)?,
        }
        Ok(())
    }

    /// One hole's value, as `collections::holes_value` shows it.
    /// A scalar value (or a nullable one known present) in a hole.
    fn write_scalar(&mut self, v: &V, depth: usize, span: Span) -> G<()> {
        let sc = Self::sc_of_v(v).unwrap_or(Sc::I64);
        self.load(v, depth, R0, R1, span)?;
        match sc {
            Sc::I64 => self.a.bl(self.rt.out_i64),
            Sc::Flag => {
                let (yes, done) = (self.a.new_label(), self.a.new_label());
                self.a.cmp_imm(R0, 0);
                self.a.bcond(Cond::Ne, yes);
                self.a.data_address(R0, self.rt.false_text, 0);
                self.a.movw(R1, 5);
                self.a.b(done);
                self.a.bind(yes);
                self.a.data_address(R0, self.rt.true_text, 0);
                self.a.movw(R1, 4);
                self.a.bind(done);
                self.a.bl(self.rt.out_bytes);
            }
            Sc::Char => {
                // The character, from a byte in the frame.
                let w = self.alloc(4, 4);
                self.a.str(R0, FP, w as i64);
                self.a.add_const(R0, FP, w as i64);
                self.a.movw(R1, 1);
                self.a.bl(self.rt.out_bytes);
            }
            Sc::Bits(w) => {
                self.a.movw(R2, (w / 4) as u16);
                self.a.bl(self.rt.out_hex);
            }
            Sc::Choice => return Err(unsupported(span, "a choice in a hole")),
            Sc::F32 => self.a.bl(self.rt.out_f32),
        }
        Ok(())
    }

    fn write_value(&mut self, v: &V, depth: usize, span: Span) -> G<()> {
        match v {
            // A nullable value in a hole may be null: `null`, as the VM
            // writes it, or its value.
            V::Agg(p, Lay::Null(inner)) if matches!(**inner, Lay::Sc(_)) => {
                let (null, done) = (self.a.new_label(), self.a.new_label());
                self.addr(R12, *p, 0);
                self.a
                    .mem(true, Size::B, R0, R12, presence_at(inner) as i64);
                self.a.cmp_imm(R0, 0);
                self.a.bcond(Cond::Eq, null);
                self.write_scalar(v, depth, span)?;
                self.a.b(done);
                self.a.bind(null);
                let s = self.d.string(b"null");
                self.a.data_address(R0, s, 0);
                self.a.movw(R1, 4);
                self.a.bl(self.rt.out_bytes);
                self.a.bind(done);
            }
            V::Imm(..) | V::Slot(..) | V::Home(_) => self.write_scalar(v, depth, span)?,
            V::Str(s, n) => {
                self.a.data_address(R0, *s, 8);
                self.a.mov32(R1, *n as u32);
                self.a.bl(self.rt.out_bytes);
            }
            V::Agg(p, Lay::Text(_)) => {
                self.addr(R2, *p, 0);
                self.a.ldr(R1, R2, 0);
                self.a.addw(R0, R2, 8);
                self.a.bl(self.rt.out_bytes);
            }
            V::DynText(w) => {
                self.a.ldr(R2, FP, *w as i64);
                self.a.ldr(R1, R2, 0);
                self.a.addw(R0, R2, 8);
                self.a.bl(self.rt.out_bytes);
            }
            V::Agg(p, Lay::Arr(e, dims)) if **e == Lay::Sc(Sc::Char) && dims.len() == 1 => {
                self.addr(R0, *p, 0);
                self.a.mov32(R1, dims[0] as u32);
                self.a.bl(self.rt.out_bytes);
            }
            V::Dyn(w, Lay::Sc(Sc::Char), 1) => {
                self.a.ldr(R0, FP, *w as i64);
                self.a.ldr(R1, FP, *w as i64 + 4);
                self.a.bl(self.rt.out_bytes);
            }
            _ => return Err(unsupported(span, "writing this value")),
        }
        Ok(())
    }
}

/// One comparison of `equal_whole`, at an offset from each value.
#[derive(Clone, Debug)]
enum EqStep {
    /// These bytes, the same on both sides.
    Bytes(u64, u64),
    /// A text block: its length, then its characters in use.
    Text(u64),
    /// A nullable value's presence byte, then its value's steps when
    /// both are present.
    Null(u64, Vec<EqStep>),
}

/// How two values of layout `lay` at offset `off` compare, as
/// `operators::equal` does: false for what can't be (a float compares
/// only by `compare`, an array of many aggregates isn't built).
fn eq_plan(lay: &Lay, off: u64, out: &mut Vec<EqStep>) -> bool {
    match lay {
        Lay::Sc(Sc::F32) => false,
        Lay::Sc(sc) => {
            out.push(EqStep::Bytes(off, sc.size() as u64));
            true
        }
        Lay::Text(_) => {
            out.push(EqStep::Text(off));
            true
        }
        Lay::Rec(r) => r
            .fields
            .iter()
            .all(|(_, foff, fl)| eq_plan(fl, off + *foff as u64, out)),
        Lay::Arr(e, dims) => {
            let count: u64 = dims.iter().product();
            match **e {
                Lay::Sc(Sc::F32) => false,
                Lay::Sc(_) => {
                    out.push(EqStep::Bytes(off, lay.size()));
                    true
                }
                _ if count <= 64 => (0..count).all(|k| eq_plan(e, off + k * e.size(), out)),
                _ => false,
            }
        }
        Lay::Null(inner) => {
            let mut sub = Vec::new();
            if !eq_plan(inner, off, &mut sub) {
                return false;
            }
            out.push(EqStep::Null(off + presence_at(inner), sub));
            true
        }
    }
}

/// A dimension's length: constant, or in a frame word.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Len {
    K(u64),
    Word(u32),
}

/// Where an argument word comes from.
#[derive(Clone, Debug)]
enum WordSrc {
    Scalar(V, usize),
    Addr(Place),
    K(u32),
    Frame(u32),
}

/// A constant array's bytes in its layout.
fn const_bytes(v: &Value, lay: &Lay, out: &mut Vec<u8>) -> Option<()> {
    match (v, lay) {
        (Value::Array(items), Lay::Arr(e, dims)) => {
            if items.len() as u64 != dims[0] {
                return None;
            }
            let inner = if dims.len() > 1 {
                Lay::Arr(e.clone(), dims[1..].to_vec())
            } else {
                (**e).clone()
            };
            for it in items.iter() {
                const_bytes(it, &inner, out)?;
            }
            Some(())
        }
        (v, Lay::Sc(sc)) => {
            let x: u64 = match v {
                Value::Int(i) => *i as u64,
                Value::Bool(b) => *b as u64,
                Value::Char(c) => *c as u64,
                Value::Bits { value, .. } => *value,
                Value::Choice { index, .. } => *index as u64,
                Value::Float32(x) => u64::from(x.to_bits()),
                _ => return None,
            };
            out.extend_from_slice(&x.to_le_bytes()[..sc.size() as usize]);
            Some(())
        }
        _ => None,
    }
}

fn op_name(op: &Op) -> String {
    let s = format!("{op:?}");
    let name = s.split(['(', ' ']).next().unwrap_or("").to_string();
    // CamelCase to words.
    let mut out = String::new();
    for (k, c) in name.chars().enumerate() {
        if c.is_uppercase() && k > 0 {
            out.push(' ');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[allow(dead_code)]
fn unused(_: CutKind, _: HashSet<u32>) {}

#[cfg(test)]
pub(crate) mod tests_api {
    pub(crate) use super::Item;

    /// Where AAPCS puts each word: `r0`, `s8` (8 bytes into the stack
    /// arguments), then the stack arguments' size.
    pub(crate) fn assign_text(items: &[Item]) -> String {
        let (locs, size) = super::assign(items);
        let parts: Vec<String> = locs
            .iter()
            .map(|l| match l {
                super::ArgLoc::Reg(r) => format!("r{r}"),
                super::ArgLoc::Stack(s) => format!("s{s}"),
            })
            .collect();
        format!("{} | {size}", parts.join(" "))
    }
}
