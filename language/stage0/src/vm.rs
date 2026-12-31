//! The Lane virtual machine (stage 0): it runs the Lane IR (`ir/mod.rs`).
//!
//! The IR is lowered once from the checked tree (`ir/lower.rs`), and the
//! VM executes it as it is: a stack machine over the IR's instruction
//! list, with every name already a numbered slot, contexts already jumps,
//! and a record field reached by its position. Native code generation
//! compiles the same instructions (`native/codegen.rs`), and Taster's
//! probes are instructions in it (`ir/probes.rs`), counted here
//! (`vm/probes.rs`).
//!
//! The VM is the reference engine: `lane run` uses it, and the tests
//! compare native executables against it (`native/differential.rs`, and
//! `tests::run_in` for every program native code supports). It shares
//! with native code generation and the checker the values and their
//! storing rules (`value.rs`), the operators (`operators.rs`), whole-number
//! arithmetic (`semantics.rs`), and the built-ins (`builtins::run`).

use std::cell::RefCell;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;

use crate::ast::*;
use crate::builtins::Method;
use crate::collections::{self, Collection};
use crate::diag::Diagnostic;
use crate::ir::{Builtin, CutKind, DeclInfo, Op, PStep, Program as Ir, Slot, MAX_INDICES};
use crate::operators;
use crate::process::Process;
use crate::span::Span;
use crate::value::{
    self, field_ref, label_matches, mask, navigate_mut, rt, RecordValue, Step, Value, R,
};

mod probes;

// ---------------------------------------------------------------------------
// Virtual machine
// ---------------------------------------------------------------------------

/// What stops a program the VM runs (`lane debug`, `debug/`, LN-1584): it
/// is asked at the start of each statement, before its first
/// instruction, and may look at the VM (`debug_frames`, `debug_local`,
/// `debug_globals`) while it holds the program there. Only the VM's
/// debugging instance of its loop asks (`run_loop::<true>`), so `lane run`
/// runs the same loop with no question in it.
pub trait Debugger {
    /// The statement that starts at instruction `pc` is about to run: the
    /// instruction to go on from, `pc` itself unless the debugger put the
    /// VM back to an earlier state (`debug_restore`, stepping backwards,
    /// LN-1585). `Err` ends the run there (the person ended it, or the
    /// debugger starts it again).
    fn statement(&mut self, vm: &mut Vm<'_>, pc: usize) -> R<usize>;

    /// A built-in that reads or changes the world outside the program
    /// ([`touches_outside`]) is about to run: its result as recorded the
    /// first time the run came here, if it did, so a replay reads nothing
    /// and writes nothing twice.
    fn replayed(&mut self, _b: Builtin) -> Option<R<Option<Value>>> {
        None
    }

    /// Such a built-in ran, for the first time at this point of the run:
    /// its result, to record.
    fn record(&mut self, _b: Builtin, _result: &R<Option<Value>>) {}
}

/// Does built-in `b` read or change the world outside the program (a
/// file, the current folder), so a replay must not run it again? The
/// arguments and standard input's number are the run's own; standard
/// output and error are written each time and the debugger shows each
/// byte once.
pub fn touches_outside(b: Builtin) -> bool {
    match b {
        Builtin::ReadFile | Builtin::FileLength => true,
        Builtin::Process(k) => matches!(
            crate::process::NAMES[k as usize],
            "open_file"
                | "create_file"
                | "append_file"
                | "read_chunk"
                | "write_file"
                | "close_file"
                | "current_folder"
        ),
        _ => false,
    }
}

/// The VM's state at a statement's start, as a debugger keeps it to come
/// back to (LN-1585): the stack, the locals and module values, the frames
/// and the recursion cycles. Values share their parts (`Rc`) and are
/// copied when written (`Rc::make_mut`), so a copy is cheap and later
/// writes don't reach it.
#[derive(Clone)]
pub struct VmState {
    stack: Vec<Value>,
    locals: Vec<Value>,
    globals: Vec<Value>,
    frames: Vec<Frame>,
    cycles: Vec<(i64, Vec<i64>)>,
    unassigned: Vec<bool>,
}

impl VmState {
    /// Every value it holds directly.
    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.stack.iter().chain(&self.locals).chain(&self.globals)
    }

    /// Was the code that gives module values theirs running (as
    /// `Vm::debug_in_module_values`)?
    pub fn in_module_values(&self) -> bool {
        self.frames.first().is_none_or(|f| f.return_pc != u32::MAX)
    }
}

/// A routine's frame, as a debugger sees it: the function, where its
/// locals start, and where it was called from (the call, and the
/// instruction after it).
#[derive(Debug, Clone, Copy)]
pub struct FrameView {
    pub func: u32,
    pub base: usize,
    pub call_span: Span,
    pub return_pc: u32,
}

#[derive(Clone)]
struct Frame {
    func: u32,
    return_pc: u32,
    base: usize,
    call_span: Span,
    /// A recursive routine's cycle and the measure it replaced as the
    /// cycle's, put back when it returns (`Op::RecursionEnter`).
    recursion: Option<(u32, Vec<i64>)>,
}

/// The widths in `Vm::widths`: a whole number's 64-bit words, beyond
/// 128 bits as many as it has (4 for 256, LN-1940).
const OTHER: u8 = 0;
const NARROW: u8 = 1;
const WIDE: u8 = 2;

