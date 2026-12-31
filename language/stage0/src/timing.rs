//! Timing (section 4 of the concurrency proposal): the worst-case
//! execution time (WCET) of each function, on the shared IR, for one
//! simple abstract core; and, in `timing/report.rs`, each task's
//! worst-case response time and `lane timing`.
//!
//! **The core** is the IR's own machine: each instruction costs the
//! cycles its opcode has in a cost table (`COSTS`, changed per opcode in
//! a bakery `target` block, `cost_div: 40,`), and the core runs
//! `cycles_per__<unit>` cycles in one unit of time (`target ecu {
//! cycles_per__microseconds: 100, }`). Nothing in `.lane` source states a
//! time (LN-510). An instruction whose work grows with what it touches (a
//! list, a fill, a collection's method, a text's search, a record's
//! fields, a text's holes) costs its opcode's cycles once per item, by
//! the sizes the types give; a 128-bit number's product, quotient or
//! conversion costs its cycles once per bit, and its other arithmetic
//! twice (LN-1579); everything else costs its cycles once. It is
//! a model: a real core's table, and the cost of moving a large value,
//! come with its target (LN-1305).
//!
//! **Paths.** The IR is structured: every loop is a context a `restart`
//! jumps back to (`ir::LoopMark`), and every other jump goes forward. So
//! a function's WCET is the longest path through it, where each loop
//! counts as its passes times the longest path through one pass (to a
//! `restart` or out of it), innermost first, and each call as the
//! callee's WCET. That is sound: no pass costs more than its longest
//! path, and none runs more often than its bound.
//!
//! **Bounds come from the source** (section 4.1): what the ranges proved
//! of each loop (`ranges::LoopBound`: a for-each, `.restarts() < N`, a
//! counter, a `-- decreases` measure), a for-each's items by the size its
//! type gives, and a loop the lowering made for an array operation by the
//! length it walks (`#pass.restarts() < #len`), with an array parameter's
//! length taken from each call. The smallest bound found is used. A loop
//! with none makes its function's WCET unbounded, and the reason names
//! it. Recursion runs at most its stated depth (R5): a cycle of routines
//! costs at most its longest body times the calls a chain of that depth
//! can make.
//!
//! How others do it: aiT and OTAWA compute WCET on the binary with loop
//! bounds from annotations or value analysis and a cache and pipeline
//! model; Heptane and SWEET work on an intermediate form with flow facts
//! from the source, as Lane does; SPARK leaves timing to such tools.
//! Lane's loops all carry their bounds in the source, so no annotation
//! file is needed.

pub mod report;

use std::collections::{HashMap, HashSet};

use crate::ir::{self, LoopMark, Op, Slot};
use crate::span::Span;
use crate::types::{Dim, Type};
use crate::value::Value;

/// The abstract core's cycles for each IR opcode, as `ir::opcode` names
/// it: a simple in-order core with no cache, where a whole number is one
/// word and memory answers in one cycle. Division and conversion are
/// slow, a call saves and restores, and a built-in or a method on a
/// collection is a short routine.
pub const COSTS: &[(&str, u64)] = &[
    ("pop", 1),
    ("is_null", 1),
    ("is_not_null", 1),
    ("first", 1),
    ("last", 1),
    ("record", 1),
    ("fit", 2),
    ("load_path", 2),
    ("path", 2),
    ("store_path", 2),
    ("const", 1),
    ("load", 1),
    ("store", 1),
    ("set", 1),
    ("declare", 1),
    ("declare_view", 1),
    ("load_index", 2),
    ("store_index", 2),
    ("length", 1),
    ("size", 1),
    ("transpose", 4),
    ("add", 1),
    ("sub", 1),
    ("mul", 3),
    ("div", 20),
    ("rem", 20),
    ("mod", 20),
    ("eq", 1),
    ("ne", 1),
    ("lt", 1),
    ("le", 1),
    ("gt", 1),
    ("ge", 1),
    ("bit_and", 1),
    ("bit_or", 1),
    ("xor", 1),
    ("wrap_add", 1),
    ("wrap_sub", 1),
    ("wrap_mul", 3),
    ("shl", 1),
    ("shr", 1),
    ("rotl", 1),
    ("rotr", 1),
    ("neg", 1),
    ("not", 1),
    ("and_then", 2),
    ("or_else", 2),
    ("and", 1),
    ("or", 1),
    ("jump", 2),
    ("jump_if_false", 2),
    ("jump_if_true", 2),
    ("list", 1),
    ("fill", 1),
    ("fill_like", 1),
    ("fit_like", 1),
    ("call", 5),
    ("builtin", 10),
    ("return", 3),
    ("return_value", 3),
    ("check", 2),
    ("recursion_enter", 4),
    ("check_param_length", 2),
    ("fail", 1),
    ("fit_text_param", 4),
    ("char_as_text", 2),
    ("fall_off", 1),
    ("collection", 2),
    ("copy_collection", 2),
    ("map_load", 3),
    ("map_store", 3),
    ("method", 4),
    ("method_in_place", 4),
    ("view", 4),
    ("store_view", 4),
    ("holes", 40),
    ("convert", 20),
    ("range_check", 3),
    ("counter_reset", 1),
    ("counter_step", 1),
    ("each_start", 2),
    ("each_test", 1),
    ("each_item", 2),
    ("on_value", 1),
    ("on_test", 2),
    ("probe_statement", 0),
    ("probe_entry", 0),
    ("probe_condition", 0),
    ("probe_decision", 0),
    ("probe_for_each", 0),
    ("probe_on", 0),
    ("probe_check", 0),
];

