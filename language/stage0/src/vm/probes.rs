//! Coverage probes for Taster (`taster/mod.rs`): while compiling, build the
//! coverage model and add probe instructions to the Lane IR; while running,
//! count them into `Hits`.
//!
//! The probes only read: each one counts, or looks at the value on top of
//! the stack, and none changes the stack, a variable, or where control
//! goes, so a program runs the same with them as without them. A program
//! compiled with `vm::compile` has none.

use super::{Builtin, Compiler, DeclInfo, Op, PStep, Slot, Vm};
use crate::ast::*;
use crate::builtins::Method;
use crate::names;
use crate::span::Span;
use crate::taster::{
    BranchKind, BranchPoint, CheckKind, Condition, Decision, DecisionKind, Exit, Hits, Model, Node,
    Outcome,
};
use crate::value::{label_matches, Value, R};

/// The coverage state of a compilation.
#[derive(Default)]
pub(super) struct Cover {
    pub(super) model: Model,
    /// Where a flag value with an operator is written, for messages
    /// ("initializer", "assignment", ...), set by each statement.
    place: &'static str,
    /// The value a statement stores into a flag name: (its span, the name).
    target: Option<(Span, String)>,
    /// Inside a contract: its expressions are proof obligations, not
    /// decisions (1.6).
    quiet: u32,
}

/// A flag expression's top Boolean operator (1.4), if it has one.
enum BoolOp<'e> {
    /// `and`, `or`: the right side only when the left doesn't decide (D1).
    Logic(BinOp, &'e Expr, &'e Expr),
    /// `xor`, `==`, `!=` between flags (D2): both sides.
    Strict(BinOp, &'e Expr, &'e Expr),
    /// `not` over a Boolean operator.
    Not(&'e Expr),
}

fn bool_op(e: &Expr) -> Option<BoolOp<'_>> {
    match &e.kind {
        ExprKind::Binary { op, lhs, rhs } => match op {
            BinOp::And | BinOp::Or if is_flag(lhs) || is_flag(rhs) => {
                Some(BoolOp::Logic(*op, lhs, rhs))
            }
            BinOp::Xor if is_flag(lhs) || is_flag(rhs) => Some(BoolOp::Strict(*op, lhs, rhs)),
            BinOp::Eq | BinOp::Ne if is_flag(lhs) && is_flag(rhs) => {
                Some(BoolOp::Strict(*op, lhs, rhs))
            }
            _ => None,
        },
        ExprKind::Unary {
            op: UnOp::Not,
            operand,
        } if bool_op(operand).is_some() => Some(BoolOp::Not(operand)),
        _ => None,
    }
}

/// Is this expression a flag? Read from its form and from the units in
/// names (R1, R66): the checker has already proved the types agree, so
/// either side of `and` or `or` tells.
fn is_flag(e: &Expr) -> bool {
    let unit_is_flag = |n: &Name| names::unit(&n.norm) == Some("flag");
    match &e.kind {
        ExprKind::Bool(_) | ExprKind::IsNull { .. } => true,
        ExprKind::Binary { op, lhs, rhs } => match op {
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => true,
            BinOp::And | BinOp::Or | BinOp::Xor => is_flag(lhs) || is_flag(rhs),
            _ => false,
        },
        ExprKind::Unary {
            op: UnOp::Not,
            operand,
        } => is_flag(operand),
        ExprKind::Name(n) | ExprKind::Index { base: n, .. } => unit_is_flag(n),
        ExprKind::Field { field, .. } => unit_is_flag(field),
        ExprKind::Element { base, .. } => is_flag(base),
        ExprKind::Call { callee, .. } => unit_is_flag(callee),
        ExprKind::MethodCall { method, .. } => {
            matches!(
                Method::find(&method.norm),
                Some(Method::Contains | Method::StartsWith)
            ) || unit_is_flag(method)
        }
        _ => false,
    }
}

/// The decision's structure, numbering its conditions left to right.
fn shape<'e>(e: &'e Expr, leaves: &mut Vec<&'e Expr>) -> Node {
    match bool_op(e) {
        Some(BoolOp::Logic(op, l, r)) => {
            let (l, r) = (Box::new(shape(l, leaves)), Box::new(shape(r, leaves)));
            if op == BinOp::And {
                Node::And(l, r)
            } else {
                Node::Or(l, r)
            }
        }
        Some(BoolOp::Strict(op, l, r)) => {
            let l = Box::new(shape(l, leaves));
            Node::Strict(op, l, Box::new(shape(r, leaves)))
        }
        Some(BoolOp::Not(x)) => Node::Not(Box::new(shape(x, leaves))),
        None => {
            leaves.push(e);
            Node::Leaf(leaves.len() - 1)
        }
    }
}