pub struct Vm<'a> {
    ir: &'a Ir,
    stack: Vec<Value>,
    locals: Vec<Value>,
    globals: Vec<Value>,
    frames: Vec<Frame>,
    /// Each cycle of recursive routines: how many of its calls are
    /// running, and the innermost one's measures (R5, LN-065, LN-773).
    cycles: Vec<(i64, Vec<i64>)>,
    base_dir: PathBuf,
    out: &'a mut dyn Write,
    /// Each instruction's whole-number width, worked out once (LN-1403):
    /// `WIDE` for a 128-bit value (or a nullable one), its words for one
    /// beyond 128 bits (LN-1940), `NARROW` for a 64-bit whole number,
    /// `OTHER` for anything else.
    widths: Vec<u8>,
    /// The code as the VM runs it (`quickened`): the program's, with the
    /// 128-bit forms of the instructions whose width matters (LN-1582).
    code: Rc<[Op]>,
    /// Coverage counts, for a program lowered with `ir::lower_covered`.
    cov: Option<Box<crate::taster::Hits>>,
    /// Arguments, standard input and error, and the exit status.
    pub process: Process<'a>,
    /// How many times each instruction ran, when a test asks (the WCET
    /// analysis is checked against it, `timing.rs`).
    #[cfg(test)]
    pub executed: Option<Vec<u64>>,
    /// The debugger the VM stops for, if one is attached (`attach`), and
    /// which instructions start a statement, where it may stop.
    debugger: Option<Rc<RefCell<dyn Debugger>>>,
    starts: Vec<bool>,
    /// The locals declared with no value (R112) not yet assigned, by
    /// their place in `locals` (LN-1592): kept by the debugging loop only.
    unassigned: Vec<bool>,
}

impl<'a> Vm<'a> {
    pub fn new(ir: &'a Ir, base_dir: PathBuf, out: &'a mut dyn Write) -> Self {
        let widths: Vec<u8> = ir
            .types
            .iter()
            .map(|&t| match ir.type_table[t as usize].present() {
                crate::types::Type::Wide(w) => (w.words() as u8).max(WIDE),
                crate::types::Type::Whole => NARROW,
                _ => OTHER,
            })
            .collect();
        let code = quickened(&ir.code, &widths);
        Vm {
            ir,
            stack: Vec::with_capacity(256),
            locals: Vec::with_capacity(1024),
            globals: vec![Value::Int(0); ir.globals as usize],
            frames: Vec::new(),
            cycles: vec![(0, Vec::new()); ir.cycles.len()],
            base_dir,
            out,
            widths,
            code,
            cov: None,
            process: Process::real(Vec::new()),
            #[cfg(test)]
            executed: None,
            debugger: None,
            starts: Vec::new(),
            unassigned: Vec::new(),
        }
    }

    /// Run under `debugger`: it is asked at the start of every statement
    /// (`Program::stmts`).
    pub fn attach(&mut self, debugger: Rc<RefCell<dyn Debugger>>) {
        let mut starts = vec![false; self.ir.code.len()];
        for s in &self.ir.stmts {
            if let Some(at) = starts.get_mut(s.start as usize) {
                *at = true;
            }
        }
        self.starts = starts;
        self.debugger = Some(debugger);
    }

    /// The program the VM runs.
    pub fn ir(&self) -> &Ir {
        self.ir
    }

    /// The routines running, the first called first (for a debugger).
    pub fn debug_frames(&self) -> Vec<FrameView> {
        self.frames
            .iter()
            .map(|f| FrameView {
                func: f.func,
                base: f.base,
                call_span: f.call_span,
                return_pc: f.return_pc,
            })
            .collect()
    }

    /// Is the code that gives module values theirs running, rather than
    /// the main procedure (whose frame is the first, called from nowhere)?
    pub fn debug_in_module_values(&self) -> bool {
        self.frames.first().is_none_or(|f| f.return_pc != u32::MAX)
    }

    /// How many routines are running.
    pub fn debug_depth(&self) -> usize {
        self.frames.len()
    }

    /// Local `slot` of the frame whose locals start at `base`.
    pub fn debug_local(&self, base: usize, slot: usize) -> Option<&Value> {
        self.locals.get(base + slot)
    }

    /// The module-level values, numbered as `Program::global_names`.
    pub fn debug_globals(&self) -> &[Value] {
        &self.globals
    }

    /// Is local `slot` of the frame whose locals start at `base` declared
    /// with no value (R112) and not assigned since (LN-1592)?
    pub fn debug_unassigned(&self, base: usize, slot: usize) -> bool {
        self.unassigned.get(base + slot) == Some(&true)
    }

    /// The VM's state, to come back to (LN-1585).
    pub fn debug_state(&self) -> VmState {
        VmState {
            stack: self.stack.clone(),
            locals: self.locals.clone(),
            globals: self.globals.clone(),
            frames: self.frames.clone(),
            cycles: self.cycles.clone(),
            unassigned: self.unassigned.clone(),
        }
    }

    /// Put the VM back as it was in `state`, taken in the same part of the
    /// run (the module values' code or the main procedure): the debugger
    /// then goes on from the instruction it was at.
    pub fn debug_restore(&mut self, state: &VmState) {
        self.stack.clone_from(&state.stack);
        self.locals.clone_from(&state.locals);
        self.globals.clone_from(&state.globals);
        self.frames.clone_from(&state.frames);
        self.cycles.clone_from(&state.cycles);
        self.unassigned.clone_from(&state.unassigned);
    }

    /// Mark local `slot` of the running frame declared, with no value if
    /// its declaration has none.
    #[cold]
    fn debug_declared(&mut self, slot: Slot) {
        let Slot::Local(i) = slot else {
            return;
        };
        let Some(frame) = self.frames.last() else {
            return;
        };
        let no_value = self
            .ir
            .funcs
            .get(frame.func as usize)
            .and_then(|f| f.locals.get(i as usize))
            .is_some_and(|s| s.no_value);
        let at = frame.base + i as usize;
        if no_value && self.unassigned.len() <= at {
            self.unassigned.resize(at + 1, false);
        }
        if let Some(u) = self.unassigned.get_mut(at) {
            *u = no_value;
        }
    }

    /// Mark local `slot` of the running frame assigned.
    #[inline]
    fn debug_assigned(&mut self, slot: Slot) {
        if let (Slot::Local(i), Some(frame)) = (slot, self.frames.last()) {
            if let Some(u) = self.unassigned.get_mut(frame.base + i as usize) {
                *u = false;
            }
        }
    }

