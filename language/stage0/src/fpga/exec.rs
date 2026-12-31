//! From the IR to hardware: the IR's stack code is run symbolically, with
//! nodes of the graph for values (design notes 13.12).
//!
//! **Paths merge.** Every jump in the IR goes forward except a loop's
//! jump back to its start, so the instructions are already in an order in
//! which every join comes after all the paths into it. The run keeps one
//! state per path (its condition, its frames' slots and stacks), and
//! where paths meet, merges them into one: each slot becomes a
//! multiplexer chosen by the paths' conditions. An `if`, an `else if`
//! chain, an `on` over a choice, a short-circuit `and`: all are
//! multiplexers in the end, and an expression's logic is shared by the
//! paths that compute it. A call is inlined: the callee's frame is pushed
//! and its instructions run inside the caller's, so a state's place is
//! the list of call sites and the instruction (`key`), which sorts as the
//! inlined code would.
//!
//! **Loops are clock cycles.** A loop's start (the target of a jump back)
//! is a state of a finite state machine. A *segment* is what one clock
//! cycle computes: everything from one state (or the function's entry)
//! up to the next loop start reached, forward or by the jump back, or to
//! the `return`. Every slot and pending stack value live at a loop start
//! is a register. A function with no loop has one segment and no state:
//! it is combinational.
//!
//! **Registers get exact widths.** A register holds a slot's declared
//! range where it has one; otherwise its width is the union of the values
//! written to it, worked out by running the segments again with the
//! widths found (each run starts from widths that hold every value, so
//! each result holds every value too, and stops at a fixed point).

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use super::graph::{self, Cmp, Graph, Kind, N};
use super::Refusal;
use crate::ast::{BinOp, OnLabel};
use crate::ir::{Builtin, Decision, Op, Program, Slot};
use crate::span::Span;
use crate::taster::CheckKind;
use crate::types::Type;
use crate::value::Value;

/// A value in a slot or on the stack.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    /// Not yet assigned (a local before its declaration).
    Undef,
    S(N),
    /// An array: its elements, row by row, and its sizes.
    Arr(Rc<Vec<N>>, Rc<Vec<usize>>),
    /// A record: its type (in `Program::record_types`) and its fields, in
    /// declaration order.
    Rec(u32, Rc<Vec<Val>>),
    /// An array in block RAM, by its number in `Machine::mems`.
    Mem(u32),
    /// The element a block RAM read gives one clock cycle later: the
    /// value of its read register when the next cycle starts.
    Pending(u32),
    /// A task's connection (a shared value or a channel), by its index in
    /// the system's connections: known when compiling, so no wire.
    Conn(u32),
}

/// A connection a task's step names, as the step's module sees it
/// (design notes 13.12): its name and its item's interval.
#[derive(Clone, Debug)]
pub struct ConnIn {
    pub name: String,
    pub kind: Kind,
    /// A shared value holding a record: its type (in
    /// `Program::record_types`) and each field's shared value, by its
    /// place among the connections (the first is this one).
    pub fields: Option<(u32, Vec<u32>)>,
    /// A channel whose item is a record: each field's interval.
    pub item: Option<Vec<Kind>>,
}

/// An output of a step's module that says what the job does to a
/// connection this cycle: a publication of a shared value (one a cycle,
/// the last wins), or the `slot`-th item sent on a channel this cycle.
#[derive(Clone, Debug, PartialEq)]
pub struct EventPort {
    pub conn: u32,
    pub send: bool,
    pub slot: u32,
    pub kind: Kind,
    /// A record item's field, and the item's fields (1 for a single
    /// value).
    pub leaf: u32,
    pub leaves: u32,
}

/// A publication or a send a path makes this cycle.
#[derive(Clone, Debug)]
struct Ev {
    port: u32,
    en: N,
    data: N,
}

/// A block RAM (design notes 13.12): an array of at least
/// `Options::ram_from` elements, read and written one element a clock
/// cycle, a read giving its value a cycle later.
#[derive(Clone, Debug)]
pub struct MemInfo {
    /// The array's name, made fit for Verilog.
    pub name: String,
    /// Each element's interval.
    pub kind: Kind,
    pub dims: Vec<usize>,
    /// The array parameter it holds, loaded through the parameter's port
    /// (its number in `Design::arrays`).
    pub param: Option<u32>,
}

impl MemInfo {
    pub fn len(&self) -> usize {
        self.dims.iter().product()
    }

    pub fn address_width(&self) -> u32 {
        graph::unsigned_width((self.len() as i128 - 1).max(1))
    }
}

/// A write a path makes to a block RAM this cycle: when `en` holds (on
/// the path), `data` goes to element `addr`.
#[derive(Clone, Debug)]
struct MemWrite {
    m: u32,
    en: N,
    addr: N,
    data: N,
}

/// A state the IR has no loop for, which the FPGA target adds: filling a
/// block RAM, an element a cycle, or a division one bit a cycle. Its key
/// is its continuation's (the state's place once it is done) with one
/// more number, `MICRO_FILL` or `MICRO_DIVIDE`.
#[derive(Clone, Debug)]
enum Micro {
    /// Fill memory `m` with `value` (a constant, or `None`: the value is
    /// in the state's register 1).
    Fill { m: u32, value: Option<i128> },
    /// `a op b` by shift and subtract, `bits` steps (the dividend's
    /// magnitude's width): the quotient rounded as written, the
    /// remainder (`rem`), or the modulus (`mod`), of the given interval.
    Divide {
        op: BinOp,
        bits: u32,
        result: Kind,
        a: Kind,
        b: Kind,
    },
}

const MICRO_FILL: u32 = u32::MAX;
const MICRO_DIVIDE: u32 = u32::MAX - 1;

/// How a parameter of the top function reaches the circuit: a single
/// value is an input port (by its position in `Design::inputs`); a record
/// is its fields, each flattened the same way; an array is a memory the
/// module loads through its own port (by its position in
/// `Design::arrays`), each element read as `InElem`.
#[derive(Clone, Debug)]
pub enum ParamIn {
    Scalar(u32, Kind),
    Record(u32, Vec<ParamIn>),
    Array {
        port: u32,
        kind: Kind,
        dims: Vec<usize>,
        /// Held in block RAM.
        ram: bool,
    },
    /// A task's connection, by its index in the system's connections.
    Conn(u32),
}

#[derive(Clone, Debug)]
struct Frame {
    func: u32,
    pc: u32,
    locals: Vec<Val>,
    stack: Vec<Val>,
}

/// One path's state.
#[derive(Clone, Debug)]
struct St {
    cond: N,
    frames: Vec<Frame>,
    /// The block RAM writes made on the path this cycle.
    writes: Vec<MemWrite>,
    /// Registers of an added state set on the way into it.
    sets: Vec<(RegKey, N)>,
    /// The publications and sends made on the path this cycle.
    events: Vec<Ev>,
}

impl St {
    fn top(&mut self) -> &mut Frame {
        self.frames.last_mut().unwrap()
    }

    fn key(&self) -> Vec<u32> {
        self.frames.iter().map(|f| f.pc).collect()
    }

    fn pop(&mut self) -> Val {
        self.top().stack.pop().unwrap_or(Val::Undef)
    }

    fn push(&mut self, v: Val) {
        self.top().stack.push(v);
    }
}

/// Where a register's value lives in a state: a slot of a frame (with
/// its element, for an array), or a pending stack value.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RegKey {
    Local {
        calls: Vec<u32>,
        func: u32,
        slot: u32,
        elem: u32,
    },
    Stack {
        at: Vec<u32>,
        depth: u32,
        elem: u32,
    },
    /// Register `which` of an added state (`Micro`), by its key.
    Micro {
        key: Vec<u32>,
        which: u32,
    },
}

/// A register: its name in the Verilog and its interval.
#[derive(Clone, Debug)]
pub struct RegInfo {
    pub name: String,
    pub kind: Kind,
}

/// What one clock cycle computes from a state.
#[derive(Clone, Debug)]
pub struct Seg {
    /// Each next state (by its number in `Machine::states`) with the
    /// condition that goes there.
    pub next: Vec<(N, usize)>,
    /// Each register's next value, when the machine goes on.
    pub updates: Vec<(u32, N)>,
    /// The function returned: its result, flattened (`leaves`); empty
    /// when the segment never returns.
    pub done: N,
    pub result: Vec<N>,
    /// A kept run-time check failed.
    pub fault: N,
    /// Each block RAM read this cycle: the memory and the address.
    pub reads: Vec<(u32, N)>,
    /// Each block RAM written this cycle: the memory, the write enable,
    /// the address and the data.
    pub mem_writes: Vec<(u32, N, N, N)>,
    /// Each publication or send this cycle: its port (in
    /// `Machine::events`), its enable, and its value.
    pub events: Vec<(u32, N, N)>,
}

/// The machine: the entry's segment (run when `start__flag` is set) and
/// each state's.
pub struct Machine {
    pub graph: Graph,
    pub regs: Vec<RegInfo>,
    pub entry: Seg,
    pub states: Vec<(String, Seg)>,
    /// The kept checks the hardware carries, in words (for the header).
    pub checks: Vec<String>,
    /// The shape of the result, as the `return`s give it.
    pub result_shape: Shape,
    /// Every block RAM.
    pub mems: Vec<MemInfo>,
    /// The block RAM the result is, when it is one.
    pub result_mem: Option<u32>,
    /// The loops unrolled, in words (for the header).
    pub unrolled: Vec<String>,
    /// The divisions given a divider of one bit a cycle, in words.
    pub serial: Vec<String>,
    /// A step's outputs for publications and sends.
    pub events: Vec<EventPort>,
    /// Inputs a step reads besides its parameters (`latest` of a shared
    /// value, `release_time()`), numbered after them: names and intervals.
    pub extra_inputs: Vec<(String, Kind)>,
}

/// What one segment's run found.
#[derive(Default)]
struct SegOut {
    trans: Vec<(N, Vec<u32>, St)>,
    rets: Vec<(N, Val, Vec<MemWrite>, Vec<Ev>)>,
    faults: Vec<N>,
    /// Each block RAM read issued: the path's condition, the memory and
    /// the address.
    reads: Vec<(N, u32, N)>,
}

/// The shape of a slot at a state: what registers it needs.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    None,
    Scalar(bool),
    Arr(Vec<usize>, bool),
    Rec(u32, Vec<Shape>),
    /// An array parameter as loaded, unchanged: its memory holds it while
    /// the machine runs, so it needs no registers of its own.
    Loaded(u32, Kind, Vec<usize>),
    /// A block RAM: no registers.
    Mem(u32),
    /// A block RAM's read, read from its read register.
    Pending(u32),
    /// A task's connection: no registers.
    Conn(u32),
}

/// Every single value a value holds, in order: an array's elements row by
/// row, a record's fields in declaration order (each flattened).
pub fn leaves(v: &Val, out: &mut Vec<N>) {
    match v {
        Val::Undef | Val::Mem(_) | Val::Pending(_) | Val::Conn(_) => {}
        Val::S(n) => out.push(*n),
        Val::Arr(e, _) => out.extend(e.iter()),
        Val::Rec(_, fs) => fs.iter().for_each(|f| leaves(f, out)),
    }
}

/// How each slot and stack value of a state's frames is held.
#[derive(Clone, Debug)]
struct Layout {
    frames: Vec<(u32, u32, Vec<Shape>, Vec<Shape>)>,
}

pub struct Ctx<'a> {
    prog: &'a Program,
    pub g: Graph,
    globals: Vec<Val>,
    labels: Vec<bool>,
    headers: Vec<bool>,
    top: u32,
    /// How each parameter of the top function reaches the circuit.
    params: Vec<ParamIn>,
    /// Register intervals from the last round.
    reg_kinds: HashMap<RegKey, Kind>,
    /// Every register used this round, by key.
    reg_ids: BTreeMap<RegKey, u32>,
    reg_list: Vec<(RegKey, Kind)>,
    /// The union of what this round writes to each register.
    writes: HashMap<RegKey, (i128, i128)>,
    checks: Vec<String>,
    result_shape: Shape,
    options: super::Options,
    /// Every block RAM this round, and each local array's by its place
    /// (call sites, function, slot).
    mems: Vec<MemInfo>,
    mem_ids: BTreeMap<(Vec<u32>, u32, u32), u32>,
    result_mem: Option<u32>,
    /// Each added state this round, by its key.
    micros: BTreeMap<Vec<u32>, Micro>,
    /// Each added state's register's limit.
    micro_kinds: HashMap<RegKey, Kind>,
    /// The loop starts to unroll (the targets of their jumps back).
    unroll: Vec<bool>,
    /// How many passes of unrolled loops this segment has run.
    passes: u32,
    unroll_counts: BTreeMap<String, u32>,
    serial: Vec<String>,
    /// What can't be built, found where no refusal can be returned.
    bad: Option<Refusal>,
    /// A task's step: its connections, and the first input after its
    /// parameters'.
    conns: Vec<ConnIn>,
    first_input: u32,
    tasks: bool,
    event_ports: Vec<EventPort>,
    extra_inputs: Vec<(String, Kind)>,
}

/// The most passes of unrolled loops one cycle runs.
const UNROLL_LIMIT: u32 = 4096;

/// A path that goes on to the next instruction in another cycle's
/// place: a transition to the state there.
fn work_push(out: &mut SegOut, st: St) {
    let key = st.key();
    out.trans.push((st.cond, key, st));
}

/// How many indices a path pops.
fn path_indices(steps: &[crate::ir::PStep]) -> usize {
    steps
        .iter()
        .map(|s| match s {
            crate::ir::PStep::Index(n) => *n,
            crate::ir::PStep::Field(..) => 0,
        })
        .sum()
}

fn span_of(prog: &Program, pc: u32) -> Span {
    prog.spans.get(pc as usize).copied().unwrap_or_default()
}

/// The interval a slot of this type and declared range holds, or why the
/// FPGA target can't hold it.
pub fn kind_of(prog: &Program, ty: &Type, range: Option<(i128, i128)>) -> Option<Kind> {
    Some(match ty {
        Type::Flag => Kind::Flag,
        Type::Whole => {
            let (lo, hi) = range.unwrap_or((i128::from(i64::MIN), i128::from(i64::MAX)));
            Kind::Num(lo, hi)
        }
        // Up to 128 bits (LN-1403); wider ones (LN-1940) aren't held.
        Type::Wide(w) if *w == crate::types::Width::W128 => {
            let (lo, hi) = range.unwrap_or((i128::MIN, i128::MAX));
            Kind::Num(lo, hi)
        }
        Type::Character => Kind::Num(0, 127),
        Type::Byte => Kind::Num(0, 255),
        Type::Bits(w) => Kind::Num(0, (1i128 << *w) - 1),
        Type::Choice(name) => {
            let n = choice_members(prog, name)?;
            Kind::Num(0, n.saturating_sub(1) as i128)
        }
        Type::Array(elem, _) => kind_of(prog, elem, range)?,
        _ => return None,
    })
}