/// A constant whose value is written as literals is data, not a statement
/// (1.2: folded constants).
fn folded(d: &Decl, members: &std::collections::HashMap<String, Value>) -> bool {
    fn literal(e: &Expr, members: &std::collections::HashMap<String, Value>) -> bool {
        match &e.kind {
            ExprKind::Int(_)
            | ExprKind::Bits(_)
            | ExprKind::Bool(_)
            | ExprKind::Decimal(_)
            | ExprKind::Str(_)
            | ExprKind::Null => true,
            ExprKind::Name(n) => members.contains_key(&n.norm),
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => literal(operand, members),
            _ => false,
        }
    }
    fn init(i: &Init, members: &std::collections::HashMap<String, Value>) -> bool {
        match i {
            Init::Expr(e) | Init::Fill { value: e, .. } => literal(e, members),
            Init::List { items, .. } => items.iter().all(|i| init(i, members)),
        }
    }
    // A variable declared with no value (R112) is given one that is never
    // read: like a folded constant, it is no statement of its own.
    d.no_value || (d.is_const && init(d.value(), members))
}

/// The inserted check an instruction carries (certification.md 4.1).
fn site_kind(op: &Op, paths: &[Vec<PStep>]) -> Option<CheckKind> {
    let has_index = |p: &u32| {
        paths[*p as usize]
            .iter()
            .any(|s| matches!(s, PStep::Index(_)))
    };
    let length = |info: &DeclInfo| info.sizes == 1 || info.text.is_some();
    Some(match op {
        Op::LoadIndex(..) | Op::StoreIndex(..) => CheckKind::Index,
        Op::LengthOf(_, n, _) if *n > 0 => CheckKind::Index,
        Op::LoadPath(_, p) | Op::PathTop(p) | Op::StorePath(_, p) if has_index(p) => {
            CheckKind::Index
        }
        Op::ViewAt(..)
        | Op::ViewTop(..)
        | Op::ViewPath(..)
        | Op::ViewPathTop(..)
        | Op::ViewStore(..) => CheckKind::Index,
        Op::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul) | Op::Negate | Op::Convert(_) => {
            CheckKind::Overflow
        }
        Op::Binary(BinOp::Div(_) | BinOp::Rem | BinOp::Mod) => CheckKind::Division,
        Op::Binary(
            BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight,
        ) => CheckKind::Shift,
        Op::RangeCheck(_) => CheckKind::Range,
        Op::Check(_) => CheckKind::Contract,
        Op::CheckParamLen(..) | Op::FitText(..) | Op::FitLike => CheckKind::Length,
        Op::Declare(_, info) | Op::Fit(info) if length(info) => CheckKind::Length,
        Op::MapStore(_) | Op::MakeCollection(..) | Op::CopyCollection(_) => {
            CheckKind::FullCollection
        }
        Op::MethodInPlace(_, Method::Add, _) => CheckKind::FullCollection,
        Op::MethodAt(_, Method::ParseInteger, _) | Op::MethodTop(Method::ParseInteger, _) => {
            CheckKind::Overflow
        }
        Op::CallBuiltin(b, _) => match b {
            Builtin::CharacterFromCode => CheckKind::CharacterCode,
            Builtin::ToBits(_) => CheckKind::BitsRange,
            Builtin::AbsoluteValue => CheckKind::Overflow,
            Builtin::ReadFile | Builtin::FileLength => CheckKind::File,
            _ => return None,
        },
        _ => return None,
    })
}