/// Whether `name` is an opcode the cost table has.
pub fn is_opcode(name: &str) -> bool {
    COSTS.iter().any(|(n, _)| *n == name)
}

/// The cost table in use: the defaults, with a target's changes.
#[derive(Debug, Clone)]
pub struct Costs {
    table: HashMap<&'static str, u64>,
    /// How many entries a target changed.
    pub changed: usize,
}

impl Costs {
    pub fn defaults() -> Costs {
        Costs {
            table: COSTS.iter().copied().collect(),
            changed: 0,
        }
    }

    /// Set an opcode's cycles (a target's `cost_<opcode>`).
    pub fn set(&mut self, opcode: &str, cycles: u64) {
        if let Some((name, _)) = COSTS.iter().find(|(n, _)| *n == opcode) {
            self.table.insert(name, cycles);
            self.changed += 1;
        }
    }

    pub fn of(&self, opcode: &str) -> u64 {
        self.table.get(opcode).copied().unwrap_or(1)
    }
}

/// Why a WCET has no bound: what, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Why {
    pub span: Span,
    pub message: String,
}

/// A WCET in cycles, or why there is none.
pub type Cycles = Result<u128, Why>;

/// How many times its opcode's cycles a product, quotient or conversion
/// beyond 64 bits costs: its routine takes up to one step per bit, each
/// on the value's words (two at 128 bits, LN-1579; four at 256, LN-1940).
fn wide_routine(w: crate::types::Width) -> u64 {
    u64::from(w.bits()) * w.words() as u64 / 2
}

/// A loop's bound as the analysis used it.
#[derive(Debug, Clone)]
pub struct UsedLoop {
    /// The function it is in.
    pub func: u32,
    pub name: String,
    pub span: Span,
    /// The most passes on one entry: one more than its restarts.
    pub passes: u128,
    pub how: String,
}

/// What a function's analysis counts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Cycles.
    Time,
    /// The calls into cycle `c` on one path (each 1, all else 0).
    Calls(u32),
}

/// One function under analysis.
struct Ctx<'c> {
    f: u32,
    /// The most items each parameter's array holds, where the call says.
    lens: &'c [Option<u64>],
    mode: Mode,
    /// In a cycle's bodies: calls into it cost only the call.
    cycle: Option<u32>,
    /// The function's loops: contexts a `restart` jumps back to.
    loops: Vec<LoopMark>,
    /// Each instruction's operands, from the function's entry.
    operands: Vec<Vec<u32>>,
}

/// The longest path through a region: one pass of a loop, or a whole
/// function.
struct Summary {
    pass: u128,
    /// Where it leaves the region (other than a `restart`).
    exits: Vec<u32>,
    /// Whether some path returns.
    ends: bool,
}

/// The WCET analysis of a lowered program.
pub struct Wcet<'a> {
    ir: &'a ir::Program,
    costs: &'a Costs,
    /// What the ranges proved of each loop, by its name's span.
    bounds: HashMap<Span, (Option<u128>, String)>,
    memo: HashMap<(u32, Vec<Option<u64>>), Cycles>,
    cycles: HashMap<u32, Cycles>,
    busy: HashSet<u32>,
    /// Every loop bound used, once each.
    pub used: Vec<UsedLoop>,
}

fn overflow(span: Span) -> Why {
    Why {
        span,
        message: "its WCET is more cycles than 128 bits hold".into(),
    }
}

/// The most items an array of type `t` holds, when its sizes are known
/// when compiling.
fn elements(t: &Type) -> Option<u64> {
    match t {
        Type::Array(e, dims) => {
            let mut n: u64 = 1;
            for d in dims {
                match d {
                    Dim::Fixed(k) => n = n.checked_mul(*k)?,
                    Dim::Dynamic => return None,
                }
            }
            match &**e {
                Type::Array(..) => n.checked_mul(elements(e)?),
                _ => Some(n),
            }
        }
        _ => None,
    }
}

/// The items a for-each walks of a value of type `t`: an array's first
/// dimension, a collection's capacity.
fn items_of(t: &Type) -> Option<u64> {
    match t.present() {
        Type::Array(_, dims) => match dims.first() {
            Some(Dim::Fixed(k)) => Some(*k),
            _ => None,
        },
        Type::Collection(c) => c.capacity,
        _ => None,
    }
}

/// Where control can go after instruction `at`, and whether it leaves
/// the function.
fn successors(op: &Op, at: u32) -> (Vec<u32>, bool) {
    match op {
        Op::Jump(t) | Op::CounterReset(_, t) => (vec![*t], false),
        Op::JumpIfFalse(t) | Op::JumpIfTrue(t) | Op::LogicStart(_, t) | Op::OnTest(_, _, t) => {
            (vec![at + 1, *t], false)
        }
        // A failure stops the program: the code after it never runs.
        Op::Return | Op::ReturnValue | Op::FallOff(_) | Op::Fail(_) => (Vec::new(), true),
        _ => (vec![at + 1], false),
    }
}

