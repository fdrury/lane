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
}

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
    },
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
}

/// What one segment's run found.
#[derive(Default)]
struct SegOut {
    trans: Vec<(N, Vec<u32>, St)>,
    rets: Vec<(N, Val)>,
    faults: Vec<N>,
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
}

/// Every single value a value holds, in order: an array's elements row by
/// row, a record's fields in declaration order (each flattened).
pub fn leaves(v: &Val, out: &mut Vec<N>) {
    match v {
        Val::Undef => {}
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
        Type::Wide => {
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
        _ => None,
    }
}

impl<'a> Ctx<'a> {
    pub fn new(prog: &'a Program, top: u32, params: Vec<ParamIn>) -> Ctx<'a> {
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
                        Val::Undef | Val::Rec(..) => return Err(self.unsupported_value(pc)),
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
                            Val::Undef | Val::Rec(..) => ok = false,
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
        St { cond, frames }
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
            }),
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
            let out = self.segment(st)?;
            let seg = self.finish(out, &mut keys, &mut layouts)?;
            states.push((self.state_name(&keys[k]), seg));
            k += 1;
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
        })
    }

    /// A parameter's value at the entry: input ports, and the elements of
    /// a loaded array.
    fn param_val(&mut self, p: &ParamIn) -> Val {
        match p {
            ParamIn::Scalar(k, kind) => Val::S(self.g.input(*k, *kind)),
            ParamIn::Record(r, fields) => {
                let fs = fields.iter().map(|f| self.param_val(f)).collect();
                Val::Rec(*r, Rc::new(fs))
            }
            ParamIn::Array { port, kind, dims } => {
                let n: usize = dims.iter().product();
                let e = (0..n)
                    .map(|k| self.g.in_elem(*port, k as u32, *kind))
                    .collect();
                Val::Arr(Rc::new(e), Rc::new(dims.clone()))
            }
        }
    }

    fn state_name(&self, key: &[u32]) -> String {
        let pc = *key.last().unwrap();
        let s = span_of(self.prog, pc);
        let mut name = String::from("STATE");
        for c in &key[..key.len() - 1] {
            name.push_str(&format!("_CALL{c}"));
        }
        name.push_str(&format!("_LINE{}_AT{pc}", s.line));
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
        for (c, _) in &out.rets {
            done = self.g.or(done, *c);
        }
        let mut result = Vec::new();
        if !out.rets.is_empty() {
            let conds: Vec<N> = out.rets.iter().map(|(c, _)| *c).collect();
            let vals: Vec<Val> = out.rets.iter().map(|(_, v)| v.clone()).collect();
            let merged = self.merge_vals(&conds, &vals);
            self.result_shape = self.shape(&merged);
            leaves(&merged, &mut result);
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
            for (rk, v) in self.regs_of(&st) {
                if let Shape::Loaded(..) = self.shape(&v) {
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
        Ok(Seg {
            next,
            updates,
            done,
            result,
            fault,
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
        while let Some((key, sts)) = work.pop_first() {
            let st = self.merge(sts);
            if self.g.konst(st.cond) == Some(0) {
                continue;
            }
            if !first && self.headers[*key.last().unwrap() as usize] {
                out.trans.push((st.cond, key, st));
                continue;
            }
            first = false;
            self.run(st, &mut out, &mut work)?;
        }
        Ok(out)
    }

    fn goto(
        &self,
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
        if target <= from {
            // A loop's jump back: the next clock cycle starts there.
            out.trans.push((st.cond, st.key(), st));
        } else {
            work.entry(st.key()).or_default().push(st);
        }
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
                    self.store(&mut st, slot, v, pc)?;
                }
                Op::LoadIndex(slot, n) => {
                    let idx = self.pop_indices(&mut st, n as usize, pc)?;
                    let Val::Arr(e, d) = self.load(&st, slot, pc)? else {
                        return Err(self.unsupported_op(pc, "this index"));
                    };
                    let at = self.position(&st, &d, &idx, pc, out)?;
                    let v = self.select(&e, at);
                    st.push(Val::S(v));
                }
                Op::StoreIndex(slot, n) => {
                    let v = self.pop_s(&mut st, pc)?;
                    let idx = self.pop_indices(&mut st, n as usize, pc)?;
                    let Val::Arr(e, d) = self.load(&st, slot, pc)? else {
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
                    let Val::Arr(_, d) = self.load(&st, slot, pc)? else {
                        return Err(self.unsupported_op(pc, "this length"));
                    };
                    let len = d.get(idx.len()).copied().unwrap_or(0);
                    let v = self.g.num(len as i128);
                    st.push(Val::S(v));
                }
                Op::LengthTop(_) => {
                    let Val::Arr(_, d) = st.pop() else {
                        return Err(self.unsupported_op(pc, "this length"));
                    };
                    let v = self.g.num(d[0] as i128);
                    st.push(Val::S(v));
                }
                Op::LengthDim(k) => {
                    let Val::Arr(_, d) = st.pop() else {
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
                            Val::Undef | Val::Rec(..) => {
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
                        Val::Undef | Val::Rec(..) => {
                            return Err(self.unsupported_op(pc, "this fill"))
                        }
                    };
                    st.push(Val::Arr(Rc::new(elems), Rc::new(dims)));
                }
                Op::Binary(bop) => {
                    let b = st.pop();
                    let a = st.pop();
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
                    if callee.is_procedure {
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
                        out.rets.push((st.cond, v));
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
                    if !matches!(v, Val::Arr(..)) {
                        return Err(self.unsupported_op(pc, "a for-each over this value"));
                    }
                    st.top().locals[slot as usize] = v;
                }
                Op::EachTest(items, c) => {
                    let f = st.frames.last().unwrap();
                    let (Val::Arr(_, d), Val::S(k)) =
                        (f.locals[items as usize].clone(), f.locals[c as usize].clone())
                    else {
                        return Err(self.unsupported_op(pc, "this for-each"));
                    };
                    let n = self.g.num(d[0] as i128);
                    let v = self.g.cmp(Cmp::Lt, k, n);
                    st.push(Val::S(v));
                }
                Op::EachItem(items, c, item) => {
                    let f = st.frames.last().unwrap();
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
            Type::Wide => (i128::MIN, i128::MAX),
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
