//! Functions and statements, from the IR: each function's instructions
//! in order, each statement's root instruction compiled with its operand
//! trees (`ir::Program::operands`), each jump to the label of the
//! instruction it goes to. Declarations and assignments are here; values
//! are in `codegen.rs`.

use super::*;
use crate::ast::OnLabel;
use crate::ir::StmtMark;

/// The registers that hold scalar locals (design notes 13.1a, rule 1), in
/// the order they are given out. Callee-saved in the Windows x64
/// convention; templates never use them, and the routines that do
/// (`read_file` in `windows.rs` and `linux.rs`, a collection's search in
/// `coll.rs`) save them first.
pub(super) const HOME_REGS: [Reg; 4] = [R12, R13, R14, R15];

/// The local slots instruction `op` names, each with whether the use is
/// one a register can serve (13.1a, rule 1): a load, a store, a scalar
/// declaration, a restart counter's reset and step.
fn local_mentions(op: &Op) -> Vec<(u32, bool)> {
    let local = |s: &Slot| match s {
        Slot::Local(k) => Some(*k),
        Slot::Global(_) => None,
    };
    match op {
        Op::Load(s) | Op::Store(s) => local(s).map(|k| (k, true)).into_iter().collect(),
        Op::Declare(s, info) => {
            let scalar = info.sizes == 0 && !info.as_text && info.text.is_none();
            local(s).map(|k| (k, scalar)).into_iter().collect()
        }
        Op::CounterReset(k, _) | Op::CounterStep(k) => vec![(*k, true)],
        Op::DeclareView(s, _) => local(s).map(|k| (k, false)).into_iter().collect(),
        Op::Set(s)
        | Op::LoadPath(s, _)
        | Op::StorePath(s, _)
        | Op::LoadIndex(s, _)
        | Op::StoreIndex(s, _)
        | Op::LengthOf(s, ..)
        | Op::MapLoad(s)
        | Op::MapStore(s)
        | Op::MethodAt(s, ..)
        | Op::MethodInPlace(s, ..)
        | Op::ViewAt(s, _)
        | Op::ViewPath(s, ..)
        | Op::ViewStore(s, ..) => local(s).map(|k| (k, false)).into_iter().collect(),
        Op::CheckParamLen(k, _)
        | Op::FitText(k, ..)
        | Op::CharAsText(k, _)
        | Op::EachStart(k, _)
        | Op::OnValue(k)
        | Op::OnTest(k, ..)
        | Op::CovOn(_, _, k) => vec![(*k, false)],
        Op::EachTest(a, b) => vec![(*a, false), (*b, false)],
        Op::EachItem(a, b, c) => vec![(*a, false), (*b, false), (*c, false)],
        Op::Pop
        | Op::IsNull(_)
        | Op::First
        | Op::Last
        | Op::MakeRecord(..)
        | Op::Fit(_)
        | Op::PathTop(_)
        | Op::Const(_)
        | Op::LengthTop(_)
        | Op::LengthDim(_)
        | Op::Transpose(_)
        | Op::Binary(_)
        | Op::WideBinary(_)
        | Op::Negate
        | Op::WideNegate
        | Op::Not
        | Op::LogicStart(..)
        | Op::LogicEnd(_)
        | Op::Jump(_)
        | Op::JumpIfFalse(_)
        | Op::JumpIfTrue(_)
        | Op::MakeList(_)
        | Op::MakeFill(_)
        | Op::FillLike
        | Op::FitLike
        | Op::Call(..)
        | Op::CallBuiltin(..)
        | Op::WideBuiltin(..)
        | Op::Return
        | Op::ReturnValue
        | Op::Check(_)
        | Op::RecursionEnter(..)
        | Op::Fail(_)
        | Op::FallOff(_)
        | Op::MakeCollection(..)
        | Op::CopyCollection(_)
        | Op::MethodTop(..)
        | Op::ViewTop(_)
        | Op::ViewPathTop(..)
        | Op::Holes(_)
        | Op::Convert(_)
        | Op::WideConvert(_)
        | Op::ProductConvert(_)
        | Op::WideProductConvert(_)
        | Op::RangeCheck(_)
        | Op::CovStmt(_)
        | Op::CovEntry(_)
        | Op::CovCond(_)
        | Op::CovDecide(_)
        | Op::CovForEach(_)
        | Op::CovSite(_) => Vec::new(),
    }
}

/// A starting value, read from the IR: a value, `{ all := value }`, or a
/// list (each item one of these), as the declaration or field wrote it.
#[derive(Clone)]
pub(super) enum IInit {
    Expr(X),
    Fill { value: X, span: Span },
    List { items: Vec<IInit>, open: Span },
}

/// A declaration, read from the IR: its slot's name and sizes, and its
/// starting value.
pub(super) struct DeclView<'p> {
    pub(super) slot: Slot,
    pub(super) info: &'p SlotInfo,
    pub(super) init: IInit,
    pub(super) span: Span,
}

impl DeclView<'_> {
    fn name(&self) -> &Name {
        &self.info.name
    }
}

impl<'p> Cg<'p> {
    // ----- the IR ------------------------------------------------------------

