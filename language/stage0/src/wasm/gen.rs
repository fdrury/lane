//! Lane IR to WebAssembly: one WebAssembly function per routine the main
//! procedure reaches, its control flow made structured by `cfg.rs`.
//!
//! The IR is stack code and so is WebAssembly, so most instructions map
//! one to one: an IR value is a WebAssembly value on the operand stack,
//! of the machine type its static type gives (`val_of`). Values that
//! cross from one basic block to the next (the left side of `and`, a
//! value an expression's branches agree on) go through a local of their
//! own per stack depth, since WebAssembly blocks here take no values.
//!
//! Every run-time check the IR keeps is compiled where the instruction
//! is, with the VM's coded message, rendered when compiling as `lane run`
//! renders it, the numbers it names filled in when it fails. Anything not
//! compiled yet is refused with L1320, never miscompiled.

use std::collections::HashMap;

use super::cfg::{Cfg, Exit};
use super::encode::{Code, Module, Val};
use super::runtime::{self, Rt, CHECK_FAILED, STATIC_BASE};
use crate::ast::{BinOp, OnLabel};
use crate::builtins::Id as B;
use crate::diag::{render_human, Diagnostic};
use crate::ir::{Decision, Op, Program as Ir, Slot};
use crate::span::Span;
use crate::taster::CheckKind;
use crate::types::Type;
use crate::value::Value;

pub type G<T> = Result<T, Diagnostic>;

/// L1320: something the WebAssembly back end doesn't compile yet.
pub fn unsupported(span: Span, what: impl Into<String>) -> Diagnostic {
    Diagnostic::error(
        "L1320",
        span,
        format!(
            "the WebAssembly back end doesn't compile {} yet",
            what.into()
        ),
    )
    .with_help("`lane run` runs the program on the VM, and `lane build` for `windows-x86-64` or `linux-x86-64` compiles it natively (see language/stage0/src/wasm/README.md)")
}

/// A scalar's machine type, or `None` for a value kept in memory.
/// How an IR value is held: a scalar's machine type, or i32 for the
/// address of an array or text object (`arrays.rs`).
/// Set in a spill's depth for the local that carries a nullable
/// scalar's presence (`spill_slot`).
const PRESENCE: usize = 1 << 24;

pub fn held(t: &Type) -> Option<Val> {
    val_of(t).or_else(|| match t {
        // A for-each's items of text from a collection (`colls.rs`).
        Type::Array(e, _) if matches!(**e, Type::Text(_)) => Some(Val::I32),
        t => super::arrays::shape_of(t).map(|_| Val::I32),
    })
}

/// A nullable scalar's machine type (`_i_n`, `_n` on a flag or a
/// choice): it is held as two values, the value and then a presence flag
/// (i32, 1 present, 0 null), as Rust's `Option` is passed in two
/// registers. A null value is 0 with presence 0.
pub fn nullable_val(t: &Type) -> Option<Val> {
    match t {
        Type::Nullable(inner) => val_of(inner).or_else(|| result_shape(inner).map(|_| Val::I32)),
        _ => None,
    }
}

/// A nullable array, text or record (`best__pair_n`): its address and
/// presence, as a nullable scalar is its value and presence (LN-2038).
pub fn nullable_object(t: &Type) -> Option<super::arrays::Shape> {
    match t {
        Type::Nullable(inner) if val_of(inner).is_none() => result_shape(inner),
        _ => None,
    }
}

/// The type a value has once it is known present: a nullable value's
/// inner type, any other type itself.
/// A text of one character, what a character passed for text becomes.
const TEXT_OF_ONE: &Type = &Type::Text(crate::types::Dim::Fixed(1));

pub fn plain(t: &Type) -> &Type {
    match t {
        Type::Nullable(inner) => inner,
        t => t,
    }
}

/// How a value is held where an instruction takes it.
/// What one of the IR's stack slots is in WebAssembly where it crosses
/// from one block to the next: one value, or a nullable scalar's value
/// and its presence (`true`), as `adapt` leaves it for its taker
/// (LN-2310); `None` for a value kept in memory, which can't cross.
type Carried = Option<(Val, bool)>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Form {
    /// One value (or nothing yet, for `null`).
    One,
    /// A nullable scalar: the value, then its presence.
    Pair(Val),
    /// The `null` literal, before it is given a form.
    Null,
}

/// Where a module-level value lives.
#[derive(Clone, Copy)]
enum GPlace {
    /// A WebAssembly global (a scalar).
    Global(u32),
    /// Two globals: a nullable scalar's value and presence.
    Pair(u32, u32),
    /// An object in static memory (an array or text).
    Object(u32),
}

pub fn val_of(t: &Type) -> Option<Val> {
    match t {
        Type::Whole | Type::Character | Type::Choice(_) | Type::Bits(_) | Type::Byte => {
            Some(Val::I64)
        }
        Type::Flag => Some(Val::I32),
        Type::Float => Some(Val::F64),
        Type::Float32 => Some(Val::F32),
        _ => None,
    }
}

pub fn describe(t: &Type) -> String {
    match t {
        Type::Wide(w) => format!("{w}-bit whole numbers"),
        Type::Float | Type::Float32 => "floats".into(),
        Type::Record(r) => super::records::refusal(r).unwrap_or_else(|| format!("records (`{r}`)")),
        Type::Nullable(_) => "nullable values".into(),
        Type::Array(..) => "arrays".into(),
        Type::Text(_) => "text values (other than literals and holes written out)".into(),
        Type::Collection(_) => "collections".into(),
        Type::Connection(..) => "connections between tasks".into(),
        other => format!("values of type `{}`", crate::ir::type_text(other)),
    }
}

/// One part of a stop's message: text, or a number filled in when it
/// fails, from a local: a whole number (`\u{1}d0\u{1}`), a position from
/// `first` (`p`), a 128-bit whole number at an address (`w`), or a
/// fixed-point value at a delta 1/N (`q`, N from `Gen::fixed_den`).
enum Seg {
    Text(u32, u32),
    Dec,
    Pos,
    Wide,
    Fixed(u64),
}

/// Static memory: literals and messages, laid out when compiling.
pub struct Statics {
    pub image: Vec<u8>,
    strings: HashMap<Vec<u8>, u32>,
}

impl Statics {
    pub fn addr(&self) -> u32 {
        STATIC_BASE + self.image.len() as u32
    }

    pub fn align(&mut self, a: u32) {
        while self.addr() % a != 0 {
            self.image.push(0);
        }
    }

    pub fn bytes(&mut self, b: &[u8]) -> u32 {
        if let Some(&at) = self.strings.get(b) {
            return at;
        }
        let at = self.addr();
        self.image.extend_from_slice(b);
        self.strings.insert(b.to_vec(), at);
        at
    }
}

pub struct Gen<'a> {
    ir: &'a Ir,
    pub m: Module,
    pub rt: Rt,
    files: Vec<(String, String)>,
    pub statics: Statics,
    /// Each IR routine's WebAssembly function, if compiled.
    funcs: Vec<Option<u32>>,
    /// Each module-level value's place.
    globals: Vec<Option<GPlace>>,
    /// Where each instruction's checks start in `ir.sites`.
    pub sites: HashMap<u32, usize>,
    /// The line of the call that entered the running routine, for a
    /// contract's "called from line N" (an i32 global).
    call_line: u32,
    /// The call instruction that entered the running routine, for a
    /// message that names the call (an i32 global).
    pub call_site: u32,
    /// Each choice member's position, by its lowercased name.
    members: HashMap<String, u32>,
    /// Each choice's members' names in memory: (pointer, length) pairs.
    choice_names: HashMap<String, u32>,
    /// Each cycle of recursive routines (R5): an i64 global counting its
    /// running calls, and one i64 global for each of the innermost
    /// call's measures, made when first needed.
    cycles: HashMap<u32, (u32, Vec<u32>)>,
    /// The routines that show numbers in holes, once a hole needs them.
    show: Option<super::show::Show>,
    /// The N of the delta 1/N of a stop's fixed-point value (`Seg::Fixed`).
    pub fixed_den: u64,
    /// Every failure path left in the program's code, by its code and
    /// position, as the native listing traces them: what a proven build
    /// lists (`--checks none`, LN-2403).
    pub trace: crate::native::listing::Trace,
    /// The 128-bit routines, once needed (`wide.rs`).
    pub wide: Option<super::wide::WideRt>,
    /// `floats::fixed_to_float`'s routines, binary64 then binary32.
    pub fixed_float: [Option<u32>; 2],
    /// `floats::to_fixed`'s routine.
    pub to_fixed: Option<u32>,
    /// The WASI functions for files, when the program reads one.
    pub file_imports: Option<super::files::FileImports>,
    /// `files::read_file_rt`'s routine and the piece it measures with.
    pub read_file: Option<(u32, u32)>,
    /// The text methods' routines (`text.rs`).
    pub text: Option<super::text::TextRt>,
    /// `views::param_rooms`, worked out when first needed.
    rooms: Option<HashMap<(usize, u32), u64>>,
    /// Each collection type's search routine (`colls.rs`).
    pub searches: HashMap<String, u32>,
    /// Where a scalar key is written for a search.
    key_scratch: Option<u32>,
}