impl Compiler<'_> {
    /// Add an instruction with no inserted check of its own: a probe, or
    /// compiler glue (restart counters, a for-each's position, `last`).
    pub(super) fn emit_plain(&mut self, op: Op, span: Span) -> usize {
        self.ir.code.push(op);
        self.ir.spans.push(span);
        self.ir.code.len() - 1
    }

    /// Before an instruction that carries an inserted check: count it.
    pub(super) fn cov_site(&mut self, op: &Op, span: Span) {
        let Some(cov) = &mut self.cov else { return };
        if let Some(kind) = site_kind(op, &self.ir.paths) {
            let id = cov.model.add_check(span, kind);
            self.emit_plain(Op::CovSite(id), span);
        }
    }

    /// At the start of a statement.
    pub(super) fn cov_statement(&mut self, s: &Stmt) {
        let Some(cov) = &mut self.cov else { return };
        let (what, place) = match &s.kind {
            StmtKind::Decl(d) => {
                cov.place = "initializer";
                cov.target = match d.value() {
                    Init::Expr(e) => Some((e.span, d.name.text.clone())),
                    _ => None,
                };
                if folded(d, &self.members) {
                    return;
                }
                ("declaration", "initializer")
            }
            StmtKind::Assign { target, value } => {
                cov.target = match &target.kind {
                    ExprKind::Name(n) => Some((value.span, n.text.clone())),
                    _ => None,
                };
                ("assignment", "assignment")
            }
            StmtKind::AssignList { .. } => ("assignment", "assignment"),
            StmtKind::Call(_) | StmtKind::Discard(_) => ("call", "argument"),
            StmtKind::Return { .. } => ("return", "returned value"),
            StmtKind::Leave { .. } => ("leave", "value"),
            StmtKind::Restart { .. } => ("restart", "value"),
            StmtKind::Context { .. } | StmtKind::On { .. } => ("start", "value"),
        };
        if !matches!(s.kind, StmtKind::Decl(_) | StmtKind::Assign { .. }) {
            cov.target = None;
        }
        cov.place = place;
        let id = cov.model.add_statement(s.span, what);
        if matches!(s.kind, StmtKind::Return { .. }) {
            cov.model.exits.push(Exit {
                statement: id as usize,
                guard: None,
            });
        }
        self.emit_plain(Op::CovStmt(id), s.span);
    }

    /// A module-level declaration: a statement of the initialization
    /// routine (1.2).
    pub(super) fn cov_global(&mut self, d: &Decl) {
        let Some(cov) = &mut self.cov else { return };
        cov.place = "initializer";
        cov.target = match d.value() {
            Init::Expr(e) => Some((e.span, d.name.text.clone())),
            _ => None,
        };
        if folded(d, &self.members) {
            return;
        }
        let id = cov.model.add_statement(d.span, "declaration");
        self.emit_plain(Op::CovStmt(id), d.span);
    }

    /// At a function's entry (1.3).
    pub(super) fn cov_entry(&mut self, f: &Function) {
        let Some(cov) = &mut self.cov else { return };
        let id = cov.model.add_entry(f.name.span, f.name.text.clone());
        self.emit_plain(Op::CovEntry(id), f.name.span);
    }

    /// Contracts are compiled between `cov_quiet(true)` and
    /// `cov_quiet(false)`: no decisions in them.
    pub(super) fn cov_quiet(&mut self, on: bool) {
        if let Some(cov) = &mut self.cov {
            if on {
                cov.quiet += 1;
            } else {
                cov.quiet -= 1;
            }
        }
    }

    /// Compile a flag expression that steers control flow (rule 1): an arm
    /// or a guard. Without coverage, an ordinary expression.
    pub(super) fn cov_condition(&mut self, e: &Expr, kind: impl FnOnce() -> DecisionKind) {
        match &self.cov {
            Some(cov) if cov.quiet == 0 => {
                let kind = kind();
                let id = self.cov_decision(e, kind.clone());
                if let DecisionKind::Guard { verb: "return", .. } = kind {
                    let cov = self.cov.as_mut().expect("coverage");
                    if let Some(exit) = cov.model.exits.last_mut() {
                        exit.guard = Some(id as usize);
                    }
                }
            }
            _ => self.expr(e),
        }
    }

    /// At the top of `expr`: a flag expression with a Boolean operator is a
    /// decision wherever it is written (rule 2). Compiles it and returns
    /// true if so.
    pub(super) fn cov_value(&mut self, e: &Expr) -> bool {
        let Some(cov) = &self.cov else { return false };
        if cov.quiet > 0 || bool_op(e).is_none() {
            return false;
        }
        let target = cov
            .target
            .as_ref()
            .filter(|(s, _)| *s == e.span)
            .map(|(_, n)| n.clone());
        let place = cov.place;
        self.cov_decision(e, DecisionKind::Value { place, target });
        true
    }

    /// Compile `e` as a decision with a probe after each condition and one
    /// after the outcome. The code is what `expr` gives, plus the probes.
    fn cov_decision(&mut self, e: &Expr, kind: DecisionKind) -> u32 {
        let mut leaves = Vec::new();
        let tree = shape(e, &mut leaves);
        let conds = leaves
            .iter()
            .map(|l| Condition {
                span: l.span,
                constant: match l.kind {
                    ExprKind::Bool(b) => Some(b),
                    _ => None,
                },
            })
            .collect();
        let cov = self.cov.as_mut().expect("coverage");
        let (id, base) = cov.model.add_decision(Decision {
            span: e.span,
            kind,
            conds,
            tree,
        });
        let mut next = base;
        self.cov_node(e, &mut next);
        self.emit_plain(Op::CovDecide(id), e.span);
        id
    }

    fn cov_node(&mut self, e: &Expr, next: &mut u32) {
        match bool_op(e) {
            Some(BoolOp::Logic(op, l, r)) => {
                // As `expr` compiles `and`/`or`.
                self.cov_node(l, next);
                let start = self.emit(Op::LogicStart(op, 0), e.span);
                self.cov_node(r, next);
                self.emit(Op::LogicEnd(op), e.span);
                let end = self.here();
                self.patch(start, end);
            }
            Some(BoolOp::Strict(op, l, r)) => {
                self.cov_node(l, next);
                self.cov_node(r, next);
                self.emit(Op::Binary(op), e.span);
            }
            Some(BoolOp::Not(x)) => {
                self.cov_node(x, next);
                self.emit(Op::Not, e.span);
            }
            None => {
                self.expr(e);
                self.emit_plain(Op::CovCond(*next), e.span);
                *next += 1;
            }
        }
    }

    /// A for-each's test, "is there a next item?", is on the stack: a
    /// branch point (1.4).
    pub(super) fn cov_for_each(&mut self, context: &Name, span: Span) {
        let Some(cov) = &mut self.cov else { return };
        let outcomes = ["next item", "no items left"]
            .iter()
            .enumerate()
            .map(|(k, l)| Outcome {
                label: l.to_string(),
                branch: k,
            })
            .collect();
        let bp = cov.model.add_branch_point(BranchPoint {
            span,
            kind: BranchKind::ForEach,
            context: context.text.clone(),
            outcomes,
        });
        self.emit_plain(Op::CovForEach(bp), span);
    }

    /// Register an `on` as a branch point: one outcome per label (D5).
    pub(super) fn cov_on(&mut self, s: &Stmt, context: &Name, branches: &[OnBranch]) -> u32 {
        let Some(cov) = &mut self.cov else { return 0 };
        let mut outcomes = Vec::new();
        for (k, b) in branches.iter().enumerate() {
            for l in &b.labels {
                let label = match l {
                    OnLabel::Member(n) => n.text.clone(),
                    OnLabel::Null(_) => "null".to_string(),
                    OnLabel::NotNull(_) => "not null".to_string(),
                };
                outcomes.push(Outcome { label, branch: k });
            }
        }
        cov.model.add_branch_point(BranchPoint {
            span: s.span,
            kind: BranchKind::On,
            context: context.text.clone(),
            outcomes,
        })
    }

    /// At the start of branch `k` of `on` branch point `bp`: count which of
    /// its labels the value (in local `temp`) matched.
    pub(super) fn cov_on_branch(&mut self, bp: u32, k: usize, set: u32, temp: u32, span: Span) {
        let Some(cov) = &mut self.cov else { return };
        let first = cov.model.branch_points[bp as usize]
            .outcomes
            .iter()
            .position(|o| o.branch == k)
            .unwrap_or(0);
        let probe = cov.model.add_on_probe(bp, first as u32);
        self.emit_plain(Op::Load(Slot::Local(temp)), span);
        self.emit_plain(Op::CovOn(probe, set), span);
    }
}