    /// Run a built-in that touches the outside world under a debugger: its
    /// recorded result on a replay, else the built-in itself, recorded.
    #[cold]
    #[inline(never)]
    fn debug_outside(&mut self, b: Builtin, argc: usize, span: Span) -> R<Option<Value>> {
        let Some(d) = self.debugger.clone() else {
            return self.builtin(b, argc, span);
        };
        let replayed = d.borrow_mut().replayed(b);
        if let Some(result) = replayed {
            self.stack.truncate(self.stack.len() - argc);
            return result;
        }
        let result = self.builtin(b, argc, span);
        d.borrow_mut().record(b, &result);
        result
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
        // LN-1330: nothing calls the main procedure (L0640, checked in the
        // checker; IR read back from text is checked here, as native code
        // checks it), so its frame is the first in `locals` and stays there
        // for the whole run: static memory, as native code puts it in
        // `.bss` (LN-1125).
        if let Some(at) = (0..self.ir.code.len())
            .find(|&at| matches!(self.ir.code[at], Op::Call(c, ..) if c == index))
        {
            return Err(rt(
                "L0640",
                self.ir.spans[at],
                format!("`{entry}` is the main procedure, and nothing may call it"),
            ));
        }
        let gives = f.gives;
        self.run(f.entry, Some(index))?;
        let _ = self.out.flush();
        // The main procedure's result is a member of its status choice, which
        // leaves the process as that member's exit code (R37, R122).
        if gives {
            if let Value::Choice { index, .. } = self.pop() {
                self.process.set_status(index);
            }
        }
        Ok(())
    }

    /// Run the code that gives the module-level values theirs (once,
    /// before the first job of a program with tasks).
    pub fn init_globals(&mut self) -> R<()> {
        self.run(self.ir.init_entry, None)
    }

    /// The value of the module-level value `norm` (lowercased), once
    /// `init_globals` has run.
    pub fn global(&self, norm: &str) -> Option<Value> {
        let at = self
            .ir
            .global_names
            .iter()
            .position(|g| g.name.norm == norm)?;
        self.globals.get(at).cloned()
    }

    /// The value of the one module-level value whose name ends with
    /// `suffix` (a module's private constant, `module:name`).
    pub fn global_ending(&self, suffix: &str) -> Option<Value> {
        let mut found = self
            .ir
            .global_names
            .iter()
            .enumerate()
            .filter(|(_, g)| g.name.norm.ends_with(suffix));
        match (found.next(), found.next()) {
            (Some((at, _)), None) => self.globals.get(at).cloned(),
            _ => None,
        }
    }

    /// Write a line of the runtime's own on standard output (a watched
    /// connection, `tasks::run`).
    pub fn write_line(&mut self, line: &str) -> R<()> {
        writeln!(self.out, "{line}").map_err(|e| {
            rt(
                "L1022",
                Span::default(),
                format!("cannot write standard output: {e}"),
            )
        })
    }

    /// Call the procedure `index` with `args`, as the runtime calls a step
    /// (LN-500): its result, if it gives one.
    pub fn call_step(&mut self, index: u32, args: Vec<Value>) -> R<Option<Value>> {
        let f = &self.ir.funcs[index as usize];
        let (entry, gives, argc) = (f.entry, f.gives, args.len());
        self.stack.extend(args);
        self.run_with(entry, Some(index), argc)?;
        Ok(if gives { Some(self.pop()) } else { None })
    }