impl<'a> Gen<'a> {
    pub fn new(ir: &'a Ir, files: Vec<(String, String)>) -> Gen<'a> {
        super::records::set_program(ir);
        let mut m = Module::default();
        let fd_write = m.import(
            "wasi_snapshot_preview1",
            "fd_write",
            &[Val::I32, Val::I32, Val::I32, Val::I32],
            &[Val::I32],
        );
        let proc_exit = m.import("wasi_snapshot_preview1", "proc_exit", &[Val::I32], &[]);
        let file_imports = super::files::FileImports::import(&mut m, ir);
        let rt = Rt::emit(&mut m, fd_write, proc_exit);
        let call_line = m.global(Val::I32, 0);
        let call_site = m.global(Val::I32, 0);
        let mut sites = HashMap::new();
        for (k, s) in ir.sites.iter().enumerate() {
            sites.entry(s.at).or_insert(k);
        }
        let mut members = HashMap::new();
        for (_, ms) in &ir.choices {
            for (k, n) in ms.iter().enumerate() {
                members.insert(n.norm.clone(), k as u32);
            }
        }
        Gen {
            ir,
            m,
            rt,
            files,
            statics: Statics {
                image: Vec::new(),
                strings: HashMap::new(),
            },
            funcs: vec![None; ir.funcs.len()],
            globals: vec![None; ir.globals as usize],
            sites,
            call_line,
            call_site,
            members,
            choice_names: HashMap::new(),
            cycles: HashMap::new(),
            show: None,
            fixed_den: 0,
            trace: Default::default(),
            wide: None,
            fixed_float: [None; 2],
            to_fixed: None,
            file_imports,
            read_file: None,
            text: None,
            rooms: None,
            searches: HashMap::new(),
            key_scratch: None,
        }
    }

    /// Sixteen bytes a scalar key is written to for a search.
    pub fn key_scratch(&mut self) -> u32 {
        if let Some(a) = self.key_scratch {
            return a;
        }
        self.statics.align(8);
        let a = self.statics.addr();
        let len = self.statics.image.len();
        self.statics.image.resize(len + 16, 0);
        self.key_scratch = Some(a);
        a
    }

    /// The most elements parameter `k` of routine `f` is given, where
    /// every call's argument has a length known when compiling.
    pub fn param_room(&mut self, f: usize, k: u32) -> Option<u64> {
        let ir = self.ir;
        self.rooms
            .get_or_insert_with(|| super::views::param_rooms(ir))
            .get(&(f, k))
            .copied()
    }

    /// The routines that show numbers (`show.rs`), added when first
    /// needed, with their scratch area.
    pub fn show(&mut self) -> super::show::Show {
        if let Some(s) = self.show {
            return s;
        }
        self.statics.align(8);
        let base = self.statics.addr();
        let len = self.statics.image.len();
        self.statics
            .image
            .resize(len + super::show::SCRATCH as usize, 0);
        let signs = len + super::show::SIGNS as usize;
        self.statics.image[signs] = b'-';
        self.statics.image[signs + 1] = b'.';
        let s = super::show::emit(&mut self.m, &self.rt, base);
        self.show = Some(s);
        s
    }

    /// Was the check of `kind` at instruction `at` proved never to fail
    /// (R100)? Then it is left out, as natively.
    pub(super) fn proved(&self, at: u32, kind: CheckKind) -> bool {
        let Some(&first) = self.sites.get(&at) else {
            return false;
        };
        self.ir.sites[first..]
            .iter()
            .take_while(|s| s.at == at)
            .find(|s| s.kind == kind)
            .is_some_and(|s| matches!(s.decision, Decision::Omitted(_)))
    }

    /// A stop's message as `lane run` renders it, with `\u{1}d0\u{1}`
    /// (a number) and `\u{1}p0\u{1}` (a position) filled in from locals.
    fn message(&mut self, d: &Diagnostic, locals: &[u32]) -> Vec<(Seg, Option<u32>)> {
        let (file, source) = self
            .files
            .get(d.span.file as usize)
            .or(self.files.first())
            .map_or(("", ""), |(f, s)| (f.as_str(), s.as_str()));
        let text = render_human(d, file, source);
        let mut out = Vec::new();
        for (i, part) in text.split('\u{1}').enumerate() {
            if i % 2 == 0 {
                if !part.is_empty() {
                    let at = self.statics.bytes(part.as_bytes());
                    out.push((Seg::Text(at, part.len() as u32), None));
                }
            } else {
                let (kind, k) = part.split_at(1);
                let k: usize = k.parse().expect("placeholder number");
                let seg = match kind {
                    "p" => Seg::Pos,
                    "w" => Seg::Wide,
                    "q" => Seg::Fixed(self.fixed_den),
                    _ => Seg::Dec,
                };
                out.push((seg, locals.get(k).copied()));
            }
        }
        out
    }

    /// Lay out an object of a known shape in static memory: its address.
    pub fn object(&mut self, shape: &super::arrays::Shape) -> Option<u32> {
        super::arrays::lay_out(&mut self.statics, shape)
    }

    /// The choice's member names, as (pointer, length) pairs of i32.
    fn choice_table(&mut self, choice: &str) -> Option<u32> {
        if let Some(&t) = self.choice_names.get(choice) {
            return Some(t);
        }
        let (_, members) = self.ir.choices.iter().find(|(n, _)| n.norm == choice)?;
        let names: Vec<String> = members.iter().map(|m| m.text.clone()).collect();
        let mut pairs = Vec::new();
        for n in &names {
            let at = self.statics.bytes(n.as_bytes());
            pairs.push((at, n.len() as u32));
        }
        self.statics.align(4);
        let table = self.statics.addr();
        for (at, len) in pairs {
            self.statics.image.extend_from_slice(&at.to_le_bytes());
            self.statics.image.extend_from_slice(&len.to_le_bytes());
        }
        self.choice_names.insert(choice.to_string(), table);
        Some(table)
    }

    /// Compile the program from its main procedure: the module's bytes.
    pub fn program(
        mut self,
        entry: usize,
        exit_codes: Option<Vec<u8>>,
    ) -> G<(Vec<u8>, super::stack::Bound, crate::native::listing::Trace)> {
        let ir = self.ir;
        // The routines reached from the main procedure and the
        // module-level values' code, each compiled once.
        let mut reached = vec![false; ir.funcs.len()];
        let mut work = vec![entry];
        let scan = |start: u32, end: u32, work: &mut Vec<usize>| {
            for at in start..end {
                if let Op::Call(f, ..) = ir.code[at as usize] {
                    work.push(f as usize);
                }
            }
        };
        scan(ir.init_entry, ir.init_end, &mut work);
        while let Some(f) = work.pop() {
            if reached[f] {
                continue;
            }
            reached[f] = true;
            let info = &ir.funcs[f];
            scan(info.entry, info.end, &mut work);
        }
        // Module-level values: scalars in globals, arrays and text in
        // static memory.
        for (k, g) in ir.global_names.iter().enumerate() {
            if let Some(v) = val_of(&g.ty) {
                self.globals[k] = Some(GPlace::Global(self.m.global(v, 0)));
            } else if nullable_object(&g.ty).is_some() {
                // Not yet: refused where it is used.
            } else if let Some(v) = nullable_val(&g.ty) {
                let value = self.m.global(v, 0);
                let present = self.m.global(Val::I32, 0);
                self.globals[k] = Some(GPlace::Pair(value, present));
            } else if let Some(shape) = global_shape(g) {
                if let Some(addr) = self.object(&shape) {
                    self.globals[k] = Some(GPlace::Object(addr));
                }
            }
        }
        for (k, info) in ir.funcs.iter().enumerate() {
            if !reached[k] {
                continue;
            }
            let mut params = Vec::new();
            for p in &info.locals[..info.params as usize] {
                match held(&p.ty) {
                    Some(v) => params.push(v),
                    None if nullable_val(&p.ty).is_some() => {
                        params.push(nullable_val(&p.ty).unwrap());
                        params.push(Val::I32);
                    }
                    None => {
                        return Err(unsupported(
                            p.name.span,
                            format!("parameters that are {}", describe(&p.ty)),
                        ))
                    }
                }
            }
            let results = if info.gives {
                match val_of(&info.ty) {
                    Some(v) => vec![v],
                    None if nullable_val(&info.ty).is_some()
                        && (nullable_object(&info.ty).is_none() || info.cycle.is_none()) =>
                    {
                        vec![nullable_val(&info.ty).unwrap(), Val::I32]
                    }
                    // An array, text or record: the address of a copy
                    // (`ReturnValue`, `Call`).
                    None if result_shape(&info.ty).is_some() && info.cycle.is_none() => {
                        vec![Val::I32]
                    }
                    None => {
                        return Err(unsupported(
                            info.span,
                            format!("results that are {}", describe(&info.ty)),
                        ))
                    }
                }
            } else {
                vec![]
            };
            self.funcs[k] = Some(self.m.declare(&params, &results, &info.name));
        }
        let init = self.m.declare(&[], &[], "lane_module_values");
        let start = self.m.declare(&[], &[], "_start");
        // Module-level values first, then each routine.
        let body = FnGen::compile(&mut self, None, ir.init_entry, ir.init_end)?;
        let init_values = body.0.len() as u64;
        self.m.define(init, body.0, body.1);
        // Each routine's values (parameters and locals), for the stack's
        // bound (LN-2034).
        let mut values = vec![None; ir.funcs.len()];
        for (k, info) in ir.funcs.iter().enumerate() {
            let Some(index) = self.funcs[k] else {
                continue;
            };
            let (locals, code) = FnGen::compile(&mut self, Some(k), info.entry, info.end)?;
            values[k] = Some((self.m.signature(index).0.len() + locals.len()) as u64);
            self.m.define(index, locals, code);
        }
        let mut roots = vec![entry];
        for at in ir.init_entry..ir.init_end {
            if let Op::Call(f, ..) = ir.code[at as usize] {
                roots.push(f as usize);
            }
        }
        // `_start` and the module-level values' code sit under the main
        // procedure, and under the routines that code calls.
        let mut stack = super::stack::bound(ir, &values, &roots)
            .ok_or_else(|| unsupported(ir.funcs[entry].span, "recursion outside a stated cycle"))?;
        stack.bytes += super::stack::frame(1) + super::stack::frame(init_values);
        self.m
            .custom
            .push(("lane.stack".into(), super::stack::section(stack)));
        // `_start`: the module-level values, the main procedure, then exit
        // with its status's code (R122), or 0.
        let mut c = Code::default();
        c.call(init);
        let main = self.funcs[entry].expect("the main procedure is compiled");
        c.call(main);
        if ir.funcs[entry].gives {
            // The member's position picks its exit code; one past the
            // table is 1, as the VM's `set_status`.
            let codes = exit_codes.unwrap_or_default();
            let table = self.statics.bytes(&codes);
            c.local_tee(0);
            c.i64_const(codes.len() as i64);
            c.i64_lt_u();
            c.if_val(Val::I32);
            c.local_get(0);
            c.i32_wrap_i64();
            c.i32_const(table as i32);
            c.i32_add();
            c.i32_load8_u(0);
            c.else_();
            c.i32_const(1);
            c.end();
        } else {
            c.i32_const(0);
        }
        c.call(self.rt.exit);
        c.unreachable();
        c.end();
        let locals = if ir.funcs[entry].gives {
            vec![Val::I64]
        } else {
            vec![]
        };
        self.m.define(start, locals, c.bytes);
        self.m.export_func("_start", start);
        self.m.export_memory("memory");
        let end = self.statics.addr();
        self.m.pages = end.div_ceil(65536).max(1);
        let image = std::mem::take(&mut self.statics.image);
        // Memory starts zeroed: only the stretches with something in them
        // are data (a run of 16 zeros or more splits a segment), so a
        // large array costs the module nothing.
        let mut k = 0;
        while k < image.len() {
            if image[k] == 0 {
                k += 1;
                continue;
            }
            let start = k;
            let mut end = k;
            while k < image.len() && k - end < 16 {
                if image[k] != 0 {
                    end = k + 1;
                }
                k += 1;
            }
            self.m
                .data(STATIC_BASE + start as u32, image[start..end].to_vec());
            k = end;
        }
        let trace = std::mem::take(&mut self.trace);
        Ok((self.m.finish(), stack, trace))
    }
}

/// The shape of a routine's result that is an object, its lengths known.
pub fn result_shape(t: &Type) -> Option<super::arrays::Shape> {
    let s = super::arrays::shape_of(t)?;
    s.bytes()?;
    Some(s)
}

/// The shape of a module-level value's object.
fn global_shape(g: &crate::ir::SlotInfo) -> Option<super::arrays::Shape> {
    use super::arrays::{shape_of, Shape};
    Some(match shape_of(&g.ty)? {
        Shape::Text(None) => Shape::Text(
            g.dims
                .first()
                .copied()
                .flatten()
                .and_then(|c| u32::try_from(c).ok()),
        ),
        Shape::Array(e, dims) => Shape::Array(
            e,
            dims.iter()
                .enumerate()
                .map(|(k, d)| {
                    d.or_else(|| {
                        g.dims
                            .get(k)
                            .copied()
                            .flatten()
                            .and_then(|n| u64::try_from(n).ok())
                    })
                })
                .collect(),
        ),
        s => s,
    })
}

/// Where a structured branch goes: Ramsey's contexts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctx {
    If,
    Loop(usize),
    Block(usize),
}

pub struct FnGen<'g, 'a> {
    pub g: &'g mut Gen<'a>,
    pub func: Option<usize>,
    start: u32,
    end: u32,
    pub code: Code,
    params: u32,
    locals: Vec<Val>,
    /// Each IR local slot's WebAssembly local.
    slots: Vec<Option<u32>>,
    /// The presence local of each nullable slot.
    presence: HashMap<u32, u32>,
    /// The locals that carry stack values between blocks: (depth, type).
    spills: HashMap<(usize, Val), u32>,
    /// Scratch locals by type, numbered.
    temps: HashMap<(Val, u32), u32>,
    ctx: Vec<Ctx>,
    cfg: Option<Cfg>,
    /// The types on the stack where each block starts.
    entry_types: HashMap<u32, Vec<Carried>>,
    /// Which instruction takes each instruction's value.
    pub(super) consumer: HashMap<u32, u32>,
    /// Each instruction's operands (`ir::Program::operands`).
    ops: Vec<Vec<u32>>,
    /// The local holding the line of the call that entered this routine.
    saved_line: Option<u32>,
    /// A recursive routine's cycle (R5), the locals that keep the
    /// measures of the call that called it, and a flag (i32 local) set
    /// once its `RecursionEnter` has run.
    recursion: Option<(u32, Vec<u32>, u32)>,
    /// Values held another way than their IR type says, once given: a
    /// 64-bit whole number widened where 128 bits are stored, a 128-bit
    /// one narrowed where 64 (`adapt`).
    /// An array list of 64-bit elements stored where 128-bit ones are
    /// held is built with 128-bit elements from the start.
    retyped: HashMap<u32, &'a Type>,
    /// Each nullable array, text or record variable's own object.
    null_objects: HashMap<u32, (u32, super::arrays::Shape)>,
    /// The instruction being compiled, which sees its own IR type.
    current: u32,
    /// The span an instruction's checks name, where it isn't its own: a
    /// view's path is checked at the path (`views[id]`).
    span_of: Option<(u32, Span)>,
    /// The for-each items slots that hold a collection, and its type.
    pub(super) coll_items: HashMap<u32, Type>,
}

impl<'g, 'a> FnGen<'g, 'a> {
    fn compile(
        g: &'g mut Gen<'a>,
        func: Option<usize>,
        start: u32,
        end: u32,
    ) -> G<(Vec<Val>, Vec<u8>)> {
        let ir = g.ir;
        let (params, slot_infos) = match func {
            Some(k) => (ir.funcs[k].params as u32, ir.funcs[k].locals.clone()),
            None => (0, Vec::new()),
        };
        // WebAssembly's parameters: a nullable one is two.
        let wasm_params: u32 = slot_infos
            .iter()
            .take(params as usize)
            .map(|s| if nullable_val(&s.ty).is_some() { 2 } else { 1 })
            .sum();
        let mut f = FnGen {
            g,
            func,
            start,
            end,
            code: Code::default(),
            params: wasm_params,
            locals: Vec::new(),
            slots: Vec::new(),
            presence: HashMap::new(),
            spills: HashMap::new(),
            temps: HashMap::new(),
            ctx: Vec::new(),
            cfg: None,
            entry_types: HashMap::new(),
            retyped: HashMap::new(),
            null_objects: HashMap::new(),
            span_of: None,
            coll_items: HashMap::new(),
            current: u32::MAX,
            consumer: HashMap::new(),
            ops: Vec::new(),
            saved_line: None,
            recursion: None,
        };
        if let Some(c) = func.and_then(|k| ir.funcs[k].cycle) {
            let measures = ir.cycles[c as usize].measures;
            let outer = (0..measures).map(|_| f.new_local(Val::I64)).collect();
            let entered = f.new_local(Val::I32);
            f.recursion = Some((c, outer, entered));
            if f.g.cycles.get(&c).is_none() {
                let running = f.g.m.global(Val::I64, 0);
                let ms = (0..measures).map(|_| f.g.m.global(Val::I64, 0)).collect();
                f.g.cycles.insert(c, (running, ms));
            }
        }
        // The slots whose own object is written: a declaration, an
        // assignment, an element stored.
        let mut written = std::collections::HashSet::new();
        for at in start..end {
            match ir.code[at as usize] {
                Op::Declare(Slot::Local(k), _)
                | Op::Store(Slot::Local(k))
                | Op::Set(Slot::Local(k))
                | Op::StoreIndex(Slot::Local(k), _)
                | Op::OnValue(k) => {
                    written.insert(k);
                }
                _ => {}
            }
        }
        // The parameters come first; a nullable one is two.
        let mut wasm_params = 0;
        for (k, s) in slot_infos.iter().enumerate().take(params as usize) {
            f.slots.push(Some(wasm_params));
            wasm_params += 1;
            if nullable_val(&s.ty).is_some() {
                f.presence.insert(k as u32, wasm_params);
                wasm_params += 1;
            }
        }
        debug_assert_eq!(f.params, wasm_params);
        for (k, s) in slot_infos.iter().enumerate() {
            if (k as u32) < params {
                continue;
            } else if let Some(v) = nullable_val(&s.ty) {
                let l = f.new_local(v);
                f.slots.push(Some(l));
                let p = f.new_local(Val::I32);
                f.presence.insert(k as u32, p);
                if let Some(shape) = nullable_object(&s.ty) {
                    if written.contains(&(k as u32)) {
                        if f.recursion.is_some() {
                            return Err(unsupported(
                                s.name.span,
                                "nullable arrays, text and records in a routine that recurses",
                            ));
                        }
                        // Its own object, which a present value is copied
                        // into (`store`).
                        if let Some(addr) = f.g.object(&shape) {
                            f.null_objects.insert(k as u32, (addr, shape));
                        }
                    }
                }
            } else {
                match held(&s.ty) {
                    Some(v) => {
                        let l = f.new_local(v);
                        f.slots.push(Some(l));
                        if v == Val::I32 && written.contains(&(k as u32)) {
                            if f.recursion.is_some() {
                                return Err(unsupported(
                                    s.name.span,
                                    "array and text variables in a routine that recurses",
                                ));
                            }
                            // An array or text variable: its object in the
                            // routine's static memory.
                            if let Some(addr) = f
                                .slot_shape(Slot::Local(k as u32))
                                .and_then(|shape| f.g.object(&shape))
                            {
                                f.code.i32_const(addr as i32);
                                f.code.local_set(l);
                            }
                        }
                    }
                    None => f.slots.push(None),
                }
            }
        }
        f.ops = ir.operands(start, end);
        for (k, ops) in f.ops.iter().enumerate() {
            for &o in ops {
                f.consumer.insert(o, start + k as u32);
            }
        }
        if func.is_some_and(|k| ir.funcs[k].has_contracts) {
            let l = f.new_local(Val::I32);
            f.code.global_get(f.g.call_line);
            f.code.local_set(l);
            f.saved_line = Some(l);
        }
        f.retype();
        f.types()?;
        let cfg = Cfg::build(start, end, |at| f.exit_of(at)).map_err(|at| {
            Diagnostic::error(
                "L1321",
                ir.spans[at as usize],
                "the WebAssembly back end found a jump into the middle of a loop",
            )
            .with_help("this is a fault of the compiler, not of the program: please report it; `lane run` and native builds still run it")
        })?;
        f.cfg = Some(cfg);
        f.do_tree(0)?;
        // Every path has returned or stopped; WebAssembly's validator
        // doesn't know that the end can't be reached.
        f.code.unreachable();
        f.code.end();
        Ok((f.locals, f.code.bytes))
    }