    /// The instruction at `x`.
    pub(super) fn op(&self, x: X) -> &'p Op {
        &self.ir.code[x as usize]
    }

    pub(super) fn sp(&self, x: X) -> Span {
        self.ir.spans[x as usize]
    }

    /// The static type of the value `x` gives.
    pub(super) fn ty_of(&self, x: X) -> &'p Type {
        self.ir.ty(x)
    }

    /// The instructions that give `x`'s operands, in order.
    pub(super) fn argv(&self, x: X) -> Vec<X> {
        self.f.args[(x - self.f.start) as usize]
            .iter()
            .map(|&a| self.peel(a))
            .collect()
    }

    pub(super) fn arg(&self, x: X, k: usize) -> X {
        self.peel(self.f.args[(x - self.f.start) as usize][k])
    }

    /// `x`, or what it checks if it is a range check the ranges proved
    /// and `--audit-checks` audits: native code leaves it out (R100), so
    /// it is the same with or without the audit.
    fn peel(&self, x: X) -> X {
        match self.op(x) {
            Op::RangeCheck(id) if self.ir.ranges[*id as usize].3.is_some() => {
                self.peel(self.f.args[(x - self.f.start) as usize][0])
            }
            _ => x,
        }
    }

    /// What a slot is: its name, type, and declaration.
    pub(super) fn slot_info(&self, s: Slot) -> &'p SlotInfo {
        match s {
            Slot::Local(k) => &self.f.locals[k as usize],
            Slot::Global(k) => &self.ir.global_names[k as usize],
        }
    }

    /// The label of instruction `at`, a jump's target.
    fn label_at(&mut self, at: u32) -> Label {
        if let Some(&l) = self.f.labels.get(&at) {
            return l;
        }
        let l = self.a.new_label();
        self.f.labels.insert(at, l);
        l
    }

    /// Before compiling the code that starts at `at`: bind the labels of
    /// the instructions up to it that jumps go to, and record what the
    /// lowering left out before it (R100).
    pub(super) fn reach(&mut self, at: u32) {
        self.f.dbg_reached.push((at, self.a.offset()));
        if at >= self.f.bound {
            let targets: Vec<u32> = self.f.targets.range(self.f.bound..=at).copied().collect();
            for t in targets {
                let l = self.label_at(t);
                self.a.bind(l);
            }
            self.f.bound = at + 1;
        }
        while let Some(o) = self.ir.omitted.get(self.f.omit_next) {
            if o.at > at || o.at >= self.f.end {
                break;
            }
            let (what, span, reason) = (o.what, o.span, o.reason.clone());
            self.omit(what, span, reason);
            self.f.omit_next += 1;
        }
    }

    /// Skip the code up to `at` (never compiled: after a stop): what the
    /// lowering left out there isn't recorded either.
    fn skip_to(&mut self, at: u32) {
        while let Some(o) = self.ir.omitted.get(self.f.omit_next) {
            if o.at >= at || o.at >= self.f.end {
                break;
            }
            self.f.omit_next += 1;
        }
        self.f.bound = self.f.bound.max(at);
    }

    /// Whether the lowering decided the check of `kind` that instruction
    /// `x` carries can never fail: then it is left out (R100), and
    /// recorded as omitted under `label`.
    pub(super) fn proved_at(&mut self, x: X, kind: CheckKind, label: &'static str) -> bool {
        let Some(&first) = self.sites.get(&x) else {
            return false;
        };
        let site = self.ir.sites[first..]
            .iter()
            .take_while(|s| s.at == x)
            .find(|s| s.kind == kind);
        match site.map(|s| &s.decision) {
            Some(Decision::Omitted(p)) => {
                let (span, reason) = (self.sp(x), p.clone());
                self.omit(label, span, reason);
                true
            }
            _ => false,
        }
    }

    /// The decisions about the bounds checks of the indices of `x`, in
    /// order (`None`: kept, or not recorded).
    pub(super) fn index_proofs(&self, x: X) -> Vec<Option<String>> {
        let Some(&first) = self.sites.get(&x) else {
            return Vec::new();
        };
        self.ir.sites[first..]
            .iter()
            .take_while(|s| s.at == x)
            .filter(|s| s.kind == CheckKind::Index)
            .map(|s| match &s.decision {
                Decision::Omitted(p) => Some(p.clone()),
                _ => None,
            })
            .collect()
    }

    /// The starting value an instruction gives, as written.
    pub(super) fn init_of(&self, x: X) -> IInit {
        match self.op(x) {
            Op::MakeFill(n) => IInit::Fill {
                value: self.arg(x, *n as usize),
                span: self.sp(x),
            },
            Op::MakeList(_) => IInit::List {
                items: self
                    .argv(x)
                    .into_iter()
                    .map(|a| self.init_item(a))
                    .collect(),
                open: self.sp(x),
            },
            _ => IInit::Expr(x),
        }
    }

    /// An item of a list: a value fitted to the sizes below the list's
    /// level is the value itself.
    fn init_item(&self, x: X) -> IInit {
        match self.op(x) {
            Op::Fit(info) if info.sizes == 1 => IInit::Expr(self.arg(x, 1)),
            _ => self.init_of(x),
        }
    }

    pub(super) fn init_span(&self, i: &IInit) -> Span {
        match i {
            IInit::Expr(x) => self.sp(*x),
            IInit::Fill { span, .. } => *span,
            IInit::List { open, .. } => *open,
        }
    }

    /// The variable an expression's place starts from: `x`, `x[i]`,
    /// `x.f[i].g`, a view of one.
    pub(super) fn root_slot(&self, x: X) -> Option<Slot> {
        match self.op(x) {
            Op::Load(s)
            | Op::LoadIndex(s, _)
            | Op::LoadPath(s, _)
            | Op::ViewAt(s, _)
            | Op::ViewPath(s, ..) => Some(*s),
            _ => None,
        }
    }

    /// Does the tree of `x` read the slot `s` anywhere (or build a list,
    /// which may)?
    pub(super) fn tree_mentions(&self, x: X, s: Slot) -> bool {
        // With a work list, not recursion: a chain is as deep as it is long
        // (LN-758).
        let mut work = vec![x];
        while let Some(x) = work.pop() {
            let here = match self.op(x) {
                Op::Load(t)
                | Op::LoadIndex(t, _)
                | Op::LoadPath(t, _)
                | Op::LengthOf(t, ..)
                | Op::MapLoad(t)
                | Op::MethodAt(t, ..)
                | Op::ViewAt(t, _)
                | Op::ViewPath(t, ..) => *t == s,
                Op::MakeList(_) => true,
                _ => false,
            };
            if here {
                return true;
            }
            work.extend(self.argv(x));
        }
        false
    }

    // ----- values by slot ------------------------------------------------------

    /// The value in slot `s`, once declared.
    pub(super) fn var_of(&self, s: Slot) -> Option<&VarInfo> {
        match s {
            Slot::Local(k) => self.f.vars.get(&k),
            Slot::Global(k) => self.globals.get(&k),
        }
    }

    pub(super) fn var(&self, s: Slot) -> CR<VarInfo> {
        self.var_of(s).cloned().ok_or_else(|| {
            let name = &self.slot_info(s).name;
            unsupported(
                name.span,
                format!(
                    "`{}` is not known here (the native back end needs module-level values \
                     declared before the functions that run while they are initialized)",
                    name.text
                ),
            )
        })
    }

    pub(super) fn declare(&mut self, s: Slot, info: VarInfo) {
        match s {
            Slot::Local(k) => {
                self.f.vars.insert(k, info);
            }
            Slot::Global(k) => {
                self.globals.insert(k, info);
            }
        }
    }

    // ----- functions -------------------------------------------------------

    /// Compile function `idx` if it has not been compiled yet. A call
    /// needs what compiling its callee finds (its result's type and
    /// capacity, its stack, its parameters), so a callee is compiled at
    /// its first call, in the middle of its caller; its code then moves to
    /// just before its caller's (`begin_routine`), so each routine's code
    /// is one stretch, callees before callers.
    pub(super) fn ensure_fn(&mut self, idx: usize) -> CR<()> {
        match self.funcs[idx].status {
            Status::Done => Ok(()),
            // A recursive call (R5, LN-065): the routine is being compiled
            // already, with its parameters known.
            Status::Compiling if self.funcs[idx].info.cycle.is_some() => Ok(()),
            Status::Compiling => Err(unsupported(
                self.funcs[idx].info.span,
                "recursion without `-- recursion <= N;` (L0619)",
            )),
            Status::Pending => {
                let saved = std::mem::take(&mut self.f);
                let (section, tag) = (self.section, self.a.tag());
                self.begin_routine();
                let r = self.compile_fn(idx);
                let moved = self.end_routine();
                self.section = section;
                self.untag(tag);
                self.f = saved;
                if let Some(m) = moved {
                    self.f.moved(&|at| m.outer(at));
                }
                r
            }
        }
    }

    /// A routine's code starts here: the encoder's, and the statements'
    /// and routines' records for the debug information so far.
    fn begin_routine(&mut self) {
        self.a.begin_routine();
        let stmts = self.dbg.stmts.len();
        self.routine_marks
            .push((stmts, stmts, self.dbg.routines.len()));
    }

    /// The routine begun last ends here; inside another, its code moves
    /// before that one's own (`Asm::end_routine`), and so do the offsets
    /// recorded for it: its statements' and its routines' (with those
    /// compiled inside it). The outer routine's own state (`FnState`) is
    /// its caller's to move.
    fn end_routine(&mut self) -> Option<crate::native::x86::Moved> {
        let (stmts, _, routines) = self.routine_marks.pop().expect("a routine begun");
        let m = self.a.end_routine()?;
        let outer = &mut self.routine_marks.last_mut()?.1;
        let list = &mut self.dbg.stmts;
        for (k, s) in list.iter_mut().enumerate().skip(*outer) {
            s.1 = if k < stmts {
                m.outer(s.1)
            } else {
                m.inner(s.1)
            };
        }
        list[*outer..].rotate_left(stmts - *outer);
        *outer += list.len() - stmts;
        for r in &mut self.dbg.routines[routines..] {
            r.moved(&|at| m.inner(at));
        }
        Some(m)
    }

    /// The prologue, at the routine's start (`FnState::code`), with its
    /// frame's size patched in by `finish_frame`.
    fn prologue(&mut self) {
        self.f.code = self.a.offset();
        let old = self.tag_item(Ins::FrameEnter);
        self.a.push(Rbp);
        let pushed = self.a.offset();
        self.a.mov_rr(W64, Rbp, Rsp);
        let framed = self.a.offset();
        self.f.dbg_frame = (pushed, framed, framed);
        self.f.frame_patch = self.a.sub_rsp_imm32(0);
        self.untag(old);
    }

    pub(super) fn epilogue(&mut self) {
        // The checks of a `return`'s value that passed (`cover.rs`).
        self.cover_flush();
        if let Some((saved, state)) = self.f.recursion {
            // A recursive routine returns (R5, LN-065): one call of its
            // cycle fewer, and its caller's measure back (rax holds the
            // result, so rcx carries it).
            let old = self.tag_item(Ins::RecursionExit);
            self.a.load(W64, Rcx, Mem::Symbol(state, 0));
            self.a.alu_ri(Alu::Sub, W64, Rcx, 1);
            self.a.store(W64, Mem::Symbol(state, 0), Rcx);
            // Each of its caller's measures back (LN-773).
            let count = self
                .f
                .cycle
                .map_or(1, |c| self.ir.cycles[c as usize].measures);
            for k in 0..count as i32 {
                self.a.load(W64, Rcx, saved.mem(8 * k));
                self.a.store(W64, Mem::Symbol(state, 8 + 8 * k), Rcx);
            }
            self.untag(old);
        }
        let old = self.tag_item(Ins::FrameExit);
        for (r, at) in self.f.saved.clone() {
            self.a.load(W64, r, at.mem(0));
        }
        self.a.mov_rr(W64, Rsp, Rbp);
        self.a.pop(Rbp);
        let popped = self.a.offset();
        self.a.ret();
        self.f.dbg_epilogues.push((popped, self.a.offset()));
        self.untag(old);
    }

    /// Rule 1 of design notes 13.1a: which of a function's scalar locals
    /// live in registers. A local slot is a candidate when every
    /// instruction that names it is a `load`, a `store`, a scalar
    /// `declare`, or its restart counter's `counter_reset` and
    /// `counter_step`, and its type is a single value held in a general
    /// register (a whole number, float, flag, character, bit pattern,
    /// byte, or choice; a parameter of one of those types). Each candidate
    /// weighs 16^d for each instruction naming it, d the number of loops
    /// (backward jumps) around that instruction; the heaviest get
    /// `HOME_REGS` in order, ties going to the lower slot number.
    fn choose_homes(&self, f: &ir::FuncInfo, params: &[Ty]) -> HashMap<u32, Reg> {
        let n = f.locals.len();
        let (mut plain, mut weight) = (vec![true; n], vec![0u64; n]);
        let mut named = vec![false; n];
        let back: Vec<(u32, u32)> = (f.entry..f.end)
            .filter(|&at| !matches!(self.op(at), Op::LogicStart(..)))
            .filter_map(|at| self.op(at).target().filter(|&t| t <= at).map(|t| (t, at)))
            .collect();
        for at in f.entry..f.end {
            let depth = back.iter().filter(|&&(t, j)| t <= at && at <= j).count();
            let w = 1u64 << (4 * depth.min(15));
            for (slot, ok) in local_mentions(self.op(at)) {
                let Some(k) = usize::try_from(slot).ok().filter(|&k| k < n) else {
                    continue;
                };
                named[k] = true;
                plain[k] &= ok;
                weight[k] = weight[k].saturating_add(w);
            }
        }
        let held = |k: usize| match params.get(k) {
            Some(Ty::S(s)) => !s.is_agg(),
            Some(_) => false,
            None => {
                matches!(
                    f.locals[k].ty,
                    Type::Whole
                        | Type::Float
                        | Type::Float32
                        | Type::Character
                        | Type::Flag
                        | Type::Byte
                        | Type::Choice(_)
                ) || matches!(f.locals[k].ty, Type::Bits(w) if w > 0)
            }
        };
        let mut candidates: Vec<usize> = (0..n)
            .filter(|&k| named[k] && plain[k] && held(k))
            .collect();
        candidates.sort_by_key(|&k| (std::cmp::Reverse(weight[k]), k));
        candidates
            .into_iter()
            .zip(HOME_REGS)
            .map(|(k, r)| (k as u32, r))
            .collect()
    }

    /// Where a scalar declared in `slot` is held: its home register, or a
    /// new 8-byte slot of the frame (static memory for a module-level
    /// value).
    pub(super) fn scalar_home(&mut self, slot: Slot, span: Span) -> CR<Loc> {
        match slot {
            Slot::Local(k) if self.f.homes.contains_key(&k) => Ok(Loc::Reg(self.f.homes[&k])),
            _ => self.alloc(8, 8, span),
        }
    }

    /// Patch the frame size; returns the stack this function needs.
    fn finish_frame(&mut self) -> u64 {
        let total = self.frame_bytes();
        self.a.patch_u32(self.f.frame_patch, total as u32);
        16 + total + self.f.callee_stack.max(STACK_BYTES)
    }

    /// The bytes the prologue's `sub rsp` reserves: the frame's slots,
    /// then the outgoing argument words (at least the 32-byte home area).
    pub(super) fn frame_bytes(&self) -> u64 {
        let out = (self.f.out_words as u64 * 8).max(32).div_ceil(16) * 16;
        self.f.frame.div_ceil(16) * 16 + out
    }

    /// The state for compiling the instructions `start..end`.
    fn fn_state(&self, start: u32, end: u32, locals: &'p [SlotInfo]) -> FnState<'p> {
        // The instructions jumps go to (not `and`/`or`'s own, compiled
        // with labels of their own).
        let targets = (start..end)
            .filter(|&at| !matches!(self.op(at), Op::LogicStart(..)))
            .filter_map(|at| self.op(at).target())
            .collect();
        FnState {
            locals,
            start,
            end,
            bound: start,
            targets,
            args: Rc::new(self.ir.operands(start, end)),
            omit_next: self.ir.omitted.partition_point(|o| o.at < start),
            ..FnState::default()
        }
    }

    fn compile_fn(&mut self, idx: usize) -> CR<()> {
        let f = self.funcs[idx].info;
        self.funcs[idx].status = Status::Compiling;
        let params_info = &f.locals[..f.params as usize];
        let mut params = Vec::new();
        for p in params_info {
            params.push(self.param_ty(p)?);
        }
        self.funcs[idx].params = params.clone();
        let result_agg = self.result_agg(f)?;
        self.f = FnState {
            name: f.name.clone(),
            cycle: f.cycle,
            has_ensures: f.has_ensures,
            result_name: f.result.as_ref().map(|r| r.norm.clone()),
            result_agg,
            result_text: match &f.ty {
                crate::types::Type::Text(crate::types::Dim::Fixed(n)) => Some(Some(*n)),
                crate::types::Type::Text(crate::types::Dim::Dynamic) => Some(None),
                _ => None,
            },
            // LN-1125: the main procedure runs once and nothing calls it
            // (L0640), so each of its locals, and each temporary it
            // needs, is static memory, as a module-level value is; its
            // frame holds the 8-byte temporaries and what it passes.
            static_frame: self.entry == Some(idx),
            ..self.fn_state(f.entry, f.end, &f.locals)
        };
        let (kind, file) = (
            if f.is_procedure {
                "procedure"
            } else {
                "function"
            },
            self.files
                .get(f.span.file as usize)
                .map_or("", |(p, _)| p.as_str()),
        );
        self.section = self
            .tracer
            .section(format!("{kind} {} ({file}:{})", f.name, f.span.line));
        self.tag(What::Source, f.span);
        self.a.bind(self.funcs[idx].label);
        self.a.name_label(self.funcs[idx].label, &f.name);
        self.prologue();
        // The home registers this function uses keep their callers'
        // values in the frame (13.1a, rule 1).
        self.f.homes = self.choose_homes(f, &params);
        let mut regs: Vec<Reg> = self.f.homes.values().copied().collect();
        regs.sort_by_key(|r| HOME_REGS.iter().position(|h| h == r));
        let old = self.tag_item(Ins::FrameEnter);
        for r in regs {
            let at = self.alloc(8, 8, f.span)?;
            self.a.store(W64, at.mem(0), r);
            self.f.saved.push((r, at));
        }
        self.f.dbg_frame.2 = self.a.offset();
        self.untag(old);
        let mut word = 0i32;
        let strided = self.funcs[idx].strided.clone();
        for (k, ty) in params.iter().enumerate() {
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
                    match self.f.homes.get(&(k as u32)) {
                        // A parameter held in a register: loaded on entry.
                        Some(&r) => {
                            let old = self.tag_item(Ins::FrameEnter);
                            self.a.load(W64, r, at(word - 1).mem(0));
                            self.untag(old);
                            self.f.dbg_loads.push((k as u32, self.a.offset(), word - 1));
                            Var::Scalar(*s, Loc::Reg(r))
                        }
                        None => Var::Scalar(*s, at(word - 1)),
                    }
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
                    // Text takes its capacity after its length (LN-195).
                    let text = match self.param_text(idx, k) {
                        Some(_) => {
                            word += 1;
                            Some(DimV::At(at(word - 1)))
                        }
                        None => None,
                    };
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
                        text,
                    })
                }
            };
            self.declare(
                Slot::Local(k as u32),
                VarInfo {
                    var,
                    global: false,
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
        // The ensures' name for the result: the slot after the parameters.
        if f.has_ensures && f.result.is_some() {
            self.f.result_local = Some(f.params as u32);
        }
        // The entry: a parameter's fits and checks are its caller's
        // (`call_user`); the preconditions are checked here.
        let mut ended = false;
        for at in f.entry..f.body {
            if self.cover.is_some() {
                // The entry's probe, and those of the checks of the
                // parameters, which the caller makes (`cover.rs`).
                self.cover_between(at);
                if !matches!(self.op(at), Op::Check(_)) {
                    self.cover_enter(at);
                    self.cover_exit(at, None);
                }
            }
            if let Op::Check(_) = self.op(at) {
                self.reach(at);
                self.cover_enter(at);
                let r = self.contract(at);
                self.cover_exit(at, None);
                if let Some(d) = trapped(r)? {
                    self.emit_trap(&d);
                    ended = true;
                    break;
                }
            }
        }
        // The body, and the stop after it if a path reaches its end.
        let fall = f.end - 1;
        if !ended {
            self.block_code(f.body, fall, 0)?;
        } else {
            self.skip_to(fall);
        }
        self.reach(fall);
        // Every path through the body ends in `return` (the checker, L0504),
        // so nothing is compiled after it: no stop for "ended without
        // `return`" (R100).
        let left_out = self.ir.omitted.iter().any(|o| o.at == fall);
        if !left_out {
            return Err(unsupported(
                self.sp(fall),
                format!("`{}` can reach its end without `return` (L0504)", f.name),
            ));
        }
        self.emit_stubs();
        self.record_routine(Some(idx), self.f.code);
        let stack = self.finish_frame();
        let outside = self.f.callee_stack.max(STACK_BYTES);
        let e = &mut self.funcs[idx];
        e.stack = stack;
        e.frame = stack - outside;
        e.outside = outside;
        e.result = self.f.result.clone();
        e.result_cap = self.f.result_cap;
        e.status = Status::Done;
        // No `return` compiled (each one is after a statement that always
        // stops): a single value's type is the function's static type.
        if f.result.is_some() && self.funcs[idx].result.is_none() {
            if let Some(sc) = self.sc_of(&f.ty, f.span)? {
                self.funcs[idx].result = Some(Ty::S(sc));
            }
        }
        let e = &mut self.funcs[idx];
        if f.result.is_some() && e.result.is_none() {
            return Err(unsupported(
                f.span,
                format!(
                    "can't tell what `{}` returns: none of its `return` statements compiles",
                    f.name
                ),
            ));
        }
        if let Some(p) = &e.predicted {
            if e.result.as_ref() != Some(p) {
                return Err(unsupported(
                    f.span,
                    format!(
                        "`{}` calls itself before its result's type is known natively",
                        f.name
                    ),
                ));
            }
        }
        self.cycle_stack(idx);
        Ok(())
    }

    /// The result a recursive call gives while its routine is still being
    /// compiled (R5, LN-065): a record or nullable value by its name, or a
    /// single value by its static type. An array or a collection is known
    /// only from the routine's `return`s, so it isn't compiled yet.
    pub(super) fn predicted_result(&mut self, idx: usize, span: Span) -> CR<Option<Ty>> {
        let f = self.funcs[idx].info;
        if f.result.is_none() {
            return Ok(None);
        }
        let ty = match self.result_agg(f)? {
            Some(sc) => Ty::S(sc),
            None => match self.sc_of(&f.ty, span)? {
                Some(sc) if !matches!(f.ty, crate::types::Type::Array(..)) => Ty::S(sc),
                _ => {
                    return Err(unsupported(
                        span,
                        format!(
                            "`{}` calls itself and returns an array or a collection, which isn't compiled natively yet",
                            f.name
                        ),
                    ))
                }
            },
        };
        self.funcs[idx].predicted = Some(ty.clone());
        Ok(Some(ty))
    }

    /// Once every routine of a recursive routine's cycle is compiled, the
    /// stack each needs (R5, LN-065): at most `depth + 1` frames of the
    /// cycle at once, each no larger than its largest, below the deepest
    /// the cycle's routines call outside it.
    fn cycle_stack(&mut self, idx: usize) {
        let Some(cycle) = self.funcs[idx].info.cycle else {
            return;
        };
        let c = &self.ir.cycles[cycle as usize];
        if c.members
            .iter()
            .any(|&m| self.funcs[m as usize].status != Status::Done)
        {
            return;
        }
        let frame = c
            .members
            .iter()
            .map(|&m| self.funcs[m as usize].frame)
            .max()
            .unwrap_or(0);
        let outside = c
            .members
            .iter()
            .map(|&m| self.funcs[m as usize].outside)
            .max()
            .unwrap_or(0);
        let stack = frame
            .saturating_mul(c.depth.saturating_add(1))
            .saturating_add(outside);
        for &m in &c.members {
            self.funcs[m as usize].stack = stack;
        }
    }

    /// A recursive routine's entry (`Op::RecursionEnter`, R5, LN-065):
    /// each measure checked against 0, the measures against the caller's
    /// in order when a routine of the cycle called it (LN-773: the first
    /// smaller passes, larger fails, equal goes on to the next; all equal
    /// fails), and the cycle's depth, as the VM checks them; then this
    /// call's measures are the cycle's, and one more of its calls runs.
    /// The cycle's state is the calls running, then its measures, one
    /// word each.
    pub(super) fn recursion_enter(&mut self, at: X, cycle: u32, first: u32) -> CR<()> {
        let span = self.sp(at);
        let count = self.ir.cycles[cycle as usize].measures;
        // Each measure into a slot of its own, in order.
        let mut measures = Vec::new();
        for k in 0..count {
            let m = self.arg(at, k as usize);
            let v = self.expr(m)?;
            if v.sc != Sc::Int {
                return Err(unsupported(span, "a measure is a whole number"));
            }
            let slot = self.temp();
            self.a.store(W64, slot.mem(0), Rax);
            measures.push(slot);
        }
        let state = match self.cycle_state.get(&cycle) {
            Some(&s) => s,
            None => {
                let s = self.img.bss(8 + 8 * count, 8);
                self.cycle_state.insert(cycle, s);
                s
            }
        };
        let depth = self.ir.cycles[cycle as usize].depth;
        let old = self.tag(What::Source, span);
        let stubs: Vec<Label> = (0..3)
            .map(|k| {
                let failure = &self.ir.failures[(first + k) as usize];
                let d = Diagnostic::error(failure.code, span, failure.message.clone())
                    .with_help(format!("called from line {}", ph('d', 0)));
                let pre = match self.f.call_line {
                    Some(slot) => vec![Pre::Load(Rdx, slot)],
                    None => vec![],
                };
                let fail = self.rt.fail;
                self.stub(&d, fail, pre)
            })
            .collect();
        // Each at least 0.
        for slot in &measures {
            self.a.load(W64, Rax, slot.mem(0));
            self.a.test_rr(W64, Rax, Rax);
            self.a.jcc(Cond::L, stubs[0]);
        }
        // Smaller than the caller's, in order, when a call of the cycle is
        // running: the first that differs decides.
        let first_call = self.a.new_label();
        let smaller = self.a.new_label();
        self.a.load(W64, Rcx, Mem::Symbol(state, 0));
        self.a.test_rr(W64, Rcx, Rcx);
        self.a.jcc(Cond::E, first_call);
        for (k, slot) in measures.iter().enumerate() {
            self.a.load(W64, Rax, slot.mem(0));
            self.a.load(W64, Rdx, Mem::Symbol(state, 8 + 8 * k as i32));
            self.a.cmp_rr(W64, Rax, Rdx);
            self.a.jcc(Cond::L, smaller);
            self.a.jcc(Cond::G, stubs[1]);
        }
        self.a.jmp(stubs[1]);
        self.a.bind(smaller);
        // No more calls running than the depth allows.
        self.imm(Rdx, i64::try_from(depth).unwrap_or(i64::MAX));
        self.a.cmp_rr(W64, Rcx, Rdx);
        self.a.jcc(Cond::G, stubs[2]);
        self.a.bind(first_call);
        // This call's measures are the cycle's until it returns; the ones
        // they replace wait in the frame.
        let saved = self.temp_words(count);
        for (k, slot) in measures.iter().enumerate() {
            let at = Mem::Symbol(state, 8 + 8 * k as i32);
            self.a.load(W64, Rdx, at);
            self.a.store(W64, saved.mem(8 * k as i32), Rdx);
            self.a.load(W64, Rax, slot.mem(0));
            self.a.store(W64, at, Rax);
        }
        self.a.alu_ri(Alu::Add, W64, Rcx, 1);
        self.a.store(W64, Mem::Symbol(state, 0), Rcx);
        self.f.recursion = Some((saved, state));
        self.untag(old);
        Ok(())
    }

    /// Module-level declarations, in order, as one routine.
    pub(super) fn compile_init(&mut self, label: Label) -> CR<()> {
        let ir = self.ir;
        self.f = FnState {
            name: "initialization".into(),
            is_init: true,
            ..self.fn_state(ir.init_entry, ir.init_end, &[])
        };
        self.section = self
            .tracer
            .section("initialization of module-level values".into());
        self.tag(What::Source, Span::default());
        // A routine of its own, before which the routines it calls go.
        self.begin_routine();
        self.a.bind(label);
        self.a.name_label(label, "initialization");
        self.prologue();
        let first = ir.stmts.partition_point(|s| s.start < ir.init_entry);
        for (k, s) in ir.stmts.iter().enumerate().skip(first) {
            if s.start >= ir.init_end {
                break;
            }
            self.tag(What::Source, s.span);
            self.reach(s.start);
            self.dbg.stmts.push((k, self.a.offset()));
            if let Some(d) = trapped(self.stmt_code(k))? {
                // Initialization always stops here: nothing after it
                // runs, the entry procedure included.
                self.emit_trap(&d);
                self.init_traps = true;
                break;
            }
        }
        self.epilogue();
        self.emit_stubs();
        self.record_routine(None, self.f.code);
        let stack = self.finish_frame();
        self.end_routine();
        self.f.callee_stack = stack;
        Ok(())
    }

    /// A proof line's condition (`check`, an IR `Check`): a `requires` or
    /// `ensures`, which on false stops with its failure and "called from
    /// line N", or a loop's or a variable's (LN-206), which stops with its
    /// failure alone, as the VM does.
    fn contract(&mut self, check: X) -> CR<()> {
        let span = self.sp(check);
        let Op::Check(id) = self.op(check) else {
            unreachable!("a check")
        };
        let failure = &self.ir.failures[*id as usize];
        let old = self.tag(What::Source, span);
        let c = self.arg(check, 0);
        self.cond(c, span)?;
        let d = Diagnostic::error(failure.code, span, failure.message.clone());
        let (d, pre) = if failure.with_call_site {
            let d = d.with_help(format!("called from line {}", ph('d', 0)));
            let pre = match self.f.call_line {
                Some(slot) => vec![Pre::Load(Rdx, slot)],
                None => vec![],
            };
            (d, pre)
        } else {
            (d, vec![])
        };
        let fail = self.rt.fail;
        let stub = self.stub(&d, fail, pre);
        self.a.test_rr(W32, Rax, Rax);
        self.a.jcc(Cond::E, stub);
        self.untag(old);
        Ok(())
    }

    // ----- statements ------------------------------------------------------

    /// The statements of a block, the instructions `start..end`, each in
    /// turn. After one that always stops, nothing more of the block is
    /// compiled: it can never run.
    fn block_code(&mut self, start: u32, end: u32, after: usize) -> CR<()> {
        let ir = self.ir;
        let mut at = start;
        // The statements after the one the block is part of (which may
        // start where the block does: a context with only a body).
        let mut k = ir.stmts.partition_point(|s| s.start < start).max(after);
        while at < end {
            while k < ir.stmts.len() && ir.stmts[k].start < at {
                k += 1;
            }
            let Some(s) = ir.stmts.get(k).filter(|s| s.start < end) else {
                break;
            };
            let r = self.stmt(k);
            if let Some(d) = trapped(r)? {
                // Everything after this statement is unreachable, and is
                // not compiled.
                self.emit_trap(&d);
                self.skip_to(end);
                return Ok(());
            }
            at = s.end.max(s.start + 1);
        }
        Ok(())
    }

    fn stmt(&mut self, k: usize) -> CR<()> {
        let s = &self.ir.stmts[k];
        let old = self.tag(What::Source, s.span);
        self.dbg.stmts.push((k, self.a.offset()));
        let r = self.stmt_code(k);
        self.untag(old);
        r
    }

    /// The instructions of one statement: each root instruction (one that
    /// gives no value to a later one) with its operand trees, and each
    /// block inside it (an arm's body, a branch's) by `block_code`.
    fn stmt_code(&mut self, k: usize) -> CR<()> {
        let ir = self.ir;
        let s: &'p StmtMark = &ir.stmts[k];
        let mut at = s.start;
        while at < s.end {
            if let Some(end) = self.block_from(at, k) {
                self.reach(at);
                self.block_code(at, end, k + 1)?;
                at = end;
                continue;
            }
            if self.is_root(at) {
                self.reach(at);
                self.cover_enter(at);
                let r = self.root(at);
                self.cover_exit(at, None);
                match r {
                    // An arm's condition that always stops: the later arms
                    // are never reached.
                    Err(CErr::Trap(d)) if s.what == "start" && self.is_arm(at) => {
                        self.emit_trap(&d);
                        self.untag_arm();
                        self.skip_to(s.end);
                        return Ok(());
                    }
                    r => r?,
                }
            } else if self.cover.is_some() && matches!(self.op(at), Op::CovStmt(_) | Op::CovOn(..))
            {
                // A statement's or an `on` branch's probe (`cover.rs`).
                self.reach(at);
                self.cover_between(at);
            }
            at += 1;
        }
        let _ = ir;
        Ok(())
    }

    /// The end of the block of statement `k` that starts at `at`, if one
    /// does (and has statements).
    fn block_from(&self, at: u32, k: usize) -> Option<u32> {
        let ir = self.ir;
        let first = ir.blocks.partition_point(|b| b.0 < at);
        ir.blocks[first..]
            .iter()
            .take_while(|b| b.0 == at)
            .find(|b| b.1 > b.0 && b.2 == k as u32)
            .map(|b| b.1)
    }

    /// Does instruction `at` start a tree: does it give no value to a
    /// later instruction? (Probes and `and`/`or`'s first half are no
    /// code of their own.)
    fn is_root(&self, at: u32) -> bool {
        let op = self.op(at);
        if op.is_probe() || matches!(op, Op::LogicStart(..)) {
            return false;
        }
        !self.ir.effect(at).1
    }

    /// Is the jump at `at` an arm's condition (`if not cond, jump`)?
    fn is_arm(&self, at: u32) -> bool {
        matches!(self.op(at), Op::JumpIfFalse(_))
            && !matches!(self.op(self.arg(at, 0)), Op::EachTest(..))
    }

    /// After an arm's condition stopped: its own tag is done.
    fn untag_arm(&mut self) {
        if let Some(old) = self.f.arm_tag.take() {
            self.untag(old);
        }
    }

    /// One root instruction and its operand trees.
    fn root(&mut self, at: u32) -> CR<()> {
        let span = self.sp(at);
        match *self.op(at) {
            Op::Declare(slot, _) => self.decl(at, slot),
            Op::DeclareView(slot, copy) => self.decl_view_held(at, slot, copy),
            Op::Store(slot) => self.assign_store(at, slot),
            Op::StoreIndex(slot, n) => self.assign_index(at, slot, n),
            Op::StorePath(..) => self.assign_path(at),
            Op::MapStore(slot) => {
                // `m[key] := value;` (R92): the value, then the key.
                let (value, key) = (self.arg(at, 0), self.arg(at, 1));
                let Var::Coll(c) = self.var(slot)?.var else {
                    return Err(trap(
                        "L1010",
                        span,
                        "indexing something that is not an array",
                    ));
                };
                self.map_store(&c, key, value, span)
            }
            Op::ViewStore(..) => self.assign_view(at),
            Op::MethodInPlace(slot, m, _) => {
                // `q := q.add(item);` changes `q` in place (R92).
                let c = match self.var(slot)?.var {
                    Var::Coll(c) => c,
                    _ => return Err(unsupported(span, "a collection is needed here")),
                };
                let args = self.argv(at);
                self.coll_change(&c, m, &args, span)
            }
            Op::Set(slot) => {
                let value = self.arg(at, 0);
                // The result, named for `ensures`, before they are checked.
                if Some(slot) == self.f.result_local.map(Slot::Local) {
                    return self.ret(Some(value), span, true);
                }
                // A single value the lowering keeps in a slot of its own:
                // a loop's measure as its pass starts (LN-012).
                let v = self.expr(value)?;
                if v.sc.is_agg() {
                    return Err(unsupported(span, "an internal store natively"));
                }
                let loc = match self.var_of(slot) {
                    Some(VarInfo {
                        var: Var::Scalar(_, loc),
                        ..
                    }) => *loc,
                    Some(_) => return Err(unsupported(span, "an internal store natively")),
                    None => {
                        let loc = self.temp();
                        self.declare(
                            slot,
                            VarInfo {
                                var: Var::Scalar(v.sc, loc),
                                global: false,
                                konst: None,
                            },
                        );
                        loc
                    }
                };
                self.a.store(W64, loc.mem(0), Rax);
                Ok(())
            }
            Op::Pop => {
                let e = self.arg(at, 0);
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
            Op::Call(f, ..) => {
                self.user_call(at, None)?;
                let _ = f;
                Ok(())
            }
            Op::CallBuiltin(b, _) => {
                let name = ir::builtin_name(b);
                if self.oven_statement(&name, &self.argv(at), span)? {
                    return Ok(());
                }
                if io::is_statement(&name) {
                    let args = self.argv(at);
                    return self.io_statement(&name, &args, span);
                }
                Err(unsupported(
                    span,
                    format!("`{name}` can't be used as a statement"),
                ))
            }
            Op::Jump(t) => {
                let l = self.label_at(t);
                self.a.jmp(l);
                Ok(())
            }
            Op::JumpIfFalse(t) => {
                let c = self.arg(at, 0);
                if let Op::EachTest(items, counter) = *self.op(c) {
                    return self.each_test(c, items, counter, t);
                }
                // An arm's condition, or a `return`'s guard.
                let old = self.tag(What::Source, span);
                self.f.arm_tag = Some(old);
                let l = self.label_at(t);
                self.cond_jump(c, span, l, false)?;
                self.f.arm_tag = None;
                self.untag(old);
                Ok(())
            }
            Op::JumpIfTrue(t) => {
                // `leave ... if cond;` or `restart ... if cond;`.
                let c = self.arg(at, 0);
                let l = self.label_at(t);
                self.cond_jump(c, span, l, true)
            }
            Op::Return => self.ret(None, span, false),
            Op::ReturnValue => {
                let value = self.arg(at, 0);
                if self.f.result_local.is_some() && self.f.has_ensures {
                    // After the `ensures`: the result back in rax.
                    if let Some(slot) = self.f.result_slot {
                        self.a.load(W64, Rax, slot.mem(0));
                    }
                    self.epilogue();
                    return Ok(());
                }
                self.ret(Some(value), span, false)
            }
            Op::Check(_) => self.contract(at),
            Op::RecursionEnter(cycle, first) => self.recursion_enter(at, cycle, first),
            Op::CounterReset(c, top) => {
                let counter = match self.f.homes.get(&c) {
                    Some(&r) => Loc::Reg(r),
                    None => self.temp(),
                };
                self.declare(
                    Slot::Local(c),
                    VarInfo {
                        var: Var::Scalar(Sc::Int, counter),
                        global: false,
                        konst: None,
                    },
                );
                let old = self.tag_item(Ins::ContextCounter);
                let l = self.label_at(top);
                match counter {
                    Loc::Reg(r) => self.a.alu_rr(Alu::Xor, W32, r, r),
                    _ => self.a.store_imm(W64, counter.mem(0), 0),
                }
                self.a.jmp(l);
                self.untag(old);
                Ok(())
            }
            Op::CounterStep(c) => {
                let Var::Scalar(_, counter) = self.var(Slot::Local(c))?.var else {
                    unreachable!("a counter")
                };
                let old = self.tag_item(Ins::ContextCounter);
                match counter {
                    Loc::Reg(r) => self.a.alu_ri(Alu::Add, W64, r, 1),
                    _ => {
                        self.a.load(W64, Rax, counter.mem(0));
                        self.a.alu_ri(Alu::Add, W64, Rax, 1);
                        self.a.store(W64, counter.mem(0), Rax);
                    }
                }
                self.untag(old);
                Ok(())
            }
            Op::EachStart(items, changes) => {
                let e = self.arg(at, 0);
                self.each_start(e, items, changes)
            }
            Op::EachItem(items, counter, item) => self.each_item(items, counter, item, span),
            Op::OnValue(temp) => {
                let e = self.arg(at, 0);
                self.on_value(e, temp)
            }
            Op::OnTest(temp, set, target) => {
                let Var::Scalar(_, t) = self.var(Slot::Local(temp))?.var else {
                    unreachable!("an `on` value")
                };
                let l = self.label_at(target);
                self.a.load(W64, Rax, t.mem(0));
                match &self.ir.label_sets[set as usize][0] {
                    OnLabel::Member(m) => {
                        let k = self.members[&m.norm].1;
                        self.a.cmp_ri(W64, Rax, k as i32);
                        self.a.jcc(Cond::E, l);
                    }
                    OnLabel::Null(_) => {
                        self.a.test_rr(W32, Rax, Rax);
                        self.a.jcc(Cond::E, l);
                    }
                    OnLabel::NotNull(_) => {
                        self.a.test_rr(W32, Rax, Rax);
                        self.a.jcc(Cond::Ne, l);
                    }
                }
                Ok(())
            }
            // A parameter's checks and fits are its caller's (`call_user`);
            // the stop after a body every path of which returns is left out.
            Op::CharAsText(..) | Op::FitText(..) | Op::CheckParamLen(..) | Op::FallOff(_) => Ok(()),
            Op::Fail(id) => {
                let f = &self.ir.failures[id as usize];
                Err(trap(f.code, span, f.message.clone()))
            }
            ref other => Err(unsupported(
                span,
                format!("`{}` can't be compiled natively here", ir::opcode(other)),
            )),
        }
    }

    /// Jump to `l` when the condition `c` is `when`: the condition into
    /// rax, then a test and a jump; or, for a comparison of two single
    /// values, the compare's own flags (13.1a, rule 4).
    fn cond_jump(&mut self, c: X, span: Span, l: Label, when: bool) -> CR<()> {
        // With coverage, the condition's flag is in rax for its probes.
        if self.cover.is_none() {
            self.f.fuse = Some((c, l, when));
        }
        self.f.fused = false;
        let r = self.cond(c, span);
        self.f.fuse = None;
        r?;
        // The checks of the condition that passed, before it jumps.
        self.cover_flush();
        if !std::mem::take(&mut self.f.fused) {
            self.a.test_rr(W32, Rax, Rax);
            self.a.jcc(if when { Cond::Ne } else { Cond::E }, l);
        }
        Ok(())
    }

    // ----- contexts -----------------------------------------------------------

    /// The array or collection a for-each walks (`e`), bound to the local
    /// slot `items`. The VM walks a copy of its items; here a copy is made
    /// only when the lowering found the body could change the original.
    fn each_start(&mut self, e: X, items: u32, changes: bool) -> CR<()> {
        let each = if let Shape::Coll(_) = self.shape(e)? {
            let c = self.coll(e)?;
            if changes {
                Var::Coll(self.coll_snapshot(&c, self.sp(e))?)
            } else {
                Var::Coll(c)
            }
        } else {
            if !self.is_array(e)? {
                let v = self.expr(e)?;
                return Err(trap(
                    "L1010",
                    self.sp(e),
                    format!(
                        "`for ... in` needs an array or a collection, found a {}",
                        v.sc.kind()
                    ),
                ));
            }
            let r = self.arr(e)?;
            Var::Array(self.each_copy(e, r, changes)?)
        };
        self.declare(
            Slot::Local(items),
            VarInfo {
                var: each,
                global: false,
                konst: None,
            },
        );
        Ok(())
    }

    /// The array a for-each walks: a copy, when the body may change it and
    /// its sizes are known when compiling.
    fn each_copy(&mut self, e: X, r: ArrRef, changes: bool) -> CR<ArrRef> {
        if !changes || self.root_slot(e).is_none() {
            return Ok(r);
        }
        let Some(dims) = r.fixed_dims() else {
            if matches!(
                self.op(e),
                Op::ViewAt(..) | Op::ViewTop(_) | Op::ViewPath(..) | Op::ViewPathTop(..)
            ) {
                return self.each_view_copy(e, r);
            }
            return Ok(r);
        };
        let span = self.sp(e);
        let copy = self.temp_array(r.elem, &dims, span)?;
        let old = self.tag_item(Ins::Snapshot);
        self.copy_array(&r, &copy, span, StoreMode::Declare)?;
        self.untag(old);
        Ok(copy)
    }

    /// A view whose length is known only when running, walked by a
    /// for-each whose body changes its array (LN-119): its items are
    /// copied first, as the VM walks a snapshot, into frame storage as
    /// large as the variable the view lies in, with the view's lengths
    /// kept in slots of their own.
    fn each_view_copy(&mut self, e: X, r: ArrRef) -> CR<ArrRef> {
        let span = self.sp(e);
        let bytes = match self
            .root_slot(e)
            .and_then(|s| self.var_of(s))
            .map(|v| &v.var)
        {
            Some(Var::Array(a)) => a
                .fixed_dims()
                .map(|d| d.iter().product::<u64>() * a.elem.size() as u64),
            Some(Var::Obj(o)) => Some(o.sc.size() as u64),
            _ => None,
        };
        let Some(bytes) = bytes else {
            return Err(unsupported(
                span,
                "a for-each over a view of an array that its body changes is not \
                 supported natively yet",
            ));
        };
        let was = self.f.is_init;
        self.f.is_init = false;
        let at = self.alloc(bytes, 8, span);
        self.f.is_init = was;
        let mut dims = Vec::new();
        for d in &r.dims {
            dims.push(match *d {
                DimV::K(n) => DimV::K(n),
                DimV::At(_) => {
                    let slot = self.temp();
                    self.dim(Rax, *d);
                    self.a.store(W64, slot.mem(0), Rax);
                    DimV::At(slot)
                }
            });
        }
        let copy = ArrRef {
            base: ABase::At(at?),
            elem: r.elem,
            dims,
            steps: None,
            text: None,
        };
        let old = self.tag_item(Ins::Snapshot);
        self.copy_array(&r, &copy, span, StoreMode::Declare)?;
        self.untag(old);
        Ok(copy)
    }

    /// A constant holding a view (LN-1103): the view's pointer, lengths
    /// and steps kept in slots of its own, so later changes to what made
    /// them change nothing; and when the block may write the viewed array
    /// (`copy`, its capacity in elements), the view's elements copied
    /// first into frame storage that large, laid out row after row, as a
    /// for-each's snapshot is.
    fn decl_view_held(&mut self, at: X, slot: Slot, copy: Option<u64>) -> CR<()> {
        let view = self.arg(at, 0);
        let span = self.sp(at);
        let r = self.arr(view)?;
        let keep = |cg: &mut Self, d: DimV| match d {
            DimV::K(n) => DimV::K(n),
            DimV::At(_) => {
                let t = cg.temp();
                cg.dim(Rax, d);
                cg.a.store(W64, t.mem(0), Rax);
                DimV::At(t)
            }
        };
        let dims: Vec<DimV> = r.dims.iter().map(|&d| keep(self, d)).collect();
        // Text (LN-195) keeps its capacity; its length is the first
        // dimension.
        let text = r.text.map(|d| keep(self, d));
        let held = match copy {
            None => {
                let steps = r
                    .steps
                    .clone()
                    .map(|s| s.into_iter().map(|d| keep(self, d)).collect());
                let p = self.temp();
                self.addr_of(Rax, r.base);
                self.a.store(W64, p.mem(0), Rax);
                ArrRef {
                    base: ABase::Via(p),
                    elem: r.elem,
                    dims,
                    steps,
                    text,
                }
            }
            Some(n) => {
                let bytes = n.checked_mul(r.elem.size() as u64).ok_or_else(|| {
                    unsupported(
                        span,
                        "a copy of this view is too large for the native back end",
                    )
                })?;
                // Text stored keeps its length in the 8 bytes before its
                // characters (LN-195).
                let before = if text.is_some() { 8 } else { 0 };
                let was = self.f.is_init;
                self.f.is_init = false;
                let buffer = self.alloc(bytes.max(1) + before, 8, span);
                self.f.is_init = was;
                let held = ArrRef {
                    base: ABase::At(buffer?.plus(before as i32)),
                    elem: r.elem,
                    dims,
                    steps: None,
                    text,
                };
                let old = self.tag_item(Ins::Snapshot);
                self.copy_array(&r, &held, span, StoreMode::Declare)?;
                self.untag(old);
                held
            }
        };
        self.declare(
            slot,
            VarInfo {
                var: Var::Array(held),
                global: false,
                konst: None,
            },
        );
        Ok(())
    }

    /// R76: stop when the items run out (jump to `end`).
    fn each_test(&mut self, test: X, items: u32, counter: u32, end: u32) -> CR<()> {
        let Var::Scalar(_, counter) = self.var(Slot::Local(counter))?.var else {
            unreachable!("a counter")
        };
        let end = self.label_at(end);
        let counts = self.cover_each(test);
        match self.var(Slot::Local(items))?.var {
            Var::Coll(c) => {
                let p = self.coll_slot(&c);
                self.f.each_slot = Some(p);
                self.a.load(W64, Rcx, p.mem(0));
                self.a.load(W64, Rax, counter.mem(0));
                self.a
                    .alu_rm(Alu::Cmp, W64, Rax, Mem::Base(Rcx, coll::COUNT));
                self.each_jump(end, counts);
            }
            Var::Array(arr) => {
                self.a.load(W64, Rcx, counter.mem(0));
                self.dim(Rdx, arr.dims[0]);
                self.a.cmp_rr(W64, Rcx, Rdx);
                self.each_jump(end, counts);
            }
            _ => unreachable!("the items of a for-each"),
        }
        Ok(())
    }

    /// A for-each's jump out when its items are done (the flags of the
    /// compare before it), counting both ways when `counts` (`cover.rs`):
    /// "next item", then "no items left". Keeps every register.
    fn each_jump(&mut self, end: Label, counts: Option<(Mem, Mem)>) {
        let Some((next, none)) = counts else {
            self.a.jcc(Cond::Ge, end);
            return;
        };
        let more = self.a.new_label();
        self.a.jcc(Cond::L, more);
        self.a.add_mem_imm8(W64, none, 1);
        self.a.jmp(end);
        self.a.bind(more);
        self.a.add_mem_imm8(W64, next, 1);
    }

    /// Bind the for-each's item at its counter's position.
    fn each_item(&mut self, items: u32, counter: u32, item: u32, span: Span) -> CR<()> {
        let Var::Scalar(_, counter) = self.var(Slot::Local(counter))?.var else {
            unreachable!("a counter")
        };
        let var = match self.var(Slot::Local(items))?.var {
            Var::Coll(c) => {
                let p = self.f.each_slot.take().expect("the collection's slot");
                self.slot_addr(&c, p, counter, false);
                let slot = self.temp();
                let item = c.ty.item;
                if let Some(n) = self.text_len(item) {
                    self.a.store(W64, slot.mem(0), Rax);
                    Var::Array(self.text_ref(ABase::Via(slot), n as u64))
                } else if item.is_agg() {
                    self.a.store(W64, slot.mem(0), Rax);
                    Var::Obj(ObjRef {
                        base: ABase::Via(slot),
                        sc: item,
                    })
                } else {
                    self.load_elem(Rax, item, Mem::Base(Rax, 0));
                    self.a.store(W64, slot.mem(0), Rax);
                    Var::Scalar(item, slot)
                }
            }
            Var::Array(arr) => {
                let rest = arr.dims[1..].to_vec();
                // rcx still holds the counter: `EachTest` compared it, and
                // the lowering puts this item right after its jump.
                self.step(R10, &arr, 0);
                let _ = span;
                self.a.imul_rr(W64, Rcx, R10);
                self.addr_of(Rax, arr.base);
                self.a.alu_rr(Alu::Add, W64, Rax, Rcx);
                let slot = self.temp();
                let text = self.text_len(arr.elem).filter(|_| rest.is_empty());
                if let Some(n) = text {
                    // An item of an array of texts (LN-195).
                    self.a.store(W64, slot.mem(0), Rax);
                    Var::Array(self.text_ref(ABase::Via(slot), n as u64))
                } else if rest.is_empty() && arr.elem.is_agg() {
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
                }
            }
            _ => unreachable!("the items of a for-each"),
        };
        self.declare(
            Slot::Local(item),
            VarInfo {
                var,
                global: false,
                konst: None,
            },
        );
        Ok(())
    }

    /// The value an `on` chooses by (R81), into the local slot `temp`: a
    /// choice's member's position, or whether a nullable value is present.
    fn on_value(&mut self, value: X, temp: u32) -> CR<()> {
        let span = self.sp(value);
        let not = || unsupported(span, "`on` needs a choice or a nullable value");
        // A nullable choice known present, dispatched on its members
        // (LN-980): the lowering gave the temporary the choice's type.
        let members = !matches!(self.slot_info(Slot::Local(temp)).ty, Type::Nullable(_));
        match self.shape(value)? {
            Shape::Obj(sc) if members && self.nullable_base(sc).is_some_and(|b| !b.is_agg()) => {
                // Its member's position, read as a single value.
                let v = self.expr(value)?;
                let Sc::Choice(_) = v.sc else {
                    return Err(not());
                };
            }
            Shape::Obj(sc) => {
                // The presence byte: 0 for null.
                let b = self.nullable_base(sc).ok_or_else(not)?;
                let o = self.obj(value)?;
                self.addr_of(Rax, o.base);
                self.a.load_u8(Rax, Mem::Base(Rax, b.size() as i32));
            }
            Shape::Scalar => {
                let v = self.expr(value)?;
                let Sc::Choice(_) = v.sc else {
                    return Err(not());
                };
            }
            _ => return Err(not()),
        }
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        self.declare(
            Slot::Local(temp),
            VarInfo {
                var: Var::Scalar(Sc::Int, t),
                global: false,
                konst: None,
            },
        );
        Ok(())
    }

    // ----- returns ------------------------------------------------------------

    /// `return;` or `return value;`. With `named`, the value goes to the
    /// result `ensures` names, which are checked next (its own root
    /// instructions), and the `return` itself then loads it back.
    fn ret(&mut self, v: Option<X>, span: Span, named: bool) -> CR<()> {
        let Some(e) = v else {
            self.ensures_scope(None)?;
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
        if let Some(cap) = self.f.result_text {
            return self.ret_text(e, cap, span);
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
            let src_ty = self.array_ty(e)?;
            let Ty::A(elem, dims) = &src_ty else {
                unreachable!()
            };
            // A call whose `return`s differ in length gives at most this
            // many (LN-452).
            let callee_cap = match self.op(e) {
                Op::Call(f, _, false) => self.funcs[*f as usize].result_cap,
                _ => None,
            };
            let fixed: Option<Vec<u64>> = match callee_cap {
                Some(cap) => Some(vec![cap]),
                None => dims
                    .iter()
                    .map(|d| match d {
                        Dim::Fixed(n) => Some(*n),
                        Dim::Dynamic => None,
                    })
                    .collect(),
            };
            let Some(fixed) = fixed else {
                return Err(unsupported(
                    self.sp(e),
                    "an array result needs a size known when compiling (return a local array)",
                ));
            };
            self.set_array_result(*elem, &fixed, callee_cap.is_some(), span)?;
            let dest = ArrRef {
                base: ABase::Via(hidden),
                elem: *elem,
                dims: fixed.iter().map(|&d| DimV::K(d)).collect(),
                steps: None,
                text: None,
            };
            if let Op::Call(_, _, false) = self.op(e) {
                // The callee writes straight into our own result (and a
                // length it gives is in rax).
                self.user_call(e, Some(dest.base))?;
                if callee_cap.is_none() && fixed.len() == 1 {
                    self.imm(Rax, fixed[0] as i64);
                }
            } else {
                let src = self.arr(e)?;
                self.copy_array(&src, &dest, span, StoreMode::Declare)?;
                if fixed.len() == 1 {
                    // The length, for a caller of a function whose
                    // `return`s differ in length (LN-452).
                    self.imm(Rax, fixed[0] as i64);
                }
            }
            if self.f.has_ensures {
                // The result, under its name, for the `ensures` next; the
                // `return` after them gives its length back in rax.
                let mut dest = dest;
                if fixed.len() == 1 {
                    let slot = self.result_slot();
                    self.a.store(W64, slot.mem(0), Rax);
                    dest.dims = vec![DimV::At(slot)];
                }
                self.name_result(Var::Array(dest));
                return Ok(());
            }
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
                // A 128-bit value from a 64-bit function: narrowed, its
                // range checked or proved (LN-1403).
                None if self.is_wide(s) => None,
                None => Some(s),
            },
            (None, Shape::Null) => {
                return Err(unsupported(
                    self.sp(e),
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
            self.set_result(Ty::S(want), span)?;
            self.store_value(ABase::Via(hidden), want, e, true, span)?;
            if self.f.has_ensures {
                // The result, under its name, for the `ensures` next.
                self.name_result(Var::Obj(ObjRef {
                    base: ABase::Via(hidden),
                    sc: want,
                }));
                return Ok(());
            }
            self.epilogue();
            return Ok(());
        }
        let v = self.expr(e)?;
        self.set_result(Ty::S(v.sc), span)?;
        if named {
            // The `ensures` come next, then the `return` loads it back.
            return self.ensures_scope(Some(v.sc));
        }
        self.ensures_scope(Some(v.sc))?;
        self.epilogue();
        Ok(())
    }

    /// `return t;` from a function whose result is text (LN-195): the
    /// characters into the caller's storage, of the result's capacity,
    /// and their count in rax.
    fn ret_text(&mut self, e: X, cap: Option<u64>, span: Span) -> CR<()> {
        let Some(cap) = cap else {
            return Err(unsupported(
                self.sp(e),
                "a text result needs a capacity known when compiling (return a local text)",
            ));
        };
        let hidden = self
            .f
            .hidden
            .ok_or_else(|| unsupported(span, "a procedure returns with a bare `return;`"))?;
        self.set_array_result(Sc::Char, &[cap], true, span)?;
        let src = self.text_source(e)?;
        match src {
            Source::Scalar(v, t) if v.sc == Sc::Char => {
                self.a.load(W64, Rdi, hidden.mem(0));
                self.a.load(W64, Rax, t.mem(0));
                self.a.store8(Mem::Base(Rdi, 0), Rax);
                self.imm(Rax, 1);
            }
            Source::Scalar(..) => return Err(unsupported(self.sp(e), "text is needed here")),
            Source::Arr(r) => {
                if r.elem != Sc::Char || r.dims.len() != 1 {
                    return Err(unsupported(self.sp(e), "text is needed here"));
                }
                self.needs_rows(&r, span, "returning text")?;
                self.addr_of(Rsi, r.base);
                self.dim(Rcx, r.dims[0]);
                self.a.load(W64, Rdi, hidden.mem(0));
                self.a.mov_rr(W64, Rax, Rcx);
                self.a.rep_movsb();
            }
        }
        if self.f.has_ensures {
            // The result, under its name, for the `ensures` next; the
            // `return` after them gives its length back in rax.
            let slot = self.result_slot();
            self.a.store(W64, slot.mem(0), Rax);
            self.name_result(Var::Array(ArrRef {
                base: ABase::Via(hidden),
                elem: Sc::Char,
                dims: vec![DimV::At(slot)],
                steps: None,
                text: Some(DimV::K(cap)),
            }));
            return Ok(());
        }
        self.epilogue();
        Ok(())
    }

    /// An array result of `dims` (a call's with a length known only when
    /// running, for `varlen`): one-dimensional `return`s of different
    /// lengths make a result of the longest's room and a length given in
    /// rax (LN-452); any other difference is refused.
    fn set_array_result(&mut self, elem: Sc, dims: &[u64], varlen: bool, span: Span) -> CR<()> {
        let fixed = Ty::A(elem, dims.iter().map(|&d| Dim::Fixed(d)).collect());
        let one = Ty::A(elem, vec![Dim::Dynamic]);
        let n = match dims {
            [n] => *n,
            _ => return self.set_result(fixed, span),
        };
        let merged = match (&self.f.result, self.f.result_cap) {
            (None, _) if !varlen => return self.set_result(fixed, span),
            (None, _) => n,
            (Some(t), Some(cap)) if *t == one => cap.max(n),
            (Some(Ty::A(e, d)), None) if *e == elem && d.len() == 1 => match d[0] {
                Dim::Fixed(m) if m == n && !varlen => return Ok(()),
                Dim::Fixed(m) => m.max(n),
                Dim::Dynamic => return self.set_result(fixed, span),
            },
            _ => return self.set_result(fixed, span),
        };
        self.f.result = Some(one);
        self.f.result_cap = Some(merged);
        Ok(())
    }

    pub(super) fn set_result(&mut self, ty: Ty, span: Span) -> CR<()> {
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

    /// The slot that keeps the result (or an array result's length) while
    /// the `ensures` are checked; the `return` after them loads it.
    fn result_slot(&mut self) -> Loc {
        match self.f.result_slot {
            Some(s) => s,
            None => {
                let s = self.temp();
                self.f.result_slot = Some(s);
                s
            }
        }
    }

    /// An array, record, nullable or collection result, written to the
    /// caller's storage, under the name `ensures` gives it.
    pub(super) fn name_result(&mut self, var: Var) {
        if let Some(local) = self.f.result_local {
            self.declare(
                Slot::Local(local),
                VarInfo {
                    var,
                    global: false,
                    konst: None,
                },
            );
        }
    }

    /// Before the postconditions (the result, if any, in rax): the result
    /// kept in its slot, under the name `ensures` gives it.
    fn ensures_scope(&mut self, result: Option<Sc>) -> CR<()> {
        if !self.f.has_ensures {
            return Ok(());
        }
        if let Some(sc) = result {
            let slot = match self.f.result_slot {
                Some(s) => s,
                None => {
                    let s = self.temp();
                    self.f.result_slot = Some(s);
                    s
                }
            };
            self.a.store(W64, slot.mem(0), Rax);
            if let Some(local) = self.f.result_local {
                self.declare(
                    Slot::Local(local),
                    VarInfo {
                        var: Var::Scalar(sc, slot),
                        global: false,
                        konst: None,
                    },
                );
            }
        }
        Ok(())
    }

    // ----- declarations ------------------------------------------------------

    /// A declaration's size `k`, which must be a positive constant.
    fn const_dim(&self, info: &SlotInfo, k: usize) -> CR<u64> {
        match info.dims.get(k).copied().flatten() {
            Some(v) if v > 0 && (v as u64) <= MAX_OBJECT => Ok(v as u64),
            _ => Err(unsupported(
                info.dim_spans.get(k).copied().unwrap_or_default(),
                "array size must be a positive constant",
            )),
        }
    }

    /// Every size of a declaration, each a positive constant.
    pub(super) fn const_dims(&self, info: &SlotInfo) -> CR<Vec<u64>> {
        (0..info.dims.len())
            .map(|k| self.const_dim(info, k))
            .collect()
    }

    /// The element type a declaration's name asks for, checked against the
    /// type its value has. Bit patterns take the declared width (VM: sized).
    fn decl_elem(&mut self, name: &Name, value: Sc) -> CR<Sc> {
        let want = match self.implied(name, name.span)? {
            Some(Implied::Sc(s)) => s,
            Some(Implied::Text) | Some(Implied::Named(_)) => Sc::Char,
            Some(Implied::Coll(_)) => {
                return Err(unsupported(name.span, "a collection is not an array"))
            }
            None => return Ok(value),
        };
        if let (Sc::Bits(_), Sc::Bits(_)) = (want, value) {
            return Ok(want);
        }
        if want != value {
            return Err(unsupported(
                name.span,
                format!(
                    "`{}` holds a {} by its name, but starts as a {}",
                    name.text,
                    want.describe(),
                    value.describe()
                ),
            ));
        }
        Ok(want)
    }

    /// The record or nullable type a declaration holds, or a 128-bit whole
    /// number (LN-1403): what its name says, and its range.
    fn obj_of(&mut self, info: &SlotInfo) -> CR<Option<Sc>> {
        let t = match &info.ty {
            Type::Array(e, _) => e.as_ref(),
            t => t,
        };
        if matches!(t.present(), Type::Wide(_)) {
            return self.sc_of(t, info.name.span);
        }
        self.obj_named(&info.name)
    }

    /// A declaration, read from its `Declare` instruction.
    fn decl_view(&self, at: X, slot: Slot) -> DeclView<'p> {
        let Op::Declare(_, info) = self.op(at) else {
            unreachable!("a declaration")
        };
        let value = self.arg(at, info.sizes as usize);
        let init = match self.op(value) {
            Op::MakeCollection(..) | Op::CopyCollection(_) => IInit::Expr(value),
            _ => self.init_of(value),
        };
        DeclView {
            slot,
            info: self.slot_info(slot),
            init,
            span: self.sp(at),
        }
    }

    /// A variable declared with no value (R112): its storage, which
    /// nothing writes here, since the checker proved it is assigned before
    /// it is read (R100: no store of a value nobody reads). `false` for a
    /// collection or a named text, which start as their lowered value says.
    fn decl_no_value(&mut self, d: &DeclView<'p>) -> CR<bool> {
        // Text is declared with its length 0 (`decl_text`), nullable text
        // as null.
        if names::unit(&d.name().norm) == Some("text_n") {
            return Ok(false);
        }
        let elem = match self.implied_ty(d.name(), d.name().span, &d.info.ty)? {
            Some(Implied::Coll(_)) | Some(Implied::Named(_)) | Some(Implied::Text) => {
                return Ok(false)
            }
            Some(Implied::Sc(s)) => s,
            None => Sc::Int,
        };
        let var = if d.info.dims.is_empty() {
            if elem.is_agg() {
                let loc = self.alloc(elem.size() as u64, 8, d.span)?;
                Var::Obj(ObjRef {
                    base: ABase::At(loc),
                    sc: elem,
                })
            } else {
                Var::Scalar(elem, self.scalar_home(d.slot, d.span)?)
            }
        } else {
            let dims = self.const_dims(d.info)?;
            Var::Array(self.alloc_array(elem, &dims, d.span)?)
        };
        let global = self.f.is_init;
        self.declare(
            d.slot,
            VarInfo {
                var,
                global,
                konst: None,
            },
        );
        Ok(true)
    }

    fn decl(&mut self, at: X, slot: Slot) -> CR<()> {
        let d = self.decl_view(at, slot);
        if d.info.no_value && self.decl_no_value(&d)? {
            return Ok(());
        }
        let konst = d.info.konst.filter(|_| d.info.dims.is_empty());
        let konst = match d.init {
            IInit::Expr(_) => konst,
            _ => None,
        };
        let global = self.f.is_init;
        // Nullable text (LN-205): one value, of the capacity its size
        // gives, or null.
        if names::unit(&d.name().norm) == Some("text_n") && d.info.dims.len() == 1 {
            let dims = self.const_dims(d.info)?;
            let n = u32::try_from(dims[0]).map_err(|_| {
                unsupported(d.span, "this text is too large for the native back end")
            })?;
            let agg = self.text_agg(n);
            let sc = self.nullable(agg);
            let loc = self.alloc(sc.size() as u64, 8, d.span)?;
            self.zero(ABase::At(loc), sc.size() as u64);
            if let (false, IInit::Expr(e)) = (d.info.no_value, d.init.clone()) {
                self.store_value(ABase::At(loc), sc, e, true, d.span)?;
            }
            self.declare(
                d.slot,
                VarInfo {
                    var: Var::Obj(ObjRef {
                        base: ABase::At(loc),
                        sc,
                    }),
                    global,
                    konst: None,
                },
            );
            return Ok(());
        }
        match self.implied_ty(d.name(), d.name().span, &d.info.ty)? {
            Some(Implied::Coll(ct)) => {
                let ct = self.with_order(ct, d.name(), &d.info.order);
                return self.decl_coll(&d, ct);
            }

            Some(Implied::Named(n)) => {
                let dims = self.const_dims(d.info)?;
                return self.decl_text(&d, n, &dims);
            }
            // Text (LN-195): its one size is its capacity.
            Some(Implied::Text) if d.info.dims.len() == 1 => {
                let dims = self.const_dims(d.info)?;
                let n = u32::try_from(dims[0]).map_err(|_| {
                    unsupported(d.span, "this text is too large for the native back end")
                })?;
                return self.decl_text(&d, n, &[]);
            }
            _ => {}
        }
        if d.info.dims.is_empty() {
            let IInit::Expr(e) = d.init else {
                return Err(unsupported(
                    d.span,
                    "only arrays take `{ ... }` initializers",
                ));
            };
            let shape = self.shape(e)?;
            let obj_ty = match (self.obj_of(d.info)?, shape) {
                (Some(s), _) => Some(s),
                (None, Shape::Obj(s))
                    if matches!(self.implied(d.name(), d.name().span), Ok(None)) =>
                {
                    Some(s)
                }
                _ => None,
            };
            if let Some(sc) = obj_ty {
                // A record or nullable value: built in its own storage.
                let loc = self.alloc(sc.size() as u64, 8, d.span)?;
                self.store_value(ABase::At(loc), sc, e, true, d.span)?;
                self.declare(
                    d.slot,
                    VarInfo {
                        var: Var::Obj(ObjRef {
                            base: ABase::At(loc),
                            sc,
                        }),
                        global,
                        konst: None,
                    },
                );
                return Ok(());
            }
            match shape {
                Shape::Array => {
                    return Err(unsupported(
                        self.sp(e),
                        "a single value can't start as an array",
                    ))
                }
                // A nullable single value known present here (R82,
                // LN-980): its value is read, as `expr` reads it.
                Shape::Obj(s) if self.nullable_base(s).is_some_and(|b| !b.is_agg()) => {}
                // A 128-bit number into a 64-bit one: narrowed, its range
                // proved (LN-1403).
                Shape::Obj(s) if self.is_wide(s) => {}
                Shape::Obj(_) | Shape::Null | Shape::Coll(_) => {
                    return Err(unsupported(
                        self.sp(e),
                        format!("`{}` can't hold this value", d.name().text),
                    ))
                }
                Shape::Scalar => {}
            }
            let v = self.expr(e)?;
            let sc = self.decl_scalar(&d, v)?;
            let loc = self.scalar_home(d.slot, d.span)?;
            self.store_loc(loc, Rax);
            self.declare(
                d.slot,
                VarInfo {
                    var: Var::Scalar(sc, loc),
                    global,
                    konst,
                },
            );
            return Ok(());
        }
        let dims = self.const_dims(d.info)?;
        let r = match d.init.clone() {
            IInit::Fill { value, .. } => {
                let shape = self.shape(value)?;
                let obj_ty = match (self.obj_of(d.info)?, shape) {
                    (Some(s), _) => Some(s),
                    (None, Shape::Obj(s))
                        if matches!(self.implied(d.name(), d.name().span), Ok(None)) =>
                    {
                        Some(s)
                    }
                    _ => None,
                };
                if let Some(elem) = obj_ty {
                    let r = self.alloc_array(elem, &dims, d.span)?;
                    self.fill_agg(&r, value, d.span)?;
                    self.declare(
                        d.slot,
                        VarInfo {
                            var: Var::Array(r),
                            global,
                            konst: None,
                        },
                    );
                    return Ok(());
                }
                if !self.is_single(value)? {
                    return Err(unsupported(self.sp(value), "fill values are single values"));
                }
                let v = self.expr(value)?;
                let sc = self.decl_scalar(&d, v)?;
                let r = self.alloc_array(sc, &dims, d.span)?;
                let count: u64 = dims.iter().product();
                self.addr_of(Rdi, r.base);
                self.imm(Rcx, count as i64);
                self.fill_stos(sc);
                r
            }
            init @ IInit::List { .. } => {
                let elem = match self.implied_ty(d.name(), d.name().span, &d.info.ty)? {
                    Some(Implied::Sc(s)) => s,
                    Some(Implied::Text) | Some(Implied::Named(_)) => Sc::Char,
                    Some(Implied::Coll(_)) => {
                        return Err(unsupported(d.name().span, "a collection is not an array"))
                    }
                    // A name without a unit: its type is its value's.
                    None => self
                        .declared_elem(&d.info.ty, d.name().span)?
                        .unwrap_or(Sc::Int),
                };
                let r = self.alloc_array(elem, &dims, d.span)?;
                let mut index = 0u64;
                self.init_list((d.name(), d.span), &init, &dims, elem, r.base, &mut index)?;
                r
            }
            IInit::Expr(e) => self.decl_array_expr(&d, e, &dims)?,
        };
        self.declare(
            d.slot,
            VarInfo {
                var: Var::Array(r),
                global,
                konst: None,
            },
        );
        Ok(())
    }

    /// Check a declared scalar (or fill value) in rax against its name,
    /// sizing bit-pattern literals as the VM does.
    fn decl_scalar(&mut self, d: &DeclView<'p>, v: Val) -> CR<Sc> {
        if let Some(Implied::Sc(Sc::Bits(w))) = self.implied(d.name(), d.name().span)? {
            types::size_bits(v.sc.operand(v.lit), w).map_err(|f| type_error(f.at(d.span)))?;
            self.fit_check(v, w, d.span);
            return Ok(Sc::Bits(w));
        }
        self.decl_elem(d.name(), v.sc)
    }

    /// A bit-pattern literal of unknown value (in rax) stored as `width`
    /// bits must fit (VM: `size_bits`).
    pub(super) fn fit_check(&mut self, v: Val, width: u8, span: Span) {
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
    pub(super) fn init_list(
        &mut self,
        (name, span): (&Name, Span),
        init: &IInit,
        dims: &[u64],
        elem: Sc,
        base: ABase,
        index: &mut u64,
    ) -> CR<()> {
        match init {
            IInit::List { items, open } => {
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
            IInit::Expr(e) if dims.is_empty() && elem.is_agg() => {
                let offset = (*index * elem.size() as u64) as u32;
                let at = self.offset_base(base, offset);
                self.store_value(at, elem, *e, true, span)?;
                *index += 1;
                Ok(())
            }
            IInit::Expr(e) if dims.is_empty() => {
                let e = *e;
                if !self.is_single(e)? {
                    return Err(unsupported(self.sp(e), "array items are single values"));
                }
                let v = self.expr(e)?;
                let sc = match elem {
                    // A name without a unit takes the width of its first item.
                    Sc::Bits(w) if w != 0 => {
                        types::size_bits(v.sc.operand(v.lit), w)
                            .map_err(|f| type_error(f.at(self.sp(e))))?;
                        self.fit_check(v, w, span);
                        elem
                    }
                    _ => v.sc,
                };
                if sc != elem {
                    return Err(unsupported(
                        self.sp(e),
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
            IInit::Expr(e) if dims.len() == 1 && !elem.is_agg() => {
                let e = *e;
                // A whole row, fitted as the VM fits it: a text literal is
                // padded with spaces (longer stops with L0620); any other
                // array must have the row's length (L1011).
                let offset = (*index * elem.size() as u64) as u32;
                let row = ArrRef {
                    base: self.offset_base(base, offset),
                    elem,
                    dims: vec![DimV::K(dims[0])],
                    steps: None,
                    text: None,
                };
                match self.text_const(e) {
                    Some(s) if elem == Sc::Char => {
                        if s.len() as u64 > dims[0] {
                            return Err(trap("L0620", self.sp(e), "text is longer than the array"));
                        }
                        let src = self.string(&s);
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
                        self.copy_array(&src, &row, self.sp(e), StoreMode::Declare)?;
                    }
                    _ => {
                        return Err(unsupported(
                            self.sp(e),
                            "the initializer does not match the array's shape",
                        ))
                    }
                }
                *index += dims[0];
                Ok(())
            }
            other => Err(unsupported(
                self.init_span(other),
                "the initializer does not match the array's shape",
            )),
        }
    }

    fn decl_array_expr(&mut self, d: &DeclView<'p>, e: X, dims: &[u64]) -> CR<ArrRef> {
        // A literal fills a character array only at its exact length
        // (LN-234; the checker says so first, L0244).
        if let Some(s) = self.text_const(e) {
            if dims.len() != 1 {
                return Err(unsupported(
                    self.sp(e),
                    "text initializes a one-dimensional array",
                ));
            }
            self.decl_elem(d.name(), Sc::Char)?;
            if s.len() as u64 != dims[0] {
                return Err(trap(
                    "L1011",
                    d.span,
                    format!("{} items can't initialize an array of {}", s.len(), dims[0]),
                ));
            }
            let r = self.alloc_array(Sc::Char, dims, d.span)?;
            let src = self.string(&s);
            self.addr_of(Rdi, r.base);
            self.a.lea(Rsi, Mem::Symbol(src, 0));
            self.imm(Rcx, s.len() as i64);
            self.a.rep_movsb();
            return Ok(r);
        }
        if let Op::CallBuiltin(ir::Builtin::ReadFile, _) = self.op(e) {
            self.decl_elem(d.name(), Sc::Char)?;
            let r = self.alloc_array(Sc::Char, dims, d.span)?;
            let path = self.arg(e, 0);
            self.read_file_into(&r, path, self.sp(e), d.span, StoreMode::Declare)?;
            return Ok(r);
        }
        if !self.is_array(e)? {
            return Err(unsupported(self.sp(e), "an array needs an array value"));
        }
        let Ty::A(elem, src_dims) = self.array_ty(e)? else {
            unreachable!()
        };
        let elem = self.decl_elem(d.name(), elem)?;
        if src_dims.len() != dims.len() {
            return Err(unsupported(
                self.sp(e),
                format!(
                    "`{}` has {} dimension(s) but its value has {}",
                    d.name().text,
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
        if let Op::Call(..) = self.op(e) {
            if src_dims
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

    /// The text a text literal is, when `x` is one (one character long,
    /// it is a character constant in the IR).
    pub(super) fn text_const(&self, x: X) -> Option<Vec<u8>> {
        let Op::Const(k) = self.op(x) else {
            return None;
        };
        match &self.ir.consts[*k as usize] {
            Value::Char(c) => Some(vec![*c]),
            // Bytes are not text (LN-405).
            Value::Array(items) if matches!(items.first(), Some(Value::Bits { .. })) => None,
            Value::Array(items) => Some(
                items
                    .iter()
                    .map(|v| match v {
                        Value::Char(c) => *c,
                        _ => b'?',
                    })
                    .collect(),
            ),
            _ => None,
        }
    }

    // ----- assignments ---------------------------------------------------------

    /// `x := value;` (or `x := { ... };`, R113).
    fn assign_store(&mut self, at: X, slot: Slot) -> CR<()> {
        let value = self.arg(at, 0);
        let span = self.sp(at);
        if let Op::FillLike | Op::FitLike = self.op(value) {
            return self.assign_list(at, value);
        }
        let info = self.var(slot)?;
        match info.var {
            Var::Scalar(sc, loc) => {
                if self.is_array(value)? {
                    self.arr(value)?;
                    return Err(trap(
                        "L1010",
                        span,
                        format!("cannot store a array where a {} is held", sc.kind()),
                    ));
                }
                let v = self.expr(value)?;
                self.store_check(sc, v, span)?;
                self.store_loc(loc, Rax);
                Ok(())
            }
            Var::Array(r) => self.assign_array(&r, slot, info.global, value, span),
            // The value is built apart first: it may read the old one.
            Var::Obj(o) => self.store_value(o.base, o.sc, value, false, span),
            Var::Coll(c) => self.assign_coll(&c, slot, value, span),
        }
    }

    /// `x[i, ...] := value;`.
    fn assign_index(&mut self, at: X, slot: Slot, n: u8) -> CR<()> {
        let args = self.argv(at);
        let (indices, value) = (&args[..n as usize], args[n as usize]);
        let span = self.sp(at);
        if let Op::FillLike | Op::FitLike = self.op(value) {
            return self.assign_list(at, value);
        }
        let info = self.var(slot)?;
        let Var::Array(r) = info.var else {
            return Err(trap(
                "L1010",
                span,
                "indexing something that is not an array",
            ));
        };
        if indices.len() > r.dims.len() {
            return Err(unsupported(span, "too many indices"));
        }
        if indices.len() < r.dims.len() {
            // A row (a named text in an array of them): indices, the value,
            // then the bounds check, as in the VM.
            let idx = self.indices(indices, false)?;
            let src = self.text_source(value)?;
            self.index_addr(&r, &idx, at);
            let base = self.rax_base();
            let row = r.rows(indices.len(), base);
            return self.store_source(src, &row, span);
        }
        // With a value read where it is, nothing is evaluated between the
        // indices and the bounds check.
        let now = !r.elem.is_agg() && self.stable_leaf(value)?.is_some();
        let idx = self.indices(indices, now)?;
        if r.elem.is_agg() {
            // Indices, then the value (built apart), then the bounds
            // check, as in the VM.
            let t = self.temp_obj(r.elem, span)?;
            self.store_value(ABase::At(t), r.elem, value, true, span)?;
            self.index_addr(&r, &idx, at);
            let base = self.rax_base();
            self.copy_bytes(ABase::At(t), base, r.elem.size() as u64);
            return Ok(());
        }
        // A value read where it is waits for nothing (13.1a, rule 2);
        // any other waits in a temporary while the bounds are checked.
        let pending = match self.stable_leaf(value)? {
            Some((leaf, v)) => Some((v, leaf)),
            None if self.is_array(value)? => {
                self.arr(value)?;
                None
            }
            None => {
                let v = self.expr(value)?;
                let t = self.temp();
                self.a.store(W64, t.mem(0), Rax);
                Some((v, Leaf::At(t)))
            }
        };
        self.index_addr(&r, &idx, at);
        let Some((v, value)) = pending else {
            return Err(trap(
                "L1010",
                span,
                format!("cannot store a array where a {} is held", r.elem.kind()),
            ));
        };
        // The element's address waits in r9, which the checks keep.
        self.a.mov_rr(W64, R9, Rax);
        self.leaf_into(Rax, value);
        self.store_check(r.elem, v, span)?;
        self.store_elem(r.elem, Mem::Base(R9, 0), Rax);
        Ok(())
    }

    /// `grid := { all := 0 };` or `row := { a, b, };` (R113): into the
    /// place's own storage, as a declaration fills its own. The place
    /// first (a row's bounds check), then the value, as in the VM. A list
    /// is built apart (its items may read the place), then copied in.
    /// `store` is the store instruction, `value` its `FillLike` or
    /// `FitLike` (whose first operand, the place's value, the VM reads for
    /// its sizes; here the sizes are known).
    pub(super) fn assign_list(&mut self, store: X, value: X) -> CR<()> {
        let span = self.sp(value);
        let init = match self.op(value) {
            Op::FillLike => IInit::Fill {
                value: self.arg(value, 1),
                span: self.sp(self.arg(value, 1)),
            },
            _ => self.init_of(self.arg(value, 1)),
        };
        if let Op::Store(slot) = *self.op(store) {
            if let Var::Coll(c) = self.var(slot)?.var {
                // `q := {};` (R121; the checker allows only `{}`).
                return self.empty_coll(&c, span);
            }
        }
        let name = &self.slot_info(self.store_slot(store)).name;
        let dst = self.list_place(store)?;
        let dims = dst.fixed_dims();
        if dims.is_none() && !matches!(init, IInit::Fill { .. }) {
            return Err(unsupported(
                self.sp(store),
                "an array of known sizes is needed here",
            ));
        }
        let dims = dims.unwrap_or_default();
        match init {
            IInit::Fill { value, .. } if dst.steps.is_some() || dst.fixed_dims().is_none() => {
                // A block or a column (R84): each element in place.
                let v = self.temp();
                if dst.elem.is_agg() {
                    let t = self.temp_obj(dst.elem, span)?;
                    if self.shape(value)? == Shape::Null {
                        if self.nullable_base(dst.elem).is_none() {
                            return Err(unsupported(
                                self.sp(value),
                                "`null` goes only into nullable values",
                            ));
                        }
                        self.zero(ABase::At(t), dst.elem.size() as u64);
                    } else {
                        self.store_value(ABase::At(t), dst.elem, value, true, span)?;
                    }
                    self.a.lea(Rax, t.mem(0));
                } else {
                    if !self.is_single(value)? {
                        return Err(unsupported(self.sp(value), "fill values are single values"));
                    }
                    let val = self.expr(value)?;
                    self.store_check(dst.elem, val, span)?;
                }
                self.a.store(W64, v.mem(0), Rax);
                self.fill_strided(&dst, v)
            }
            IInit::Fill { value, .. } => {
                if dst.elem.is_agg() {
                    return self.fill_agg(&dst, value, span);
                }
                if !self.is_single(value)? {
                    return Err(unsupported(self.sp(value), "fill values are single values"));
                }
                let v = self.expr(value)?;
                self.store_check(dst.elem, v, span)?;
                let count: u64 = dims.iter().product();
                self.addr_of(Rdi, dst.base);
                self.imm(Rcx, count as i64);
                self.fill_stos(dst.elem);
                Ok(())
            }
            init => {
                let tmp = self.alloc_array(dst.elem, &dims, span)?;
                let mut index = 0u64;
                self.init_list((name, span), &init, &dims, dst.elem, tmp.base, &mut index)?;
                if dst.steps.is_some() {
                    return self.copy_strided(&tmp, &dst, false);
                }
                let bytes = dims.iter().product::<u64>() * dst.elem.size() as u64;
                self.copy_bytes(tmp.base, dst.base, bytes);
                Ok(())
            }
        }
    }

    /// The slot a store instruction stores into.
    fn store_slot(&self, store: X) -> Slot {
        match self.op(store) {
            Op::Store(s) | Op::StoreIndex(s, _) | Op::StorePath(s, _) | Op::ViewStore(s, ..) => *s,
            _ => unreachable!("a store"),
        }
    }

    /// The array an R113 assignment fills: a variable, a row of one (its
    /// bounds checked), or an array field.
    fn list_place(&mut self, store: X) -> CR<ArrRef> {
        let span = self.sp(store);
        let not_array = || unsupported(span, "an array is needed here");
        match *self.op(store) {
            Op::Store(slot) => match self.var(slot)?.var {
                Var::Array(r) => Ok(r),
                _ => Err(not_array()),
            },
            Op::StoreIndex(slot, n) => {
                let Var::Array(r) = self.var(slot)?.var else {
                    return Err(not_array());
                };
                if n as usize >= r.dims.len() {
                    return Err(not_array());
                }
                let args = self.argv(store);
                let idx = self.indices(&args[..n as usize], true)?;
                self.index_addr(&r, &idx, store);
                let at = self.rax_base();
                Ok(r.rows(n as usize, at))
            }
            Op::StorePath(..) => match self.place(store)? {
                Place::Arr(a) => Ok(a),
                Place::Elem(..) => Err(not_array()),
            },
            // A view of a variable's array (R84), checked when it is made.
            Op::ViewStore(..) => self.view_place(store),
            _ => Err(not_array()),
        }
    }

    /// `record.field := value;` or `record.array[i] := value;`: the value
    /// first, then the path to the place, then the store (as in the VM).
    fn assign_path(&mut self, at: X) -> CR<()> {
        let span = self.sp(at);
        let value = self.arg(at, 0);
        // Text into a nullable text field, fitted to its capacity by the
        // VM (`Fit`): `store_value` fits it here (LN-205).
        let value = match self.op(value) {
            Op::Fit(info) if info.as_text && info.sizes == 1 => self.arg(value, 1),
            _ => value,
        };
        if let Op::FillLike | Op::FitLike = self.op(value) {
            return self.assign_list(at, value);
        }
        match self.place_shape(at)? {
            Shape::Scalar => {
                if !self.is_single(value)? {
                    return Err(unsupported(self.sp(value), "a single value is needed here"));
                }
                let v = self.expr(value)?;
                let vt = self.temp();
                self.a.store(W64, vt.mem(0), Rax);
                let Place::Elem(base, elem) = self.place(at)? else {
                    return Err(unsupported(span, "a single value is needed here"));
                };
                self.addr_of(Rax, base);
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
                let Place::Elem(base, _) = self.place(at)? else {
                    return Err(unsupported(span, "a record is needed here"));
                };
                self.copy_bytes(ABase::At(t), base, sc.size() as u64);
                Ok(())
            }
            Shape::Array => {
                let src = self.text_source(value)?;
                match self.place(at)? {
                    Place::Arr(dst) => self.store_source(src, &dst, span),
                    // A text field or element: its length, then its
                    // characters (LN-195).
                    Place::Elem(base, sc) => match self.text_len(sc) {
                        Some(n) => self.store_text(base, n as u64, src, span),
                        None => Err(unsupported(span, "an array is needed here")),
                    },
                }
            }
            Shape::Null | Shape::Coll(_) => Err(unsupported(span, "this can't be assigned to")),
        }
    }

    /// The VM's assignment rules for a scalar (`store_into`), with the
    /// value in rax.
    pub(super) fn store_check(&mut self, target: Sc, v: Val, span: Span) -> CR<()> {
        types::store(target.operand(None), v.sc.operand(v.lit))
            .map_err(|f| type_error(f.at(span)))?;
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
        slot: Slot,
        global: bool,
        value: X,
        span: Span,
    ) -> CR<()> {
        if let Op::CallBuiltin(ir::Builtin::ReadFile, _) = self.op(value) {
            let path = self.arg(value, 0);
            return self.read_file_into(dst, path, self.sp(value), span, StoreMode::Assign);
        }
        if let Op::Call(f, _, false) = *self.op(value) {
            let idx = f as usize;
            self.ensure_fn(idx)?;
            if let Some(Ty::A(elem, dims)) = self.funcs[idx].result.clone() {
                let same = elem == dst.elem
                    && dims.len() == dst.dims.len()
                    && dims.iter().zip(&dst.dims).all(|(a, b)| match (a, b) {
                        (Dim::Fixed(x), DimV::K(y)) => x == y,
                        _ => false,
                    });
                let aliased = global
                    || self
                        .argv(value)
                        .into_iter()
                        .any(|a| self.tree_mentions(a, slot));
                if same && !aliased {
                    self.user_call(value, Some(dst.base))?;
                    return Ok(());
                }
            }
        }
        if !self.is_array(value)? && !self.is_single(value)? {
            return Err(unsupported(self.sp(value), "an array is needed here"));
        }
        let src = self.text_source(value)?;
        self.store_source(src, dst, span)
    }
}