fn choice_members(prog: &Program, name: &str) -> Option<usize> {
    prog.choices
        .iter()
        .find(|(n, _)| n.norm == name)
        .map(|(_, m)| m.len())
}

/// The position of a choice member by its name, in its choice.
fn member_index(prog: &Program, member: &str) -> Option<i128> {
    let norm = member.to_ascii_lowercase();
    for (_, members) in &prog.choices {
        if let Some(k) = members.iter().position(|m| m.norm == norm) {
            return Some(k as i128);
        }
    }
    None
}

/// What a type is called in a refusal.
pub fn unsupported_type(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Float | Type::Float32 => Some("a float (`_f`)"),
        Type::Text(_) => Some("text"),
        Type::Collection(_) => Some("a collection (queue, set, or map)"),
        Type::Nullable(_) => Some("a nullable value (`_n`)"),
        Type::Connection(..) => Some("a task connection"),
        Type::Null => Some("`null`"),
        Type::Array(elem, _) if matches!(**elem, Type::Record(_)) => Some("an array of records"),
        Type::Array(elem, _) => unsupported_type(elem),
        Type::Wide(w) if *w > crate::types::Width::W128 => {
            Some("a whole number wider than 128 bits")
        }
        _ => None,
    }
}

impl<'a> Ctx<'a> {
    pub fn new(
        prog: &'a Program,
        top: u32,
        params: Vec<ParamIn>,
        options: &super::Options,
    ) -> Ctx<'a> {
        let n = prog.code.len() + 1;
        let mut labels = vec![false; n];
        let mut headers = vec![false; n];
        for (pc, op) in prog.code.iter().enumerate() {
            if let Some(t) = op.target() {
                labels[t as usize] = true;
                if t as usize <= pc {
                    headers[t as usize] = true;
                }
            }
        }
        Ctx {
            prog,
            g: Graph::new(),
            globals: Vec::new(),
            labels,
            headers,
            top,
            params,
            reg_kinds: HashMap::new(),
            reg_ids: BTreeMap::new(),
            reg_list: Vec::new(),
            writes: HashMap::new(),
            checks: Vec::new(),
            result_shape: Shape::None,
            options: options.clone(),
            mems: Vec::new(),
            mem_ids: BTreeMap::new(),
            result_mem: None,
            micros: BTreeMap::new(),
            micro_kinds: HashMap::new(),
            unroll: {
                let mut u = vec![false; n];
                for l in &prog.loops {
                    if options
                        .unroll
                        .iter()
                        .any(|w| w == "all" || *w == l.name.norm)
                    {
                        u[l.restart as usize] = true;
                        u[l.top as usize] = true;
                    }
                }
                u
            },
            passes: 0,
            unroll_counts: BTreeMap::new(),
            serial: Vec::new(),
            bad: None,
            conns: Vec::new(),
            first_input: 0,
            tasks: false,
            event_ports: Vec::new(),
            extra_inputs: Vec::new(),
        }
    }

    /// Makes this the machine of a task's step: `conns` are the system's
    /// connections, and the step's own inputs are numbered from
    /// `first_input`.
    pub fn for_step(&mut self, conns: Vec<ConnIn>, first_input: u32) {
        self.conns = conns;
        self.first_input = first_input;
        self.tasks = true;
    }

    /// An input the step reads besides its parameters, by name.
    fn extra_input(&mut self, name: &str, kind: Kind) -> N {
        let k = match self.extra_inputs.iter().position(|(n, _)| n == name) {
            Some(k) => k,
            None => {
                self.extra_inputs.push((name.to_string(), kind));
                self.extra_inputs.len() - 1
            }
        };
        self.g.input(self.first_input + k as u32, kind)
    }

    /// A publication (the last of a cycle wins) or a send (each its own
    /// slot, in order) on the path.
    fn event(&mut self, st: &mut St, conn: u32, send: bool, v: N) {
        let kind = self.conns[conn as usize].kind;
        self.event_leaf(st, conn, send, v, kind, 0, 1);
    }

    /// An event of field `leaf` of `leaves` (a record item sent, a field
    /// at a time, each in the slot its first field took).
    #[allow(clippy::too_many_arguments)]
    fn event_leaf(
        &mut self,
        st: &mut St,
        conn: u32,
        send: bool,
        v: N,
        kind: Kind,
        leaf: u32,
        leaves: u32,
    ) {
        let data = self.g.narrow(v, kind);
        let slot = if send {
            st.events
                .iter()
                .filter(|e| {
                    let p = &self.event_ports[e.port as usize];
                    p.conn == conn && p.send && p.leaf == leaf
                })
                .count() as u32
        } else {
            0
        };
        let want = EventPort {
            conn,
            send,
            slot,
            kind,
            leaf,
            leaves,
        };
        let port = match self.event_ports.iter().position(|p| *p == want) {
            Some(p) => p as u32,
            None => {
                self.event_ports.push(want);
                self.event_ports.len() as u32 - 1
            }
        };
        let en = self.g.flag(true);
        if let Some(e) = st.events.iter_mut().find(|e| e.port == port) {
            e.en = en;
            e.data = data;
            return;
        }
        st.events.push(Ev { port, en, data });
    }

    /// A task built-in in a step: `latest`, `release_time`, `publish` and
    /// `send`. Gives the value, if the built-in gives one.
    fn task_builtin(
        &mut self,
        st: &mut St,
        name: &str,
        args: &[Val],
        pc: u32,
    ) -> Result<Option<Val>, Refusal> {
        let conn = |a: Option<&Val>| match a {
            Some(Val::Conn(c)) => Some(*c),
            _ => None,
        };
        match name {
            "latest" => {
                let Some(c) = conn(args.first()) else {
                    return Err(self.unsupported_op(pc, "`latest` of this value"));
                };
                if let Some((rt, fs)) = self.conns[c as usize].fields.clone() {
                    let mut vals = Vec::new();
                    for f in fs {
                        let ci = &self.conns[f as usize];
                        let (n, k) = (ci.name.clone(), ci.kind);
                        vals.push(Val::S(self.extra_input(&n, k)));
                    }
                    return Ok(Some(Val::Rec(rt, Rc::new(vals))));
                }
                let ci = &self.conns[c as usize];
                let (n, k) = (ci.name.clone(), ci.kind);
                Ok(Some(Val::S(self.extra_input(&n, k))))
            }
            "release_time" => {
                let k = Kind::Num(0, i128::from(i64::MAX));
                Ok(Some(Val::S(self.extra_input("release_time", k))))
            }
            "publish" | "send" => {
                // A record item: each field sent in its own port.
                if let (Some(c), Some(Val::Rec(_, vals)), true) =
                    (conn(args.first()), args.get(1), name == "send")
                {
                    if let Some(kinds) = self.conns[c as usize].item.clone() {
                        let vals = vals.clone();
                        if kinds.len() == vals.len() {
                            let n = kinds.len() as u32;
                            for (j, (k, v)) in kinds.iter().zip(vals.iter()).enumerate() {
                                let Val::S(v) = v else {
                                    return Err(self.unsupported_op(pc, "`send` of this value"));
                                };
                                self.event_leaf(st, c, true, *v, *k, j as u32, n);
                            }
                            return Ok(None);
                        }
                    }
                }
                // A record shared value: each field published to its own.
                if let (Some(c), Some(Val::Rec(_, vals))) = (conn(args.first()), args.get(1)) {
                    if let (Some((_, fs)), false) =
                        (self.conns[c as usize].fields.clone(), name == "send")
                    {
                        let vals = vals.clone();
                        if fs.len() == vals.len() {
                            for (f, v) in fs.iter().zip(vals.iter()) {
                                let Val::S(v) = v else {
                                    return Err(self.unsupported_op(pc, "`publish` of this value"));
                                };
                                self.event(st, *f, false, *v);
                            }
                            return Ok(None);
                        }
                    }
                }
                let (Some(c), Some(Val::S(v))) = (conn(args.first()), args.get(1)) else {
                    return Err(self.unsupported_op(pc, &format!("`{name}` of this value")));
                };
                self.event(st, c, name == "send", *v);
                Ok(None)
            }
            _ => Err(self.refuse(
                pc,
                "L1201",
                format!("the built-in `{name}` is not supported on the FPGA target"),
            )),
        }
    }

    fn refuse(&self, pc: u32, code: &'static str, message: String) -> Refusal {
        Refusal {
            code,
            span: span_of(self.prog, pc),
            message,
        }
    }

    /// Whether the check of this kind at `pc` is kept (a proven build, or
    /// one whose ranges prove it, has none).
    fn kept(&self, pc: u32, kind: CheckKind) -> bool {
        self.prog
            .sites
            .iter()
            .any(|s| s.at == pc && s.kind == kind && s.decision == Decision::Kept)
    }

    fn fault(&mut self, out: &mut SegOut, st: &St, failed: N, pc: u32, what: &str) {
        let c = self.g.and(st.cond, failed);
        if self.g.konst(c) == Some(0) {
            return;
        }
        let s = span_of(self.prog, pc);
        let note = format!("{what} at line {}", s.line);
        if !self.checks.contains(&note) {
            self.checks.push(note);
        }
        out.faults.push(c);
    }

    fn value(&mut self, v: &Value, pc: u32) -> Result<Val, Refusal> {
        Ok(match v {
            Value::Int(n) => Val::S(self.g.num(i128::from(*n))),
            Value::Wide(n) => Val::S(self.g.num(*n)),
            Value::Bool(b) => Val::S(self.g.flag(*b)),
            Value::Char(c) => Val::S(self.g.num(i128::from(*c))),
            Value::Bits { value, .. } => Val::S(self.g.num(i128::from(*value))),
            Value::Choice { index, .. } => Val::S(self.g.num(i128::from(*index))),
            Value::Record(rv) => {
                let r = self.record_type(&rv.info.name, pc)?;
                let mut fs = Vec::new();
                for f in &rv.fields {
                    fs.push(self.value(f, pc)?);
                }
                Val::Rec(r, Rc::new(fs))
            }
            Value::Array(items) => {
                let mut elems = Vec::new();
                let mut inner: Option<Vec<usize>> = None;
                for item in items.iter() {
                    match self.value(item, pc)? {
                        Val::S(n) => elems.push(n),
                        Val::Arr(e, d) => {
                            elems.extend(e.iter());
                            inner = Some(d.to_vec());
                        }
                        Val::Undef
                        | Val::Rec(..)
                        | Val::Mem(_)
                        | Val::Pending(_)
                        | Val::Conn(_) => return Err(self.unsupported_value(pc)),
                    }
                }
                let mut dims = vec![items.len()];
                dims.extend(inner.unwrap_or_default());
                Val::Arr(Rc::new(elems), Rc::new(dims))
            }
            _ => return Err(self.unsupported_value(pc)),
        })
    }

    fn unsupported_value(&self, pc: u32) -> Refusal {
        self.refuse(
            pc,
            "L1200",
            format!(
                "a constant of type {} is not supported on the FPGA target yet",
                crate::ir::type_text(self.prog.ty(pc))
            ),
        )
    }

    /// Runs the module-level initialization: the globals are constants.
    pub fn init_globals(&mut self) -> Result<(), Refusal> {
        let prog = self.prog;
        self.globals = vec![Val::Undef; prog.globals as usize];
        let mut stack: Vec<Val> = Vec::new();
        let mut pc = prog.init_entry;
        // The checks of constants are the compiler's: a constant out of
        // range is an error before the program runs.
        let cond = self.g.flag(true);
        let dummy = St {
            cond,
            frames: Vec::new(),
            writes: Vec::new(),
            sets: Vec::new(),
            events: Vec::new(),
        };
        let mut out = SegOut::default();
        while pc < prog.init_end {
            // A global the function never reads need not be one the FPGA
            // target can hold: anything it can't is left undefined, and
            // refused only where it is read.
            match &prog.code[pc as usize] {
                Op::Return => break,
                Op::Const(id) => {
                    let v = self.value(&prog.consts[*id as usize], pc);
                    stack.push(v.unwrap_or(Val::Undef));
                }
                Op::Binary(bop) => {
                    let b = stack.pop().unwrap_or(Val::Undef);
                    let a = stack.pop().unwrap_or(Val::Undef);
                    let v = self.binary(&dummy, *bop, a, b, pc, &mut out);
                    stack.push(v.unwrap_or(Val::Undef));
                }
                Op::Negate => {
                    let v = match stack.pop() {
                        Some(Val::S(n)) => Val::S(self.g.neg(n)),
                        _ => Val::Undef,
                    };
                    stack.push(v);
                }
                Op::CallBuiltin(b, argc) => {
                    let mut args = Vec::new();
                    for _ in 0..*argc {
                        args.push(stack.pop().unwrap_or(Val::Undef));
                    }
                    args.reverse();
                    let v = self.builtin(&dummy, *b, &args, pc, &mut out);
                    stack.push(v.unwrap_or(Val::Undef));
                }
                Op::MakeList(n) => {
                    let mut items = Vec::new();
                    for _ in 0..*n {
                        items.push(stack.pop().unwrap_or(Val::Undef));
                    }
                    items.reverse();
                    let mut elems = Vec::new();
                    let mut inner: Option<Vec<usize>> = None;
                    let mut ok = true;
                    for it in items {
                        match it {
                            Val::S(x) => elems.push(x),
                            Val::Arr(e, d) => {
                                elems.extend(e.iter());
                                inner = Some(d.to_vec());
                            }
                            Val::Undef
                            | Val::Rec(..)
                            | Val::Mem(_)
                            | Val::Pending(_)
                            | Val::Conn(_) => ok = false,
                        }
                    }
                    let mut dims = vec![*n as usize];
                    dims.extend(inner.unwrap_or_default());
                    stack.push(if ok {
                        Val::Arr(Rc::new(elems), Rc::new(dims))
                    } else {
                        Val::Undef
                    });
                }
                Op::Fit(info) => {
                    let v = stack.pop().unwrap_or(Val::Undef);
                    for _ in 0..info.sizes {
                        stack.pop();
                    }
                    stack.push(if info.as_text { Val::Undef } else { v });
                }
                Op::Declare(Slot::Global(g), info) => {
                    let v = stack.pop().unwrap_or(Val::Undef);
                    for _ in 0..info.sizes {
                        stack.pop();
                    }
                    self.globals[*g as usize] = v;
                }
                Op::Store(Slot::Global(g)) | Op::Set(Slot::Global(g)) => {
                    self.globals[*g as usize] = stack.pop().unwrap_or(Val::Undef);
                }
                Op::Load(Slot::Global(g)) => stack.push(self.globals[*g as usize].clone()),
                Op::MakeRecord(record, layout) => {
                    let info = &prog.records[*record as usize];
                    let lay = &prog.layouts[*layout as usize];
                    let mut vals = Vec::new();
                    for _ in 0..lay.len() {
                        vals.push(stack.pop().unwrap_or(Val::Undef));
                    }
                    vals.reverse();
                    let mut fields = vec![Val::Undef; info.fields.len()];
                    for (k, v) in lay.iter().zip(vals) {
                        fields[*k] = v;
                    }
                    stack.push(match self.record_type(&info.name, pc) {
                        Ok(r) if !fields.contains(&Val::Undef) => Val::Rec(r, Rc::new(fields)),
                        _ => Val::Undef,
                    });
                }
                op if op.is_probe() => {}
                // Anything else computed at module level is left
                // undefined: the function is refused if it reads it.
                _ => {
                    let (pops, pushes) = prog.effect(pc);
                    for _ in 0..pops {
                        stack.pop();
                    }
                    if pushes {
                        stack.push(Val::Undef);
                    }
                }
            }
            pc += 1;
        }
        self.checks.clear();
        Ok(())
    }

    fn scalar(&self, v: &Val, pc: u32) -> Result<N, Refusal> {
        match v {
            Val::S(n) => Ok(*n),
            _ => Err(self.refuse(
                pc,
                "L1201",
                "this value is not supported on the FPGA target yet: a single value was expected"
                    .to_string(),
            )),
        }
    }

    fn pop_s(&self, st: &mut St, pc: u32) -> Result<N, Refusal> {
        let v = st.pop();
        self.scalar(&v, pc)
    }

    /// The declared range of a slot, as a kind.
    fn slot_kind(&self, func: u32, slot: Slot) -> Option<Kind> {
        let info = match slot {
            Slot::Local(k) => self.prog.funcs[func as usize].locals.get(k as usize)?,
            Slot::Global(k) => self.prog.global_names.get(k as usize)?,
        };
        let (lo, hi) = info.range?;
        Some(Kind::Num(lo, hi))
    }

    fn narrow_val(&mut self, v: Val, kind: Option<Kind>) -> Val {
        let Some(kind) = kind else {
            return v;
        };
        match v {
            Val::S(n) if matches!(self.g.kind(n), Kind::Num(..)) => Val::S(self.g.narrow(n, kind)),
            Val::Arr(e, d) if e.first().is_some_and(|n| self.g.kind(*n) != Kind::Flag) => {
                let e = e.iter().map(|n| self.g.narrow(*n, kind)).collect();
                Val::Arr(Rc::new(e), d)
            }
            v => v,
        }
    }

    /// A record type's number in `Program::record_types`, by its name.
    fn record_type(&self, name: &str, pc: u32) -> Result<u32, Refusal> {
        let norm = name.to_ascii_lowercase();
        self.prog
            .record_types
            .iter()
            .position(|r| r.name.norm == norm)
            .map(|k| k as u32)
            .ok_or_else(|| self.unsupported_op(pc, "this record"))
    }

    /// The position of field `f` in record type `r`.
    fn field_pos(&self, r: u32, f: &str, at: Option<u32>, pc: u32) -> Result<usize, Refusal> {
        if let Some(k) = at {
            return Ok(k as usize);
        }
        let norm = f.to_ascii_lowercase();
        self.prog.record_types[r as usize]
            .fields
            .iter()
            .position(|(n, _)| n.norm == norm)
            .ok_or_else(|| self.unsupported_op(pc, "this field"))
    }

    /// The value at a path (fields and full indices) inside `v`.
    #[allow(clippy::too_many_arguments)]
    fn path_get(
        &mut self,
        st: &St,
        mut v: Val,
        steps: &[crate::ir::PStep],
        idx: &[N],
        pc: u32,
        out: &mut SegOut,
    ) -> Result<Val, Refusal> {
        let mut k = 0;
        for s in steps {
            match s {
                crate::ir::PStep::Index(n) => {
                    let Val::Arr(e, d) = v else {
                        return Err(self.unsupported_op(pc, "this index"));
                    };
                    let at = self.position(st, &d, &idx[k..k + n], pc, out)?;
                    v = Val::S(self.select(&e, at));
                    k += n;
                }
                crate::ir::PStep::Field(f, at) => {
                    let Val::Rec(r, fs) = v else {
                        return Err(self.unsupported_op(pc, "this field"));
                    };
                    let p = self.field_pos(r, f, *at, pc)?;
                    v = fs[p].clone();
                }
            }
        }
        Ok(v)
    }

    /// `base` with the value at a path replaced by `new`.
    #[allow(clippy::too_many_arguments)]
    fn path_set(
        &mut self,
        st: &St,
        base: Val,
        steps: &[crate::ir::PStep],
        idx: &[N],
        new: Val,
        pc: u32,
        out: &mut SegOut,
    ) -> Result<Val, Refusal> {
        let Some((first, rest)) = steps.split_first() else {
            return Ok(new);
        };
        match first {
            crate::ir::PStep::Field(f, at) => {
                let Val::Rec(r, fs) = base else {
                    return Err(self.unsupported_op(pc, "this field"));
                };
                let p = self.field_pos(r, f, *at, pc)?;
                let inner = self.path_set(st, fs[p].clone(), rest, idx, new, pc, out)?;
                let mut fs = fs.to_vec();
                fs[p] = inner;
                Ok(Val::Rec(r, Rc::new(fs)))
            }
            crate::ir::PStep::Index(n) => {
                let (Val::Arr(e, d), true, Val::S(v)) = (base, rest.is_empty(), new) else {
                    return Err(self.unsupported_op(pc, "storing into part of this array"));
                };
                let at = self.position(st, &d, &idx[..*n], pc, out)?;
                let mut e = e.to_vec();
                for (k, x) in e.iter_mut().enumerate() {
                    let kn = self.g.num(k as i128);
                    let c = self.g.cmp(Cmp::Eq, at, kn);
                    *x = self.g.mux(c, v, *x);
                }
                Ok(Val::Arr(Rc::new(e), d))
            }
        }
    }

    /// Merges the states of every path into one place.
    fn merge(&mut self, mut sts: Vec<St>) -> St {
        if sts.len() == 1 {
            return sts.pop().unwrap();
        }
        let conds: Vec<N> = sts.iter().map(|s| s.cond).collect();
        let mut cond = conds[0];
        for c in &conds[1..] {
            cond = self.g.or(cond, *c);
        }
        let mut out = sts[0].clone();
        out.cond = cond;
        // Block RAM writes: enabled where a path wrote, the address and
        // data of the path that did.
        let mut mems: Vec<u32> = sts
            .iter()
            .flat_map(|s| s.writes.iter().map(|w| w.m))
            .collect();
        mems.sort();
        mems.dedup();
        out.writes.clear();
        for m in mems {
            let off = self.g.flag(false);
            let mut ens = Vec::new();
            let mut cs = Vec::new();
            let mut addrs = Vec::new();
            let mut datas = Vec::new();
            for s in &sts {
                match s.writes.iter().find(|w| w.m == m) {
                    Some(w) => {
                        ens.push(Val::S(w.en));
                        cs.push(s.cond);
                        addrs.push(Val::S(w.addr));
                        datas.push(Val::S(w.data));
                    }
                    None => ens.push(Val::S(off)),
                }
            }
            let (Val::S(en), Val::S(addr), Val::S(data)) = (
                self.merge_vals(&conds, &ens),
                self.merge_vals(&cs, &addrs),
                self.merge_vals(&cs, &datas),
            ) else {
                unreachable!()
            };
            out.writes.push(MemWrite { m, en, addr, data });
        }
        // Publications and sends: enabled where a path made one, the
        // value of the path that did.
        let mut ports: Vec<u32> = sts
            .iter()
            .flat_map(|s| s.events.iter().map(|e| e.port))
            .collect();
        ports.sort();
        ports.dedup();
        out.events.clear();
        for port in ports {
            let off = self.g.flag(false);
            let mut ens = Vec::new();
            let mut cs = Vec::new();
            let mut datas = Vec::new();
            for s in &sts {
                match s.events.iter().find(|e| e.port == port) {
                    Some(e) => {
                        ens.push(Val::S(e.en));
                        cs.push(s.cond);
                        datas.push(Val::S(e.data));
                    }
                    None => ens.push(Val::S(off)),
                }
            }
            let (Val::S(en), Val::S(data)) =
                (self.merge_vals(&conds, &ens), self.merge_vals(&cs, &datas))
            else {
                unreachable!()
            };
            out.events.push(Ev { port, en, data });
        }
        // Registers set on the way into an added state.
        let mut keys: Vec<RegKey> = sts
            .iter()
            .flat_map(|s| s.sets.iter().map(|(k, _)| k.clone()))
            .collect();
        keys.sort();
        keys.dedup();
        out.sets.clear();
        for k in keys {
            let mut cs = Vec::new();
            let mut vs = Vec::new();
            for s in &sts {
                if let Some((_, n)) = s.sets.iter().find(|(j, _)| *j == k) {
                    cs.push(s.cond);
                    vs.push(Val::S(*n));
                }
            }
            if let Val::S(n) = self.merge_vals(&cs, &vs) {
                out.sets.push((k, n));
            }
        }
        for d in 0..out.frames.len() {
            let nl = out.frames[d].locals.len();
            for j in 0..nl {
                let vals: Vec<Val> = sts.iter().map(|s| s.frames[d].locals[j].clone()).collect();
                out.frames[d].locals[j] = self.merge_vals(&conds, &vals);
            }
            let ns = sts.iter().map(|s| s.frames[d].stack.len()).min().unwrap();
            out.frames[d].stack.truncate(ns);
            for j in 0..ns {
                let vals: Vec<Val> = sts.iter().map(|s| s.frames[d].stack[j].clone()).collect();
                out.frames[d].stack[j] = self.merge_vals(&conds, &vals);
            }
        }
        out
    }

    fn merge_vals(&mut self, conds: &[N], vals: &[Val]) -> Val {
        let defined: Vec<(N, &Val)> = conds
            .iter()
            .zip(vals)
            .filter(|(_, v)| **v != Val::Undef)
            .map(|(c, v)| (*c, v))
            .collect();
        let Some((_, last)) = defined.last() else {
            return Val::Undef;
        };
        if defined.iter().all(|(_, v)| v == last) {
            return (*last).clone();
        }
        match last {
            Val::S(_) => {
                let mut acc = match last {
                    Val::S(n) => *n,
                    _ => unreachable!(),
                };
                for (c, v) in defined.iter().rev().skip(1) {
                    if let Val::S(n) = v {
                        acc = self.g.mux(*c, *n, acc);
                    }
                }
                Val::S(acc)
            }
            Val::Arr(e, dims) => {
                let mut acc: Vec<N> = e.to_vec();
                for (c, v) in defined.iter().rev().skip(1) {
                    if let Val::Arr(ve, _) = v {
                        for (k, a) in acc.iter_mut().enumerate() {
                            if let Some(x) = ve.get(k) {
                                *a = self.g.mux(*c, *x, *a);
                            }
                        }
                    }
                }
                Val::Arr(Rc::new(acc), dims.clone())
            }
            Val::Rec(r, fs) => {
                let mut merged = Vec::new();
                for j in 0..fs.len() {
                    let mut cs = Vec::new();
                    let mut vs = Vec::new();
                    for (c, v) in &defined {
                        if let Val::Rec(_, f) = v {
                            cs.push(*c);
                            vs.push(f[j].clone());
                        }
                    }
                    merged.push(self.merge_vals(&cs, &vs));
                }
                Val::Rec(*r, Rc::new(merged))
            }
            Val::Mem(_) | Val::Pending(_) => {
                if self.bad.is_none() {
                    self.bad = Some(Refusal {
                        code: "L1207",
                        span: Span::default(),
                        message: "two paths meet with different block RAM arrays in one place, which the FPGA target can't choose between".to_string(),
                    });
                }
                (*last).clone()
            }
            Val::Conn(_) => {
                if self.bad.is_none() {
                    self.bad = Some(Refusal {
                        code: "L1201",
                        span: Span::default(),
                        message: "two paths meet with different connections in one place, which the FPGA target can't choose between".to_string(),
                    });
                }
                (*last).clone()
            }
            Val::Undef => Val::Undef,
        }
    }

    /// The default interval of a register before the first round: the
    /// slot's declared range, or what its type holds.
    fn default_kind(&self, key: &RegKey, written: Option<Kind>) -> Kind {
        if let RegKey::Local { func, slot, .. } = key {
            let info = &self.prog.funcs[*func as usize].locals[*slot as usize];
            if let Some(k) = kind_of(self.prog, &info.ty, info.range) {
                return k;
            }
        }
        if let Some(k) = self.micro_kinds.get(key) {
            return *k;
        }
        match written {
            Some(Kind::Flag) => Kind::Flag,
            Some(Kind::Num(lo, hi)) => {
                Kind::Num(lo.min(i128::from(i64::MIN)), hi.max(i128::from(i64::MAX)))
            }
            None => Kind::Num(i128::from(i64::MIN), i128::from(i64::MAX)),
        }
    }

    fn reg(&mut self, key: RegKey, written: Option<Kind>) -> u32 {
        if let Some(id) = self.reg_ids.get(&key) {
            return *id;
        }
        // Before a round has seen it written, a register holds nothing
        // yet: 0, the bottom of the widths' ascent.
        let kind = match self.reg_kinds.get(&key) {
            Some(k) => *k,
            None => match self.default_kind(&key, written) {
                Kind::Flag => Kind::Flag,
                Kind::Num(..) => Kind::Num(0, 0),
            },
        };
        let id = self.reg_list.len() as u32;
        self.reg_ids.insert(key.clone(), id);
        self.reg_list.push((key, kind));
        id
    }

    fn reg_node(&mut self, id: u32) -> N {
        let kind = self.reg_list[id as usize].1;
        self.g.reg(id, kind)
    }

    /// The registers of a state's frames, by key, with each value.
    fn regs_of(&self, st: &St) -> Vec<(RegKey, Val)> {
        let mut out = Vec::new();
        let pcs = st.key();
        for (d, f) in st.frames.iter().enumerate() {
            let calls = pcs[..d].to_vec();
            for (j, v) in f.locals.iter().enumerate() {
                out.push((
                    RegKey::Local {
                        calls: calls.clone(),
                        func: f.func,
                        slot: j as u32,
                        elem: 0,
                    },
                    v.clone(),
                ));
            }
            for (j, v) in f.stack.iter().enumerate() {
                out.push((
                    RegKey::Stack {
                        at: pcs[..=d].to_vec(),
                        depth: j as u32,
                        elem: 0,
                    },
                    v.clone(),
                ));
            }
        }
        out
    }

    fn with_elem(key: &RegKey, e: u32) -> RegKey {
        let mut k = key.clone();
        match &mut k {
            RegKey::Local { elem, .. } | RegKey::Stack { elem, .. } => *elem = e,
            RegKey::Micro { .. } => {}
        }
        k
    }

    fn shape(&self, v: &Val) -> Shape {
        match v {
            Val::Undef => Shape::None,
            Val::S(n) => Shape::Scalar(self.g.kind(*n) == Kind::Flag),
            Val::Arr(e, d) => {
                if let Some(&first) = e.first() {
                    if let graph::Op::InElem(port, 0) = self.g.op(first) {
                        let loaded = e
                            .iter()
                            .enumerate()
                            .all(|(k, n)| self.g.op(*n) == graph::Op::InElem(port, k as u32));
                        if loaded {
                            return Shape::Loaded(port, self.g.kind(first), d.to_vec());
                        }
                    }
                }
                Shape::Arr(
                    d.to_vec(),
                    e.first().is_some_and(|n| self.g.kind(*n) == Kind::Flag),
                )
            }
            Val::Rec(r, fs) => Shape::Rec(*r, fs.iter().map(|f| self.shape(f)).collect()),
            Val::Mem(m) => Shape::Mem(*m),
            Val::Pending(m) => Shape::Pending(*m),
            Val::Conn(c) => Shape::Conn(*c),
        }
    }

    fn layout(&self, st: &St) -> Layout {
        Layout {
            frames: st
                .frames
                .iter()
                .map(|f| {
                    (
                        f.func,
                        f.pc,
                        f.locals.iter().map(|v| self.shape(v)).collect(),
                        f.stack.iter().map(|v| self.shape(v)).collect(),
                    )
                })
                .collect(),
        }
    }

    /// The state at the start of a cycle in a machine state: every slot
    /// read from its register.
    fn state_from_regs(&mut self, layout: &Layout) -> St {
        let mut frames = Vec::new();
        let pcs: Vec<u32> = layout.frames.iter().map(|f| f.1).collect();
        for (d, (func, pc, locals, stack)) in layout.frames.iter().enumerate() {
            let calls = pcs[..d].to_vec();
            let mut fl = Vec::new();
            for (j, s) in locals.iter().enumerate() {
                let key = RegKey::Local {
                    calls: calls.clone(),
                    func: *func,
                    slot: j as u32,
                    elem: 0,
                };
                fl.push(self.read_shape(&key, s));
            }
            let mut fs = Vec::new();
            for (j, s) in stack.iter().enumerate() {
                let key = RegKey::Stack {
                    at: pcs[..=d].to_vec(),
                    depth: j as u32,
                    elem: 0,
                };
                fs.push(self.read_shape(&key, s));
            }
            frames.push(Frame {
                func: *func,
                pc: *pc,
                locals: fl,
                stack: fs,
            });
        }
        let cond = self.g.flag(true);
        St {
            cond,
            frames,
            writes: Vec::new(),
            sets: Vec::new(),
            events: Vec::new(),
        }
    }

    fn read_shape(&mut self, key: &RegKey, s: &Shape) -> Val {
        let mut next = 0;
        self.read_leaves(key, s, &mut next)
    }

    /// A value of this shape read from its registers, the leaves numbered
    /// from `next` on.
    fn read_leaves(&mut self, key: &RegKey, s: &Shape, next: &mut u32) -> Val {
        let written = |flag: bool| if flag { Some(Kind::Flag) } else { None };
        match s {
            Shape::None => Val::Undef,
            Shape::Scalar(flag) => {
                let id = self.reg(Self::with_elem(key, *next), written(*flag));
                *next += 1;
                Val::S(self.reg_node(id))
            }
            Shape::Arr(dims, flag) => {
                let n: usize = dims.iter().product();
                let mut e = Vec::new();
                for _ in 0..n {
                    let id = self.reg(Self::with_elem(key, *next), written(*flag));
                    *next += 1;
                    e.push(self.reg_node(id));
                }
                Val::Arr(Rc::new(e), Rc::new(dims.clone()))
            }
            Shape::Rec(r, fs) => {
                let vals = fs.iter().map(|f| self.read_leaves(key, f, next)).collect();
                Val::Rec(*r, Rc::new(vals))
            }
            Shape::Loaded(port, kind, dims) => self.param_val(&ParamIn::Array {
                port: *port,
                kind: *kind,
                dims: dims.clone(),
                ram: false,
            }),
            Shape::Mem(m) => Val::Mem(*m),
            Shape::Pending(m) => {
                let kind = self.mems[*m as usize].kind;
                Val::S(self.g.mem_data(*m, kind))
            }
            Shape::Conn(c) => Val::Conn(*c),
        }
    }

    /// The machine for the top function.
    pub fn machine(&mut self) -> Result<Machine, Refusal> {
        // The registers' widths, by abstract interpretation over the
        // rounds: up from nothing, each round's widths the last's joined
        // with what it writes, a bound still growing after three rounds
        // widened to the slot's limit (its declared range, or what its
        // type holds), until nothing grows: then the widths hold every
        // value a register can take. Then down: each round's widths are
        // just what the last round writes, which still hold every value,
        // and are narrower where a loop's test cut a widened bound.
        let mut ascending = true;
        let mut descents = 0;
        let mut last: Option<Machine> = None;
        for round in 0..40 {
            if round == 39 && ascending {
                // Never settled: every register at its limit.
                let all: Vec<(RegKey, Kind)> = self.reg_list.clone();
                for (key, kind) in all {
                    let lim = self.default_kind(&key, Some(kind));
                    self.reg_kinds.insert(key, lim);
                }
                ascending = false;
                descents = 99;
            }
            self.g = Graph::new();
            self.reg_ids.clear();
            self.reg_list.clear();
            self.writes.clear();
            self.checks.clear();
            self.mems.clear();
            self.mem_ids.clear();
            self.result_mem = None;
            self.micros.clear();
            self.micro_kinds.clear();
            self.unroll_counts.clear();
            self.serial.clear();
            self.event_ports.clear();
            self.extra_inputs.clear();
            self.init_globals()?;
            let m = self.build()?;
            last = Some(m);
            let mut next: HashMap<RegKey, Kind> = self.reg_kinds.clone();
            for (key, kind) in &self.reg_list {
                let k = match (kind, self.writes.get(key)) {
                    (Kind::Flag, _) => Kind::Flag,
                    (k, None) => *k,
                    (Kind::Num(lo, hi), Some((wlo, whi))) => {
                        let Kind::Num(llo, lhi) = self.default_kind(key, Some(*kind)) else {
                            unreachable!()
                        };
                        let (mut nlo, mut nhi) = if ascending {
                            ((*lo).min(*wlo), (*hi).max(*whi))
                        } else {
                            (*wlo, *whi)
                        };
                        if ascending && round >= 3 {
                            if nlo < *lo {
                                nlo = llo;
                            }
                            if nhi > *hi {
                                nhi = lhi;
                            }
                        }
                        nlo = nlo.max(llo);
                        nhi = nhi.min(lhi);
                        if nlo > nhi {
                            (nlo, nhi) = (llo, lhi);
                        }
                        Kind::Num(nlo, nhi)
                    }
                };
                next.insert(key.clone(), k);
            }
            // A register first read this round was read at nothing: not
            // settled yet.
            let stable = self
                .reg_list
                .iter()
                .all(|(key, kind)| next.get(key) == Some(kind) && self.reg_kinds.contains_key(key));
            if ascending {
                self.reg_kinds = next;
                if stable {
                    ascending = false;
                }
                continue;
            }
            descents += 1;
            if stable || descents >= 3 {
                break;
            }
            self.reg_kinds = next;
        }
        Ok(last.unwrap())
    }

    fn build(&mut self) -> Result<Machine, Refusal> {
        let func = &self.prog.funcs[self.top as usize];
        let mut locals = vec![Val::Undef; func.slots as usize];
        for (k, p) in self.params.clone().iter().enumerate() {
            locals[k] = self.param_val(p);
        }
        let cond = self.g.flag(true);
        let start = St {
            cond,
            frames: vec![Frame {
                func: self.top,
                pc: func.entry,
                locals,
                stack: Vec::new(),
            }],
            writes: Vec::new(),
            sets: Vec::new(),
            events: Vec::new(),
        };
        let mut keys: Vec<Vec<u32>> = Vec::new();
        let mut layouts: Vec<Layout> = Vec::new();
        let out = self.segment(start)?;
        let entry = self.finish(out, &mut keys, &mut layouts)?;
        let mut states = Vec::new();
        let mut k = 0;
        while k < keys.len() {
            let layout = layouts[k].clone();
            let st = self.state_from_regs(&layout);
            let key = keys[k].clone();
            let out = if *key.last().unwrap() >= MICRO_DIVIDE {
                self.micro_segment(&key, st)?
            } else {
                self.segment(st)?
            };
            let seg = self.finish(out, &mut keys, &mut layouts)?;
            states.push((self.state_name(&keys[k]), seg));
            k += 1;
        }
        if let Some(r) = self.bad.take() {
            return Err(r);
        }
        let regs = self
            .reg_list
            .iter()
            .map(|(key, kind)| RegInfo {
                name: self.reg_name(key),
                kind: *kind,
            })
            .collect();
        Ok(Machine {
            graph: std::mem::take(&mut self.g),
            regs,
            entry,
            states,
            checks: self.checks.clone(),
            result_shape: self.result_shape.clone(),
            mems: self.mems.clone(),
            result_mem: self.result_mem,
            unrolled: self
                .unroll_counts
                .iter()
                .map(|(name, n)| format!("`{name}`, {n} passes"))
                .collect(),
            serial: self.serial.clone(),
            events: self.event_ports.clone(),
            extra_inputs: self.extra_inputs.clone(),
        })
    }

    /// One cycle of an added state: a block RAM's fill, or a step of a
    /// division.
    fn micro_segment(&mut self, key: &[u32], st: St) -> Result<SegOut, Refusal> {
        let mut out = SegOut::default();
        let cont: Vec<u32> = key[..key.len() - 1].to_vec();
        let micro = self.micros.get(key).cloned();
        let reg = |which: u32| RegKey::Micro {
            key: key.to_vec(),
            which,
        };
        match micro {
            Some(Micro::Fill { m, value }) => {
                let n = self.mems[m as usize].len() as i128;
                let cid = self.reg(reg(0), None);
                let count = self.reg_node(cid);
                let data = match value {
                    Some(v) => self.g.num(v),
                    None => {
                        let vid = self.reg(reg(1), None);
                        self.reg_node(vid)
                    }
                };
                let last = self.g.num(n - 1);
                let done = self.g.cmp(Cmp::Eq, count, last);
                let addr = self.g.narrow(count, Kind::Num(0, n - 1));
                let one = self.g.num(1);
                let next = self.g.add(count, one);
                let next = self.g.narrow(next, Kind::Num(0, n - 1));
                let on = self.g.flag(true);
                let write = MemWrite {
                    m,
                    en: on,
                    addr,
                    data,
                };
                let mut stay = st.clone();
                stay.cond = self.g.not(done);
                stay.writes.push(write.clone());
                stay.sets.push((reg(0), next));
                if value.is_none() {
                    stay.sets.push((reg(1), data));
                }
                out.trans.push((stay.cond, key.to_vec(), stay));
                let mut go = st;
                go.cond = done;
                go.writes.push(write);
                out.trans.push((done, cont, go));
            }
            Some(Micro::Divide {
                op,
                bits,
                result,
                a,
                b,
            }) => {
                self.divide_step(key, st, op, bits, result, a, b, &mut out);
            }
            None => {
                return Err(Refusal {
                    code: "L1201",
                    span: Span::default(),
                    message: "an added state the FPGA target lost".to_string(),
                })
            }
        }
        Ok(out)
    }

    /// The memory for a local array, by its place, made the first time.
    fn local_mem(&mut self, st: &St, slot: u32, kind: Kind, dims: &[usize]) -> u32 {
        let pcs = st.key();
        let calls = pcs[..pcs.len() - 1].to_vec();
        let func = st.frames.last().unwrap().func;
        let place = (calls.clone(), func, slot);
        if let Some(m) = self.mem_ids.get(&place) {
            return *m;
        }
        let info = &self.prog.funcs[func as usize].locals[slot as usize];
        let mut name = String::from("ram_");
        for c in &calls {
            name.push_str(&format!("call{c}_"));
        }
        name.extend(
            info.name
                .text
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }),
        );
        self.mems.push(MemInfo {
            name,
            kind,
            dims: dims.to_vec(),
            param: None,
        });
        let m = self.mems.len() as u32 - 1;
        self.mem_ids.insert(place, m);
        m
    }

    /// Whether a path has a write to memory `m` this cycle already.
    fn writes_to(&self, st: &St, m: u32) -> bool {
        st.writes
            .iter()
            .any(|w| w.m == m && self.g.konst(w.en) != Some(0))
    }

    /// A block RAM read: the address goes out this cycle and the path
    /// stops; the next cycle starts at the next instruction, with the
    /// value read in the stack (`to` is `None`) or in a local slot. A
    /// read after a write to the same memory in the same cycle waits a
    /// cycle, so it sees the write: the indices go back on the stack and
    /// the next cycle starts at this instruction again.
    #[allow(clippy::too_many_arguments)]
    fn mem_read(
        &mut self,
        mut st: St,
        m: u32,
        idx: &[N],
        to: Option<u32>,
        pc: u32,
        out: &mut SegOut,
    ) -> Result<(), Refusal> {
        if self.writes_to(&st, m) {
            for i in idx {
                st.push(Val::S(*i));
            }
            let key = st.key();
            out.trans.push((st.cond, key, st));
            return Ok(());
        }
        let dims = self.mems[m as usize].dims.clone();
        let at = self.position(&st, &dims, idx, pc, out)?;
        out.reads.push((st.cond, m, at));
        match to {
            None => st.push(Val::Pending(m)),
            Some(slot) => st.top().locals[slot as usize] = Val::Pending(m),
        }
        st.top().pc = pc + 1;
        let key = st.key();
        out.trans.push((st.cond, key, st));
        Ok(())
    }

    /// A local array of `Options::ram_from` elements or more becomes a
    /// block RAM where it is declared: filled with its starting value,
    /// one element a cycle, in a state of its own. Gives whether it did.
    fn declare_mem(
        &mut self,
        st: &mut St,
        slot: Slot,
        v: &Val,
        pc: u32,
        out: &mut SegOut,
    ) -> Result<bool, Refusal> {
        let (Slot::Local(s), Val::Arr(e, dims)) = (slot, v) else {
            return Ok(false);
        };
        let from = self.options.ram_from;
        if from == 0 || e.len() < from {
            return Ok(false);
        }
        let first = e[0];
        if e.iter().any(|x| *x != first) {
            return Err(self.refuse(
                pc,
                "L1207",
                format!(
                    "this array of {} elements is a block RAM on the FPGA target, which starts from a fill such as `{{ all := 0 }}`, not a list or a copy",
                    e.len()
                ),
            ));
        }
        if self.g.kind(first) == Kind::Flag {
            return Ok(false);
        }
        let func = st.frames.last().unwrap().func;
        let info = &self.prog.funcs[func as usize].locals[s as usize];
        let kind = kind_of(self.prog, &info.ty, info.range).unwrap_or(self.g.kind(first));
        let m = self.local_mem(st, s, kind, dims);
        let mut go = st.clone();
        go.top().locals[s as usize] = Val::Mem(m);
        go.top().pc = pc + 1;
        let mut key = go.key();
        key.push(MICRO_FILL);
        let value = self.g.konst(first);
        self.micros.insert(key.clone(), Micro::Fill { m, value });
        let n = e.len() as i128;
        let count = RegKey::Micro {
            key: key.clone(),
            which: 0,
        };
        self.micro_kinds.insert(count.clone(), Kind::Num(0, n - 1));
        let zero = self.g.num(0);
        go.sets.push((count, zero));
        if value.is_none() {
            let vkey = RegKey::Micro {
                key: key.clone(),
                which: 1,
            };
            self.micro_kinds.insert(vkey.clone(), kind);
            let first = self.g.narrow(first, kind);
            go.sets.push((vkey, first));
        }
        out.trans.push((go.cond, key, go));
        Ok(true)
    }

    /// A parameter's value at the entry: input ports, and the elements of
    /// a loaded array.
    fn param_val(&mut self, p: &ParamIn) -> Val {
        match p {
            ParamIn::Scalar(k, kind) => Val::S(self.g.input(*k, *kind)),
            ParamIn::Conn(c) => Val::Conn(*c),
            ParamIn::Record(r, fields) => {
                let fs = fields.iter().map(|f| self.param_val(f)).collect();
                Val::Rec(*r, Rc::new(fs))
            }
            ParamIn::Array {
                port,
                kind,
                dims,
                ram: true,
            } => {
                self.mems.push(MemInfo {
                    name: format!("ram_param{port}"),
                    kind: *kind,
                    dims: dims.clone(),
                    param: Some(*port),
                });
                Val::Mem(self.mems.len() as u32 - 1)
            }
            ParamIn::Array {
                port, kind, dims, ..
            } => {
                let n: usize = dims.iter().product();
                let e = (0..n)
                    .map(|k| self.g.in_elem(*port, k as u32, *kind))
                    .collect();
                Val::Arr(Rc::new(e), Rc::new(dims.clone()))
            }
        }
    }

    fn state_name(&self, key: &[u32]) -> String {
        let (key, what) = match key.last() {
            Some(&MICRO_FILL) => (&key[..key.len() - 1], "_FILL"),
            Some(&MICRO_DIVIDE) => (&key[..key.len() - 1], "_DIVIDE"),
            _ => (key, ""),
        };
        let pc = *key.last().unwrap();
        let s = span_of(self.prog, pc);
        let mut name = String::from("STATE");
        for c in &key[..key.len() - 1] {
            name.push_str(&format!("_CALL{c}"));
        }
        name.push_str(&format!("_LINE{}_AT{pc}{what}", s.line));
        name
    }

    fn reg_name(&self, key: &RegKey) -> String {
        match key {
            RegKey::Local {
                calls,
                func,
                slot,
                elem,
            } => {
                let info = &self.prog.funcs[*func as usize].locals[*slot as usize];
                let mut base: String = info
                    .name
                    .text
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect();
                if base.is_empty() || base.starts_with(|c: char| c.is_ascii_digit()) {
                    base = format!("slot{slot}");
                }
                let mut name = String::from("reg_");
                for c in calls {
                    name.push_str(&format!("call{c}_"));
                }
                name.push_str(&base);
                if matches!(info.ty, Type::Array(..) | Type::Record(_)) {
                    name.push_str(&format!("_e{elem}"));
                }
                name
            }
            RegKey::Stack { at, depth, elem } => {
                let mut name = String::from("reg_stack");
                for c in at {
                    name.push_str(&format!("_{c}"));
                }
                name.push_str(&format!("_d{depth}_e{elem}"));
                name
            }
            RegKey::Micro { key, which } => {
                let mut name = String::from(match key.last() {
                    Some(&MICRO_FILL) => "reg_fill",
                    _ => "reg_divide",
                });
                for c in &key[..key.len() - 1] {
                    name.push_str(&format!("_{c}"));
                }
                name.push_str(&format!("_r{which}"));
                name
            }
        }
    }

    /// The segment's outputs, with a number for each next state.
    fn finish(
        &mut self,
        out: SegOut,
        keys: &mut Vec<Vec<u32>>,
        layouts: &mut Vec<Layout>,
    ) -> Result<Seg, Refusal> {
        let mut fault = self.g.flag(false);
        for f in &out.faults {
            fault = self.g.or(fault, *f);
        }
        let mut done = self.g.flag(false);
        for (c, _, _, _) in &out.rets {
            done = self.g.or(done, *c);
        }
        let mut result = Vec::new();
        if !out.rets.is_empty() {
            let conds: Vec<N> = out.rets.iter().map(|(c, _, _, _)| *c).collect();
            let vals: Vec<Val> = out.rets.iter().map(|(_, v, _, _)| v.clone()).collect();
            let merged = self.merge_vals(&conds, &vals);
            self.result_shape = self.shape(&merged);
            if let Val::Mem(m) = merged {
                self.result_mem = Some(m);
            }
            leaves(&merged, &mut result);
        }
        // Block RAM reads: one address a memory, the paths' own.
        let mut read_cands: BTreeMap<u32, Vec<(N, N)>> = BTreeMap::new();
        for (c, m, a) in &out.reads {
            read_cands.entry(*m).or_default().push((*c, *a));
        }
        let mut reads = Vec::new();
        for (m, cs) in read_cands {
            let mut acc = cs.last().unwrap().1;
            for (c, a) in cs.iter().rev().skip(1) {
                acc = self.g.mux(*c, *a, acc);
            }
            reads.push((m, acc));
        }
        // Block RAM writes, from every path that leaves the cycle.
        let mut write_cands: BTreeMap<u32, Vec<(N, N, N)>> = BTreeMap::new();
        let mut event_cands: BTreeMap<u32, Vec<(N, N)>> = BTreeMap::new();
        for (c, _, ws, evs) in &out.rets {
            for w in ws {
                let en = self.g.and(*c, w.en);
                write_cands
                    .entry(w.m)
                    .or_default()
                    .push((en, w.addr, w.data));
            }
            for e in evs {
                let en = self.g.and(*c, e.en);
                event_cands.entry(e.port).or_default().push((en, e.data));
            }
        }
        // Group the transitions by where they go.
        let mut by_key: BTreeMap<Vec<u32>, Vec<St>> = BTreeMap::new();
        for (_, key, st) in out.trans {
            by_key.entry(key).or_default().push(st);
        }
        let mut next = Vec::new();
        let mut cands: BTreeMap<u32, Vec<(N, N)>> = BTreeMap::new();
        for (key, sts) in by_key {
            let st = self.merge(sts);
            let idx = match keys.iter().position(|k| *k == key) {
                Some(i) => i,
                None => {
                    keys.push(key.clone());
                    layouts.push(self.layout(&st));
                    keys.len() - 1
                }
            };
            next.push((st.cond, idx));
            for w in &st.writes {
                let en = self.g.and(st.cond, w.en);
                write_cands
                    .entry(w.m)
                    .or_default()
                    .push((en, w.addr, w.data));
            }
            for e in &st.events {
                let en = self.g.and(st.cond, e.en);
                event_cands.entry(e.port).or_default().push((en, e.data));
            }
            for (rk, n) in &st.sets {
                let id = self.reg(rk.clone(), Some(self.g.kind(*n)));
                self.note_write(rk, *n);
                cands.entry(id).or_default().push((st.cond, *n));
            }
            for (rk, v) in self.regs_of(&st) {
                if let Shape::Loaded(..) | Shape::Mem(_) | Shape::Pending(_) = self.shape(&v) {
                    continue;
                }
                let mut ls = Vec::new();
                leaves(&v, &mut ls);
                for (k, n) in ls.iter().enumerate() {
                    let ek = Self::with_elem(&rk, k as u32);
                    let id = self.reg(ek.clone(), Some(self.g.kind(*n)));
                    self.note_write(&ek, *n);
                    cands.entry(id).or_default().push((st.cond, *n));
                }
            }
        }
        // Each register's next value; when the machine stops, any value
        // will do, so the last candidate needs no condition.
        let mut updates = Vec::new();
        for (id, cs) in cands {
            let mut acc = cs.last().unwrap().1;
            for (c, n) in cs.iter().rev().skip(1) {
                acc = self.g.mux(*c, *n, acc);
            }
            let kind = self.reg_list[id as usize].1;
            if kind == Kind::Flag {
                updates.push((id, acc));
            } else {
                updates.push((id, self.g.narrow(acc, kind)));
            }
        }
        let mut mem_writes = Vec::new();
        for (m, cs) in write_cands {
            let mut we = self.g.flag(false);
            for (en, _, _) in &cs {
                we = self.g.or(we, *en);
            }
            let (_, mut addr, mut data) = *cs.last().unwrap();
            for (en, a, d) in cs.iter().rev().skip(1) {
                addr = self.g.mux(*en, *a, addr);
                data = self.g.mux(*en, *d, data);
            }
            let kind = self.mems[m as usize].kind;
            let data = self.g.narrow(data, kind);
            mem_writes.push((m, we, addr, data));
        }
        let mut events = Vec::new();
        for (port, cs) in event_cands {
            let mut en = self.g.flag(false);
            for (e, _) in &cs {
                en = self.g.or(en, *e);
            }
            let (_, mut data) = *cs.last().unwrap();
            for (e, d) in cs.iter().rev().skip(1) {
                data = self.g.mux(*e, *d, data);
            }
            let kind = self.event_ports[port as usize].kind;
            let data = self.g.narrow(data, kind);
            events.push((port, en, data));
        }
        Ok(Seg {
            next,
            updates,
            done,
            result,
            fault,
            reads,
            mem_writes,
            events,
        })
    }

    fn note_write(&mut self, key: &RegKey, n: N) {
        let (lo, hi) = self.g.bounds(n);
        let e = self.writes.entry(key.clone()).or_insert((lo, hi));
        e.0 = e.0.min(lo);
        e.1 = e.1.max(hi);
    }

    /// Runs one clock cycle's worth of the program from a state.
    fn segment(&mut self, start: St) -> Result<SegOut, Refusal> {
        let mut out = SegOut::default();
        let mut work: BTreeMap<Vec<u32>, Vec<St>> = BTreeMap::new();
        work.insert(start.key(), vec![start]);
        let mut first = true;
        self.passes = 0;
        while let Some((key, sts)) = work.pop_first() {
            let st = self.merge(sts);
            if self.g.konst(st.cond) == Some(0) {
                continue;
            }
            let at = *key.last().unwrap() as usize;
            if !first && self.headers[at] && !self.unroll[at] {
                out.trans.push((st.cond, key, st));
                continue;
            }
            first = false;
            self.run(st, &mut out, &mut work)?;
        }
        Ok(out)
    }

    fn goto(
        &mut self,
        mut st: St,
        target: u32,
        out: &mut SegOut,
        work: &mut BTreeMap<Vec<u32>, Vec<St>>,
    ) {
        if self.g.konst(st.cond) == Some(0) {
            return;
        }
        let from = st.top().pc;
        st.top().pc = target;
        if target <= from && !self.unroll[target as usize] {
            // A loop's jump back: the next clock cycle starts there.
            out.trans.push((st.cond, st.key(), st));
        } else {
            if target <= from {
                // An unrolled loop's jump back: the next pass is more
                // logic in the same cycle.
                self.passes += 1;
                let name = self.loop_name(target);
                *self.unroll_counts.entry(name.clone()).or_default() += 1;
                if self.passes > UNROLL_LIMIT {
                    if self.bad.is_none() {
                        self.bad = Some(self.refuse(
                            from,
                            "L1208",
                            format!(
                                "`{name}` can't be unrolled: it runs more than {UNROLL_LIMIT} passes, or a number not known when compiling"
                            ),
                        ));
                    }
                    return;
                }
            }
            work.entry(st.key()).or_default().push(st);
        }
    }

    /// The name of the loop a jump back to `target` restarts.
    fn loop_name(&self, target: u32) -> String {
        self.prog
            .loops
            .iter()
            .find(|l| l.restart == target || l.top == target)
            .map_or_else(|| format!("the loop at {target}"), |l| l.name.text.clone())
    }

    /// An array's sizes: its own, or its block RAM's.
    fn dims_of(&self, v: &Val) -> Option<Rc<Vec<usize>>> {
        match v {
            Val::Arr(_, d) => Some(d.clone()),
            Val::Mem(m) => Some(Rc::new(self.mems[*m as usize].dims.clone())),
            _ => None,
        }
    }

    /// A division by a value not known when compiling, as a divider of
    /// one bit a cycle (LN-1807): the path stops here, and a state of its
    /// own runs one step of shift and subtract a cycle on the operands'
    /// magnitudes, then gives the result, rounded as written, to the
    /// next instruction.
    #[allow(clippy::too_many_arguments)]
    fn serial_divide(
        &mut self,
        mut st: St,
        op: BinOp,
        a: N,
        b: N,
        pc: u32,
        out: &mut SegOut,
    ) -> Result<(), Refusal> {
        if self.kept(pc, CheckKind::Division) {
            let zero = self.g.num(0);
            let z = self.g.cmp(Cmp::Eq, b, zero);
            self.fault(out, &st, z, pc, "a division by zero");
        }
        let d = self.g.nonzero(b);
        // The result's interval, as the one-cycle divider's (its logic is
        // never written: nothing uses it).
        let comb = match op {
            BinOp::Div(r) => self.g.div(a, d, r),
            BinOp::Rem => self.g.rem(a, d),
            _ => self.g.modulo(a, d),
        };
        let result = self.g.kind(comb);
        let (rlo, rhi) = result.bounds();
        if rlo < i128::from(i64::MIN) || rhi > i128::from(i64::MAX) {
            // Only the most negative number divided by -1 gets here:
            // keep the one-cycle divider and its overflow check.
            self.overflow(&st, comb, pc, out);
            st.push(Val::S(comb));
            st.top().pc = pc + 1;
            work_push(out, st);
            return Ok(());
        }
        let (alo, ahi) = self.g.bounds(a);
        let amax = alo.unsigned_abs().max(ahi.unsigned_abs());
        let bits = graph::unsigned_width(i128::try_from(amax).unwrap_or(i128::MAX));
        let (blo, bhi) = self.g.bounds(d);
        let (bmin, bmax) = if blo > 0 {
            (blo, bhi)
        } else if bhi < 0 {
            (-bhi, -blo)
        } else {
            (1, blo.abs().max(bhi.abs()))
        };
        st.top().pc = pc + 1;
        let mut key = st.key();
        key.push(MICRO_DIVIDE);
        let ka = self.g.kind(a);
        let kb = self.g.kind(d);
        self.micros.insert(
            key.clone(),
            Micro::Divide {
                op,
                bits,
                result,
                a: ka,
                b: kb,
            },
        );
        let s = span_of(self.prog, pc);
        let note = format!("a division at line {} ({bits} cycles)", s.line);
        if !self.serial.contains(&note) {
            self.serial.push(note);
        }
        let reg = |which: u32| RegKey::Micro {
            key: key.clone(),
            which,
        };
        let limits = [
            Kind::Num(0, i128::from(bits) - 1),
            Kind::Num(0, (1i128 << bits) - 1),
            Kind::Num(0, bmax - 1),
            Kind::Num(bmin, bmax),
            Kind::Flag,
            Kind::Flag,
        ];
        for (k, lim) in limits.iter().enumerate() {
            self.micro_kinds.insert(reg(k as u32), *lim);
        }
        let zero = self.g.num(0);
        let qa = self.g.abs(a);
        let bm = self.g.abs(d);
        let an = self.g.cmp(Cmp::Lt, a, zero);
        let bn = self.g.cmp(Cmp::Lt, d, zero);
        st.sets.push((reg(0), zero));
        st.sets.push((reg(1), qa));
        st.sets.push((reg(2), zero));
        st.sets.push((reg(3), bm));
        st.sets.push((reg(4), an));
        st.sets.push((reg(5), bn));
        out.trans.push((st.cond, key, st));
        Ok(())
    }

    /// One cycle of a serial division: one quotient bit; in the last, the
    /// result goes to the next instruction.
    #[allow(clippy::too_many_arguments)]
    fn divide_step(
        &mut self,
        key: &[u32],
        st: St,
        op: BinOp,
        bits: u32,
        result: Kind,
        _a: Kind,
        _b: Kind,
        out: &mut SegOut,
    ) {
        let cont: Vec<u32> = key[..key.len() - 1].to_vec();
        let reg = |which: u32| RegKey::Micro {
            key: key.to_vec(),
            which,
        };
        let mut r = Vec::new();
        for k in 0..6 {
            let flag = if k >= 4 { Some(Kind::Flag) } else { None };
            let id = self.reg(reg(k), flag);
            r.push(self.reg_node(id));
        }
        let (count, q, rem, bm, an, bn) = (r[0], r[1], r[2], r[3], r[4], r[5]);
        let Kind::Num(_, bmax) = self.micro_kinds[&reg(3)] else {
            unreachable!()
        };
        // Shift the next dividend bit into the partial remainder.
        let top = self.g.shr(q, bits - 1);
        let top = self.g.narrow(top, Kind::Num(0, 1));
        let two = self.g.num(2);
        let twice = self.g.mul(rem, two);
        let r2 = self.g.add(twice, top);
        let q2 = self.g.shl(q, 1, bits);
        let ge = self.g.cmp(Cmp::Ge, r2, bm);
        let less = self.g.sub(r2, bm);
        let r3 = self.g.mux(ge, less, r2);
        let r3 = self.g.narrow(r3, Kind::Num(0, bmax - 1));
        let one = self.g.num(1);
        let q2b = self.g.bit_or(q2, one);
        let q3 = self.g.mux(ge, q2b, q2);
        let q3 = self.g.narrow(q3, Kind::Num(0, (1i128 << bits) - 1));
        let last_n = self.g.num(i128::from(bits) - 1);
        let last = self.g.cmp(Cmp::Eq, count, last_n);
        let next = self.g.add(count, one);
        let next = self.g.narrow(next, Kind::Num(0, i128::from(bits) - 1));
        let mut stay = st.clone();
        stay.cond = self.g.not(last);
        stay.sets.push((reg(0), next));
        stay.sets.push((reg(1), q3));
        stay.sets.push((reg(2), r3));
        out.trans.push((stay.cond, key.to_vec(), stay));
        // The signs: the quotient toward zero, the remainder with the
        // dividend's sign, then the rounding as written.
        let differ = self.g.xor(an, bn);
        let nq = self.g.neg(q3);
        let quot = self.g.mux(differ, nq, q3);
        let nr = self.g.neg(r3);
        let remainder = self.g.mux(an, nr, r3);
        let nb = self.g.neg(bm);
        let divisor = self.g.mux(bn, nb, bm);
        let v = match op {
            BinOp::Div(rounding) => self.g.round_quotient(quot, remainder, divisor, rounding),
            BinOp::Rem => remainder,
            _ => self.g.mod_fix(remainder, divisor),
        };
        let v = self.g.narrow(v, result);
        let mut go = st;
        go.cond = last;
        go.push(Val::S(v));
        out.trans.push((last, cont, go));
    }

    /// Splits a path on a condition: the part where `c` holds goes to
    /// `target`, the rest falls through.
    fn branch(
        &mut self,
        st: St,
        c: N,
        target: u32,
        out: &mut SegOut,
        work: &mut BTreeMap<Vec<u32>, Vec<St>>,
    ) {
        let pc = st.frames.last().unwrap().pc;
        let mut taken = st.clone();
        taken.cond = self.g.and(st.cond, c);
        let nc = self.g.not(c);
        let mut fall = st;
        fall.cond = self.g.and(fall.cond, nc);
        self.refine(&mut taken, c, true, 0);
        self.refine(&mut fall, c, false, 0);
        self.goto(taken, target, out, work);
        self.goto(fall, pc + 1, out, work);
    }

    /// Narrows the slots a path's condition bounds: past `i < 8` the
    /// path's `i` is at most 7, so a loop's counter, and what it computes,
    /// keep exact widths (as the ranges narrow a name after a test, 5.2a).
    fn refine(&mut self, st: &mut St, c: N, holds: bool, depth: u32) {
        if depth > 8 {
            return;
        }
        match self.g.op(c) {
            graph::Op::Not(x) => self.refine(st, x, !holds, depth + 1),
            graph::Op::And(x, y) if holds => {
                self.refine(st, x, true, depth + 1);
                self.refine(st, y, true, depth + 1);
            }
            graph::Op::Or(x, y) if !holds => {
                self.refine(st, x, false, depth + 1);
                self.refine(st, y, false, depth + 1);
            }
            graph::Op::Cmp(op, a, b) => {
                let op = if holds {
                    op
                } else {
                    match op {
                        Cmp::Eq => Cmp::Ne,
                        Cmp::Ne => Cmp::Eq,
                        Cmp::Lt => Cmp::Ge,
                        Cmp::Le => Cmp::Gt,
                        Cmp::Gt => Cmp::Le,
                        Cmp::Ge => Cmp::Lt,
                    }
                };
                let ((alo, ahi), (blo, bhi)) = (self.g.bounds(a), self.g.bounds(b));
                let (ka, kb) = match op {
                    Cmp::Lt => ((alo, ahi.min(bhi - 1)), (blo.max(alo + 1), bhi)),
                    Cmp::Le => ((alo, ahi.min(bhi)), (blo.max(alo), bhi)),
                    Cmp::Gt => ((alo.max(blo + 1), ahi), (blo, bhi.min(ahi - 1))),
                    Cmp::Ge => ((alo.max(blo), ahi), (blo, bhi.min(ahi))),
                    Cmp::Eq => ((alo.max(blo), ahi.min(bhi)), (alo.max(blo), ahi.min(bhi))),
                    Cmp::Ne => {
                        let trim = |(lo, hi): (i128, i128), k: Option<i128>| match k {
                            Some(k) if k == lo => (lo + 1, hi),
                            Some(k) if k == hi => (lo, hi - 1),
                            _ => (lo, hi),
                        };
                        (
                            trim((alo, ahi), self.g.konst(b)),
                            trim((blo, bhi), self.g.konst(a)),
                        )
                    }
                };
                for (n, (lo, hi)) in [(a, ka), (b, kb)] {
                    if lo > hi || (lo, hi) == self.g.bounds(n) || self.g.konst(n).is_some() {
                        continue;
                    }
                    let narrowed = self.g.narrow(n, Kind::Num(lo, hi));
                    if narrowed != n {
                        Self::replace(st, n, narrowed);
                    }
                }
            }
            _ => {}
        }
    }

    fn replace(st: &mut St, from: N, to: N) {
        fn swap(v: &mut Val, from: N, to: N) {
            match v {
                Val::S(n) if *n == from => *n = to,
                Val::Arr(e, _) if e.contains(&from) => {
                    let mut e2 = e.to_vec();
                    for x in e2.iter_mut() {
                        if *x == from {
                            *x = to;
                        }
                    }
                    *e = Rc::new(e2);
                }
                Val::Rec(_, fs) => {
                    let mut f2 = fs.to_vec();
                    f2.iter_mut().for_each(|f| swap(f, from, to));
                    *fs = Rc::new(f2);
                }
                _ => {}
            }
        }
        for f in &mut st.frames {
            f.locals.iter_mut().for_each(|v| swap(v, from, to));
            f.stack.iter_mut().for_each(|v| swap(v, from, to));
        }
    }

    fn load(&self, st: &St, slot: Slot, pc: u32) -> Result<Val, Refusal> {
        let f = st.frames.last().unwrap();
        let v = match slot {
            Slot::Local(k) => f.locals[k as usize].clone(),
            Slot::Global(k) => self.globals[k as usize].clone(),
        };
        if v == Val::Undef && matches!(slot, Slot::Global(_)) {
            return Err(self.refuse(
                pc,
                "L1201",
                "this module-level value is not a constant the FPGA target can hold".to_string(),
            ));
        }
        Ok(v)
    }

    fn store(&mut self, st: &mut St, slot: Slot, v: Val, pc: u32) -> Result<(), Refusal> {
        if let Val::Mem(_) = v {
            // A block RAM array can't be copied in one cycle.
            return Err(self.refuse(
                pc,
                "L1207",
                "a block RAM array copied whole, which the FPGA target doesn't build: copy it an element at a time in a loop".to_string(),
            ));
        }
        let func = st.frames.last().unwrap().func;
        let v = self.narrow_val(v, self.slot_kind(func, slot));
        match slot {
            Slot::Local(k) => st.top().locals[k as usize] = v,
            Slot::Global(_) => {
                return Err(self.refuse(
                    pc,
                    "L1201",
                    "a module-level variable is not supported on the FPGA target yet".to_string(),
                ))
            }
        }
        Ok(())
    }

    /// The flat position of an element, with a fault where a kept index
    /// check can fail.
    fn position(
        &mut self,
        st: &St,
        dims: &[usize],
        idx: &[N],
        pc: u32,
        out: &mut SegOut,
    ) -> Result<N, Refusal> {
        if idx.len() != dims.len() {
            return Err(self.refuse(
                pc,
                "L1201",
                "indexing part of an array is not supported on the FPGA target yet".to_string(),
            ));
        }
        let check = self.kept(pc, CheckKind::Index);
        let mut flat = self.g.num(0);
        let mut bad = self.g.flag(false);
        for (d, i) in idx.iter().enumerate() {
            let size = self.g.num(dims[d] as i128);
            if check {
                let zero = self.g.num(0);
                let lo = self.g.cmp(Cmp::Lt, *i, zero);
                let hi = self.g.cmp(Cmp::Ge, *i, size);
                let b = self.g.or(lo, hi);
                bad = self.g.or(bad, b);
            }
            let scaled = self.g.mul(flat, size);
            flat = self.g.add(scaled, *i);
        }
        if check {
            self.fault(out, st, bad, pc, "an index outside its array");
        }
        let n: usize = dims.iter().product();
        let top = (n as i128 - 1).max(0);
        Ok(self.g.narrow(flat, Kind::Num(0, top)))
    }

    fn select(&mut self, elems: &[N], at: N) -> N {
        if let Some(k) = self.g.konst(at) {
            return elems[(k.max(0) as usize).min(elems.len() - 1)];
        }
        let (lo, hi) = self.g.bounds(at);
        let lo = lo.max(0) as usize;
        let hi = (hi.max(0) as usize).min(elems.len() - 1);
        let mut acc = elems[hi];
        for e in (lo..hi).rev() {
            let k = self.g.num(e as i128);
            let c = self.g.cmp(Cmp::Eq, at, k);
            acc = self.g.mux(c, elems[e], acc);
        }
        acc
    }

    fn pop_indices(&self, st: &mut St, n: usize, pc: u32) -> Result<Vec<N>, Refusal> {
        let mut idx = vec![0; n];
        for k in (0..n).rev() {
            idx[k] = self.pop_s(st, pc)?;
        }
        Ok(idx)
    }

    fn unsupported_op(&self, pc: u32, what: &str) -> Refusal {
        self.refuse(
            pc,
            "L1201",
            format!("{what} is not supported on the FPGA target yet"),
        )
    }

    /// Runs one path's instructions until it jumps, returns, or reaches a
    /// place other paths may join.
    fn run(
        &mut self,
        mut st: St,
        out: &mut SegOut,
        work: &mut BTreeMap<Vec<u32>, Vec<St>>,
    ) -> Result<(), Refusal> {
        let prog = self.prog;
        loop {
            let pc = st.top().pc;
            let op = prog.code[pc as usize].clone();
            match op {
                Op::Pop => {
                    st.pop();
                }
                Op::First => {
                    let z = self.g.num(0);
                    st.push(Val::S(z));
                }
                Op::Last => {
                    let n = self.pop_s(&mut st, pc)?;
                    let one = self.g.num(1);
                    let v = self.g.sub(n, one);
                    st.push(Val::S(v));
                }
                Op::Fit(info) => {
                    let v = st.pop();
                    for _ in 0..info.sizes {
                        st.pop();
                    }
                    if info.as_text || info.text.is_some() {
                        return Err(self.unsupported_op(pc, "text"));
                    }
                    st.push(v);
                }
                Op::Const(id) => {
                    let v = self.value(&prog.consts[id as usize], pc)?;
                    st.push(v);
                }
                Op::Load(slot) => {
                    let v = self.load(&st, slot, pc)?;
                    st.push(v);
                }
                Op::Store(slot) | Op::Set(slot) => {
                    let v = st.pop();
                    self.store(&mut st, slot, v, pc)?;
                }
                Op::Declare(slot, info) => {
                    let v = st.pop();
                    for _ in 0..info.sizes {
                        st.pop();
                    }
                    if info.as_text || info.text.is_some() {
                        return Err(self.unsupported_op(pc, "text"));
                    }
                    if self.declare_mem(&mut st, slot, &v, pc, out)? {
                        return Ok(());
                    }
                    self.store(&mut st, slot, v, pc)?;
                }
                Op::LoadIndex(slot, n) => {
                    let idx = self.pop_indices(&mut st, n as usize, pc)?;
                    let base = self.load(&st, slot, pc)?;
                    if let Val::Mem(m) = base {
                        return self.mem_read(st, m, &idx, None, pc, out);
                    }
                    let Val::Arr(e, d) = base else {
                        return Err(self.unsupported_op(pc, "this index"));
                    };
                    let at = self.position(&st, &d, &idx, pc, out)?;
                    let v = self.select(&e, at);
                    st.push(Val::S(v));
                }
                Op::StoreIndex(slot, n) => {
                    let v = self.pop_s(&mut st, pc)?;
                    let idx = self.pop_indices(&mut st, n as usize, pc)?;
                    let base = self.load(&st, slot, pc)?;
                    if let Val::Mem(m) = base {
                        if self.mems[m as usize].param.is_some() {
                            return Err(self.unsupported_op(pc, "a store into a parameter"));
                        }
                        if self.writes_to(&st, m) {
                            // One write a cycle: this one waits for the next.
                            for i in &idx {
                                st.push(Val::S(*i));
                            }
                            st.push(Val::S(v));
                            let key = st.key();
                            out.trans.push((st.cond, key, st));
                            return Ok(());
                        }
                        let kind = self.mems[m as usize].kind;
                        let data = self.g.narrow(v, kind);
                        let dims = self.mems[m as usize].dims.clone();
                        let addr = self.position(&st, &dims, &idx, pc, out)?;
                        let en = self.g.flag(true);
                        st.writes.push(MemWrite { m, en, addr, data });
                        let npc = pc + 1;
                        st.top().pc = npc;
                        if self.labels[npc as usize] {
                            work.entry(st.key()).or_default().push(st);
                            return Ok(());
                        }
                        continue;
                    }
                    let Val::Arr(e, d) = base else {
                        return Err(self.unsupported_op(pc, "this index"));
                    };
                    let func = st.frames.last().unwrap().func;
                    let v = match self.slot_kind(func, slot) {
                        Some(k) => self.g.narrow(v, k),
                        None => v,
                    };
                    let at = self.position(&st, &d, &idx, pc, out)?;
                    let mut e = e.to_vec();
                    for (k, x) in e.iter_mut().enumerate() {
                        let kn = self.g.num(k as i128);
                        let c = self.g.cmp(Cmp::Eq, at, kn);
                        *x = self.g.mux(c, v, *x);
                    }
                    let Slot::Local(s) = slot else {
                        return Err(self.unsupported_op(pc, "a module-level array"));
                    };
                    st.top().locals[s as usize] = Val::Arr(Rc::new(e), d);
                }
                Op::LengthOf(slot, n, _) => {
                    let idx = self.pop_indices(&mut st, n as usize, pc)?;
                    let base = self.load(&st, slot, pc)?;
                    let Some(d) = self.dims_of(&base) else {
                        return Err(self.unsupported_op(pc, "this length"));
                    };
                    let len = d.get(idx.len()).copied().unwrap_or(0);
                    let v = self.g.num(len as i128);
                    st.push(Val::S(v));
                }
                Op::LengthTop(_) => {
                    let base = st.pop();
                    let Some(d) = self.dims_of(&base) else {
                        return Err(self.unsupported_op(pc, "this length"));
                    };
                    let v = self.g.num(d[0] as i128);
                    st.push(Val::S(v));
                }
                Op::LengthDim(k) => {
                    let base = st.pop();
                    let Some(d) = self.dims_of(&base) else {
                        return Err(self.unsupported_op(pc, "this length"));
                    };
                    let len = d.get(k as usize - 1).copied().unwrap_or(0);
                    let v = self.g.num(len as i128);
                    st.push(Val::S(v));
                }
                Op::MakeList(n) => {
                    let mut items = Vec::new();
                    for _ in 0..n {
                        items.push(st.pop());
                    }
                    items.reverse();
                    let mut elems = Vec::new();
                    let mut inner: Option<Vec<usize>> = None;
                    for it in items {
                        match it {
                            Val::S(x) => elems.push(x),
                            Val::Arr(e, d) => {
                                elems.extend(e.iter());
                                inner = Some(d.to_vec());
                            }
                            Val::Undef | Val::Rec(..) | Val::Mem(_) | Val::Pending(_) | Val::Conn(_) => {
                                return Err(self.unsupported_op(pc, "an array of records"))
                            }
                        }
                    }
                    let mut dims = vec![n as usize];
                    dims.extend(inner.unwrap_or_default());
                    st.push(Val::Arr(Rc::new(elems), Rc::new(dims)));
                }
                Op::MakeFill(n) => {
                    let fill = st.pop();
                    let mut sizes = vec![0usize; n as usize];
                    for k in (0..n as usize).rev() {
                        let s = self.pop_s(&mut st, pc)?;
                        match self.g.konst(s) {
                            Some(v) if v > 0 => sizes[k] = v as usize,
                            _ => {
                                return Err(self.unsupported_op(
                                    pc,
                                    "an array whose size is not known when compiling",
                                ))
                            }
                        }
                    }
                    let (elems, dims) = match fill {
                        Val::S(x) => (vec![x; sizes.iter().product()], sizes),
                        Val::Arr(e, d) => {
                            let count: usize = sizes.iter().product();
                            let mut all = Vec::new();
                            for _ in 0..count {
                                all.extend(e.iter());
                            }
                            let mut dims = sizes;
                            dims.extend(d.iter());
                            (all, dims)
                        }
                        Val::Undef | Val::Rec(..) | Val::Mem(_) | Val::Pending(_) | Val::Conn(_) => {
                            return Err(self.unsupported_op(pc, "this fill"))
                        }
                    };
                    st.push(Val::Arr(Rc::new(elems), Rc::new(dims)));
                }
                Op::Binary(bop) => {
                    let b = st.pop();
                    let a = st.pop();
                    if self.options.serial_divider
                        && matches!(bop, BinOp::Div(_) | BinOp::Rem | BinOp::Mod)
                    {
                        if let (Val::S(x), Val::S(y)) = (&a, &b) {
                            if self.g.konst(*y).is_none() {
                                return self.serial_divide(st, bop, *x, *y, pc, out);
                            }
                        }
                    }
                    let v = self.binary(&st, bop, a, b, pc, out)?;
                    st.push(v);
                }
                Op::Negate => {
                    let a = self.pop_s(&mut st, pc)?;
                    let v = self.g.neg(a);
                    self.overflow(&st, v, pc, out);
                    st.push(Val::S(v));
                }
                Op::Not => {
                    let a = self.pop_s(&mut st, pc)?;
                    let v = match self.g.kind(a) {
                        Kind::Flag => self.g.not(a),
                        Kind::Num(..) => {
                            let w = match prog.ty(pc) {
                                Type::Bits(w) => u32::from(*w),
                                _ => 8,
                            };
                            self.g.bit_not(a, w)
                        }
                    };
                    st.push(Val::S(v));
                }
                Op::LogicStart(bop, target) => {
                    let Some(Val::S(l)) = st.frames.last().unwrap().stack.last().cloned() else {
                        return Err(self.unsupported_op(pc, "this condition"));
                    };
                    // Only a condition stops early; bit patterns' `and`
                    // and `or` evaluate both sides (as on the VM).
                    if self.g.kind(l) != Kind::Flag {
                        st.top().pc = pc + 1;
                        if self.labels[(pc + 1) as usize] {
                            work.entry(st.key()).or_default().push(st);
                            return Ok(());
                        }
                        continue;
                    }
                    let decides = if bop == BinOp::And {
                        self.g.not(l)
                    } else {
                        l
                    };
                    self.branch(st, decides, target, out, work);
                    return Ok(());
                }
                Op::LogicEnd(bop) => {
                    let r = st.pop();
                    let l = st.pop();
                    match (&l, &r) {
                        (Val::S(a), Val::S(b)) if self.g.kind(*a) != Kind::Flag => {
                            let v = if bop == BinOp::And {
                                self.g.bit_and(*a, *b)
                            } else {
                                self.g.bit_or(*a, *b)
                            };
                            st.push(Val::S(v));
                        }
                        _ => st.push(r),
                    }
                }
                Op::Jump(t) => {
                    self.goto(st, t, out, work);
                    return Ok(());
                }
                Op::JumpIfFalse(t) => {
                    let c = self.pop_s(&mut st, pc)?;
                    let nc = self.g.not(c);
                    self.branch(st, nc, t, out, work);
                    return Ok(());
                }
                Op::JumpIfTrue(t) => {
                    let c = self.pop_s(&mut st, pc)?;
                    self.branch(st, c, t, out, work);
                    return Ok(());
                }
                Op::Call(f, argc, _) => {
                    let callee = &prog.funcs[f as usize];
                    // A step may call procedures (that publish or send);
                    // what they can't do on the target is refused there.
                    if callee.is_procedure && !self.tasks {
                        return Err(self.refuse(
                            pc,
                            "L1201",
                            format!(
                                "a call of the procedure `{}` is not supported on the FPGA target",
                                callee.name
                            ),
                        ));
                    }
                    if st.frames.iter().any(|fr| fr.func == f) || callee.cycle.is_some() {
                        return Err(self.refuse(
                            pc,
                            "L1203",
                            format!(
                                "`{}` recurses, which the FPGA target does not support",
                                callee.name
                            ),
                        ));
                    }
                    let mut args = Vec::new();
                    for _ in 0..argc {
                        args.push(st.pop());
                    }
                    args.reverse();
                    let mut locals = vec![Val::Undef; callee.slots as usize];
                    for (k, a) in args.into_iter().enumerate() {
                        locals[k] = a;
                    }
                    st.frames.push(Frame {
                        func: f,
                        pc: callee.entry,
                        locals,
                        stack: Vec::new(),
                    });
                    work.entry(st.key()).or_default().push(st);
                    return Ok(());
                }
                Op::CallBuiltin(Builtin::Task(k), argc) if self.tasks => {
                    let mut args = Vec::new();
                    for _ in 0..argc {
                        args.push(st.pop());
                    }
                    args.reverse();
                    let name = crate::builtins::TASK_BUILTINS[k as usize];
                    if let Some(v) = self.task_builtin(&mut st, name, &args, pc)? {
                        st.push(v);
                    }
                }
                Op::CallBuiltin(b, argc) => {
                    let mut args = Vec::new();
                    for _ in 0..argc {
                        args.push(st.pop());
                    }
                    args.reverse();
                    let v = self.builtin(&st, b, &args, pc, out)?;
                    st.push(v);
                }
                Op::Return | Op::ReturnValue => {
                    let v = if matches!(op, Op::ReturnValue) {
                        st.pop()
                    } else {
                        Val::Undef
                    };
                    if st.frames.len() == 1 {
                        out.rets
                            .push((st.cond, v, st.writes.clone(), st.events.clone()));
                        return Ok(());
                    }
                    let callee = st.frames.pop().unwrap();
                    // The result's declared range is the callee's.
                    let rr = prog.funcs[callee.func as usize]
                        .result_range
                        .map(|(lo, hi)| Kind::Num(lo, hi));
                    let v = self.narrow_val(v, rr);
                    if prog.funcs[callee.func as usize].gives {
                        st.push(v);
                    }
                    st.top().pc += 1;
                    let npc = st.top().pc;
                    let _ = npc;
                    work.entry(st.key()).or_default().push(st);
                    return Ok(());
                }
                Op::Check(_) => {
                    let c = self.pop_s(&mut st, pc)?;
                    if self.kept(pc, CheckKind::Contract) {
                        let failed = self.g.not(c);
                        self.fault(out, &st, failed, pc, "a proof line's check");
                    }
                }
                Op::RecursionEnter(..) => {
                    let f = st.frames.last().unwrap().func;
                    return Err(self.refuse(
                        pc,
                        "L1203",
                        format!(
                            "`{}` recurses, which the FPGA target does not support",
                            prog.funcs[f as usize].name
                        ),
                    ));
                }
                Op::CheckParamLen(..) => {
                    st.pop();
                }
                Op::Fail(_) | Op::FallOff(_) => {
                    let t = self.g.flag(true);
                    let what = if matches!(op, Op::Fail(_)) {
                        "a failure"
                    } else {
                        "the end of a function without `return`"
                    };
                    self.fault(out, &st, t, pc, what);
                    return Ok(());
                }
                Op::Convert(id) | Op::ProductConvert(id) => {
                    let (num, add, den, rounding, ref from, _, width) =
                        prog.conversions[id as usize];
                    if width.is_some() {
                        return Err(self.refuse(
                            pc,
                            "L1200",
                            "a float (`_f`) is not supported on the FPGA target".to_string(),
                        ));
                    }
                    let _ = from;
                    let x = self.pop_s(&mut st, pc)?;
                    // A fixed-point product converted (LN-1746): one
                    // operation, exact inside, so the product has no check.
                    let x = if matches!(prog.code[pc as usize], Op::ProductConvert(_)) {
                        let l = self.pop_s(&mut st, pc)?;
                        self.g.mul(l, x)
                    } else {
                        x
                    };
                    let n = self.g.num(i128::from(num));
                    let a = self.g.num(i128::from(add));
                    let d = self.g.num(i128::from(den));
                    let p = self.g.mul(x, n);
                    let p = self.g.add(p, a);
                    let v = self.g.div(p, d, rounding);
                    self.overflow(&st, v, pc, out);
                    st.push(Val::S(v));
                }
                Op::RangeCheck(id) => {
                    let (lo, hi, _, ref audit, _) = prog.ranges[id as usize];
                    let (lo, hi) = (lo.clamp_i128(), hi.clamp_i128());
                    let x = self.pop_s(&mut st, pc)?;
                    if audit.is_none() {
                        let l = self.g.num(lo);
                        let h = self.g.num(hi);
                        let below = self.g.cmp(Cmp::Lt, x, l);
                        let above = self.g.cmp(Cmp::Gt, x, h);
                        let bad = self.g.or(below, above);
                        self.fault(out, &st, bad, pc, "a value outside its range");
                    }
                    let v = self.g.narrow(x, Kind::Num(lo, hi));
                    st.push(Val::S(v));
                }
                Op::CounterReset(c, t) => {
                    let z = self.g.num(0);
                    st.top().locals[c as usize] = Val::S(z);
                    self.goto(st, t, out, work);
                    return Ok(());
                }
                Op::CounterStep(c) => {
                    let Val::S(n) = st.top().locals[c as usize].clone() else {
                        return Err(self.unsupported_op(pc, "this counter"));
                    };
                    let one = self.g.num(1);
                    let v = self.g.add(n, one);
                    st.top().locals[c as usize] = Val::S(v);
                }
                Op::EachStart(slot, _) => {
                    let v = st.pop();
                    if !matches!(v, Val::Arr(..) | Val::Mem(_)) {
                        return Err(self.unsupported_op(pc, "a for-each over this value"));
                    }
                    st.top().locals[slot as usize] = v;
                }
                Op::EachTest(items, c) => {
                    let f = st.frames.last().unwrap();
                    let (items, k) = (f.locals[items as usize].clone(), f.locals[c as usize].clone());
                    let (Some(d), Val::S(k)) = (self.dims_of(&items), k) else {
                        return Err(self.unsupported_op(pc, "this for-each"));
                    };
                    let n = self.g.num(d[0] as i128);
                    let v = self.g.cmp(Cmp::Lt, k, n);
                    st.push(Val::S(v));
                }
                Op::EachItem(items, c, item) => {
                    let f = st.frames.last().unwrap();
                    if let (Val::Mem(m), Val::S(k)) =
                        (f.locals[items as usize].clone(), f.locals[c as usize].clone())
                    {
                        if self.mems[m as usize].dims.len() != 1 {
                            return Err(self.unsupported_op(
                                pc,
                                "a for-each over an array of two or more dimensions",
                            ));
                        }
                        let top = self.mems[m as usize].len() as i128 - 1;
                        let at = self.g.narrow(k, Kind::Num(0, top));
                        return self.mem_read(st, m, &[at], Some(item), pc, out);
                    }
                    let (Val::Arr(e, d), Val::S(k)) =
                        (f.locals[items as usize].clone(), f.locals[c as usize].clone())
                    else {
                        return Err(self.unsupported_op(pc, "this for-each"));
                    };
                    if d.len() != 1 {
                        return Err(self.unsupported_op(
                            pc,
                            "a for-each over an array of two or more dimensions",
                        ));
                    }
                    let top = (e.len() as i128 - 1).max(0);
                    let at = self.g.narrow(k, Kind::Num(0, top));
                    let v = self.select(&e, at);
                    st.top().locals[item as usize] = Val::S(v);
                }
                Op::OnValue(slot) => {
                    let v = st.pop();
                    st.top().locals[slot as usize] = v;
                }
                Op::OnTest(slot, set, t) => {
                    let label = &prog.label_sets[set as usize][0];
                    let OnLabel::Member(name) = label else {
                        return Err(self.refuse(
                            pc,
                            "L1200",
                            "a nullable value (`_n`) is not supported on the FPGA target yet"
                                .to_string(),
                        ));
                    };
                    let Some(k) = member_index(prog, &name.text) else {
                        return Err(self.unsupported_op(pc, "this `on`"));
                    };
                    let Val::S(v) = st.frames.last().unwrap().locals[slot as usize].clone()
                    else {
                        return Err(self.unsupported_op(pc, "this `on`"));
                    };
                    let kn = self.g.num(k);
                    let c = self.g.cmp(Cmp::Eq, v, kn);
                    self.branch(st, c, t, out, work);
                    return Ok(());
                }
                op if op.is_probe() => {}
                Op::IsNull(_) => {
                    return Err(self.refuse(
                        pc,
                        "L1200",
                        "a nullable value (`_n`) is not supported on the FPGA target yet"
                            .to_string(),
                    ))
                }
                Op::Holes(_) | Op::FitText(..) | Op::CharAsText(..) => {
                    return Err(self.refuse(
                        pc,
                        "L1200",
                        "text is not supported on the FPGA target yet".to_string(),
                    ))
                }
                Op::MakeCollection(..)
                | Op::CopyCollection(_)
                | Op::MapLoad(_)
                | Op::MapStore(_)
                | Op::MethodAt(..)
                | Op::MethodInPlace(..)
                | Op::MethodTop(..) => {
                    return Err(self.refuse(
                        pc,
                        "L1200",
                        "a collection (queue, set, or map) or a method on one is not supported on the FPGA target yet"
                            .to_string(),
                    ))
                }
                Op::MakeRecord(record, layout) => {
                    let info = &prog.records[record as usize];
                    let lay = &prog.layouts[layout as usize];
                    let mut vals = Vec::new();
                    for _ in 0..lay.len() {
                        vals.push(st.pop());
                    }
                    vals.reverse();
                    let mut fields = vec![Val::Undef; info.fields.len()];
                    for (k, v) in lay.iter().zip(vals) {
                        fields[*k] = v;
                    }
                    let r = self.record_type(&info.name, pc)?;
                    st.push(Val::Rec(r, Rc::new(fields)));
                }
                Op::LoadPath(slot, path) => {
                    let steps = &prog.paths[path as usize];
                    let n = path_indices(steps);
                    let idx = self.pop_indices(&mut st, n, pc)?;
                    let base = self.load(&st, slot, pc)?;
                    let v = self.path_get(&st, base, steps, &idx, pc, out)?;
                    st.push(v);
                }
                Op::PathTop(path) => {
                    let steps = &prog.paths[path as usize];
                    let n = path_indices(steps);
                    let idx = self.pop_indices(&mut st, n, pc)?;
                    let base = st.pop();
                    let v = self.path_get(&st, base, steps, &idx, pc, out)?;
                    st.push(v);
                }
                Op::StorePath(slot, path) => {
                    let steps = &prog.paths[path as usize];
                    let n = path_indices(steps);
                    let idx = self.pop_indices(&mut st, n, pc)?;
                    let v = st.pop();
                    let Slot::Local(s) = slot else {
                        return Err(self.unsupported_op(pc, "a module-level record"));
                    };
                    let base = self.load(&st, slot, pc)?;
                    let nv = self.path_set(&st, base, steps, &idx, v, pc, out)?;
                    st.top().locals[s as usize] = nv;
                }
                Op::ViewAt(..)
                | Op::ViewTop(_)
                | Op::ViewPath(..)
                | Op::ViewPathTop(..)
                | Op::ViewStore(..)
                | Op::DeclareView(..)
                | Op::Transpose(_)
                | Op::FillLike
                | Op::FitLike => {
                    return Err(self.unsupported_op(pc, "a view of an array, or an operation on a whole array,"))
                }
                Op::WideBinary(_) | Op::WideNegate | Op::WideBuiltin(..) => {
                    return Err(self.unsupported_op(pc, "this instruction"))
                }
                _ => return Err(self.unsupported_op(pc, "this instruction")),
            }
            let npc = pc + 1;
            st.top().pc = npc;
            if self.labels[npc as usize] {
                work.entry(st.key()).or_default().push(st);
                return Ok(());
            }
        }
    }

    /// A fault where a kept overflow check can fail: the result is beyond
    /// 64 bits (or 128, for a wide whole number).
    fn overflow(&mut self, st: &St, v: N, pc: u32, out: &mut SegOut) {
        if !self.kept(pc, CheckKind::Overflow) {
            return;
        }
        let (lo, hi) = match self.prog.ty(pc) {
            Type::Wide(_) => (i128::MIN, i128::MAX),
            _ => (i128::from(i64::MIN), i128::from(i64::MAX)),
        };
        let (vlo, vhi) = self.g.bounds(v);
        if vlo >= lo && vhi <= hi {
            return;
        }
        let l = self.g.num(lo);
        let h = self.g.num(hi);
        let below = self.g.cmp(Cmp::Lt, v, l);
        let above = self.g.cmp(Cmp::Gt, v, h);
        let bad = self.g.or(below, above);
        self.fault(out, st, bad, pc, "an overflow beyond 64 bits");
    }

    fn binary(
        &mut self,
        st: &St,
        op: BinOp,
        a: Val,
        b: Val,
        pc: u32,
        out: &mut SegOut,
    ) -> Result<Val, Refusal> {
        if let (Val::Arr(ea, da), Val::Arr(eb, _)) = (&a, &b) {
            // `==` and `!=` of whole arrays.
            if matches!(op, BinOp::Eq | BinOp::Ne) && ea.len() == eb.len() {
                let mut all = self.g.flag(true);
                for (x, y) in ea.iter().zip(eb.iter()) {
                    let e = self.g.cmp(Cmp::Eq, *x, *y);
                    all = self.g.and(all, e);
                }
                let _ = da;
                let v = if op == BinOp::Eq {
                    all
                } else {
                    self.g.not(all)
                };
                return Ok(Val::S(v));
            }
            return Err(self.unsupported_op(pc, "an operation on whole arrays"));
        }
        let (a, b) = (self.scalar(&a, pc)?, self.scalar(&b, pc)?);
        let bits = match self.prog.ty(pc) {
            Type::Bits(w) => Some(u32::from(*w)),
            Type::Byte => Some(8),
            _ => None,
        };
        let v = match op {
            BinOp::Add => {
                let v = self.g.add(a, b);
                self.overflow(st, v, pc, out);
                v
            }
            BinOp::Sub => {
                let v = self.g.sub(a, b);
                self.overflow(st, v, pc, out);
                v
            }
            BinOp::Mul => {
                let v = self.g.mul(a, b);
                self.overflow(st, v, pc, out);
                v
            }
            BinOp::Div(_) | BinOp::Rem | BinOp::Mod => {
                if self.kept(pc, CheckKind::Division) {
                    let zero = self.g.num(0);
                    let z = self.g.cmp(Cmp::Eq, b, zero);
                    self.fault(out, st, z, pc, "a division by zero");
                }
                let d = self.g.nonzero(b);
                let v = match op {
                    BinOp::Div(r) => self.g.div(a, d, r),
                    BinOp::Rem => self.g.rem(a, d),
                    _ => self.g.modulo(a, d),
                };
                self.overflow(st, v, pc, out);
                v
            }
            BinOp::Eq => self.g.cmp(Cmp::Eq, a, b),
            BinOp::Ne => self.g.cmp(Cmp::Ne, a, b),
            BinOp::Lt => self.g.cmp(Cmp::Lt, a, b),
            BinOp::Le => self.g.cmp(Cmp::Le, a, b),
            BinOp::Gt => self.g.cmp(Cmp::Gt, a, b),
            BinOp::Ge => self.g.cmp(Cmp::Ge, a, b),
            BinOp::And | BinOp::Or | BinOp::Xor if self.g.kind(a) == Kind::Flag => match op {
                BinOp::And => self.g.and(a, b),
                BinOp::Or => self.g.or(a, b),
                _ => self.g.xor(a, b),
            },
            BinOp::And => self.g.bit_and(a, b),
            BinOp::Or => self.g.bit_or(a, b),
            BinOp::Xor => self.g.bit_xor(a, b),
            BinOp::WrapAdd | BinOp::WrapSub | BinOp::WrapMul => {
                let w = bits.unwrap_or(64);
                let v = match op {
                    BinOp::WrapAdd => self.g.add(a, b),
                    BinOp::WrapSub => self.g.sub(a, b),
                    _ => self.g.mul(a, b),
                };
                self.g.wrap(v, w)
            }
            BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight => {
                let w = bits.unwrap_or(64);
                let Some(k) = self.g.konst(b) else {
                    return Err(self.unsupported_op(
                        pc,
                        "a shift or rotation by an amount not known when compiling",
                    ));
                };
                if !(0..i128::from(w)).contains(&k) {
                    return Err(self.unsupported_op(pc, "this shift"));
                }
                let k = k as u32;
                match op {
                    BinOp::ShiftLeft => self.g.shl(a, k, w),
                    BinOp::ShiftRight => self.g.shr(a, k),
                    BinOp::RotateLeft => {
                        let l = self.g.shl(a, k, w);
                        let r = self.g.shr(a, (w - k) % w);
                        if k == 0 {
                            a
                        } else {
                            self.g.bit_or(l, r)
                        }
                    }
                    _ => {
                        let l = self.g.shl(a, (w - k) % w, w);
                        let r = self.g.shr(a, k);
                        if k == 0 {
                            a
                        } else {
                            self.g.bit_or(l, r)
                        }
                    }
                }
            }
        };
        Ok(Val::S(v))
    }

    fn builtin(
        &mut self,
        st: &St,
        b: Builtin,
        args: &[Val],
        pc: u32,
        out: &mut SegOut,
    ) -> Result<Val, Refusal> {
        let mut s = Vec::new();
        for a in args {
            s.push(self.scalar(a, pc)?);
        }
        let v = match b {
            Builtin::Minimum | Builtin::Maximum => {
                let mut acc = s[0];
                for x in &s[1..] {
                    acc = if b == Builtin::Minimum {
                        self.g.min(acc, *x)
                    } else {
                        self.g.max(acc, *x)
                    };
                }
                acc
            }
            Builtin::AbsoluteValue => {
                let v = self.g.abs(s[0]);
                self.overflow(st, v, pc, out);
                v
            }
            Builtin::ToCount | Builtin::CharacterCode | Builtin::ToByte => s[0],
            Builtin::ToBits(w) => self.g.wrap(s[0], u32::from(w)),
            Builtin::CharacterFromCode => {
                if self.kept(pc, CheckKind::CharacterCode) {
                    let zero = self.g.num(0);
                    let top = self.g.num(127);
                    let lo = self.g.cmp(Cmp::Lt, s[0], zero);
                    let hi = self.g.cmp(Cmp::Gt, s[0], top);
                    let bad = self.g.or(lo, hi);
                    self.fault(out, st, bad, pc, "a character code outside 0 to 127");
                }
                self.g.narrow(s[0], Kind::Num(0, 127))
            }
            Builtin::Compare => {
                // `compare_outcome`: ABOVE, OVERLAP, BELOW, in that order.
                let gt = self.g.cmp(Cmp::Gt, s[0], s[1]);
                let eq = self.g.cmp(Cmp::Eq, s[0], s[1]);
                let above = self.g.num(0);
                let overlap = self.g.num(1);
                let below = self.g.num(2);
                let m = self.g.mux(eq, overlap, below);
                self.g.mux(gt, above, m)
            }
            Builtin::ToFloat
            | Builtin::ToFloat32
            | Builtin::SquareRoot
            | Builtin::ToWhole(_)
            | Builtin::FixedToFloat
            | Builtin::FixedToFloat32
            | Builtin::FloatToFixed(_) => {
                return Err(self.refuse(
                    pc,
                    "L1200",
                    "a float (`_f`) is not supported on the FPGA target".to_string(),
                ))
            }
            _ => {
                return Err(self.refuse(
                    pc,
                    "L1201",
                    format!(
                        "the built-in `{}` is not supported on the FPGA target",
                        crate::ir::builtin_name(b)
                    ),
                ))
            }
        };
        Ok(Val::S(v))
    }
}