    pub(super) fn ir(&self) -> &'a Ir {
        self.g.ir
    }

    pub(super) fn new_local(&mut self, v: Val) -> u32 {
        self.locals.push(v);
        self.params + self.locals.len() as u32 - 1
    }

    pub(super) fn temp(&mut self, v: Val, k: u32) -> u32 {
        if let Some(&l) = self.temps.get(&(v, k)) {
            return l;
        }
        let l = self.new_local(v);
        self.temps.insert((v, k), l);
        l
    }

    /// The locals that carry a slot across blocks: its value, and a
    /// nullable scalar's presence after it.
    fn spill_slot(&mut self, depth: usize, c: (Val, bool)) -> (u32, Option<u32>) {
        let value = self.spill(depth, c.0);
        let presence = c.1.then(|| self.spill(depth | PRESENCE, Val::I32));
        (value, presence)
    }

    fn spill(&mut self, depth: usize, v: Val) -> u32 {
        if let Some(&l) = self.spills.get(&(depth, v)) {
            return l;
        }
        let l = self.new_local(v);
        self.spills.insert((depth, v), l);
        l
    }

    pub(super) fn span(&self, at: u32) -> Span {
        match self.span_of {
            Some((a, s)) if a == at => s,
            _ => self.ir().spans[at as usize],
        }
    }

    pub(super) fn ty(&self, at: u32) -> &'a Type {
        match self.retyped.get(&at) {
            Some(t) if at != self.current || matches!(t, Type::Array(..)) => t,
            _ => self.ir().ty(at),
        }
    }

    /// The type of the place the instruction that takes `at`'s value
    /// stores it in, where it is stored as it is: a variable, a parameter,
    /// a result, a field, an element.
    fn place_ty(&self, at: u32) -> Option<Type> {
        let ir = self.ir();
        let &c = self.consumer.get(&at)?;
        let k = self.ops[(c - self.start) as usize]
            .iter()
            .position(|&o| o == at)?;
        let slot_ty = |slot: Slot| -> Option<Type> {
            match slot {
                Slot::Local(n) => self.func.map(|f| ir.funcs[f].locals[n as usize].ty.clone()),
                Slot::Global(n) => Some(ir.global_names[n as usize].ty.clone()),
            }
        };
        let n_ops = self.ops[(c - self.start) as usize].len();
        match &ir.code[c as usize] {
            Op::Store(s) | Op::Set(s) if k == 0 => slot_ty(*s),
            Op::Declare(s, info) if k + 1 == n_ops && info.sizes == 0 => slot_ty(*s),
            Op::Call(f, ..) => Some(ir.funcs[*f as usize].locals[k].ty.clone()),
            Op::ReturnValue => self.func.map(|f| ir.funcs[f].ty.clone()),
            Op::StoreIndex(s, _) if k + 1 == n_ops => {
                slot_ty(*s).and_then(|t| super::arrays::shape_of(&t)?.elem())
            }
            Op::MakeList(_) => super::arrays::shape_of(self.ty(c))?.elem(),
            Op::StorePath(slot, path) if k == 0 => {
                match self
                    .path_kind(super::records::Base::Slot(*slot), *path, c)
                    .ok()?
                {
                    super::records::Kind::Scalar(t) => Some(t),
                    super::records::Kind::Object(super::arrays::Shape::Record(r))
                        if &*r == super::records::WIDE =>
                    {
                        Some(Type::Wide(crate::types::Width::W128))
                    }
                    _ => None,
                }
            }
            Op::MakeRecord(_, layout) => {
                let field = ir.layouts[*layout as usize][k];
                match super::arrays::shape_of(ir.ty(c)) {
                    Some(super::arrays::Shape::Record(r)) => {
                        match super::records::layout(&r)?.fields[field].kind.clone() {
                            super::records::Kind::Scalar(t) => Some(t),
                            super::records::Kind::Object(super::arrays::Shape::Record(r))
                                if &*r == super::records::WIDE =>
                            {
                                Some(Type::Wide(crate::types::Width::W128))
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Which values are held another way than their IR type says
    /// (`retyped`): a 64-bit whole number stored where 128 bits are held
    /// is widened, a 128-bit one stored where 64 are (its range checked)
    /// is narrowed to its low word.
    fn retype(&mut self) {
        // Backwards, so a list is retyped before its elements.
        for at in (self.start..self.end).rev() {
            let given = plain(self.ir().ty(at));
            let list = matches!(
                &self.ir().code[at as usize],
                Op::MakeList(_) | Op::MakeFill(_)
            );
            let to_call = self
                .consumer
                .get(&at)
                .is_some_and(|&c| matches!(self.ir().code[c as usize], Op::Call(..)));
            let to_text_method = self.consumer.get(&at).is_some_and(|&c| {
                use crate::builtins::Method as M;
                matches!(
                    self.ir().code[c as usize],
                    Op::MethodAt(_, M::StartsWith | M::Find | M::FindLast, _)
                        | Op::MethodTop(M::StartsWith | M::Find | M::FindLast | M::ParseInteger, _)
                )
            });
            let to_named_text = self.consumer.get(&at).is_some_and(|&c| {
                matches!(
                    self.ir().code[c as usize],
                    Op::Fit(crate::ir::DeclInfo {
                        text: Some((0, _)),
                        sizes: 0,
                        as_text: false,
                        ..
                    }) | Op::Fit(crate::ir::DeclInfo {
                        text: None,
                        sizes: 1,
                        as_text: true,
                        ..
                    })
                )
            });
            if *given == Type::Character
                && (to_text_method || to_named_text)
                && self.ir().effect(at).1
            {
                self.retyped.insert(at, TEXT_OF_ONE);
                continue;
            }
            if *given == Type::Character && to_call && self.ir().effect(at).1 {
                // A character passed for text is a text of one (R21).
                if let Some(Type::Text(_) | Type::Array(..)) = self.place_ty(at).as_ref().map(plain)
                {
                    self.retyped.insert(at, TEXT_OF_ONE);
                }
                continue;
            }
            if !(matches!(given, Type::Whole | Type::Wide(_)) || list) || !self.ir().effect(at).1 {
                continue;
            }
            match (given, self.place_ty(at).as_ref().map(plain)) {
                (Type::Whole, Some(Type::Wide(_))) => {
                    self.retyped
                        .insert(at, &Type::Wide(crate::types::Width::W128));
                }
                (Type::Wide(_), Some(Type::Whole)) => {
                    self.retyped.insert(at, &Type::Whole);
                }
                (Type::Array(e, dims), Some(Type::Array(want, _)))
                    if **e == Type::Whole
                        && matches!(**want, Type::Wide(_))
                        && matches!(&self.ir().code[at as usize], Op::MakeList(_)) =>
                {
                    let wide: &'a Type = Box::leak(Box::new(Type::Array(
                        Box::new(Type::Wide(crate::types::Width::W128)),
                        dims.clone(),
                    )));
                    self.retyped.insert(at, wide);
                }
                // A list of literals (`0x6745_2301` is a pattern of no
                // width yet) stored where the elements have a size of
                // their own: built at that size.
                (Type::Array(e, dims), Some(Type::Array(want, _)))
                    if list
                        && e != want
                        && val_of(e) == Some(Val::I64)
                        && val_of(want) == Some(Val::I64) =>
                {
                    let sized: &'a Type =
                        Box::leak(Box::new(Type::Array(want.clone(), dims.clone())));
                    self.retyped.insert(at, sized);
                }
                _ => {}
            }
        }
    }

    /// The machine type of the value instruction `at` gives.
    pub(super) fn val(&self, at: u32) -> G<Val> {
        let t = self.ty(at);
        held(plain(t)).ok_or_else(|| unsupported(self.span(at), describe(t)))
    }

    fn exit_of(&self, at: u32) -> Exit {
        let ir = self.ir();
        match &ir.code[at as usize] {
            Op::Jump(t) | Op::CounterReset(_, t) => Exit::Goto(*t),
            Op::JumpIfFalse(t) | Op::JumpIfTrue(t) | Op::OnTest(_, _, t) => Exit::Branch(*t),
            // `and`/`or` of conditions stops early; of bit patterns it is
            // an operator (`LogicEnd`).
            Op::LogicStart(_, t) if *ir.ty(t - 1) == Type::Flag => Exit::Branch(*t),
            Op::Return | Op::ReturnValue | Op::FallOff(_) => Exit::Stop,
            _ => Exit::Next,
        }
    }

    /// The types on the stack at each block's start, as `validate` finds
    /// the depths: falling in or jumping in, they agree.
    fn types(&mut self) -> G<()> {
        let ir = self.ir();
        let mut at_target: HashMap<u32, Vec<Carried>> = HashMap::new();
        let mut stack: Option<Vec<Carried>> = Some(Vec::new());
        for at in self.start..self.end {
            let mut here = match (stack.take(), at_target.get(&at)) {
                (Some(s), _) => s,
                (None, Some(t)) => t.clone(),
                (None, None) => Vec::new(),
            };
            self.entry_types.insert(at, here.clone());
            let (pops, pushes) = ir.effect(at);
            let op = &ir.code[at as usize];
            if let Some(t) = op.target() {
                let carried = match op {
                    Op::LogicStart(..) => here.clone(),
                    _ => here[..here.len().saturating_sub(pops)].to_vec(),
                };
                at_target.entry(t).or_insert(carried);
            }
            here.truncate(here.len().saturating_sub(pops));
            if pushes {
                // A value no block boundary sees may be of any type; one
                // that crosses must be held in one value (checked where
                // spilled).
                here.push(self.carried(at));
            }
            stack = match op {
                Op::Jump(_)
                | Op::CounterReset(..)
                | Op::Return
                | Op::ReturnValue
                | Op::FallOff(_) => None,
                _ => Some(here),
            };
        }
        Ok(())
    }

    // -----------------------------------------------------------------
    // Structure (Ramsey, "Beyond Relooper")
    // -----------------------------------------------------------------

    fn cfg(&self) -> &Cfg {
        self.cfg.as_ref().expect("built")
    }

    fn do_tree(&mut self, b: usize) -> G<()> {
        let merges = self.cfg().merge_children(b);
        if self.cfg().loop_header[b] {
            self.code.loop_();
            self.ctx.push(Ctx::Loop(b));
            self.node_within(b, &merges)?;
            self.ctx.pop();
            self.code.end();
        } else {
            self.node_within(b, &merges)?;
        }
        Ok(())
    }

    fn node_within(&mut self, b: usize, merges: &[usize]) -> G<()> {
        match merges.split_first() {
            Some((&y, rest)) => {
                self.code.block();
                self.ctx.push(Ctx::Block(y));
                self.node_within(b, rest)?;
                self.ctx.pop();
                self.code.end();
                self.do_tree(y)
            }
            None => self.block_code(b),
        }
    }

    fn do_branch(&mut self, from: usize, to: usize) -> G<()> {
        let cfg = self.cfg();
        if cfg.backward(from, to) {
            let d = self.depth_of(Ctx::Loop(to));
            self.code.br(d);
            Ok(())
        } else if cfg.merge[to] {
            let d = self.depth_of(Ctx::Block(to));
            self.code.br(d);
            Ok(())
        } else {
            self.do_tree(to)
        }
    }

    fn depth_of(&self, c: Ctx) -> u32 {
        let k = self
            .ctx
            .iter()
            .rev()
            .position(|&x| x == c)
            .expect("a branch's target encloses it");
        k as u32
    }

    /// A basic block: reload what the stack carried in, its instructions,
    /// then how it leaves.
    fn block_code(&mut self, b: usize) -> G<()> {
        let block = self.cfg().blocks[b].clone();
        let carried = self.entry_types[&block.start].clone();
        for (d, &v) in carried.iter().enumerate() {
            let v = v.ok_or_else(|| self.crossing(block.start))?;
            let (l, presence) = self.spill_slot(d, v);
            self.code.local_get(l);
            if let Some(p) = presence {
                self.code.local_get(p);
            }
        }
        let last = block.end - 1;
        for at in block.start..last {
            self.op_adapted(at)?;
        }
        let ir = self.ir();
        let before = self.entry_types[&last].clone();
        match block.exit {
            Exit::Next => {
                self.op_adapted(last)?;
                let after = self.types_after(last, &before);
                self.spill_out(&after)?;
                if let Some(&s) = block.succs.first() {
                    self.do_branch(b, s)?;
                }
            }
            Exit::Goto(_) => {
                if let Op::CounterReset(c, _) = ir.code[last as usize] {
                    let l = self.slot_local(Slot::Local(c), last)?;
                    self.code.i64_const(0);
                    self.code.local_set(l);
                }
                self.spill_out(&before)?;
                self.do_branch(b, block.succs[0])?;
            }
            Exit::Branch(_) => {
                // The condition taken, as an i32, after the stack is spilled.
                let cond = self.temp(Val::I32, 0);
                match &ir.code[last as usize] {
                    Op::JumpIfFalse(_) | Op::JumpIfTrue(_) => {
                        if matches!(ir.code[last as usize], Op::JumpIfFalse(_)) {
                            self.code.i32_eqz();
                        }
                        self.code.local_set(cond);
                        let rest = &before[..before.len() - 1];
                        self.spill_out(rest)?;
                    }
                    Op::LogicStart(op, _) => {
                        self.spill_out(&before)?;
                        let (l, _) = self.spill_slot(before.len() - 1, (Val::I32, false));
                        self.code.local_get(l);
                        if *op == BinOp::And {
                            self.code.i32_eqz();
                        }
                        self.code.local_set(cond);
                    }
                    Op::OnTest(slot, set, _) => {
                        self.on_test(*slot, *set, last)?;
                        self.code.local_set(cond);
                        self.spill_out(&before)?;
                    }
                    _ => unreachable!("a branch"),
                }
                self.code.local_get(cond);
                match block.succs.as_slice() {
                    [next, target] => {
                        let (next, target) = (*next, *target);
                        self.code.if_();
                        self.ctx.push(Ctx::If);
                        self.do_branch(b, target)?;
                        self.code.else_();
                        self.do_branch(b, next)?;
                        self.ctx.pop();
                        self.code.end();
                    }
                    [target] => {
                        let target = *target;
                        self.code.if_();
                        self.ctx.push(Ctx::If);
                        self.do_branch(b, target)?;
                        self.ctx.pop();
                        self.code.end();
                        self.code.unreachable();
                    }
                    _ => unreachable!("a branch has two successors"),
                }
            }
            Exit::Stop => {
                self.op(last)?;
            }
        }
        Ok(())
    }

    fn types_after(&self, at: u32, before: &[Carried]) -> Vec<Carried> {
        let ir = self.ir();
        let (pops, pushes) = ir.effect(at);
        let mut t = before[..before.len() - pops].to_vec();
        if pushes {
            t.push(self.carried(at));
        }
        t
    }

    /// The slot instruction `at` pushes, as it crosses a block's end:
    /// a value its taker wants nullable is two (LN-2310: a whole number
    /// passed for a nullable parameter, then an `or` in a later
    /// argument, which ends the block with both on the stack).
    fn carried(&self, at: u32) -> Carried {
        match self.wanted_form(at) {
            Ok(Form::Pair(v)) => Some((v, true)),
            Ok(Form::One) if nullable_val(self.ty(at)).is_some() => {
                held(plain(self.ty(at))).map(|v| (v, false))
            }
            _ => held(self.ty(at)).map(|v| (v, false)),
        }
    }

    /// L1320 for a value kept in memory that crosses from one block to
    /// the next (a text chosen by a condition).
    fn crossing(&self, at: u32) -> Diagnostic {
        unsupported(
            self.span(at),
            "a value kept in memory that a condition chooses",
        )
    }

    /// Store the stack into the carrying locals, top first.
    fn spill_out(&mut self, types: &[Carried]) -> G<()> {
        for (d, &v) in types.iter().enumerate().rev() {
            let Some(v) = v else {
                return Err(unsupported(
                    Span::default(),
                    "a value kept in memory that a condition chooses",
                ));
            };
            let (l, presence) = self.spill_slot(d, v);
            if let Some(p) = presence {
                self.code.local_set(p);
            }
            self.code.local_set(l);
        }
        Ok(())
    }

    // -----------------------------------------------------------------
    // Stops
    // -----------------------------------------------------------------

    /// Flush standard output, write the message, exit 70.
    pub(super) fn stop(&mut self, d: &Diagnostic, values: &[u32]) {
        self.g.trace.stubs.push((0, d.code, d.span));
        let segs = self.g.message(d, values);
        let rt_flush = self.g.rt.flush;
        self.code.call(rt_flush);
        for (seg, local) in segs {
            match seg {
                Seg::Text(at, len) => {
                    self.code.i32_const(at as i32);
                    self.code.i32_const(len as i32);
                    self.code.call(self.g.rt.err);
                }
                Seg::Dec => {
                    self.code.local_get(local.expect("a value for each number"));
                    self.code.call(self.g.rt.err_i64);
                }
                Seg::Pos => {
                    self.code
                        .local_get(local.expect("a value for each position"));
                    self.code.call(self.g.rt.err_pos);
                }
                Seg::Wide => {
                    let s = self.g.show();
                    let l = local.expect("a value for each number");
                    self.code.local_get(l);
                    self.code.i64_load(0);
                    self.code.local_get(l);
                    self.code.i64_load(8);
                    self.code.call(s.wide_raw);
                    self.code.i32_const(1);
                    self.code.call(s.plain);
                }
                Seg::Fixed(den) => {
                    let s = self.g.show();
                    self.code.local_get(local.expect("a value for each number"));
                    self.code.i64_const(den as i64);
                    self.code.i32_const(crate::fixed::places(den) as i32);
                    self.code.call(s.fixed_raw);
                    self.code.i32_const(1);
                    self.code.call(s.plain);
                }
            }
        }
        self.code.i32_const(CHECK_FAILED);
        self.code.call(self.g.rt.proc_exit);
        self.code.unreachable();
    }

    /// With a condition (i32) on the stack: stop with `d` when it is true.
    pub(super) fn stop_if(&mut self, d: &Diagnostic, values: &[u32]) {
        self.code.if_();
        self.stop(d, values);
        self.code.end();
    }

    /// `RecursionEnter` (R5): with the call's measures on the stack, stop
    /// as the VM does if one is below 0, if a call of the same cycle is
    /// running and they aren't smaller than its (in order), or if more
    /// calls are running than the cycle's depth allows; then keep the
    /// caller's measures and make these the cycle's.
    fn enter_cycle(&mut self, c: u32, first: u32, at: u32) -> G<()> {
        let Some((rc, outer, entered)) = self.recursion.clone() else {
            return Err(unsupported(self.span(at), "this recursion"));
        };
        assert_eq!(rc, c, "a routine's own cycle");
        let (running, globals) = self.g.cycles[&c].clone();
        let depth = self.ir().cycles[c as usize].depth;
        let mine: Vec<u32> = (0..globals.len())
            .map(|_| self.new_local(Val::I64))
            .collect();
        for &l in mine.iter().rev() {
            self.code.local_set(l);
        }
        for &l in &mine {
            self.code.local_get(l);
            self.code.i64_const(0);
            self.code.i64_lt_s();
            self.code.if_();
            self.failure(first, at);
            self.code.end();
        }
        // Not smaller, in order: the first greater, or equal and the rest
        // not smaller; all equal is not smaller.
        let acc = self.new_local(Val::I32);
        self.code.i32_const(1);
        self.code.local_set(acc);
        for k in (0..mine.len()).rev() {
            self.code.local_get(mine[k]);
            self.code.global_get(globals[k]);
            self.code.i64_gt_s();
            self.code.local_get(mine[k]);
            self.code.global_get(globals[k]);
            self.code.i64_eq();
            self.code.local_get(acc);
            self.code.i32_and();
            self.code.i32_or();
            self.code.local_set(acc);
        }
        self.code.global_get(running);
        self.code.i64_const(0);
        self.code.i64_gt_s();
        self.code.local_get(acc);
        self.code.i32_and();
        self.code.if_();
        self.failure(first + 1, at);
        self.code.end();
        self.code.global_get(running);
        self.code
            .i64_const(i64::try_from(depth).unwrap_or(i64::MAX));
        self.code.i64_gt_s();
        self.code.if_();
        self.failure(first + 2, at);
        self.code.end();
        for k in 0..mine.len() {
            self.code.global_get(globals[k]);
            self.code.local_set(outer[k]);
            self.code.local_get(mine[k]);
            self.code.global_set(globals[k]);
        }
        self.code.global_get(running);
        self.code.i64_const(1);
        self.code.i64_add();
        self.code.global_set(running);
        self.code.i32_const(1);
        self.code.local_set(entered);
        Ok(())
    }

    /// Before a recursive routine returns: one call fewer of its cycle
    /// runs, and its caller's measures are the cycle's again.
    fn leave_cycle(&mut self) {
        let Some((c, outer, entered)) = self.recursion.clone() else {
            return;
        };
        let (running, globals) = self.g.cycles[&c].clone();
        self.code.local_get(entered);
        self.code.if_();
        self.code.global_get(running);
        self.code.i64_const(1);
        self.code.i64_sub();
        self.code.global_set(running);
        for (k, g) in globals.iter().enumerate() {
            self.code.local_get(outer[k]);
            self.code.global_set(*g);
        }
        self.code.end();
    }

    /// Objects made while running live in static memory, one for each
    /// instruction, so a routine that recurses can't make them: a deeper
    /// call would write over the one a shallower call still holds.
    pub(super) fn no_objects_here(&self, at: u32, what: &str) -> G<()> {
        if self.recursion.is_some() {
            return Err(unsupported(
                self.span(at),
                format!("{what} in a routine that recurses"),
            ));
        }
        Ok(())
    }

    /// A fixed failure of the IR (`Fail`, `FallOff`, `Check`): its
    /// message, and the call's line when it names it.
    fn failure(&mut self, id: u32, at: u32) {
        let f = self.ir().failures[id as usize].clone();
        let d = crate::value::rt(f.code, self.span(at), f.message.clone());
        if f.with_call_site {
            // "called from line N": the line is only known when running,
            // so the message is written in two parts around it.
            let line = self.temp(Val::I64, 9);
            match self.saved_line {
                Some(l) => self.code.local_get(l),
                None => self.code.global_get(self.g.call_line),
            }
            self.code.i64_extend_i32_u();
            self.code.local_set(line);
            let d = d.with_help("called from line \u{1}d0\u{1}");
            self.stop(&d, &[line]);
        } else {
            self.stop(&d, &[]);
        }
    }

    pub(super) fn slot_local(&mut self, slot: Slot, at: u32) -> G<u32> {
        match slot {
            Slot::Local(k) => self
                .slots
                .get(k as usize)
                .copied()
                .flatten()
                .ok_or_else(|| {
                    let t = self
                        .func
                        .map(|f| self.ir().funcs[f].locals[k as usize].ty.clone())
                        .unwrap_or(Type::Unknown);
                    unsupported(self.span(at), describe(&t))
                }),
            Slot::Global(_) => unreachable!("globals are global"),
        }
    }

    /// A slot's declared type.
    pub(super) fn slot_type(&self, slot: Slot) -> &'a Type {
        match slot {
            Slot::Local(k) => match self.func {
                Some(f) => &self.ir().funcs[f].locals[k as usize].ty,
                None => &Type::Unknown,
            },
            Slot::Global(k) => &self.ir().global_names[k as usize].ty,
        }
    }

    /// Push a slot's value: a nullable one's presence too, except a
    /// nullable object's, whose address alone is what reading inside it
    /// needs (it is known present there, R82); `Op::Load` takes both.
    pub(super) fn load(&mut self, slot: Slot, at: u32) -> G<()> {
        let pair = nullable_object(self.slot_type(slot)).is_none();
        self.load_with(slot, at, pair)
    }

    fn load_with(&mut self, slot: Slot, at: u32, pair: bool) -> G<()> {
        match slot {
            Slot::Local(k) => {
                let l = self.slot_local(slot, at)?;
                self.code.local_get(l);
                if let (Some(&p), true) = (self.presence.get(&k), pair) {
                    self.code.local_get(p);
                }
            }
            Slot::Global(k) => match self.g.globals[k as usize] {
                Some(GPlace::Global(gl)) => self.code.global_get(gl),
                Some(GPlace::Pair(gv, gp)) => {
                    self.code.global_get(gv);
                    self.code.global_get(gp);
                }
                Some(GPlace::Object(addr)) => self.code.i32_const(addr as i32),
                None => {
                    let t = self.ir().global_names[k as usize].ty.clone();
                    return Err(unsupported(
                        self.span(at),
                        format!("module-level values that are {}", describe(&t)),
                    ));
                }
            },
        }
        Ok(())
    }

    pub(super) fn store(&mut self, slot: Slot, at: u32) -> G<()> {
        match slot {
            Slot::Local(k) if self.null_objects.contains_key(&k) => {
                // A present value is copied into the variable's object.
                let (addr, shape) = self.null_objects[&k].clone();
                let l = self.slot_local(slot, at)?;
                let p = self.presence[&k];
                let src = self.temp(Val::I32, 55);
                self.code.local_set(p);
                self.code.local_set(src);
                self.code.i32_const(0);
                self.code.local_set(l);
                self.code.local_get(p);
                self.code.if_();
                self.code.i32_const(addr as i32);
                self.code.local_get(src);
                self.code.i32_const(shape.bytes().expect("laid out") as i32);
                self.code.memory_copy();
                self.code.i32_const(addr as i32);
                self.code.local_set(l);
                self.code.end();
            }
            Slot::Local(_) if nullable_object(self.slot_type(slot)).is_some() => {
                return Err(unsupported(self.span(at), "this nullable value"));
            }
            Slot::Local(k) => {
                let l = self.slot_local(slot, at)?;
                if let Some(&p) = self.presence.get(&k) {
                    self.code.local_set(p);
                }
                self.code.local_set(l);
            }
            Slot::Global(k) => match self.g.globals[k as usize] {
                Some(GPlace::Global(gl)) => self.code.global_set(gl),
                Some(GPlace::Pair(gv, gp)) => {
                    self.code.global_set(gp);
                    self.code.global_set(gv);
                }
                Some(GPlace::Object(_)) | None => {
                    let t = self.ir().global_names[k as usize].ty.clone();
                    return Err(unsupported(
                        self.span(at),
                        format!("module-level values that are {}", describe(&t)),
                    ));
                }
            },
        }
        Ok(())
    }

    /// The type of the `k`th operand of `at`.
    /// (Known present, so a nullable operand's inner type: what isn't
    /// taken as nullable is given as its value, `adapt`.)
    pub(super) fn operand_ty(&self, at: u32, k: usize) -> &'a Type {
        plain(self.ir().ty(self.operand(at, k)))
    }

    /// The form instruction `at` gives its value in.
    fn given_form(&self, at: u32) -> Form {
        match self.ty(at) {
            Type::Null => Form::Null,
            t => match nullable_val(t) {
                Some(v) => Form::Pair(v),
                None => Form::One,
            },
        }
    }

    /// The form the instruction that takes `at`'s value wants it in: a
    /// pair where a nullable value is stored, passed, returned, or
    /// tested; elsewhere the value alone (the checker has proved it
    /// present, R82).
    fn wanted_form(&self, at: u32) -> G<Form> {
        let ir = self.ir();
        let Some(&c) = self.consumer.get(&at) else {
            return Ok(Form::One);
        };
        let k = self.ops[(c - self.start) as usize]
            .iter()
            .position(|&o| o == at)
            .unwrap_or(0);
        let slot_ty = |slot: Slot| -> &Type {
            match slot {
                Slot::Local(n) => match self.func {
                    Some(f) => &ir.funcs[f].locals[n as usize].ty,
                    None => &Type::Unknown,
                },
                Slot::Global(n) => &ir.global_names[n as usize].ty,
            }
        };
        let to = |t: &Type| match nullable_val(t) {
            Some(v) => Form::Pair(v),
            None => Form::One,
        };
        Ok(match &ir.code[c as usize] {
            Op::Store(slot) | Op::Set(slot) | Op::Declare(slot, _) => to(slot_ty(*slot)),
            Op::OnValue(n) => to(slot_ty(Slot::Local(*n))),
            Op::Call(f, _, _) => to(&ir.funcs[*f as usize].locals[k].ty),
            Op::ReturnValue => match self.func {
                Some(f) => to(&ir.funcs[f].ty),
                None => Form::One,
            },
            Op::RangeCheck(_) => to(ir.ty(c)),
            // A scalar's fit changes nothing: its value goes on as it came.
            Op::Fit(_) => match ir.ty(c) {
                Type::Null => Form::Null,
                t => to(t),
            },
            Op::StorePath(slot, path) if k == 0 => {
                match self.path_kind(super::records::Base::Slot(*slot), *path, c)? {
                    super::records::Kind::Nullable(t) => Form::Pair(val_of(&t).expect("a scalar")),
                    super::records::Kind::NullObject(_) => Form::Pair(Val::I32),
                    _ => Form::One,
                }
            }
            Op::MakeRecord(_, layout) => {
                let field = ir.layouts[*layout as usize][k];
                match super::arrays::shape_of(ir.ty(c)) {
                    Some(super::arrays::Shape::Record(r)) => {
                        match super::records::layout(&r).map(|l| l.fields[field].kind.clone()) {
                            Some(super::records::Kind::Nullable(t)) => {
                                Form::Pair(val_of(&t).expect("a scalar"))
                            }
                            Some(super::records::Kind::NullObject(_)) => Form::Pair(Val::I32),
                            _ => Form::One,
                        }
                    }
                    _ => Form::One,
                }
            }
            Op::IsNull(_) => match self.given_form(at) {
                Form::Pair(v) => Form::Pair(v),
                _ => Form::Pair(Val::I64),
            },
            // A hole shows `null` for a null number or character (LN-1531).
            Op::Holes(_) => self.given_form(at),
            Op::Pop => match self.given_form(at) {
                Form::Null => Form::Pair(Val::I32),
                f => f,
            },
            _ => Form::One,
        })
    }

    /// After instruction `at` gave its value: put it in the form its
    /// taker wants (drop a known-present value's presence, add one to a
    /// value stored as nullable, or make `null`).
    fn adapt(&mut self, at: u32) -> G<()> {
        let given = self.given_form(at);
        let wanted = self.wanted_form(at)?;
        if given == Form::One && wanted == Form::One {
            return Ok(());
        }
        if matches!(given, Form::Pair(_))
            && !matches!(
                self.ir().code[at as usize],
                Op::Load(_)
                    | Op::Call(..)
                    | Op::RangeCheck(_)
                    | Op::LoadPath(..)
                    | Op::PathTop(_)
                    | Op::MethodAt(..)
                    | Op::MethodTop(..)
                    | Op::MapLoad(_)
                    | Op::Fit(_)
            )
        {
            return Err(unsupported(
                self.span(at),
                format!(
                    "nullable values from `{}`",
                    crate::ir::opcode(&self.ir().code[at as usize])
                ),
            ));
        }
        match (given, wanted) {
            (Form::Pair(_), Form::One) => self.code.drop(),
            (Form::One, Form::Pair(_)) => self.code.i32_const(1),
            (Form::Null, Form::Pair(v)) => {
                match v {
                    Val::I32 => self.code.i32_const(0),
                    Val::F64 => self.code.f64_const(0.0),
                    Val::F32 => self.code.f32_const(0.0),
                    Val::I64 => self.code.i64_const(0),
                }
                self.code.i32_const(0);
            }
            (Form::Null, Form::Null) => {}
            (Form::Null, _) => return Err(unsupported(self.span(at), "`null` here")),
            _ => {}
        }
        Ok(())
    }

    /// An instruction, then its value put in the form its taker wants.
    fn op_adapted(&mut self, at: u32) -> G<()> {
        self.current = at;
        let done = self.op(at);
        self.current = u32::MAX;
        done?;
        if self.ir().effect(at).1 {
            match (plain(self.ir().ty(at)), self.retyped.get(&at).copied()) {
                (Type::Whole, Some(Type::Wide(_))) => {
                    if nullable_val(self.ir().ty(at)).is_some() {
                        return Err(unsupported(
                            self.span(at),
                            "nullable values stored where 128 bits are held",
                        ));
                    }
                    self.widen(at)?;
                }
                (Type::Wide(_), Some(Type::Whole)) => self.code.i64_load(0),
                (Type::Character, Some(Type::Text(_))) => {
                    self.no_objects_here(at, "a character passed for text")?;
                    let span = self.span(at);
                    let one = self.static_object(&super::arrays::Shape::Text(Some(1)), span)?;
                    let c = self.temp(Val::I64, 45);
                    self.code.local_set(c);
                    self.code.i32_const((one + 8) as i32);
                    self.code.local_get(c);
                    self.code.i64_store8(0);
                    self.code.i32_const(one as i32);
                    self.code.i32_const(1);
                    self.code.i32_store(0);
                    self.code.i32_const(one as i32);
                }
                _ => {}
            }
            self.adapt(at)?;
        }
        Ok(())
    }

    pub(super) fn operand(&self, at: u32, k: usize) -> u32 {
        self.ops[(at - self.start) as usize][k]
    }

    // -----------------------------------------------------------------
    // Instructions
    // -----------------------------------------------------------------

    fn op(&mut self, at: u32) -> G<()> {
        let ir = self.ir();
        let span = self.span(at);
        match &ir.code[at as usize] {
            Op::Pop => {
                if matches!(self.wanted_form(self.operand(at, 0))?, Form::Pair(_)) {
                    self.code.drop();
                }
                self.code.drop();
            }
            Op::IsNull(not) => {
                // The presence, the value dropped from under it.
                let p = self.temp(Val::I32, 2);
                self.code.local_set(p);
                self.code.drop();
                self.code.local_get(p);
                if !*not {
                    self.code.i32_eqz();
                }
            }
            Op::First => self.code.i64_const(0),
            Op::Last => {
                self.code.i64_const(1);
                self.code.i64_sub();
            }
            Op::Const(k) => self.constant(&ir.consts[*k as usize].clone(), at)?,
            Op::Load(slot) => {
                self.val(at)?;
                self.load_with(*slot, at, true)?
            }
            Op::Store(slot) | Op::Set(slot) => {
                if self.is_object_slot(*slot) {
                    self.store_object(*slot, None, at)?
                } else {
                    self.store(*slot, at)?
                }
            }
            Op::Declare(slot, info) => {
                // A named text type's value is fitted where it is copied
                // in, with the same stop (`copy_object`).
                if info.text.is_some_and(|(depth, _)| depth != 0) {
                    return Err(unsupported(span, "arrays of a named text type"));
                }
                if self.is_object_slot(*slot) {
                    self.store_object(*slot, Some(*info), at)?
                } else if info.sizes != 0 || info.as_text {
                    return Err(unsupported(span, "this declaration"));
                } else {
                    self.store(*slot, at)?
                }
            }
            Op::LoadIndex(slot, n) => self.load_index(*slot, *n, at)?,
            Op::StoreIndex(slot, n) => self.store_index(*slot, *n, at)?,
            Op::LengthOf(slot, 0, used) if Self::is_coll(self.slot_type(*slot)) => {
                let t = self.slot_type(*slot).clone();
                self.load(*slot, at)?;
                self.coll_length(&t, *used, at)?
            }
            Op::LengthTop(used) if Self::is_coll(self.ty(self.operand(at, 0))) => {
                let t = self.ty(self.operand(at, 0)).clone();
                self.coll_length(&t, *used, at)?
            }
            Op::LengthOf(slot, n, used) => self.length_of(*slot, *n, *used, at)?,
            Op::LengthTop(used) => self.length_top(0, *used, at)?,
            Op::LengthDim(k) => self.length_top(*k as usize, false, at)?,
            Op::MakeList(n) => {
                self.no_objects_here(at, "arrays made while running")?;
                self.make_list(*n, at)?
            }
            Op::MakeFill(n) => {
                self.no_objects_here(at, "arrays made while running")?;
                self.make_fill(*n, at)?
            }
            Op::ViewAt(slot, s) => self.view(super::views::From::Slot(*slot), *s, at)?,
            Op::ViewTop(s) => self.view(super::views::From::Top, *s, at)?,
            Op::ViewPath(slot, id, s) => {
                self.span_of = Some((at, ir.views[*id as usize].1));
                let done = self.view(super::views::From::Path(*slot, *id), *s, at);
                self.span_of = None;
                done?
            }
            Op::ViewPathTop(id, s) => {
                self.span_of = Some((at, ir.views[*id as usize].1));
                let done = self.view(super::views::From::PathTop(*id), *s, at);
                self.span_of = None;
                done?
            }
            Op::ViewStore(slot, path, s) => self.view_store(*slot, *path, *s, at)?,
            Op::DeclareView(slot, copy) => self.declare_view(*slot, *copy, at)?,
            Op::FitLike => self.fit_like(at)?,
            Op::MethodAt(slot, m, _) if Self::is_coll(self.slot_type(*slot)) => {
                self.coll_method(Some(*slot), *m, at)?
            }
            Op::MethodTop(m, _) if Self::is_coll(self.ty(self.operand(at, 0))) => {
                self.coll_method(None, *m, at)?
            }
            Op::MethodAt(slot, m, _) => self.text_method(Some(*slot), *m, at)?,
            Op::MethodTop(m, _) => self.text_method(None, *m, at)?,
            // A character argument was made a text of one by the caller.
            Op::CharAsText(..) => {}
            Op::ProductConvert(id)
                if *self.ty(at) == Type::Whole
                    && *self.operand_ty(at, 0) == Type::Whole
                    && *self.operand_ty(at, 1) == Type::Whole =>
            {
                self.convert_in_128(*id, true, at)?
            }
            Op::FillLike => {
                self.no_objects_here(at, "arrays made while running")?;
                self.fill_like(at)?
            }
            Op::EachStart(slot, copy) if Self::is_coll(self.ty(self.operand(at, 0))) => {
                self.coll_each_start(*slot, *copy, at)?
            }
            Op::EachItem(items, c, item) if self.coll_items.contains_key(items) => {
                self.coll_each_item(*items, *c, *item, at)?
            }
            Op::MakeCollection(_, n) => self.make_collection(*n, at)?,
            Op::CopyCollection(_) => self.copy_collection(at)?,
            Op::MapLoad(slot) => self.map_load(*slot, at)?,
            Op::MapStore(slot) => self.map_store(*slot, at)?,
            Op::MethodInPlace(slot, m, _) => self.coll_in_place(*slot, *m, at)?,
            Op::EachStart(slot, copy) => {
                if *copy {
                    self.no_objects_here(at, "for-each over a copy")?;
                }
                self.each_start(*slot, *copy, at)?
            }
            Op::EachTest(items, c) => self.each_test(*items, *c, at)?,
            Op::EachItem(items, c, item) => self.each_item(*items, *c, *item, at)?,
            Op::CheckParamLen(slot, depth) => self.check_param_len(*slot, *depth, at)?,
            Op::Binary(op) => self.binary(*op, at)?,
            Op::Negate if matches!(self.ty(at), Type::Wide(_)) => self.wide_negate(at)?,
            Op::Negate => {
                let t = self.operand_ty(at, 0);
                if let Some(v) = super::floats::width(t) {
                    self.float_negate(v);
                    return Ok(());
                }
                if *t != Type::Whole {
                    return Err(unsupported(span, format!("`-` of {}", describe(t))));
                }
                let x = self.temp(Val::I64, 0);
                self.code.local_tee(x);
                if !self.g.proved(at, CheckKind::Overflow) {
                    self.code.i64_const(i64::MIN);
                    self.code.i64_eq();
                    let d = crate::value::rt("L1009", span, "arithmetic overflow");
                    self.stop_if(&d, &[]);
                    self.code.local_get(x);
                } else {
                    self.code.drop();
                    self.code.local_get(x);
                }
                let y = self.temp(Val::I64, 1);
                self.code.local_set(y);
                self.code.i64_const(0);
                self.code.local_get(y);
                self.code.i64_sub();
            }
            Op::Not => match self.operand_ty(at, 0) {
                Type::Flag => self.code.i32_eqz(),
                Type::Bits(w) if *w != 0 => {
                    self.code.i64_const(crate::value::mask(*w) as i64);
                    self.code.i64_xor();
                }
                t => return Err(unsupported(span, format!("`not` of {}", describe(t)))),
            },
            Op::LogicStart(..) => {
                // Of bit patterns: nothing here (`LogicEnd` is the
                // operator). Of conditions it ends a block.
            }
            Op::LogicEnd(op) => match self.ty(at) {
                Type::Flag => {
                    // The right side decides once the left didn't: keep it.
                    let r = self.temp(Val::I32, 1);
                    self.code.local_set(r);
                    self.code.drop();
                    self.code.local_get(r);
                }
                Type::Bits(_) => match op {
                    BinOp::And => self.code.i64_and(),
                    _ => self.code.i64_or(),
                },
                t => return Err(unsupported(span, format!("`and`/`or` of {}", describe(t)))),
            },
            Op::Call(f, _, _) => {
                let Some(index) = self.g.funcs[*f as usize] else {
                    return Err(unsupported(span, "this call"));
                };
                self.code.i32_const(span.line as i32);
                self.code.global_set(self.g.call_line);
                self.code.i32_const(at as i32);
                self.code.global_set(self.g.call_site);
                self.code.call(index);
                if let Some(shape) = result_shape(&ir.funcs[*f as usize].ty) {
                    // The callee's result object is its own: copy it out
                    // at once, into this call's (`g(f(1), f(2))`).
                    self.no_objects_here(at, "calls that give arrays, text or records")?;
                    let bytes = shape.bytes().expect("known");
                    let buf = self.static_object(&shape, span)?;
                    let src = self.temp(Val::I32, 52);
                    self.code.local_set(src);
                    self.code.i32_const(buf as i32);
                    self.code.local_get(src);
                    self.code.i32_const(bytes as i32);
                    self.code.memory_copy();
                    self.code.i32_const(buf as i32);
                } else if let Some(shape) = nullable_object(&ir.funcs[*f as usize].ty) {
                    // The same, when there is one.
                    self.no_objects_here(at, "calls that give arrays, text or records")?;
                    let bytes = shape.bytes().expect("known");
                    let buf = self.static_object(&shape, span)?;
                    let (src, p) = (self.temp(Val::I32, 52), self.temp(Val::I32, 56));
                    self.code.local_set(p);
                    self.code.local_set(src);
                    self.code.local_get(p);
                    self.code.if_();
                    self.code.i32_const(buf as i32);
                    self.code.local_get(src);
                    self.code.i32_const(bytes as i32);
                    self.code.memory_copy();
                    self.code.end();
                    self.code.i32_const(buf as i32);
                    self.code.i32_const(0);
                    self.code.local_get(p);
                    self.code.select();
                    self.code.local_get(p);
                }
            }
            Op::CallBuiltin(b, argc) => self.builtin(*b, *argc, at)?,
            Op::Return => {
                if self.func.is_some() && ir.funcs[self.func.unwrap()].gives {
                    return Err(unsupported(span, "a return with no value here"));
                }
                self.leave_cycle();
                self.code.return_();
            }
            Op::ReturnValue => {
                if let Some(shape) = self.func.and_then(|f| result_shape(&ir.funcs[f].ty)) {
                    // Into the routine's result object, as a store would.
                    let src = self.temp(Val::I32, 53);
                    self.code.local_set(src);
                    let d = self.temp(Val::I32, 54);
                    let addr = self.static_object(&shape, span)?;
                    self.code.i32_const(addr as i32);
                    self.code.local_set(d);
                    let src_ty = self.ty(self.operand(at, 0)).clone();
                    self.copy_object(d, &shape, src, &src_ty, None, false, at)?;
                    self.code.local_get(d);
                } else if let Some(shape) = self.func.and_then(|f| nullable_object(&ir.funcs[f].ty))
                {
                    let (src, p) = (self.temp(Val::I32, 53), self.temp(Val::I32, 57));
                    self.code.local_set(p);
                    self.code.local_set(src);
                    let d = self.temp(Val::I32, 54);
                    let addr = self.static_object(&shape, span)?;
                    self.code.i32_const(addr as i32);
                    self.code.local_set(d);
                    let src_ty = plain(self.ty(self.operand(at, 0))).clone();
                    self.code.local_get(p);
                    self.code.if_();
                    self.copy_object(d, &shape, src, &src_ty, None, false, at)?;
                    self.code.end();
                    self.code.local_get(d);
                    self.code.i32_const(0);
                    self.code.local_get(p);
                    self.code.select();
                    self.code.local_get(p);
                }
                self.leave_cycle();
                self.code.return_();
            }
            Op::MakeRecord(_, layout) => {
                self.no_objects_here(at, "records made while running")?;
                self.make_record(*layout, at)?
            }
            Op::LoadPath(slot, path) => {
                self.load_path(super::records::Base::Slot(*slot), *path, at)?
            }
            Op::PathTop(path) => self.load_path(super::records::Base::Top, *path, at)?,
            Op::StorePath(slot, path) => self.store_path(*slot, *path, at)?,
            Op::RecursionEnter(c, first) => self.enter_cycle(*c, *first, at)?,
            Op::Check(id) => {
                self.code.i32_eqz();
                self.code.if_();
                self.failure(*id, at);
                self.code.end();
            }
            Op::Fail(id) | Op::FallOff(id) => {
                let omitted = ir.omitted.iter().any(|o| o.at == at);
                if omitted {
                    self.code.unreachable();
                } else {
                    self.failure(*id, at);
                }
            }
            Op::CounterReset(..) | Op::Jump(_) | Op::JumpIfFalse(_) | Op::JumpIfTrue(_) => {
                unreachable!("ends a block")
            }
            Op::OnTest(..) => unreachable!("ends a block"),
            Op::CounterStep(c) => {
                let l = self.slot_local(Slot::Local(*c), at)?;
                self.code.local_get(l);
                self.code.i64_const(1);
                self.code.i64_add();
                self.code.local_set(l);
            }
            // The value of an object is copied, as a store's is.
            Op::OnValue(slot) if self.is_object_slot(Slot::Local(*slot)) => {
                self.store_object(Slot::Local(*slot), None, at)?
            }
            Op::OnValue(slot) => self.store(Slot::Local(*slot), at)?,
            Op::Holes(id) => self.holes(*id, at)?,
            Op::RangeCheck(id) if matches!(self.ty(at), Type::Wide(_)) => {
                self.wide_range_check(*id, at)?
            }
            Op::RangeCheck(id) => self.range_check(*id, at)?,
            Op::Convert(id) => self.convert(*id, at)?,
            Op::Fit(info) if info.sizes == 0 && !info.as_text && info.text.is_some() => {
                let (depth, n) = info.text.expect("a named text type");
                self.fit_named_text(depth, n, at)?
            }
            Op::FitText(slot, depth, n) => self.fit_text_param(*slot, *depth, *n, at)?,
            Op::Fit(info)
                if info.sizes == 1
                    && info.as_text
                    && info.text.is_none()
                    && info.bits.is_none() =>
            {
                self.fit_sized_text(at)?
            }
            Op::Fit(info) => {
                if info.sizes != 0 || info.as_text || info.text.is_some() {
                    return Err(unsupported(span, "arrays and text values"));
                }
                if let Some(w) = info.bits {
                    // A literal takes the width of where it goes; the
                    // checker has seen that it fits.
                    let _ = w;
                }
            }
            other => {
                return Err(unsupported(
                    span,
                    format!("the IR instruction `{}`", crate::ir::opcode(other)),
                ))
            }
        }
        Ok(())
    }

    fn constant(&mut self, v: &Value, at: u32) -> G<()> {
        if let (Value::Int(n), Type::Wide(_)) = (v, self.ty(at)) {
            // A 64-bit literal typed 128 bits (LN-1403).
            let p = self.g.statics.bytes(&i128::from(*n).to_le_bytes());
            self.code.i32_const(p as i32);
            return Ok(());
        }
        match v {
            Value::Int(n) => self.code.i64_const(*n),
            Value::Bool(b) => self.code.i32_const(i32::from(*b)),
            Value::Char(c) => self.code.i64_const(i64::from(*c)),
            Value::Bits { value, .. } => self.code.i64_const(*value as i64),
            Value::Choice { index, .. } => self.code.i64_const(i64::from(*index)),
            Value::Float(x) => self.code.f64_const(*x),
            Value::Wide(v) => {
                let p = self.g.statics.bytes(&v.to_le_bytes());
                self.code.i32_const(p as i32);
            }
            Value::Float32(x) => self.code.f32_const(*x),
            Value::Array(items) => self.const_object(items, at)?,
            // Made in the form it is taken in (`adapt`).
            Value::Null => {}
            other => {
                return Err(unsupported(
                    self.span(at),
                    format!("constants such as {}", other.kind()),
                ))
            }
        }
        Ok(())
    }

    /// Is the slot an array or text, whose value is an object?
    fn is_object_slot(&self, slot: Slot) -> bool {
        let t = match slot {
            Slot::Local(k) => match self.func {
                Some(f) => &self.ir().funcs[f].locals[k as usize].ty,
                None => return false,
            },
            Slot::Global(k) => &self.ir().global_names[k as usize].ty,
        };
        val_of(t).is_none() && held(t).is_some()
    }

    /// Does `at`'s value go straight to `write_output` or `write_error`?
    fn streamed(&self, at: u32) -> bool {
        let Some(&c) = self.consumer.get(&at) else {
            return false;
        };
        matches!(
            self.ir().code[c as usize],
            Op::CallBuiltin(B::Process(k), 1)
                if matches!(crate::process::NAMES[k as usize], "write_output" | "write_error")
        )
    }

    fn to_error(&self, c: u32) -> bool {
        matches!(
            self.ir().code[c as usize],
            Op::CallBuiltin(B::Process(k), 1) if crate::process::NAMES[k as usize] == "write_error"
        )
    }

    fn binary(&mut self, op: BinOp, at: u32) -> G<()> {
        let span = self.span(at);
        let lt = self.operand_ty(at, 0).clone();
        let rt = self.operand_ty(at, 1).clone();
        if matches!(self.ty(at), Type::Wide(_))
            || matches!(lt, Type::Wide(_))
            || matches!(rt, Type::Wide(_))
        {
            return self.wide_binary(op, at);
        }
        match (&lt, &rt) {
            (Type::Whole, Type::Whole) => self.whole_binary(op, at),
            (Type::Float, Type::Float) => self.float_binary(op, Val::F64, at),
            (Type::Float32, Type::Float32) => self.float_binary(op, Val::F32, at),
            (Type::Flag, Type::Flag) => {
                match op {
                    BinOp::Eq => self.code.i32_eq(),
                    BinOp::Ne => self.code.i32_ne(),
                    _ => return Err(unsupported(span, format!("`{}` of flags", op.symbol()))),
                }
                Ok(())
            }
            (Type::Character, Type::Character)
            | (Type::Choice(_), Type::Choice(_))
            | (Type::Byte, Type::Byte) => {
                self.compare_i64(op, span)?;
                Ok(())
            }
            (Type::Bits(a), Type::Bits(b)) => {
                let w = if *a != 0 { *a } else { *b };
                match op {
                    BinOp::Eq | BinOp::Ne => self.compare_i64(op, span),
                    BinOp::And => {
                        self.code.i64_and();
                        Ok(())
                    }
                    BinOp::Or => {
                        self.code.i64_or();
                        Ok(())
                    }
                    BinOp::Xor => {
                        self.code.i64_xor();
                        Ok(())
                    }
                    BinOp::WrapAdd | BinOp::WrapSub | BinOp::WrapMul if w != 0 => {
                        match op {
                            BinOp::WrapAdd => self.code.i64_add(),
                            BinOp::WrapSub => self.code.i64_sub(),
                            _ => self.code.i64_mul(),
                        }
                        if w < 64 {
                            self.code.i64_const(crate::value::mask(w) as i64);
                            self.code.i64_and();
                        }
                        Ok(())
                    }
                    _ => Err(unsupported(
                        span,
                        format!("`{}` of bit patterns", op.symbol()),
                    )),
                }
            }
            (Type::Text(_), Type::Text(_)) if matches!(op, BinOp::Eq | BinOp::Ne) => {
                self.text_equal(op == BinOp::Ne)
            }
            (Type::Bits(w), Type::Whole)
                if *w != 0
                    && matches!(
                        op,
                        BinOp::ShiftLeft
                            | BinOp::ShiftRight
                            | BinOp::RotateLeft
                            | BinOp::RotateRight
                    ) =>
            {
                self.shift(op, *w, at)
            }
            _ => Err(unsupported(
                span,
                format!(
                    "`{}` of {} and {}",
                    op.symbol(),
                    describe(&lt),
                    describe(&rt)
                ),
            )),
        }
    }

    fn compare_i64(&mut self, op: BinOp, span: Span) -> G<()> {
        match op {
            BinOp::Eq => self.code.i64_eq(),
            BinOp::Ne => self.code.i64_ne(),
            BinOp::Lt => self.code.i64_lt_s(),
            BinOp::Le => self.code.i64_le_s(),
            BinOp::Gt => self.code.i64_gt_s(),
            BinOp::Ge => self.code.i64_ge_s(),
            _ => return Err(unsupported(span, format!("`{}` here", op.symbol()))),
        }
        Ok(())
    }

    fn whole_binary(&mut self, op: BinOp, at: u32) -> G<()> {
        let span = self.span(at);
        let overflow = || crate::value::rt("L1009", span, "arithmetic overflow");
        let zero = || crate::value::rt("L1002", span, "division by zero");
        let (a, b, r) = (
            self.temp(Val::I64, 0),
            self.temp(Val::I64, 1),
            self.temp(Val::I64, 2),
        );
        match op {
            BinOp::Add | BinOp::Sub => {
                if self.g.proved(at, CheckKind::Overflow) {
                    if op == BinOp::Add {
                        self.code.i64_add();
                    } else {
                        self.code.i64_sub();
                    }
                    return Ok(());
                }
                self.code.local_set(b);
                self.code.local_set(a);
                self.code.local_get(a);
                self.code.local_get(b);
                if op == BinOp::Add {
                    self.code.i64_add();
                } else {
                    self.code.i64_sub();
                }
                self.code.local_set(r);
                // Add: the result's sign differs from both operands'.
                // Subtract: the operands' signs differ, and the result's
                // differs from the left's.
                self.code.local_get(a);
                self.code.local_get(r);
                self.code.i64_xor();
                if op == BinOp::Add {
                    self.code.local_get(b);
                    self.code.local_get(r);
                } else {
                    self.code.local_get(a);
                    self.code.local_get(b);
                }
                self.code.i64_xor();
                self.code.i64_and();
                self.code.i64_const(0);
                self.code.i64_lt_s();
                self.stop_if(&overflow(), &[]);
                self.code.local_get(r);
            }
            BinOp::Mul => {
                if self.g.proved(at, CheckKind::Overflow) {
                    self.code.i64_mul();
                    return Ok(());
                }
                self.code.local_set(b);
                self.code.local_set(a);
                self.code.local_get(a);
                self.code.local_get(b);
                self.code.call(self.g.rt.mul_overflows);
                self.stop_if(&overflow(), &[]);
                self.code.local_get(a);
                self.code.local_get(b);
                self.code.i64_mul();
            }
            BinOp::Div(_) | BinOp::Rem | BinOp::Mod => {
                self.code.local_set(b);
                self.code.local_set(a);
                if !self.g.proved(at, CheckKind::Division) {
                    self.code.local_get(b);
                    self.code.i64_eqz();
                    self.stop_if(&zero(), &[]);
                }
                match op {
                    BinOp::Div(rounding) => {
                        // MIN / -1 is the one quotient that overflows.
                        if !self.g.proved(at, CheckKind::Overflow) {
                            self.code.local_get(a);
                            self.code.i64_const(i64::MIN);
                            self.code.i64_eq();
                            self.code.local_get(b);
                            self.code.i64_const(-1);
                            self.code.i64_eq();
                            self.code.i32_and();
                            self.stop_if(&overflow(), &[]);
                        }
                        self.code.local_get(a);
                        self.code.local_get(b);
                        self.code.i32_const(runtime::rounding_code(rounding));
                        self.code.call(self.g.rt.divide);
                    }
                    _ => {
                        // `rem`: MIN rem -1 is 0 (WebAssembly's `rem_s`
                        // gives 0 there too, without trapping).
                        self.code.local_get(a);
                        self.code.local_get(b);
                        self.code.i64_rem_s();
                        if op == BinOp::Mod {
                            // Toward negative infinity (`semantics::modulo`):
                            // r + b when r isn't 0 and its sign differs
                            // from b's, else r.
                            self.code.local_set(r);
                            self.code.local_get(r);
                            self.code.local_get(b);
                            self.code.i64_add();
                            self.code.local_get(r);
                            self.code.local_get(r);
                            self.code.local_get(b);
                            self.code.i64_xor();
                            self.code.i64_const(0);
                            self.code.i64_lt_s();
                            self.code.local_get(r);
                            self.code.i64_const(0);
                            self.code.i64_ne();
                            self.code.i32_and();
                            self.code.select();
                        }
                    }
                }
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                self.compare_i64(op, span)?;
            }
            _ => {
                return Err(unsupported(
                    span,
                    format!("`{}` of whole numbers", op.symbol()),
                ))
            }
        }
        Ok(())
    }

    /// A shift or rotation of a `w`-bit pattern by a whole number
    /// (`operators::shifted`): a negative amount stops (L1015).
    fn shift(&mut self, op: BinOp, w: u8, at: u32) -> G<()> {
        let span = self.span(at);
        let (v, n) = (self.temp(Val::I64, 0), self.temp(Val::I64, 1));
        self.code.local_set(n);
        self.code.local_set(v);
        if !self.g.proved(at, CheckKind::Shift) {
            self.code.local_get(n);
            self.code.i64_const(0);
            self.code.i64_lt_s();
            let d = crate::value::rt(
                "L1015",
                span,
                "shift amount \u{1}d0\u{1} is negative".to_string(),
            );
            self.stop_if(&d, &[n]);
        }
        let mask = crate::value::mask(w) as i64;
        let wide = i64::from(w);
        match op {
            BinOp::ShiftLeft | BinOp::ShiftRight => {
                // n >= w gives 0.
                self.code.local_get(v);
                self.code.local_get(n);
                if op == BinOp::ShiftLeft {
                    self.code.i64_shl();
                    self.code.i64_const(mask);
                    self.code.i64_and();
                } else {
                    self.code.i64_shr_u();
                }
                self.code.i64_const(0);
                self.code.local_get(n);
                self.code.i64_const(wide);
                self.code.i64_lt_s();
                self.code.select();
            }
            _ => {
                // n mod w; a 64-bit pattern rotates with the instruction.
                self.code.local_get(n);
                self.code.i64_const(wide);
                self.code.i64_rem_s();
                self.code.local_set(n);
                if w == 64 {
                    self.code.local_get(v);
                    self.code.local_get(n);
                    if op == BinOp::RotateLeft {
                        self.code.i64_rotl();
                    } else {
                        self.code.i64_rotr();
                    }
                } else {
                    // (v << n | v >> (w - n)) & mask, and the other way.
                    let (first, second): (fn(&mut Code), fn(&mut Code)) = if op == BinOp::RotateLeft
                    {
                        (Code::i64_shl, Code::i64_shr_u)
                    } else {
                        (Code::i64_shr_u, Code::i64_shl)
                    };
                    self.code.local_get(v);
                    self.code.local_get(n);
                    first(&mut self.code);
                    self.code.local_get(v);
                    self.code.i64_const(wide);
                    self.code.local_get(n);
                    self.code.i64_sub();
                    second(&mut self.code);
                    self.code.i64_or();
                    self.code.i64_const(mask);
                    self.code.i64_and();
                    // n == 0 gives v.
                    self.code.local_get(v);
                    self.code.local_get(n);
                    self.code.i64_eqz();
                    let c = self.temp(Val::I32, 0);
                    self.code.local_set(c);
                    self.code.local_set(v);
                    let t = self.temp(Val::I64, 2);
                    self.code.local_set(t);
                    self.code.local_get(v);
                    self.code.local_get(t);
                    self.code.local_get(c);
                    self.code.select();
                }
            }
        }
        Ok(())
    }

    /// `OnTest`: push whether the `on` value in the slot matches the label.
    fn on_test(&mut self, slot: u32, set: u32, at: u32) -> G<()> {
        let label = &self.ir().label_sets[set as usize][0];
        match label {
            OnLabel::Member(n) => {
                let Some(&pos) = self.g.members.get(&n.norm) else {
                    return Err(unsupported(self.span(at), "this `on` label"));
                };
                let l = self.slot_local(Slot::Local(slot), at)?;
                self.code.local_get(l);
                self.code.i64_const(i64::from(pos));
                self.code.i64_eq();
                // A null value is no member.
                if let Some(&p) = self.presence.get(&slot) {
                    self.code.local_get(p);
                    self.code.i32_and();
                }
                Ok(())
            }
            OnLabel::Null(_) | OnLabel::NotNull(_) => {
                let Some(&p) = self.presence.get(&slot) else {
                    return Err(unsupported(self.span(at), "this `on` label"));
                };
                self.code.local_get(p);
                if matches!(label, OnLabel::Null(_)) {
                    self.code.i32_eqz();
                }
                Ok(())
            }
        }
    }

    fn range_check(&mut self, id: u32, at: u32) -> G<()> {
        if nullable_val(self.ty(at)) == Some(Val::I64) && *plain(self.ty(at)) == Type::Whole {
            // A nullable value: `null` passes; a value is checked.
            let p = self.temp(Val::I32, 3);
            self.code.local_set(p);
            let v = self.temp(Val::I64, 4);
            self.code.local_set(v);
            self.code.local_get(p);
            self.code.if_();
            self.code.local_get(v);
            self.range_check_value(id, at)?;
            self.code.drop();
            self.code.end();
            self.code.local_get(v);
            self.code.local_get(p);
            return Ok(());
        }
        self.range_check_value(id, at)
    }

    /// A range check of the whole number on the stack, left there.
    fn range_check_value(&mut self, id: u32, at: u32) -> G<()> {
        let span = self.span(at);
        let (low, high, dest, _, den) = self.ir().ranges[id as usize].clone();
        if den > u64::MAX / 10 {
            return Err(unsupported(span, "range checks at this fixed-point delta"));
        }
        if *plain(self.ty(at)) != Type::Whole {
            return Err(unsupported(span, describe(self.ty(at))));
        }
        if self.g.proved(at, CheckKind::Range) {
            return Ok(());
        }
        let v = self.temp(Val::I64, 0);
        self.code.local_set(v);
        let mut any = false;
        if let Ok(l) = i64::try_from(low) {
            self.code.local_get(v);
            self.code.i64_const(l);
            self.code.i64_lt_s();
            any = true;
        }
        if let Ok(h) = i64::try_from(high) {
            self.code.local_get(v);
            self.code.i64_const(h);
            self.code.i64_gt_s();
            if any {
                self.code.i32_or();
            }
            any = true;
        }
        if any {
            // A fixed-point value and its bounds show as decimals (LN-108).
            let (value, low, high) = if den > 0 {
                (
                    "\u{1}q0\u{1}",
                    crate::fixed::show(low.clamp_i128(), den),
                    crate::fixed::show(high.clamp_i128(), den),
                )
            } else {
                ("\u{1}d0\u{1}", low.to_string(), high.to_string())
            };
            let d = crate::value::rt(
                "L1020",
                span,
                format!("{value} is outside the range {low} to {high} of {dest}"),
            );
            self.g.fixed_den = den;
            self.stop_if(&d, &[v]);
        }
        self.code.local_get(v);
        Ok(())
    }

    /// A unit conversion (R25) of a whole number: `(x * num + add) / den`,
    /// rounded once. Built where it can't need 128 bits inside: a pure
    /// scaling up (`den` 1) or down (`num` 1), with no offset.
    fn convert(&mut self, id: u32, at: u32) -> G<()> {
        let span = self.span(at);
        let (num, add, den, rounding, ref from, ref to, width) =
            self.ir().conversions[id as usize].clone();
        if let Some(v) = super::floats::width(self.operand_ty(at, 0)) {
            return self.float_convert(v, id, at);
        }
        if matches!(self.ty(at), Type::Wide(_)) || matches!(self.operand_ty(at, 0), Type::Wide(_)) {
            return Err(unsupported(span, "conversions of 128-bit whole numbers"));
        }
        if width.is_some() || *self.ty(at) != Type::Whole {
            return Err(unsupported(span, "conversions of floats"));
        }
        if add != 0 || (num != 1 && den != 1) {
            return self.convert_in_128(id, false, at);
        }
        if num == 1 && den == 1 {
            return Ok(());
        }
        let (a, b) = (self.temp(Val::I64, 0), self.temp(Val::I64, 1));
        if den == 1 {
            self.code.local_set(a);
            self.code.local_get(a);
            self.code.i64_const(num);
            self.code.call(self.g.rt.mul_overflows);
            let d = crate::value::rt(
                "L1009",
                span,
                format!("arithmetic overflow converting {from} to {to}"),
            );
            self.stop_if(&d, &[]);
            self.code.local_get(a);
            self.code.i64_const(num);
            self.code.i64_mul();
        } else {
            let _ = b;
            // den > 1: no overflow, no division by zero.
            self.code.i64_const(den);
            self.code.i32_const(runtime::rounding_code(rounding));
            self.code.call(self.g.rt.divide);
        }
        Ok(())
    }

    /// Text with holes written straight out (LN-253): part by part.
    fn holes(&mut self, id: u32, at: u32) -> G<()> {
        let span = self.span(at);
        let ir = self.ir();
        let (texts, cap, dens) = ir.holes[id as usize].clone();
        // Written straight out, or made as a text: the same writes, into
        // a text object of the instruction's own (`runtime::Rt::sink`).
        let streamed =
            self.streamed(at) && !self.consumer.get(&at).is_some_and(|&c| self.to_error(c));
        let mut buf = None;
        if !streamed {
            self.no_objects_here(at, "text with holes kept as a value")?;
            let cap = cap
                .and_then(|c| u32::try_from(c).ok())
                .ok_or_else(|| unsupported(span, "text with holes of no stated length"))?;
            buf = Some(self.static_object(&super::arrays::Shape::Text(Some(cap)), span)?);
        }
        let plans = ir.hole_plans[id as usize].clone();
        // The holes' values, popped into locals (the last is on top).
        let ops = self.ops[(at - self.start) as usize].clone();
        let mut locals = Vec::new();
        let mut presence = HashMap::new();
        for (k, &o) in ops.iter().enumerate() {
            let v = held(plain(ir.ty(o))).ok_or_else(|| {
                unsupported(
                    ir.spans[o as usize],
                    format!("holes of {}", describe(ir.ty(o))),
                )
            })?;
            locals.push((self.temp(v, 10 + k as u32), o));
            if let Form::Pair(_) = self.given_form(o) {
                presence.insert(o, self.temp(Val::I32, 100 + k as u32));
            }
        }
        for &(l, o) in locals.iter().rev() {
            if let Some(&p) = presence.get(&o) {
                self.code.local_set(p);
            }
            self.code.local_set(l);
        }
        if let Some(b) = buf {
            self.code.i32_const(b as i32);
            self.code.i32_const(0);
            self.code.i32_store(0);
            self.code.i32_const(b as i32);
            self.code.global_set(self.g.rt.sink);
        }
        let mut next = locals.iter();
        let mut hole = 0;
        for t in &texts {
            match t {
                Some(s) => {
                    if s.is_empty() {
                        continue;
                    }
                    let p = self.g.statics.bytes(s.as_bytes());
                    self.code.i32_const(p as i32);
                    self.code.i32_const(s.len() as i32);
                    self.code.call(self.g.rt.out);
                }
                None => {
                    let &(l, o) = next.next().expect("a value per hole");
                    let plan = plans.get(hole).and_then(|p| p.as_ref());
                    let den = dens.get(hole).copied().unwrap_or(0);
                    hole += 1;
                    let (t, span) = (plain(ir.ty(o)), ir.spans[o as usize]);
                    let present = presence.get(&o).copied();
                    if let Some(p) = present {
                        if plan.is_some() || den != 0 {
                            return Err(unsupported(
                                span,
                                "holes of nullable values with a format",
                            ));
                        }
                        self.code.local_get(p);
                        self.code.if_();
                    }
                    match plan {
                        Some(plan) => self.out_formatted(l, t, plan, span)?,
                        None if den != 0 => self.out_fixed(l, t, den, span)?,
                        None => self.out_value(l, t, span)?,
                    }
                    if present.is_some() {
                        self.code.else_();
                        let n = self.g.statics.bytes(b"null");
                        self.code.i32_const(n as i32);
                        self.code.i32_const(4);
                        self.code.call(self.g.rt.out);
                        self.code.end();
                    }
                }
            }
        }
        if let Some(b) = buf {
            self.code.i32_const(0);
            self.code.global_set(self.g.rt.sink);
            self.code.i32_const(b as i32);
        }
        Ok(())
    }

    /// Write the scalar in local `l` to standard output, as a hole shows it
    /// (`collections::holes_value`, `Value::display`).
    fn out_value(&mut self, l: u32, t: &Type, span: Span) -> G<()> {
        match t {
            Type::Wide(_) => {
                let s = self.g.show();
                self.code.local_get(l);
                self.code.i64_load(0);
                self.code.local_get(l);
                self.code.i64_load(8);
                self.code.call(s.wide_raw);
                self.code.i32_const(0);
                self.code.call(s.plain);
            }
            Type::Float | Type::Float32 => {
                let s = self.g.show();
                self.code.local_get(l);
                if *t == Type::Float32 {
                    self.code.f64_promote_f32();
                }
                self.code.call(s.float_raw);
                self.code.i32_const(0);
                self.code.call(s.plain);
            }
            Type::Whole => {
                self.code.local_get(l);
                self.code.call(self.g.rt.out_i64);
            }
            Type::Character => {
                self.code.local_get(l);
                self.code.i32_wrap_i64();
                self.code.call(self.g.rt.out_byte);
            }
            Type::Flag => {
                let t = self.g.statics.bytes(b"true");
                let f = self.g.statics.bytes(b"false");
                self.code.i32_const(t as i32);
                self.code.i32_const(f as i32);
                self.code.local_get(l);
                self.code.select();
                self.code.i32_const(4);
                self.code.i32_const(5);
                self.code.local_get(l);
                self.code.select();
                self.code.call(self.g.rt.out);
            }
            Type::Bits(w) if *w != 0 => {
                let p = self.g.statics.bytes(b"0x");
                self.code.i32_const(p as i32);
                self.code.i32_const(2);
                self.code.call(self.g.rt.out);
                self.code.local_get(l);
                self.code.i32_const(i32::from(*w) / 4);
                self.code.call(self.g.rt.out_hex);
            }
            Type::Choice(name) => {
                let Some(table) = self.g.choice_table(name) else {
                    return Err(unsupported(span, "this choice in a hole"));
                };
                let p = self.temp(Val::I32, 3);
                self.code.local_get(l);
                self.code.i32_wrap_i64();
                self.code.i32_const(8);
                self.code.i32_mul();
                self.code.i32_const(table as i32);
                self.code.i32_add();
                self.code.local_tee(p);
                self.code.i32_load(0);
                self.code.local_get(p);
                self.code.i32_load(4);
                self.code.call(self.g.rt.out);
            }
            Type::Text(_) => {
                self.code.local_get(l);
                self.write_object(false);
            }
            Type::Array(e, dims) if **e == Type::Character && dims.len() == 1 => {
                self.code.local_get(l);
                self.write_object(false);
            }
            other => return Err(unsupported(span, format!("holes of {}", describe(other)))),
        }
        Ok(())
    }

    /// A fixed-point value in a hole with no format (`fixed::show`): its
    /// exact decimal, with the places its delta 1/`den` needs.
    fn out_fixed(&mut self, l: u32, t: &Type, den: u64, span: Span) -> G<()> {
        if *t != Type::Whole || den > u64::MAX / 10 {
            return Err(unsupported(span, "holes of this fixed-point value"));
        }
        let s = self.g.show();
        self.code.local_get(l);
        self.code.i64_const(den as i64);
        self.code.i32_const(crate::fixed::places(den) as i32);
        self.code.call(s.fixed_raw);
        self.code.i32_const(0);
        self.code.call(s.plain);
        Ok(())
    }

    /// A value in a hole with a bakery format (`formats::show`).
    fn out_formatted(
        &mut self,
        l: u32,
        t: &Type,
        plan: &crate::formats::Plan,
        span: Span,
    ) -> G<()> {
        use crate::formats::Shown;
        let s = self.g.show();
        let shown = match t {
            Type::Whole if plan.convert.is_none() => {
                self.code.local_get(l);
                self.code.i32_const(plan.base as i32);
                self.code.call(s.whole_raw);
                Shown::Whole
            }
            Type::Float | Type::Float32 => {
                self.code.local_get(l);
                if *t == Type::Float32 {
                    self.code.f64_promote_f32();
                }
                self.code.call(s.float_raw);
                Shown::Float
            }
            _ => {
                return Err(unsupported(
                    span,
                    format!("holes with a format of {}", describe(t)),
                ))
            }
        };
        let spec = self.g.statics.bytes(&plan.spec(shown).bytes());
        self.code.i32_const(spec as i32);
        self.code.call(s.apply);
        Ok(())
    }

    fn builtin(&mut self, b: B, argc: u8, at: u32) -> G<()> {
        let span = self.span(at);
        if matches!(self.ty(at), Type::Wide(_)) {
            return self.wide_builtin(b, at);
        }
        match b {
            B::ReadFile | B::FileLength => self.read_file(b, at),
            B::Process(k) => {
                let name = crate::process::NAMES[k as usize];
                match name {
                    "write_output" | "write_error" => {
                        let o = self.operand(at, 0);
                        let is_error = name == "write_error";
                        let t = self.ir().ty(o);
                        match &self.ir().code[o as usize] {
                            // Streamed by the holes themselves.
                            Op::Holes(_) if !is_error => {}
                            _ if super::arrays::shape_of(t).is_some() => {
                                self.write_object(is_error);
                            }
                            _ if matches!(t, Type::Float | Type::Float32) && !is_error => {
                                let s = self.g.show();
                                if *t == Type::Float32 {
                                    self.code.f64_promote_f32();
                                }
                                self.code.call(s.float_raw);
                                self.code.i32_const(0);
                                self.code.call(s.plain);
                            }
                            _ if *t == Type::Whole => {
                                let f = if is_error {
                                    self.g.rt.err_i64
                                } else {
                                    self.g.rt.out_i64
                                };
                                self.code.call(f);
                            }
                            _ if *t == Type::Character => {
                                if is_error {
                                    let c = self.temp(Val::I64, 0);
                                    self.code.local_set(c);
                                    self.code.i32_const(super::runtime::BYTE);
                                    self.code.local_get(c);
                                    self.code.i64_store8(0);
                                    self.code.i32_const(super::runtime::BYTE);
                                    self.code.i32_const(1);
                                    self.code.call(self.g.rt.err);
                                } else {
                                    self.code.i32_wrap_i64();
                                    self.code.call(self.g.rt.out_byte);
                                }
                            }
                            _ => {
                                return Err(unsupported(
                                    span,
                                    format!("`{name}` of {}", describe(self.ir().ty(o))),
                                ))
                            }
                        }
                        Ok(())
                    }
                    _ => Err(unsupported(span, format!("`{name}`"))),
                }
            }
            B::Minimum | B::Maximum => {
                let t = self.operand_ty(at, 0);
                if val_of(t) != Some(Val::I64) || matches!(t, Type::Bits(_) | Type::Byte) {
                    return Err(unsupported(span, format!("`minimum` of {}", describe(t))));
                }
                let (a, c) = (self.temp(Val::I64, 0), self.temp(Val::I64, 1));
                self.code.local_set(c);
                self.code.local_set(a);
                self.code.local_get(a);
                self.code.local_get(c);
                self.code.local_get(a);
                self.code.local_get(c);
                // minimum: a if a < b (as `operators::less`), else b.
                if b == B::Minimum {
                    self.code.i64_lt_s();
                } else {
                    self.code.i64_ge_s();
                }
                self.code.select();
                Ok(())
            }
            B::AbsoluteValue => {
                if *self.operand_ty(at, 0) != Type::Whole {
                    return Err(unsupported(span, "`absolute_value` of this"));
                }
                let a = self.temp(Val::I64, 0);
                self.code.local_tee(a);
                self.code.i64_const(i64::MIN);
                self.code.i64_eq();
                let d = crate::value::rt("L1009", span, "arithmetic overflow");
                self.stop_if(&d, &[]);
                self.code.i64_const(0);
                self.code.local_get(a);
                self.code.i64_sub();
                self.code.local_get(a);
                self.code.local_get(a);
                self.code.i64_const(0);
                self.code.i64_lt_s();
                self.code.select();
                Ok(())
            }
            B::CharacterCode => Ok(()),
            B::ToFloat | B::ToFloat32 if *self.operand_ty(at, 0) == Type::Whole => {
                self.whole_to_float(if b == B::ToFloat { Val::F64 } else { Val::F32 });
                Ok(())
            }
            B::FloatToFixed(rounding)
                if super::floats::width(self.operand_ty(at, 0)).is_some()
                    && *self.operand_ty(at, 1) == Type::Whole =>
            {
                if *self.operand_ty(at, 0) == Type::Float32 {
                    let n = self.temp(Val::I64, 0);
                    self.code.local_set(n);
                    self.code.f64_promote_f32();
                    self.code.local_get(n);
                }
                self.code.i32_const(runtime::rounding_code(rounding));
                let f = self.g.to_fixed();
                self.code.call(f);
                let d = crate::value::rt("L1009", span, "arithmetic overflow");
                self.stop_if(&d, &[]);
                let w = self.g.wide_rt();
                self.code.global_get(w.lo);
                Ok(())
            }
            B::FixedToFloat | B::FixedToFloat32 if *self.operand_ty(at, 0) == Type::Whole => {
                let f = self.g.fixed_to_float(b == B::FixedToFloat32);
                self.code.call(f);
                Ok(())
            }
            B::SquareRoot if super::floats::width(self.operand_ty(at, 0)).is_some() => {
                let v = super::floats::width(self.operand_ty(at, 0)).expect("a float");
                self.float_square_root(v, at);
                Ok(())
            }
            B::Compare
                if *self.operand_ty(at, 0) == Type::Whole
                    && *self.operand_ty(at, 1) == Type::Whole =>
            {
                // `operators::compare`: 0 above, 1 overlapping, 2 below.
                let (a, b) = (self.temp(Val::I64, 0), self.temp(Val::I64, 1));
                self.code.local_set(b);
                self.code.local_set(a);
                self.code.i32_const(1);
                self.code.local_get(a);
                self.code.local_get(b);
                self.code.i64_lt_s();
                self.code.i32_add();
                self.code.local_get(a);
                self.code.local_get(b);
                self.code.i64_gt_s();
                self.code.i32_sub();
                self.code.i64_extend_i32_u();
                Ok(())
            }
            B::Compare
                if super::floats::width(self.operand_ty(at, 0)).is_some()
                    && self.operand_ty(at, 0) == self.operand_ty(at, 1) =>
            {
                let v = super::floats::width(self.operand_ty(at, 0)).expect("a float");
                self.float_compare(v);
                Ok(())
            }
            B::ToWhole(rounding) if super::floats::width(self.operand_ty(at, 0)).is_some() => {
                let v = super::floats::width(self.operand_ty(at, 0)).expect("a float");
                self.float_to_whole(v, rounding, at);
                Ok(())
            }
            B::ToCount => match self.operand_ty(at, 0) {
                Type::Whole | Type::Byte => Ok(()),
                Type::Bits(w) if *w < 64 && *w != 0 => Ok(()),
                Type::Bits(64) => {
                    let a = self.temp(Val::I64, 0);
                    self.code.local_tee(a);
                    self.code.i64_const(0);
                    self.code.i64_lt_s();
                    let d = crate::value::rt("L1009", span, "arithmetic overflow");
                    self.stop_if(&d, &[]);
                    self.code.local_get(a);
                    Ok(())
                }
                t => Err(unsupported(span, format!("`to_count` of {}", describe(t)))),
            },
            B::ToBits(w) if *self.operand_ty(at, 0) == Type::Whole => {
                let a = self.temp(Val::I64, 0);
                self.code.local_tee(a);
                if w < 64 {
                    self.code.i64_const(crate::value::mask(w) as i64);
                    self.code.i64_gt_u();
                } else {
                    self.code.i64_const(0);
                    self.code.i64_lt_s();
                }
                if !self.g.proved(at, CheckKind::BitsRange) {
                    let d = crate::value::rt(
                        "L1017",
                        span,
                        format!("\u{1}d0\u{1} does not fit in {w} bits"),
                    );
                    self.stop_if(&d, &[a]);
                } else {
                    self.code.drop();
                }
                self.code.local_get(a);
                Ok(())
            }
            B::ToByte => match self.operand_ty(at, 0) {
                Type::Character => Ok(()),
                Type::Whole => {
                    let a = self.temp(Val::I64, 0);
                    self.code.local_tee(a);
                    self.code.i64_const(255);
                    self.code.i64_gt_u();
                    if !self.g.proved(at, CheckKind::BitsRange) {
                        let d = crate::value::rt(
                            "L1017",
                            span,
                            "\u{1}d0\u{1} does not fit in a byte".to_string(),
                        );
                        self.stop_if(&d, &[a]);
                    } else {
                        self.code.drop();
                    }
                    self.code.local_get(a);
                    Ok(())
                }
                t => Err(unsupported(span, format!("`to_byte` of {}", describe(t)))),
            },
            _ => {
                let _ = argc;
                Err(unsupported(
                    span,
                    format!("the built-in `{}`", crate::ir::builtin_name(b)),
                ))
            }
        }
    }
}