impl Vm<'_> {
    /// Count the probes of a program compiled with coverage into `hits`.
    pub fn set_coverage(&mut self, hits: Hits) {
        self.cov = Some(Box::new(hits));
    }

    pub fn take_coverage(&mut self) -> Option<Hits> {
        self.cov.take().map(|h| *h)
    }

    /// `run_entry`, counting the run, and the inserted check that stopped
    /// it, if one did.
    pub fn run_entry_covered(&mut self, entry: &str) -> R<()> {
        let result = self.run_entry(entry);
        if let Some(h) = self.cov.as_deref_mut() {
            h.runs += 1;
            if let Err(e) = &result {
                h.stopped(e.code);
            }
        }
        result
    }

    /// Run a probe instruction.
    pub(super) fn probe(&mut self, op: &Op) {
        let top = match self.stack.last() {
            Some(Value::Bool(b)) => Some(*b),
            _ => None,
        };
        if let Op::CovOn(probe, set) = op {
            let v = self.pop();
            let k = self.ir.label_sets[*set as usize]
                .iter()
                .position(|l| label_matches(l, &v));
            if let (Some(h), Some(k)) = (self.cov.as_deref_mut(), k) {
                h.on_label(*probe, k);
            }
            return;
        }
        let Some(h) = self.cov.as_deref_mut() else {
            return;
        };
        match op {
            Op::CovStmt(id) => h.statement(*id),
            Op::CovEntry(id) => h.entry(*id),
            Op::CovSite(id) => h.check(*id),
            Op::CovCond(flat) => {
                if let Some(b) = top {
                    h.condition(*flat, b);
                }
            }
            Op::CovDecide(id) => {
                if let Some(b) = top {
                    h.decide(*id, b);
                }
            }
            Op::CovForEach(bp) => {
                if let Some(b) = top {
                    h.branch(*bp, if b { 0 } else { 1 });
                }
            }
            _ => {}
        }
    }
}