    /// Run routine `func` from instruction `pc`, with its locals and the
    /// module values given, until it returns: the value it leaves on the
    /// stack. `lane debug` evaluates an expression this way (LN-1591): one
    /// statement of a routine it made up, on a VM of its own, so the
    /// program it stopped is never touched.
    pub fn debug_evaluate(
        &mut self,
        func: u32,
        pc: u32,
        locals: Vec<Value>,
        globals: Vec<Value>,
    ) -> R<Option<Value>> {
        self.globals = globals;
        self.globals.resize(self.ir.globals as usize, Value::Int(0));
        let argc = locals.len();
        self.stack.extend(locals);
        self.run_with(pc, Some(func), argc)?;
        Ok(self.stack.pop())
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

    /// The capacity a slot's static type gives text held in it.
    fn text_capacity(&self, slot: Slot) -> Option<usize> {
        let info = match slot {
            Slot::Local(i) => {
                let f = self.frames.last()?.func;
                self.ir.funcs.get(f as usize)?.locals.get(i as usize)?
            }
            Slot::Global(i) => self.ir.global_names.get(i as usize)?,
        };
        match info.ty.present() {
            crate::types::Type::Text(crate::types::Dim::Fixed(n)) => Some(*n as usize),
            _ => None,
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

    /// Is the value the instruction at `at` gives a 128-bit whole number
    /// (LN-1403), or a nullable one?
    #[inline]
    fn gives_wide(&self, at: usize) -> bool {
        self.widths.get(at).is_some_and(|w| *w >= WIDE)
    }

    /// The bits of a whole number beyond 128 that the instruction at `at`
    /// gives (LN-1940), if it gives one.
    #[inline]
    fn huge_bits(&self, at: usize) -> Option<u32> {
        match self.widths.get(at) {
            Some(&w) if w > WIDE => Some(64 * u32::from(w)),
            _ => None,
        }
    }

    /// `minimum`, `maximum` and `absolute_value` of 64-bit numbers on the
    /// stack, done in place, as `builtins::run` does them (LN-1582): false
    /// if the built-in is another, or its arguments need the general way.
    #[inline]
    fn fast_builtin(&mut self, b: Builtin) -> bool {
        let n = self.stack.len();
        match (b, &self.stack[..]) {
            (Builtin::Minimum | Builtin::Maximum, [.., Value::Int(x), Value::Int(y)]) => {
                let (x, y) = (*x, *y);
                // `minimum` takes the left one only when it is less,
                // `maximum` unless it is less.
                let v = if (b == Builtin::Minimum) == (x < y) {
                    x
                } else {
                    y
                };
                self.stack.truncate(n - 1);
                self.stack[n - 2] = Value::Int(v);
                true
            }
            (Builtin::AbsoluteValue, [.., Value::Int(x)]) if *x != i64::MIN => {
                self.stack[n - 1] = Value::Int(x.abs());
                true
            }
            _ => false,
        }
    }

    /// The top `n` values, the arguments of a built-in, and its result
    /// pushed if it gives one; a debugger hears of one that touches the
    /// world outside.
    #[inline]
    fn call_builtin<const DEBUG: bool>(&mut self, b: Builtin, argc: u8, span: Span) -> R<()> {
        let v = if DEBUG && touches_outside(b) {
            self.debug_outside(b, argc as usize, span)?
        } else {
            self.builtin(b, argc as usize, span)?
        };
        if let Some(v) = v {
            self.stack.push(v);
        }
        Ok(())
    }

    /// The top `n` values, the arguments of a 64-bit built-in: a 128-bit
    /// number among them is 64 bits there (LN-1403).
    #[inline(never)]
    fn narrow_arguments(&mut self, n: usize) {
        let at = self.stack.len() - n;
        for v in &mut self.stack[at..] {
            if let Value::Wide(w) = *v {
                if let Ok(i) = i64::try_from(w) {
                    *v = Value::Int(i);
                }
            } else if let Value::Huge(_) = v {
                *v = std::mem::replace(v, Value::Null).narrowed();
            }
        }
    }

    fn pop(&mut self) -> Value {
        self.stack.pop().expect("stack underflow")
    }

    /// Pop `n` indices into a fixed buffer (no allocation).
    fn pop_indices(&mut self, n: u8, span: Span) -> R<([i64; MAX_INDICES], usize)> {
        let n = n as usize;
        if n > MAX_INDICES {
            return Err(rt("L1010", span, "too many array dimensions for stage 0"));
        }
        let mut idx = [0i64; MAX_INDICES];
        for k in (0..n).rev() {
            idx[k] = match self.pop() {
                Value::Int(i) => i,
                // A choice member indexes an array declared with its choice
                // (R102) by its position.
                Value::Choice { index, .. } => index as i64,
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
            recursion: None,
        });
    }

    /// Run from `pc` until the frame that starts here returns.
    fn run(&mut self, start: u32, func: Option<u32>) -> R<()> {
        self.run_with(start, func, 0)
    }

    /// `run`, with `argc` arguments for `func` on the stack: the loop with
    /// a debugger's stops in it if one is attached, else the one with none
    /// (LN-1582: `lane run` keeps its speed).
    fn run_with(&mut self, start: u32, func: Option<u32>, argc: usize) -> R<()> {
        if self.debugger.is_some() {
            self.run_loop::<true>(start, func, argc)
        } else {
            self.run_loop::<false>(start, func, argc)
        }
    }

    /// The VM's loop. `DEBUG` asks the debugger at each statement's start;
    /// without it the loop has no such question at all.
    fn run_loop<const DEBUG: bool>(&mut self, start: u32, func: Option<u32>, argc: usize) -> R<()> {
        let depth = self.frames.len();
        if let Some(f) = func {
            self.push_frame(f, u32::MAX, argc, Span::default());
        }
        let mut pc = start as usize;
        let code = Rc::clone(&self.code);
        loop {
            if DEBUG && self.starts[pc] {
                if let Some(d) = self.debugger.clone() {
                    pc = d.borrow_mut().statement(self, pc)?;
                }
            }
            let span = self.ir.spans[pc];
            let op = &code[pc];
            #[cfg(test)]
            if let Some(e) = &mut self.executed {
                e[pc] += 1;
            }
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
                    if DEBUG {
                        self.debug_assigned(*slot);
                    }
                    let mut v = self.pop();
                    if let (Value::Null, Value::Array(a)) = (self.slot_ref(*slot), &v) {
                        // A nullable text that holds null keeps its
                        // capacity in its type (LN-205).
                        if let Some(cap) = self.text_capacity(*slot) {
                            v = Value::Array(value::fit_into_text(a.clone(), cap, span)?);
                        }
                    }
                    let target = self.slot_mut(*slot);
                    match (&*target, &v) {
                        // Fast paths: same kind of scalar, nothing to check.
                        (Value::Int(_), Value::Int(_))
                        | (Value::Bool(_), Value::Bool(_))
                        | (Value::Char(_), Value::Char(_)) => *target = v,
                        (Value::Bits { width: a, .. }, Value::Bits { width: b, .. }) if a == b => {
                            *target = v
                        }
                        _ => value::store_into(target, v, span)?,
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
                Op::IsNull(negated) => {
                    let v = self.pop();
                    self.stack.push(Value::Bool((v == Value::Null) != *negated));
                }
                Op::First => self.stack.push(Value::Int(0)),
                Op::Last => match self.pop() {
                    // A length is never negative, so this can't overflow.
                    Value::Int(n) => self.stack.push(Value::Int(n - 1)),
                    n => {
                        let v = operators::binary(BinOp::Sub, n, Value::Int(1), span)?;
                        self.stack.push(v);
                    }
                },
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
                    value::store_into(target, v, span)?;
                }
                Op::Declare(slot, info) => {
                    let v = self.fit(*info, span)?;
                    *self.slot_mut(*slot) = v;
                    if DEBUG {
                        self.debug_declared(*slot);
                    }
                }
                // The VM keeps the view's window, its own copy, either way
                // (LN-1103): what later writes to the array change is
                // theirs, so the constant is the view as it was made.
                Op::DeclareView(slot, _) => {
                    let v = self.pop().kept();
                    *self.slot_mut(*slot) = v;
                }
                Op::LoadIndex(slot, n) => {
                    let (idx, k) = self.pop_indices(*n, span)?;
                    let v = value::index_into(self.slot_ref(*slot), &idx[..k], span)?.clone();
                    self.stack.push(v);
                }
                Op::StoreIndex(slot, n) => {
                    let v = self.pop();
                    let (idx, k) = self.pop_indices(*n, span)?;
                    // An index outside: which one, and its array's length.
                    let mut outside = None;
                    let mut target = self.slot_mut(*slot);
                    for (d, &i) in idx[..k].iter().enumerate() {
                        if let Value::Array(items) = &*target {
                            if i < 0 || i as usize >= items.len() {
                                outside = Some((d, i, items.len()));
                                break;
                            }
                        }
                        match target {
                            Value::Array(items) => target = &mut items.make_mut()[i as usize],
                            _ => {
                                return Err(rt(
                                    "L1010",
                                    span,
                                    "indexing something that is not an array",
                                ))
                            }
                        }
                    }
                    if let Some((d, i, len)) = outside {
                        // The array's dimensions, counted only for the
                        // message (LN-1582).
                        let rank = crate::value::rank_of(self.slot_ref(*slot));
                        let dim = crate::value::dimension(d, rank);
                        return Err(rt("L1001", span, crate::value::outside(i, len, dim)));
                    }
                    value::store_into(target, v, span)?;
                }
                Op::LengthOf(slot, n, used) => {
                    let (idx, k) = self.pop_indices(*n, span)?;
                    let v = value::index_into(self.slot_ref(*slot), &idx[..k], span)?;
                    let len = length(v, *used, span)?;
                    self.stack.push(Value::Int(len));
                }
                Op::LengthTop(used) => {
                    let v = self.pop();
                    let len = length(&v, *used, span)?;
                    self.stack.push(Value::Int(len));
                }
                Op::Transpose(id) => {
                    // A copy with the dimensions reordered: a parameter is
                    // a read-only copy, so the VM may copy where native
                    // code swaps the steps (LN-475).
                    let v = self.pop();
                    let order = &self.ir.orders[*id as usize];
                    self.stack.push(value::transposed(&v, order));
                }
                Op::LengthDim(k) => {
                    let v = self.pop();
                    let len = value::dim_length(&v, *k as usize, span)?;
                    self.stack.push(Value::Int(len));
                }
                Op::Binary(op) => {
                    let r = self.pop();
                    let l = self.pop();
                    // The general way off the fast path: a 64-bit
                    // operation's operands fit 64 bits (LN-1403).
                    let v = match fast_binary(*op, &l, &r) {
                        Some(v) => v,
                        None => binary_narrow(*op, l, r, span)?,
                    };
                    self.stack.push(v);
                }
                // Two 64-bit numbers give the same result in 64 bits as in
                // 128 when the fast path's checks pass; the rest are done in
                // 128 bits, whichever form holds them.
                Op::WideBinary(op) => {
                    let r = self.pop();
                    let l = self.pop();
                    let v = match fast_binary(*op, &l, &r) {
                        Some(v) => v,
                        // Beyond 128 bits, in the instruction's width
                        // (LN-1940).
                        None => match self.huge_bits(pc - 1) {
                            Some(bits) => binary_huge(*op, l, r, bits, span)?,
                            None => binary_wide(*op, l, r, span)?,
                        },
                    };
                    self.stack.push(v);
                }
                Op::WideNegate => {
                    let bits = self.huge_bits(pc - 1);
                    let v = match (self.pop(), bits) {
                        (v, Some(bits)) if v.whole().is_some() => {
                            operators::negate_huge(v.whole().expect("whole"), bits, span)?
                        }
                        (Value::Int(i), _) => operators::negate_wide(i128::from(i), span)?,
                        (Value::Wide(i), _) => operators::negate_wide(i, span)?,
                        (v, _) => {
                            return Err(rt(
                                "L1010",
                                span,
                                format!("invalid operand: a {}", v.kind()),
                            ))
                        }
                    };
                    self.stack.push(v);
                }
                Op::Negate => match self.pop() {
                    Value::Int(i) => self.stack.push(crate::operators::negate(i, span)?),
                    Value::Wide(i) => self.stack.push(negate_narrow(i, span)?),
                    // Exact: only the sign changes.
                    Value::Float(x) => self.stack.push(Value::Float(-x)),
                    Value::Float32(x) => self.stack.push(Value::Float32(-x)),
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
                        l => self.stack.push(operators::bits_op(*op, l, r, span)?),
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
                    self.stack.push(value::filled(&v, &sizes));
                }
                Op::FillLike => {
                    let fill = self.pop();
                    let place = self.pop();
                    self.stack.push(value::filled_like(&place, &fill, span)?);
                }
                Op::FitLike => {
                    let list = self.pop();
                    let place = self.pop();
                    self.stack.push(value::fitted_like(&place, list, span)?);
                }
                Op::Call(f, argc, _) => {
                    let f = *f;
                    let entry = self.ir.funcs[f as usize].entry;
                    self.push_frame(f, pc as u32, *argc as usize, span);
                    pc = entry as usize;
                }
                Op::CallBuiltin(b, argc) => {
                    if !self.fast_builtin(*b) {
                        // A 64-bit built-in's whole numbers fit 64 bits
                        // (LN-1403).
                        self.narrow_arguments(*argc as usize);
                        self.call_builtin::<DEBUG>(*b, *argc, span)?;
                    }
                }
                // One that gives 128 bits takes them too; one that gives
                // more takes as many (LN-1940).
                Op::WideBuiltin(b, argc) => {
                    if self.huge_bits(pc - 1).is_some() {
                        let at = self.stack.len() - *argc as usize;
                        for v in &mut self.stack[at..] {
                            *v = std::mem::replace(v, Value::Null).hugened();
                        }
                    }
                    self.call_builtin::<DEBUG>(*b, *argc, span)?
                }
                Op::Return | Op::ReturnValue => {
                    if self.frames.len() == depth {
                        // The end of the global initialization code.
                        return Ok(());
                    }
                    let frame = self.frames.pop().expect("frame");
                    self.locals.truncate(frame.base);
                    if DEBUG && self.unassigned.len() > frame.base {
                        self.unassigned.truncate(frame.base);
                    }
                    // A text result has its function's capacity, the
                    // largest its `return`s give (LN-195), as natively.
                    if let (
                        Op::ReturnValue,
                        Some(crate::types::Type::Text(crate::types::Dim::Fixed(c))),
                    ) = (op, self.ir.funcs.get(frame.func as usize).map(|f| &f.ty))
                    {
                        if let Some(Value::Array(a)) = self.stack.last_mut() {
                            if a.is_text() && a.len() <= *c as usize {
                                *a = a.clone().with_capacity(Some(*c as usize));
                            }
                        }
                    }
                    if let Some((c, measure)) = frame.recursion {
                        let state = &mut self.cycles[c as usize];
                        state.0 -= 1;
                        state.1 = measure;
                    }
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
                Op::RecursionEnter(cycle, first) => {
                    let count = self.ir.cycles[*cycle as usize].measures as usize;
                    let mut measure = Vec::with_capacity(count);
                    for v in self.stack.split_off(self.stack.len() - count) {
                        match v {
                            Value::Int(n) => measure.push(n),
                            v => {
                                return Err(rt(
                                    "L1010",
                                    span,
                                    format!("expected a whole number, found a {}", v.kind()),
                                ))
                            }
                        }
                    }
                    let (running, outer) = self.cycles[*cycle as usize].clone();
                    let depth = self.ir.cycles[*cycle as usize].depth;
                    // Smaller in order (LN-773): compared as a list.
                    let failed = if measure.iter().any(|&m| m < 0) {
                        Some(*first)
                    } else if running > 0 && measure >= outer {
                        Some(*first + 1)
                    } else if u64::try_from(running).is_ok_and(|r| r > depth) {
                        Some(*first + 2)
                    } else {
                        None
                    };
                    if let Some(id) = failed {
                        return Err(self.failure(id, span));
                    }
                    self.cycles[*cycle as usize] = (running + 1, measure);
                    if let Some(frame) = self.frames.last_mut() {
                        frame.recursion = Some((*cycle, outer));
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
                        Value::Array(items) => items.len() as i64,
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
                Op::CharAsText(slot, text) => {
                    let slot = self.slot_mut(Slot::Local(*slot));
                    if matches!(slot, Value::Char(_)) {
                        let v = std::mem::replace(slot, Value::Null);
                        *slot = collections::char_as_text(v, *text);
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
                    value::store_into(&mut target, v, span)?;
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
                Op::MethodAt(Slot::Local(_) | Slot::Global(_), Method::Dropped, _)
                | Op::MethodTop(Method::Dropped, _) => {
                    // LN-504: a channel's count of dropped items.
                    let receiver = match op {
                        Op::MethodAt(slot, ..) => self.slot_ref(*slot).clone(),
                        _ => self.pop(),
                    };
                    let v = match self.process.tasks.as_ref() {
                        Some(live) => live.dropped(&receiver, span)?,
                        None => {
                            return Err(rt(
                                "L1050",
                                span,
                                "`dropped` runs only in a job of a program with tasks",
                            ))
                        }
                    };
                    self.stack.push(v);
                }
                Op::MethodAt(slot, m, argc) => {
                    let start = self.stack.len() - *argc as usize;
                    let args: Vec<Value> = self.stack.drain(start..).collect();
                    let v = if *m == Method::ParseInteger && self.gives_wide(pc - 1) {
                        wide_parse(self.slot_ref(*slot), self.huge_bits(pc - 1), span)?
                    } else if m.searches() {
                        let r = self.slot_ref(*slot).clone();
                        self.pattern(*m, &r, &args, span)?
                    } else {
                        collections::read(*m, self.slot_ref(*slot), &args, span)?
                    };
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
                    let v = if *m == Method::ParseInteger && self.gives_wide(pc - 1) {
                        wide_parse(&receiver, self.huge_bits(pc - 1), span)?
                    } else if m.searches() {
                        self.pattern(*m, &receiver, &args, span)?
                    } else {
                        collections::read(*m, &receiver, &args, span)?
                    };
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
                Op::CounterReset(c, top) => {
                    *self.slot_mut(Slot::Local(*c)) = Value::Int(0);
                    pc = *top as usize;
                }
                Op::CounterStep(c) => {
                    if let Value::Int(n) = self.slot_mut(Slot::Local(*c)) {
                        *n += 1;
                    }
                }
                Op::EachStart(slot, _) => {
                    // The VM's items are always a copy of their own.
                    let v = self.pop();
                    let items = collections::items_of(v, span)?;
                    *self.slot_mut(Slot::Local(*slot)) = Value::Array(items);
                }
                Op::EachTest(items, c) => {
                    let k = match self.slot_ref(Slot::Local(*c)) {
                        Value::Int(k) => *k,
                        _ => 0,
                    };
                    let n = match self.slot_ref(Slot::Local(*items)) {
                        Value::Array(items) => items.len() as i64,
                        _ => 0,
                    };
                    self.stack.push(Value::Bool(k < n));
                }
                Op::EachItem(items, c, item) => {
                    let k = match self.slot_ref(Slot::Local(*c)) {
                        Value::Int(k) => *k,
                        _ => 0,
                    };
                    let v = value::index_into(self.slot_ref(Slot::Local(*items)), &[k], span)?;
                    let v = v.clone();
                    *self.slot_mut(Slot::Local(*item)) = v;
                }
                Op::OnValue(slot) => {
                    let v = self.pop();
                    *self.slot_mut(Slot::Local(*slot)) = v;
                }
                Op::OnTest(slot, set, target) => {
                    let label = &self.ir.label_sets[*set as usize][0];
                    if label_matches(label, self.slot_ref(Slot::Local(*slot))) {
                        pc = *target as usize;
                    }
                }
                Op::Holes(id) => {
                    let (texts, cap, dens) = &self.ir.holes[*id as usize];
                    let n = texts.iter().filter(|t| t.is_none()).count();
                    let values = self.stack.split_off(self.stack.len() - n);
                    let texts: Vec<Option<&str>> = texts.iter().map(|t| t.as_deref()).collect();
                    let plans = &self.ir.hole_plans[*id as usize];
                    let v = collections::holes_text(&texts, values, *cap, plans, dens);
                    self.stack.push(v);
                }
                Op::Convert(id) | Op::WideConvert(id) => {
                    let (num, add, den, rounding, from, to, width) =
                        &self.ir.conversions[*id as usize];
                    let v = self.pop();
                    // Where 128 bits are held, a 64-bit value converts in
                    // 128 bits (LN-1572, LN-1943), as natively.
                    let v = match (op, v) {
                        // Beyond 128 bits (LN-1940): in the widest.
                        (Op::WideConvert(_), v)
                            if v.whole().is_some() && self.huge_bits(pc - 1).is_some() =>
                        {
                            v.hugened()
                        }
                        (Op::WideConvert(_), Value::Int(x)) => Value::Wide(i128::from(x)),
                        (_, v) => v,
                    };
                    let v =
                        operators::convert(v, *num, *add, *den, *rounding, *width, from, to, span)?;
                    self.stack.push(v);
                }
                // A fixed-point product converted, one operation exact
                // inside (LN-1746): only the result must fit, 64 bits or
                // 128 as the instruction's type is.
                Op::ProductConvert(id) | Op::WideProductConvert(id) => {
                    let conversion = &self.ir.conversions[*id as usize];
                    let r = self.pop();
                    let l = self.pop();
                    let wide = matches!(op, Op::WideProductConvert(_));
                    let v = operators::product_convert(l, r, conversion, wide, span)?;
                    self.stack.push(v);
                }
                Op::RangeCheck(id) => {
                    let (low, high, dest, audit, den) = &self.ir.ranges[*id as usize];
                    let v = self.pop();
                    let v = match (
                        operators::range_check(v, (*low, *high, *den), dest, span),
                        audit,
                    ) {
                        (Err(d), Some(proof)) => {
                            return Err(crate::ranges::audit_error("range", proof, &d))
                        }
                        (r, _) => r?,
                    };
                    self.stack.push(v);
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
    /// so) and fit it: give text its capacity, check the size, size bit
    /// patterns.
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
            if info.as_text {
                // Text of capacity `size` (LN-195): any text no longer
                // than it, or a character, which is a text of one.
                let text = match v {
                    Value::Char(c) => value::Arr::text(vec![Value::Char(c)], 1),
                    Value::Array(a) => a,
                    Value::Null => return Ok(Value::Null),
                    other => {
                        return Err(rt(
                            "L1010",
                            span,
                            format!("cannot store a {} where a text is held", other.kind()),
                        ))
                    }
                };
                v = Value::Array(value::fit_into_text(text, size, span)?);
            } else if let Value::Array(items) = &mut v {
                if items.len() != size {
                    return Err(rt(
                        "L1011",
                        span,
                        format!("{} items can't initialize an array of {size}", items.len()),
                    ));
                }
                if items.is_text() {
                    // Text into a character array of its length (LN-234).
                    *items = items.clone().with_capacity(None);
                }
            }
        }
        if let Some(w) = info.bits {
            v = value::size_bits(v, w, span)?;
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
    fn pop_path_indices(&mut self, steps: &[PStep], span: Span) -> R<Vec<i64>> {
        let n: usize = steps
            .iter()
            .map(|s| match s {
                PStep::Index(n) => *n,
                PStep::Field(..) => 0,
            })
            .sum();
        let mut idx = vec![0i64; n];
        for k in (0..n).rev() {
            idx[k] = match self.pop() {
                Value::Int(i) => i,
                Value::Choice { index, .. } => index as i64,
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

    /// A pattern method (LN-476), whose result is a type of the language's
    /// recipe.
    fn pattern(&self, m: Method, receiver: &Value, args: &[Value], span: Span) -> R<Value> {
        let ir = self.ir;
        let records = |name: &str| {
            ir.records
                .iter()
                .find(|r| r.name.eq_ignore_ascii_case(name))
                .cloned()
        };
        crate::regex::engine::run(m, receiver, args, &records, span)
    }

    /// Run a built-in whose `argc` arguments are on top of the stack.
    fn builtin(&mut self, b: Builtin, argc: usize, span: Span) -> R<Option<Value>> {
        let args = self.stack.split_off(self.stack.len() - argc);
        // A scenario's `run_until` runs the system's jobs (LN-1265).
        if let Builtin::Task(k) = b {
            if crate::builtins::TASK_BUILTINS[k as usize] == "run_until" {
                return crate::tasks::run::run_until(self, args, span);
            }
        }
        let ir = self.ir;
        let records = |name: &str| {
            ir.records
                .iter()
                .find(|r| r.name.eq_ignore_ascii_case(name))
                .cloned()
        };
        let world = crate::builtins::World {
            out: self.out,
            base_dir: &self.base_dir,
            process: &mut self.process,
            records: &records,
        };
        crate::builtins::run(b, args, world, span)
    }
}

/// Follow a path's steps into `v`, taking indices from `idx` in order.
fn walk<'v>(mut v: &'v Value, steps: &[PStep], idx: &[i64], span: Span) -> R<&'v Value> {
    let mut k = 0;
    for s in steps {
        match s {
            PStep::Index(n) => {
                v = value::index_into(v, &idx[k..k + n], span)?;
                k += n;
            }
            PStep::Field(f, at) => v = field_at(v, f, *at, span)?,
        }
    }
    Ok(v)
}

/// Field `f` of a record, by its position `at` when compiling found one.
fn field_at<'v>(v: &'v Value, f: &str, at: Option<u32>, span: Span) -> R<&'v Value> {
    match (at, v) {
        (Some(k), Value::Record(r)) => {
            debug_assert_eq!(r.info.fields[k as usize], f);
            Ok(&r.fields[k as usize])
        }
        _ => field_ref(v, f, span),
    }
}

/// The view `cuts` takes of `array` (R84), checked when it is made.
fn view_of(array: &Value, cuts: &[collections::Cut], span: Span) -> R<Value> {
    let sels = collections::view_cuts(array, cuts, span)?;
    Ok(collections::view_read(array, &sels))
}

/// `walk`, for writing.
fn walk_mut<'v>(
    mut v: &'v mut Value,
    steps: &[PStep],
    idx: &[i64],
    span: Span,
) -> R<&'v mut Value> {
    let mut k = 0;
    for s in steps {
        match s {
            PStep::Index(n) => {
                for &i in &idx[k..k + n] {
                    v = navigate_mut(v, &[Step::Index(i)], span)?;
                }
                k += n;
            }
            PStep::Field(f, at) => {
                v = match (*at, v) {
                    (Some(j), Value::Record(r)) => {
                        let r = Rc::make_mut(r);
                        debug_assert_eq!(r.info.fields[j as usize], *f);
                        &mut r.fields[j as usize]
                    }
                    (_, other) => navigate_mut(other, &[Step::Field(f.clone())], span)?,
                }
            }
        }
    }
    Ok(v)
}

/// `.capacity()` or `.used()` (R58, LN-006): a collection's capacity or
/// item count; text's capacity or characters in use; an array's length
/// either way (the checker allows only `.capacity()` on an array, L0242;
/// `last` reads how many elements there are, `.used()`, of anything).
fn length(v: &Value, used: bool, span: Span) -> R<i64> {
    if let Value::Collection(c) = v {
        // R58: the capacity, or how many items are in it now.
        return Ok(if used { c.len() } else { c.capacity } as i64);
    }
    let Value::Array(items) = v else {
        return Err(rt("L1010", span, "`.capacity()` needs an array"));
    };
    Ok(if used { items.len() } else { items.capacity() } as i64)
}

/// `t.parse_integer()` where 128 bits are wanted (LN-1403), or `bits`
/// beyond 128 (LN-1940).
fn wide_parse(t: &Value, bits: Option<u32>, span: Span) -> R<Value> {
    if let Some(bits) = bits {
        return Ok(match collections::parse_huge(t, bits, span)? {
            Some(n) => Value::of_whole(n),
            None => Value::Null,
        });
    }
    Ok(match collections::parse_wide(t, span)? {
        Some(n) => Value::Wide(n),
        None => Value::Null,
    })
}

/// The VM's copy of `code` (LN-1582): `Binary`, `Negate` and
/// `CallBuiltin` where the instruction's type is 128 bits become their
/// 128-bit forms, so the 64-bit forms carry no width at all.
fn quickened(code: &[Op], widths: &[u8]) -> Rc<[Op]> {
    code.iter()
        .enumerate()
        .map(
            |(at, op)| match (op, widths.get(at).is_some_and(|w| *w >= WIDE)) {
                (Op::Binary(b), true) => Op::WideBinary(*b),
                (Op::Negate, true) => Op::WideNegate,
                (Op::ProductConvert(id), true) => Op::WideProductConvert(*id),
                (Op::Convert(id), true) => Op::WideConvert(*id),
                (Op::CallBuiltin(b, argc), true) => Op::WideBuiltin(*b, *argc),
                (op, _) => op.clone(),
            },
        )
        .collect()
}

/// A 64-bit binary operation off the fast path (`fast_binary`): a
/// 128-bit number among its operands is 64 bits there if it fits
/// (LN-1403).
#[inline(never)]
fn binary_narrow(op: BinOp, l: Value, r: Value, span: Span) -> R<Value> {
    if matches!(l, Value::Wide(_)) || matches!(r, Value::Wide(_)) {
        return operators::binary(op, l.narrowed(), r.narrowed(), span);
    }
    operators::binary(op, l, r, span)
}

/// A 128-bit binary operation off the fast path, done in 128 bits.
#[inline(never)]
fn binary_wide(op: BinOp, l: Value, r: Value, span: Span) -> R<Value> {
    operators::binary(op, l.widened(), r.widened(), span)
}

/// A binary operation beyond 128 bits off the fast path, done in `bits`
/// bits (LN-1940).
#[inline(never)]
fn binary_huge(op: BinOp, l: Value, r: Value, bits: u32, span: Span) -> R<Value> {
    if matches!(
        op,
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) | BinOp::Rem | BinOp::Mod
    ) {
        if let (Some(a), Some(b)) = (l.whole(), r.whole()) {
            return operators::huge_arithmetic(op, a, b, bits, span);
        }
    }
    operators::binary(op, l.hugened(), r.hugened(), span)
}

/// `-x` of a 128-bit number where 64 bits are wanted: 64 bits if it fits.
#[cold]
#[inline(never)]
fn negate_narrow(i: i128, span: Span) -> R<Value> {
    match i64::try_from(i) {
        Ok(i) => operators::negate(i, span),
        Err(_) => operators::negate_wide(i, span),
    }
}

/// Common operations on plain values, without the general checks. Returns
/// `None` when the general path is needed (errors, mixed kinds, literals).
#[inline]
fn fast_binary(op: BinOp, l: &Value, r: &Value) -> Option<Value> {
    match (l, r) {
        (Value::Int(a), Value::Int(b)) => {
            let (a, b) = (*a, *b);
            Some(match op {
                // The same arithmetic as everywhere (`semantics`); an
                // overflow takes the general path, which reports it.
                BinOp::Add => Value::Int(crate::semantics::add(a, b).ok()?),
                BinOp::Sub => Value::Int(crate::semantics::subtract(a, b).ok()?),
                BinOp::Mul => Value::Int(crate::semantics::multiply(a, b).ok()?),
                BinOp::Div(r) => Value::Int(crate::semantics::divide(a, b, r).ok()?),
                BinOp::Rem => Value::Int(crate::semantics::remainder(a, b).ok()?),
                BinOp::Mod => Value::Int(crate::semantics::modulo(a, b).ok()?),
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
        // A shift or rotation by a whole number of bits (R63).
        (Value::Bits { value, width }, Value::Int(n))
            if *width != 0
                && *n >= 0
                && matches!(
                    op,
                    BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
                ) =>
        {
            Some(Value::Bits {
                value: operators::shifted(op, *value, *width, *n),
                width: *width,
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