impl<'a> Wcet<'a> {
    pub fn new(ir: &'a ir::Program, costs: &'a Costs, ranges: &crate::ranges::Report) -> Wcet<'a> {
        let bounds = ranges
            .loops
            .iter()
            .map(|l| (l.span, (l.restarts, l.how.clone())))
            .collect();
        Wcet {
            ir,
            costs,
            bounds,
            memo: HashMap::new(),
            cycles: HashMap::new(),
            busy: HashSet::new(),
            used: Vec::new(),
        }
    }

    /// The WCET of function `f` in cycles, its array parameters' lengths
    /// unknown.
    pub fn of(&mut self, f: u32) -> Cycles {
        let params = self.ir.funcs[f as usize].params as usize;
        self.function(f, &vec![None; params])
    }

    /// The WCET of function `f`, `lens` giving the most items each array
    /// parameter holds where a call says.
    fn function(&mut self, f: u32, lens: &[Option<u64>]) -> Cycles {
        let key = (f, lens.to_vec());
        if let Some(r) = self.memo.get(&key) {
            return r.clone();
        }
        let info = &self.ir.funcs[f as usize];
        let r = if let Some(c) = info.cycle {
            self.cycle(c)
        } else if !self.busy.insert(f) {
            Err(Why {
                span: info.span,
                message: format!("`{}` calls itself with no stated depth", info.name),
            })
        } else {
            let r = self.body(f, lens, Mode::Time, None);
            self.busy.remove(&f);
            r
        };
        self.memo.insert(key, r.clone());
        r
    }

    /// A cycle of routines that call each other, at most `depth` calls
    /// nested below the first (R5): each call's own body costs at most the
    /// longest of theirs, and each makes at most `k` calls into the cycle,
    /// so a first call runs at most 1 + k + ... + k^depth bodies.
    fn cycle(&mut self, c: u32) -> Cycles {
        if let Some(r) = self.cycles.get(&c) {
            return r.clone();
        }
        let cycle = self.ir.cycles[c as usize].clone();
        let mut body: u128 = 0;
        let mut calls: u128 = 0;
        for &m in &cycle.members {
            let none = vec![None; self.ir.funcs[m as usize].params as usize];
            body = body.max(self.body(m, &none, Mode::Time, Some(c))?);
            calls = calls.max(self.body(m, &none, Mode::Calls(c), Some(c))?);
        }
        let span = self.ir.funcs[cycle.members[0] as usize].span;
        let mut frames: u128 = 0;
        let mut level: u128 = 1;
        for _ in 0..=cycle.depth {
            frames = frames.checked_add(level).ok_or_else(|| overflow(span))?;
            level = level.checked_mul(calls).ok_or_else(|| overflow(span))?;
            if level == 0 {
                break;
            }
        }
        let r = body.checked_mul(frames).ok_or_else(|| overflow(span));
        self.cycles.insert(c, r.clone());
        r
    }

    fn body(&mut self, f: u32, lens: &[Option<u64>], mode: Mode, cycle: Option<u32>) -> Cycles {
        let info = &self.ir.funcs[f as usize];
        let (entry, end) = (info.entry, info.end);
        let loops: Vec<LoopMark> = self
            .ir
            .loops
            .iter()
            .filter(|l| l.restart >= entry && l.end <= end && self.restarts(l))
            .cloned()
            .collect();
        let ctx = Ctx {
            f,
            lens,
            mode,
            cycle,
            loops,
            operands: self.ir.operands(entry, end),
        };
        Ok(self.region(&ctx, entry, end, None)?.pass)
    }

    /// Whether a jump inside the context goes back to it: then it is a
    /// loop.
    fn restarts(&self, l: &LoopMark) -> bool {
        (l.restart..l.end).any(|at| {
            let (succ, _) = successors(&self.ir.code[at as usize], at);
            succ.iter()
                .any(|&t| (t == l.restart || t == l.top) && t <= at)
        })
    }

    /// The longest path from `start` through `start..end`: to a `restart`
    /// of `lp` (a pass of that loop), out of the region, or to a return.
    /// The loops inside count as their passes times their own longest pass.
    fn region(
        &mut self,
        ctx: &Ctx,
        start: u32,
        end: u32,
        lp: Option<&LoopMark>,
    ) -> Result<Summary, Why> {
        let mut dist: Vec<Option<u128>> = vec![None; (end - start) as usize];
        dist[0] = Some(0);
        let mut out = Summary {
            pass: 0,
            exits: Vec::new(),
            ends: false,
        };
        let inner: Vec<LoopMark> = ctx
            .loops
            .iter()
            .filter(|l| {
                l.restart >= start && l.end <= end && lp.is_none_or(|p| p.restart != l.restart)
            })
            .cloned()
            .collect();
        let mut at = start;
        while at < end {
            let Some(d) = dist[(at - start) as usize] else {
                at += 1;
                continue;
            };
            // A loop inside: its passes, then where it leaves.
            if let Some(l) = inner.iter().find(|l| l.restart == at) {
                let s = self.region(ctx, l.restart, l.end, Some(l))?;
                let passes = self.passes(ctx, l)?;
                let here = passes
                    .checked_mul(s.pass)
                    .and_then(|c| c.checked_add(d))
                    .ok_or_else(|| overflow(l.name.span))?;
                if s.ends {
                    out.ends = true;
                    out.pass = out.pass.max(here);
                }
                for t in s.exits {
                    self.edge(&mut dist, &mut out, &inner, start, end, lp, at, t, here)?;
                }
                at = l.end;
                continue;
            }
            let c = self.cost(ctx, at)?;
            let here = d
                .checked_add(c)
                .ok_or_else(|| overflow(self.ir.spans[at as usize]))?;
            let (succ, ends) = successors(&self.ir.code[at as usize], at);
            if ends {
                out.ends = true;
                out.pass = out.pass.max(here);
            }
            for t in succ {
                self.edge(&mut dist, &mut out, &inner, start, end, lp, at, t, here)?;
            }
            at += 1;
        }
        Ok(out)
    }

    /// An edge from `from` to `to`, reached after `here` cycles.
    #[allow(clippy::too_many_arguments)]
    fn edge(
        &self,
        dist: &mut [Option<u128>],
        out: &mut Summary,
        inner: &[LoopMark],
        start: u32,
        end: u32,
        lp: Option<&LoopMark>,
        from: u32,
        to: u32,
        here: u128,
    ) -> Result<(), Why> {
        // A `restart` of this loop, a jump back to it, ends a pass.
        if to <= from && lp.is_some_and(|l| to == l.restart || to == l.top) {
            out.pass = out.pass.max(here);
            return Ok(());
        }
        if to < start || to >= end {
            out.pass = out.pass.max(here);
            if !out.exits.contains(&to) {
                out.exits.push(to);
            }
            return Ok(());
        }
        // Entering a loop inside at its top (past its counter's step) is
        // entering it.
        let to = inner.iter().find(|l| l.top == to).map_or(to, |l| l.restart);
        let stray = inner.iter().any(|l| to > l.restart && to < l.end);
        if to <= from || stray {
            return Err(Why {
                span: self.ir.spans[from as usize],
                message: "a jump the timing analysis can't follow: it goes back, or into a loop, other than by a `restart`".into(),
            });
        }
        let slot = &mut dist[(to - start) as usize];
        *slot = Some(slot.map_or(here, |d| d.max(here)));
        Ok(())
    }

    /// The most passes of loop `l` on one entry: one more than the most
    /// restarts any bound allows; the smallest found is used.
    fn passes(&mut self, ctx: &Ctx, l: &LoopMark) -> Result<u128, Why> {
        let mut best: Option<(u128, String)> = None;
        let mut take = |r: u128, how: String| {
            if best.as_ref().is_none_or(|(b, _)| r < *b) {
                best = Some((r, how));
            }
        };
        let proved = self.bounds.get(&l.name.span).cloned();
        if let Some((Some(r), how)) = &proved {
            take(*r, how.clone());
        }
        if let Some(n) = self.each_items(ctx, l) {
            take(u128::from(n), format!("a for-each over at most {n} items"));
        }
        if let Some((n, how)) = self.condition_bound(ctx, l) {
            take(n, how);
        }
        let Some((restarts, how)) = best else {
            let why =
                proved.map_or_else(|| "no bound the source gives".to_string(), |(_, how)| how);
            return Err(Why {
                span: l.name.span,
                message: format!("loop `{}` has no bound: {why}", l.name.text),
            });
        };
        if !self.used.iter().any(|u| u.span == l.name.span) {
            self.used.push(UsedLoop {
                func: ctx.f,
                name: l.name.text.clone(),
                span: l.name.span,
                passes: restarts + 1,
                how,
            });
        }
        Ok(restarts + 1)
    }

    /// A for-each's items, by its array's type or, for an array
    /// parameter, by what the call gives.
    fn each_items(&self, ctx: &Ctx, l: &LoopMark) -> Option<u64> {
        let items = l.items?;
        let entry = self.ir.funcs[ctx.f as usize].entry;
        let at = (entry..l.restart)
            .rev()
            .find(|&k| matches!(self.ir.code[k as usize], Op::EachStart(s, _) if s == items))?;
        let array = *ctx.operands[(at - entry) as usize].first()?;
        items_of(self.ir.ty(array)).or_else(|| self.param_len(ctx, array))
    }

    /// The length of the array instruction `at` pushes, when it is an
    /// array parameter the call gave a length.
    fn param_len(&self, ctx: &Ctx, at: u32) -> Option<u64> {
        match self.ir.code[at as usize] {
            Op::Load(Slot::Local(p)) => ctx.lens.get(p as usize).copied().flatten(),
            _ => None,
        }
    }

    /// A loop whose arm runs while `restarts() < n` (or `<= n`), as the
    /// lowering writes an array operation's loop: the restarts `n` allows.
    fn condition_bound(&self, ctx: &Ctx, l: &LoopMark) -> Option<(u128, String)> {
        if l.restart == l.top {
            return None;
        }
        let Op::CounterStep(counter) = self.ir.code[l.restart as usize] else {
            return None;
        };
        let entry = self.ir.funcs[ctx.f as usize].entry;
        for at in l.top..l.end {
            let Op::JumpIfFalse(t) = self.ir.code[at as usize] else {
                continue;
            };
            if t < l.end {
                continue;
            }
            let cond = *ctx.operands[(at - entry) as usize].first()?;
            let op = match self.ir.code[cond as usize] {
                Op::Binary(op @ (crate::ast::BinOp::Lt | crate::ast::BinOp::Le)) => op,
                _ => return None,
            };
            let sides = &ctx.operands[(cond - entry) as usize];
            let [a, b] = sides.as_slice() else {
                return None;
            };
            if !matches!(self.ir.code[*a as usize], Op::Load(Slot::Local(s)) if s == counter) {
                return None;
            }
            let n = self.upper(ctx, *b, 0)?;
            let restarts = if op == crate::ast::BinOp::Le {
                n + 1
            } else {
                n
            };
            return Some((
                u128::from(restarts),
                format!("`.restarts()` below {n}, the length it walks"),
            ));
        }
        None
    }

    /// How many times a pattern search's cost counts (LN-476): for the
    /// search that never backtracks, each position of the text (and the
    /// end) runs each instruction of the program at most twice, once to add
    /// its thread and once to run it; a backtracking search runs at most
    /// its budget of instructions.
    fn pattern_scale(
        &self,
        ctx: &Ctx,
        m: crate::builtins::Method,
        receiver: Option<&Type>,
        args: &[u32],
    ) -> Option<u64> {
        // A compiled pattern (LN-1836) is as large as its capacity.
        if let Some(backtracking) = m.compiled() {
            if backtracking {
                return self.upper(ctx, *args.get(1)?, 0);
            }
            let n = match receiver?.present() {
                Type::Text(Dim::Fixed(k)) => *k,
                t => elements(t)?,
            };
            return n
                .checked_add(1)?
                .checked_mul(2 * crate::regex::INSTRUCTIONS_MAX as u64);
        }
        let (flavour, backtracking) = m.pattern()?;
        if backtracking {
            return self.upper(ctx, *args.get(1)?, 0);
        }
        let ir::Op::Const(k) = self.ir.code[*args.first()? as usize] else {
            return None;
        };
        let pattern: Vec<u8> = match &self.ir.consts[k as usize] {
            crate::value::Value::Char(c) => vec![*c],
            crate::value::Value::Array(items) => items
                .iter()
                .map(|v| match v {
                    crate::value::Value::Char(c) => Some(*c),
                    _ => None,
                })
                .collect::<Option<_>>()?,
            _ => return None,
        };
        let program =
            crate::regex::compile(&pattern, flavour, false, crate::regex::INSTRUCTIONS_MAX).ok()?;
        let n = match receiver?.present() {
            Type::Text(Dim::Fixed(k)) => *k,
            t => elements(t)?,
        };
        n.checked_add(1)?
            .checked_mul(2 * program.insts.len() as u64)
    }

    /// The largest whole number instruction `at` can push, when the code
    /// shows one: a constant, a constant's value, a declared range, an
    /// array's length.
    fn upper(&self, ctx: &Ctx, at: u32, depth: u32) -> Option<u64> {
        if depth > 8 {
            return None;
        }
        let info = &self.ir.funcs[ctx.f as usize];
        let entry = info.entry;
        let nonneg = |v: i128| u64::try_from(v.max(0)).ok();
        match self.ir.code[at as usize] {
            Op::Const(k) => match self.ir.consts[k as usize] {
                Value::Int(v) => nonneg(i128::from(v)),
                _ => None,
            },
            Op::Load(Slot::Global(g)) => {
                let slot = self.ir.global_names.get(g as usize)?;
                slot.konst
                    .and_then(nonneg)
                    .or_else(|| slot.range.and_then(|(_, hi)| nonneg(i128::from(hi))))
            }
            Op::Load(Slot::Local(s)) => {
                let slot = info.locals.get(s as usize)?;
                if let Some(k) = slot.konst {
                    return nonneg(k);
                }
                // A local declared once and never stored into again.
                let mut decl = None;
                for k in entry..info.end {
                    match self.ir.code[k as usize] {
                        Op::Declare(Slot::Local(x), _) if x == s => {
                            if decl.is_some() {
                                return None;
                            }
                            decl = Some(k);
                        }
                        Op::Store(Slot::Local(x)) | Op::Set(Slot::Local(x)) if x == s => {
                            return slot.range.and_then(|(_, hi)| nonneg(i128::from(hi)));
                        }
                        _ => {}
                    }
                }
                let from_decl = decl.and_then(|k| {
                    let v = *ctx.operands[(k - entry) as usize].last()?;
                    self.upper(ctx, v, depth + 1)
                });
                from_decl.or_else(|| slot.range.and_then(|(_, hi)| nonneg(i128::from(hi))))
            }
            Op::LengthOf(Slot::Local(s), 0, false) => {
                if (s as usize) < usize::from(info.params) {
                    if let Some(n) = ctx.lens.get(s as usize).copied().flatten() {
                        return Some(n);
                    }
                }
                items_of(&info.locals.get(s as usize)?.ty)
            }
            Op::LengthTop(false) => {
                let v = *ctx.operands[(at - entry) as usize].first()?;
                items_of(self.ir.ty(v)).or_else(|| self.param_len(ctx, v))
            }
            _ => None,
        }
    }

    /// The type of a slot.
    fn slot_ty(&self, f: u32, s: Slot) -> Option<&Type> {
        match s {
            Slot::Local(k) => self.ir.funcs[f as usize]
                .locals
                .get(k as usize)
                .map(|i| &i.ty),
            Slot::Global(k) => self.ir.global_names.get(k as usize).map(|i| &i.ty),
        }
    }

    /// What instruction `at` costs: its opcode's cycles, once per item
    /// for an instruction whose work grows with them, and a call's callee.
    fn cost(&mut self, ctx: &Ctx, at: u32) -> Cycles {
        let op = &self.ir.code[at as usize];
        let span = self.ir.spans[at as usize];
        let into_cycle =
            |g: u32| ctx.cycle.is_some() && self.ir.funcs[g as usize].cycle == ctx.cycle;
        if let Mode::Calls(_) = ctx.mode {
            return Ok(match op {
                Op::Call(g, ..) if into_cycle(*g) => 1,
                _ => 0,
            });
        }
        if op.is_probe() {
            return Ok(0);
        }
        let entry = self.ir.funcs[ctx.f as usize].entry;
        let operands = &ctx.operands[(at - entry) as usize];
        let unknown = |what: &str| Why {
            span,
            message: format!("{what} whose size isn't known when compiling"),
        };
        let scale: u64 = match op {
            Op::MakeList(n) => u64::from(*n).max(1),
            Op::MakeRecord(_, layout) => (self.ir.layouts[*layout as usize].len() as u64).max(1),
            // A fill's sizes are its first operands; a place's value comes
            // first for `fill_like` and `fit_like`.
            Op::MakeFill(n) => elements(self.ir.ty(at))
                .or_else(|| {
                    operands[..usize::from(*n).min(operands.len())]
                        .iter()
                        .try_fold(1u64, |acc, &o| acc.checked_mul(self.upper(ctx, o, 0)?))
                })
                .ok_or_else(|| unknown("it fills an array"))?,
            Op::FillLike | Op::FitLike => elements(self.ir.ty(at))
                .or_else(|| elements(self.ir.ty(*operands.first()?)))
                .ok_or_else(|| unknown("it fills an array"))?,
            Op::MakeCollection(..) | Op::CopyCollection(_) => {
                items_of(self.ir.ty(at)).ok_or_else(|| unknown("it makes a collection"))?
            }
            Op::MapLoad(s) | Op::MapStore(s) => self
                .slot_ty(ctx.f, *s)
                .and_then(items_of)
                .ok_or_else(|| unknown("it searches a map"))?,
            // LN-476: a pattern's search, bounded by its program's size or
            // its budget.
            Op::MethodAt(s, m, _) if m.searches() => {
                let receiver = self.slot_ty(ctx.f, *s).cloned();
                self.pattern_scale(ctx, *m, receiver.as_ref(), operands)
                    .ok_or_else(|| unknown("its pattern search walks a text"))?
            }
            Op::MethodTop(m, _) if m.searches() => {
                let receiver = operands.first().map(|&o| self.ir.ty(o).clone());
                self.pattern_scale(ctx, *m, receiver.as_ref(), &operands[1..])
                    .ok_or_else(|| unknown("its pattern search walks a text"))?
            }
            Op::MethodAt(s, m, _) | Op::MethodInPlace(s, m, _) => {
                let receiver = self.slot_ty(ctx.f, *s).cloned();
                let args: Vec<Type> = operands.iter().map(|&o| self.ir.ty(o).clone()).collect();
                method_scale(*m, receiver.as_ref(), &args)
                    .ok_or_else(|| unknown("its method walks a value"))?
            }
            Op::MethodTop(m, _) => {
                let receiver = operands.first().map(|&o| self.ir.ty(o).clone());
                let args: Vec<Type> = operands
                    .iter()
                    .skip(1)
                    .map(|&o| self.ir.ty(o).clone())
                    .collect();
                method_scale(*m, receiver.as_ref(), &args)
                    .ok_or_else(|| unknown("its method walks a value"))?
            }
            // A view a constant holds is copied element by element, as
            // many as the capacity of what it views, unless it is read in
            // place (LN-1103).
            Op::DeclareView(_, copy) => copy.unwrap_or(1).max(1),
            Op::Holes(id) => (self.ir.holes[*id as usize]
                .0
                .iter()
                .filter(|p| p.is_none())
                .count() as u64)
                .max(1),
            // A 128-bit result (LN-1403, LN-1579): a sum, a difference or
            // a negation works on its two words; a product,
            // a quotient, `rem`, `mod` or a conversion calls a routine
            // (`native/wide_runtime.rs`) of up to one step per bit.
            Op::Binary(b) if matches!(self.ir.ty(at).present(), Type::Wide(_)) => {
                use crate::ast::BinOp::*;
                let Type::Wide(w) = *self.ir.ty(at).present() else {
                    unreachable!("matched")
                };
                match b {
                    Mul | Div(_) | Rem | Mod => wide_routine(w),
                    _ => w.words() as u64,
                }
            }
            Op::Negate if matches!(self.ir.ty(at).present(), Type::Wide(_)) => {
                let Type::Wide(w) = *self.ir.ty(at).present() else {
                    unreachable!("matched")
                };
                w.words() as u64
            }
            Op::Convert(_) | Op::ProductConvert(_)
                if matches!(self.ir.ty(at).present(), Type::Wide(_)) =>
            {
                let Type::Wide(w) = *self.ir.ty(at).present() else {
                    unreachable!("matched")
                };
                wide_routine(w)
            }
            _ => 1,
        };
        let mut c = u128::from(self.costs.of(ir::opcode(op))) * u128::from(scale);
        if let Op::Call(g, ..) = op {
            if !into_cycle(*g) {
                let callee = &self.ir.funcs[*g as usize];
                let lens: Vec<Option<u64>> = (0..usize::from(callee.params))
                    .map(|k| {
                        let a = *operands.get(k)?;
                        items_of(self.ir.ty(a)).or_else(|| self.param_len(ctx, a))
                    })
                    .collect();
                let callee_cycles = self.function(*g, &lens)?;
                c = c.checked_add(callee_cycles).ok_or_else(|| overflow(span))?;
            }
        }
        Ok(c)
    }
}

/// How many times a method's cost counts: once per item of the
/// collection or text it walks (times the text it looks for, for a
/// search), once for a channel's count.
fn method_scale(m: crate::builtins::Method, receiver: Option<&Type>, args: &[Type]) -> Option<u64> {
    use crate::builtins::Method;
    if m == Method::Dropped {
        return Some(1);
    }
    let receiver = receiver?;
    let n = match receiver.present() {
        Type::Collection(c) => c.capacity?,
        t => elements(t)?,
    };
    let looked_for = || args.first().and_then(|a| elements(a.present()));
    let k = match m {
        Method::Find | Method::FindLast => n.checked_mul(looked_for()?)?,
        Method::StartsWith => looked_for()?.min(n),
        _ => n,
    };
    Some(k.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The WCET of each function of `src`, by name.
    fn wcets(src: &str) -> HashMap<String, Cycles> {
        let (program, diags) = crate::front_end(src);
        assert!(
            !diags
                .iter()
                .any(|d| d.severity == crate::diag::Severity::Error),
            "{diags:#?}"
        );
        let ir = crate::ir::lower(&program);
        let costs = Costs::defaults();
        let mut w = Wcet::new(&ir, &costs, &program.ranges);
        ir.funcs
            .iter()
            .enumerate()
            .map(|(k, f)| (f.name.clone(), w.of(k as u32)))
            .collect()
    }

    #[test]
    fn every_opcode_has_a_cost() {
        // `ir::opcode` names each instruction; each has an entry, so a
        // target can change any of them.
        let mut names: Vec<&str> = COSTS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len(), "an opcode is in the table twice");
        for op in [
            Op::Pop,
            Op::IsNull(true),
            Op::Binary(crate::ast::BinOp::Div(crate::ast::Rounding::TowardZero)),
            Op::CounterStep(0),
            Op::CovSite(0),
            Op::Holes(0),
        ] {
            assert!(is_opcode(crate::ir::opcode(&op)), "{op:?}");
        }
    }

    #[test]
    fn a_128_bit_product_costs_its_routine() {
        // The same product in 64 bits and in 128 (LN-1579).
        let w = wcets(
            "constant TEN__COUNT_I := 10__count_i;

function narrow__count_i(x__count_i range 0 .. 1_000__count_i) range 0 .. 10_000__count_i {
    return x__count_i * TEN__COUNT_I;
} end narrow__count_i;

function wide__count_i(x__count_i range 0 .. 10_000_000_000_000_000_000__count_i) range 0 .. 100_000_000_000_000_000_000__count_i {
    return x__count_i * TEN__COUNT_I;
} end wide__count_i;
",
        );
        let narrow = w["narrow__count_i"].clone().unwrap();
        let wide = w["wide__count_i"].clone().unwrap();
        let mul = u128::from(Costs::defaults().of("mul"));
        assert!(
            wide >= narrow + mul * (u128::from(wide_routine(crate::types::Width::W128)) - 1),
            "{wide} {narrow}"
        );
    }

    #[test]
    fn straight_code_and_branches_take_the_longest_path() {
        let w = wcets(
            "constant TWO__COUNT_I := 2__count_i;

function twice__count_i(x__count_i range 0 .. 100__count_i) range 0 .. 200__count_i {
    return x__count_i * TWO__COUNT_I;
} end twice__count_i;

function larger__count_i(a__count_i range 0 .. 100__count_i, b__count_i range 0 .. 100__count_i) range 0 .. 200__count_i {
    return twice__count_i(a__count_i) if a__count_i > b__count_i;
    return b__count_i;
} end larger__count_i;
",
        );
        let twice = w["twice__count_i"].clone().unwrap();
        let larger = w["larger__count_i"].clone().unwrap();
        // A call costs the callee's WCET and more.
        assert!(larger > twice + 5, "{larger} {twice}");
    }

    #[test]
    fn loops_cost_their_passes() {
        let w = wcets(
            "constant N__COUNT_I := 10__count_i;

function sum__count_i(void) range 0 .. 1_000__count_i {
    variable values__count_i[N__COUNT_I] range 0 .. 100__count_i := { all := 1__count_i };
    variable total__count_i range 0 .. 1_000__count_i := 0;
    start loop_sum for value__count_i in values__count_i {
        total__count_i := total__count_i + value__count_i;
        restart loop_sum;
    } end loop_sum;
    return total__count_i;
} end sum__count_i;

function count__count_i(void) range 0 .. 10__count_i {
    variable k__count_i range 0 .. 10__count_i := 0;
    start loop_count if loop_count.restarts() < N__COUNT_I {
        k__count_i := k__count_i + 1__count_i;
        restart loop_count;
    } end loop_count;
    return k__count_i;
} end count__count_i;

function spin__count_i(x__count_i range 0 .. 100__count_i) range 0 .. 100__count_i {
    variable y__count_i range 0 .. 100__count_i := x__count_i;
    start loop_spin if y__count_i > 0 {
        y__count_i := y__count_i - 1__count_i;
        restart loop_spin;
    } end loop_spin;
    return y__count_i;
} end spin__count_i;
",
        );
        let sum = w["sum__count_i"].clone().unwrap();
        let count = w["count__count_i"].clone().unwrap();
        let spin = w["spin__count_i"].clone().unwrap();
        // Ten passes of a few cycles each, and one more test.
        assert!(sum > 10 * 5 && count > 10 * 5, "{sum} {count}");
        // A counter whose range is 0 to 100 bounds `spin`.
        assert!(spin > 100 * 3, "{spin}");
    }

    #[test]
    fn a_loop_with_no_bound_is_named() {
        let w = wcets(
            "constant TEN__COUNT_I := 10__count_i;
constant SEVEN__COUNT_I := 7__count_i;

function digits__count_i(x__count_i range 0 .. 1_000_000__count_i) range 0 .. 1_000_000__count_i {
    variable y__count_i range 0 .. 1_000_000__count_i := x__count_i;
    start loop_digits if y__count_i != SEVEN__COUNT_I {
        y__count_i := (y__count_i / TEN__COUNT_I).round_toward_zero();
        restart loop_digits;
    } end loop_digits;
    return y__count_i;
} end digits__count_i;
",
        );
        let why = w["digits__count_i"].clone().unwrap_err();
        assert!(
            why.message.contains("loop `loop_digits` has no bound"),
            "{why:?}"
        );
    }

    /// Every example program with a main procedure, run on the VM with
    /// each instruction counted: the cycles it ran, at the cost table's
    /// cycles each, are never more than its main procedure's WCET, when
    /// that has a bound (the analysis is sound on these runs).
    #[test]
    fn no_run_takes_longer_than_its_wcet() {
        let root =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../projects/examples");
        let Ok(dirs) = std::fs::read_dir(&root) else {
            return;
        };
        let costs = Costs::defaults();
        let mut checked = Vec::new();
        let mut paths: Vec<std::path::PathBuf> = dirs
            .flatten()
            .filter(|d| d.path().is_dir())
            .flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "lane"))
            .collect();
        paths.sort();
        for path in paths {
            let source = std::fs::read_to_string(&path).unwrap();
            let Ok(loaded) = crate::project::load(&path, &source) else {
                continue;
            };
            let (Some(main), false) = (
                loaded.main.clone(),
                loaded
                    .diags
                    .iter()
                    .any(|d| d.severity == crate::diag::Severity::Error),
            ) else {
                continue;
            };
            let ir = crate::ir::lower(&loaded.program);
            let Some(&f) = ir.func_index.get(&main.to_ascii_lowercase()) else {
                continue;
            };
            let mut w = Wcet::new(&ir, &costs, &loaded.program.ranges);
            let Ok(bound) = w.of(f) else {
                continue;
            };
            let mut out = Vec::new();
            let mut vm = crate::vm::Vm::new(&ir, path.parent().unwrap().to_path_buf(), &mut out);
            vm.process = crate::process::Process::new(
                Vec::new(),
                Box::new(std::io::empty()),
                Box::new(std::io::sink()),
            );
            vm.executed = Some(vec![0; ir.code.len()]);
            if vm.run_entry(&main).is_err() {
                continue;
            }
            let counts = vm.executed.take().unwrap();
            let ran: u128 = (0..ir.code.len())
                .filter(|&k| !(ir.init_entry..ir.init_end).contains(&(k as u32)))
                .map(|k| {
                    u128::from(counts[k]) * u128::from(costs.of(crate::ir::opcode(&ir.code[k])))
                })
                .sum();
            assert!(
                ran <= bound,
                "{}: ran {ran} cycles, more than its WCET of {bound}",
                path.display()
            );
            checked.push(path);
        }
        if crate::test_projects::project_dir("examples").is_some() {
            assert!(checked.len() >= 3, "{checked:?}");
        }
    }

    #[test]
    fn recursion_costs_its_depth() {
        let shallow = wcets(&crate::tests_recursion::factorial("3", 3));
        let deep = wcets(&crate::tests_recursion::factorial("20", 3));
        let shallow = shallow["factorial__count_i"].clone().unwrap();
        let deep = deep["factorial__count_i"].clone().unwrap();
        // One call per level: the stated depth bounds the bodies run.
        assert!(deep > shallow * 4, "{deep} {shallow}");
    }

    #[test]
    fn a_pattern_search_costs_its_text_times_its_program() {
        // LN-476: a search that never backtracks is bounded by the text's
        // length and the program's size; a backtracking one by its budget.
        let w = wcets(
            "function short__count_i(void) range 0 .. 100__count_i {
    variable t__text[10__count_i] := \"aaab\";
    return 1__count_i if t__text.find_extended(\"a*b\") is not null;
    return 0__count_i;
} end short__count_i;

function long__count_i(void) range 0 .. 100__count_i {
    variable t__text[1_000__count_i] := \"aaab\";
    return 1__count_i if t__text.find_extended(\"a*b\") is not null;
    return 0__count_i;
} end long__count_i;

function budget__count_i(void) range 0 .. 100__count_i {
    variable t__text[10__count_i] := \"abab\";
    variable searched__backtracked_match := t__text.find_backtracking_extended(\"(ab)\\\\1\", 100_000__count_i);
    start context_searched on searched__backtracked_match {
        FOUND__BACKTRACKED_MATCH {
            return 1__count_i;
        }
        NOT_FOUND__BACKTRACKED_MATCH {
            return 0__count_i;
        }
        BUDGET_SPENT__BACKTRACKED_MATCH {
            return 2__count_i;
        }
    } end context_searched;
} end budget__count_i;
",
        );
        let short = w["short__count_i"].clone().unwrap();
        let long = w["long__count_i"].clone().unwrap();
        let budget = w["budget__count_i"].clone().unwrap();
        assert!(long > short * 50, "{long} {short}");
        // Each of the budget's 100_000 steps costs at least a cycle.
        assert!(budget > 100_000 && budget > short * 100, "{budget} {short}");
    }
}
