//! Lowering: the checked, typed tree to Lane IR (`ir/mod.rs`), once.
//!
//! Every name is resolved to a numbered slot by its symbol (`typed.rs`),
//! so running a program never looks names up. Contexts become jumps:
//! `restart` jumps back to the context's arms, `leave` jumps past its end,
//! and a record field is reached by its position, found here. Every
//! value an expression gives is typed from the type table, and every
//! run-time check is recorded with its decision (`Site`): kept, or left
//! out with the ranges' proof (R100).

use std::collections::HashMap;
use std::rc::Rc;

use super::{
    Builtin, CutKind, Decision, DeclInfo, Failure, FuncInfo, Op, PStep, Site, Slot, SlotInfo,
    StmtMark,
};
use crate::ast::*;
use crate::builtins::Method;
use crate::collections;
use crate::names;
use crate::ranges::Obligation;
use crate::span::Span;
use crate::taster::CheckKind;
use crate::typed::{SymKind, SymbolId, Table};
use crate::types::{Dim, Type};
use crate::value::{bits_width, program_types, RecordInfo, Value};

#[path = "probes.rs"]
mod probes;

type Ir = super::Program;

use super::analysis;

struct ContextLabel {
    name: String,
    /// Where `restart` jumps: increments the restart counter, then
    /// re-checks the arms (or moves to the next item).
    restart: u32,
    /// Local slot holding `.restarts()` (R77).
    counter: u32,
    leaves: Vec<usize>,
    /// The loop's `-- decreases` measure and the local slot holding its
    /// value when the pass started (LN-012), checked at each `restart`.
    measure: Option<(Expr, u32)>,
}

struct Compiler<'p> {
    ir: Ir,
    /// Every name's symbol (`typed.rs`): names resolve to slots by it.
    table: &'p Table,
    /// The ranges' proofs that checks never fail (R100), by position.
    proofs: &'p crate::ranges::Report,
    global_slots: HashMap<String, u32>,
    /// The slot of each local symbol of the function being compiled.
    locals: HashMap<SymbolId, u32>,
    next_local: u32,
    /// The names and types of the function's local slots so far.
    local_names: Vec<SlotInfo>,
    contexts: Vec<ContextLabel>,
    /// For the declaration being lowered, when it is a constant holding a
    /// view (LN-1103): whether it is copied, and into how many elements
    /// (`Op::DeclareView`), from the rest of its block.
    view_copy: Option<Option<u64>>,
    /// For `return` in the function being compiled: (result slot, ensures).
    ensures: Option<(Option<u32>, Vec<Expr>, String)>,
    /// A proven build: proof lines get no code (LN-150).
    proven: bool,
    /// The ranges calculated for `range ?` (5.2), by the name's position.
    calculated: HashMap<Span, (i128, i128)>,
    /// The predicates of the variables in scope (LN-546), by name: checked
    /// after every store into one.
    predicates: HashMap<String, (String, Vec<Expr>)>,
    record_index: HashMap<String, u32>,
    record_decls: HashMap<String, RecordDecl>,
    members: HashMap<String, Value>,
    /// Named text types and their sizes (R95).
    texts: HashMap<String, usize>,
    /// Coverage model and state, when compiling for `lane taste`.
    cov: Option<probes::Cover>,
    /// Record types by name, for the fields a set's order names (R103).
    record_infos: HashMap<String, Rc<RecordInfo>>,
    /// Each static type's number in `ir.type_table`.
    type_ids: HashMap<Type, u32>,
    /// The spans of the indices of the instruction being compiled, for its
    /// bounds checks' proofs.
    index_spans: Vec<Span>,
    /// The statements being lowered, innermost last (their marks).
    stmt_stack: Vec<usize>,
    /// Each routine's parameters' bit-pattern widths, by its name: a
    /// bit-pattern literal argument takes its parameter's width.
    param_bits: HashMap<String, Vec<Option<u8>>>,
    /// Each routine's parameters that hold bytes (`name__byte[]`), by its
    /// name: a text literal argument is passed as its bytes (LN-405).
    param_bytes: HashMap<String, Vec<bool>>,
    /// The bit-pattern width of the result of the routine being compiled.
    result_bits: Option<u8>,
}

/// Lower a checked program to Lane IR.
pub fn lower(program: &Program) -> Ir {
    lower_with(program, None).0
}

/// Lower with coverage probes, for `lane taste`; also gives the
/// coverage model, whose items the probes number. Without its probes, the
/// code is exactly what `lower` gives (`taster::tests`).
pub fn lower_covered(program: &Program) -> (Ir, crate::taster::Model) {
    let (ir, cov) = lower_with(program, Some(probes::Cover::default()));
    (ir, cov.expect("coverage").model)
}

fn lower_with(program: &Program, cov: Option<probes::Cover>) -> (Ir, Option<probes::Cover>) {
    let types = program_types(program);
    let record_infos = types.records;
    let mut c = Compiler {
        ir: Ir {
            code: Vec::new(),
            spans: Vec::new(),
            types: Vec::new(),
            type_table: Vec::new(),
            consts: Vec::new(),
            failures: Vec::new(),
            funcs: Vec::new(),
            func_index: HashMap::new(),
            records: Vec::new(),
            layouts: Vec::new(),
            paths: Vec::new(),
            views: Vec::new(),
            shapes: Vec::new(),
            orders: Vec::new(),
            label_sets: Vec::new(),
            specs: Vec::new(),
            conversions: Vec::new(),
            ranges: Vec::new(),
            holes: Vec::new(),
            hole_plans: Vec::new(),
            globals: 0,
            global_names: Vec::new(),
            cycles: Vec::new(),
            init_entry: 0,
            init_end: 0,
            sites: Vec::new(),
            path_spans: Vec::new(),
            record_types: Vec::new(),
            choices: Vec::new(),
            text_types: Vec::new(),
            stmts: Vec::new(),
            blocks: Vec::new(),
            // `--keep-checks`: no bracket is left unchecked (LN-1129).
            view_proofs: program
                .ranges
                .views
                .iter()
                .filter(|_| !crate::ranges::keep_checks())
                .map(|v| ((v.span, v.bracket), (v.start.clone(), v.length.clone())))
                .collect(),
            omitted: Vec::new(),
            loops: Vec::new(),
            widths: crate::floats::Widths::of(&program.items),
        },
        table: &program.typed,
        proofs: &program.ranges,
        global_slots: HashMap::new(),
        locals: HashMap::new(),
        next_local: 0,
        local_names: Vec::new(),
        contexts: Vec::new(),
        view_copy: None,
        ensures: None,
        proven: program.proven,
        predicates: HashMap::new(),
        calculated: program
            .ranges
            .sections
            .iter()
            .flat_map(|s| &s.vars)
            .filter(|v| v.how == crate::ranges::How::Calculated)
            .filter_map(|v| Some((v.span, v.range?.bounds128()?)))
            .collect(),
        record_index: HashMap::new(),
        record_decls: HashMap::new(),
        members: types.members,
        texts: types.texts,
        cov,
        record_infos: record_infos.clone(),
        type_ids: HashMap::new(),
        index_spans: Vec::new(),
        stmt_stack: Vec::new(),
        param_bits: program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Function(f) => Some((
                    f.name.norm.clone(),
                    f.params
                        .iter()
                        .map(|p| {
                            p.dims
                                .is_empty()
                                .then(|| bits_width(&p.name.norm))
                                .flatten()
                        })
                        .collect(),
                )),
                _ => None,
            })
            .collect(),
        result_bits: None,
        param_bytes: program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Function(f) => Some((
                    f.name.norm.clone(),
                    f.params
                        .iter()
                        .map(|p| p.dims.len() == 1 && names::unit(&p.name.norm) == Some("byte"))
                        .collect(),
                )),
                _ => None,
            })
            .collect(),
    };
    c.type_id(&Type::Void);
    for item in &program.items {
        if let Item::Record(r) = item {
            c.record_index
                .insert(r.name.norm.clone(), c.ir.records.len() as u32);
            c.ir.records.push(record_infos[&r.name.norm].clone());
            c.record_decls.insert(r.name.norm.clone(), r.clone());
        }
    }
    // Function table first, so calls can refer to functions defined later.
    let strided = analysis::strided_params(program);
    for item in &program.items {
        if let Item::Function(f) = item {
            let index = c.ir.funcs.len() as u32;
            c.ir.func_index.insert(f.name.norm.clone(), index);
            c.ir.funcs.push(FuncInfo {
                name: f.name.text.clone(),
                entry: 0,
                end: 0,
                slots: 0,
                params: f.params.len() as u8,
                is_procedure: f.is_procedure,
                gives: f.result.is_some(),
                span: f.name.span,
                locals: Vec::new(),
                fname: f.name.clone(),
                result: f.result.clone(),
                has_contracts: !program.proven && (!f.requires.is_empty() || !f.ensures.is_empty()),
                has_ensures: !program.proven && !f.ensures.is_empty(),
                body: 0,
                strided: strided.get(&f.name.norm).cloned().unwrap_or_default(),
                ty: c.decl_type(&f.name),
                result_range: c.declared_range(&f.result_range, &f.name),
                cycle: None,
            });
        }
    }
    // The cycles of routines that recurse (R5, LN-065), each with its
    // depth: the checker refused a cycle without one (L0619, L0940).
    let cycles = crate::recursion::of_program(program);
    for members in &cycles.cycles {
        let depth = members.iter().find_map(|m| {
            let Some(Item::Function(f)) = program
                .items
                .iter()
                .find(|i| matches!(i, Item::Function(f) if f.name.norm == *m))
            else {
                return None;
            };
            let value_of = |n: &Name| {
                c.table
                    .sym(n)
                    .and_then(|s| s.value)
                    .and_then(|v| v.to_i128())
            };
            let e = f.recursion.as_ref()?;
            crate::check::fold_constant(e, &value_of)
                .and_then(|r| r.ok())
                .and_then(|v| u64::try_from(v).ok())
        });
        let Some(depth) = depth else { continue };
        // Every routine of a cycle states as many measures (L0999).
        let measures = members
            .iter()
            .find_map(|m| {
                program.items.iter().find_map(|i| match i {
                    Item::Function(f) if f.name.norm == *m => Some(f.decreases.len()),
                    _ => None,
                })
            })
            .unwrap_or(1) as u32;
        let id = c.ir.cycles.len() as u32;
        let members: Vec<u32> = members
            .iter()
            .filter_map(|m| c.ir.func_index.get(m).copied())
            .collect();
        for &m in &members {
            c.ir.funcs[m as usize].cycle = Some(id);
            // A failed measure or depth says where it was called from.
            c.ir.funcs[m as usize].has_contracts |= !program.proven;
        }
        c.ir.cycles.push(super::Cycle {
            members,
            depth,
            measures,
        });
    }
    // The types the program declares, as native code lays them out.
    for item in &program.items {
        match item {
            Item::Record(r) => {
                let fields = r
                    .fields
                    .iter()
                    .map(|f| {
                        let dims = f
                            .dims
                            .iter()
                            .map(|d| match &d.kind {
                                ExprKind::Int(s) => s.parse::<u64>().ok(),
                                _ => None,
                            })
                            .collect();
                        (f.name.clone(), dims)
                    })
                    .collect();
                let wide = r
                    .fields
                    .iter()
                    .map(|f| {
                        c.table
                            .sym(&f.name)
                            .and_then(|s| crate::typed::wide_width(&s.ty))
                    })
                    .collect();
                c.ir.record_types.push(super::RecordType {
                    name: r.name.clone(),
                    fields,
                    wide,
                });
            }
            Item::Choice(ch) => c.ir.choices.push((ch.name.clone(), ch.members.clone())),
            Item::TextType(t) => {
                if let ExprKind::Int(s) = &t.size.kind {
                    c.ir.text_types
                        .push((t.name.clone(), s.parse().unwrap_or(1)));
                }
            }
            _ => {}
        }
    }
    // Global initialization code.
    c.ir.init_entry = c.ir.code.len() as u32;
    for item in &program.items {
        if let Item::Decl(d) = item {
            let slot = c.ir.globals;
            c.ir.globals += 1;
            let info = c.decl_info(d);
            c.ir.global_names.push(info);
            let mark = c.stmt_start(d.span, "declaration");
            c.cov_global(d);
            c.decl(d, Slot::Global(slot));
            c.stmt_end(mark);
            c.global_slots.insert(d.name.norm.clone(), slot);
        }
    }
    c.emit(Op::Return, Span::default());
    c.ir.init_end = c.here();
    // Functions.
    for item in &program.items {
        if let Item::Function(f) = item {
            c.function(f);
        }
    }
    c.fill_types();
    c.ir.blocks.sort_unstable();
    (c.ir, c.cov)
}

impl Compiler<'_> {
    fn emit(&mut self, op: Op, span: Span) -> usize {
        if self.cov.is_some() {
            self.cov_site(&op, span);
        }
        let at = self.emit_plain(op, span);
        self.sites(at as u32, span);
        at
    }

    /// The number of a static type in the type table.
    fn type_id(&mut self, t: &Type) -> u32 {
        if let Some(&k) = self.type_ids.get(t) {
            return k;
        }
        let k = self.ir.type_table.len() as u32;
        self.ir.type_table.push(t.clone());
        self.type_ids.insert(t.clone(), k);
        k
    }

    /// Give the last instruction that pushes a value (not a probe) the
    /// static type `t`.
    fn typed(&mut self, t: &Type) {
        let id = self.type_id(t);
        if let Some(at) = (0..self.ir.code.len())
            .rev()
            .find(|&k| !self.ir.code[k].is_probe())
        {
            self.ir.types[at] = id;
        }
    }

    /// The static type a declared name holds, from its symbol.
    fn decl_type(&self, name: &Name) -> Type {
        self.table.sym(name).map_or(Type::Unknown, |s| s.ty.clone())
    }

    /// The start of a statement: its mark, to end with `stmt_end`.
    fn stmt_start(&mut self, span: Span, what: &'static str) -> usize {
        let start = self.here();
        self.ir.stmts.push(StmtMark {
            start,
            end: start,
            span,
            what,
        });
        self.ir.stmts.len() - 1
    }

    fn stmt_end(&mut self, mark: usize) {
        self.ir.stmts[mark].end = self.here();
    }

    /// Record the run-time checks instruction `at` carries, with what the
    /// ranges prove about them (R100).
    fn sites(&mut self, at: u32, span: Span) {
        let op = &self.ir.code[at as usize];
        let index_spans = std::mem::take(&mut self.index_spans);
        // `--keep-checks` (LN-1129): every check is kept, whatever the
        // ranges prove.
        let keep = crate::ranges::keep_checks();
        let proofs = self.proofs;
        let proof = |span: Span, what: Obligation| {
            if keep {
                None
            } else {
                proofs.proof(span, what)
            }
        };
        if let Op::CallBuiltin(Builtin::Process(k), _) = op {
            // `argument(k)` names an argument: `k` is below the count.
            if crate::process::NAMES[*k as usize] == "argument" {
                let decision = match proof(span, Obligation::Argument) {
                    Some(p) => Decision::Omitted(p.to_string()),
                    None => Decision::Kept,
                };
                self.ir.sites.push(Site {
                    at,
                    kind: CheckKind::Index,
                    code: "L1001",
                    decision,
                });
            }
            return;
        }
        let Some(kind) = site_kind(op, &self.ir.paths) else {
            return;
        };
        let proved = |what: Obligation, span: Span| match proof(span, what) {
            Some(p) => Decision::Omitted(p.to_string()),
            None => Decision::Kept,
        };
        let mut add = |kind: CheckKind, code: &'static str, decision: Decision| {
            self.ir.sites.push(Site {
                at,
                kind,
                code,
                decision,
            });
        };
        match (op, kind) {
            (Op::Binary(BinOp::Div(_)), _) => {
                add(
                    CheckKind::Division,
                    "L1002",
                    proved(Obligation::Divisor, span),
                );
                add(CheckKind::Overflow, "L1009", proved(Obligation::Fits, span));
            }
            (_, CheckKind::Division) => add(
                CheckKind::Division,
                "L1002",
                proved(Obligation::Divisor, span),
            ),
            (_, CheckKind::Overflow) => {
                add(CheckKind::Overflow, "L1009", proved(Obligation::Fits, span))
            }
            (_, CheckKind::SquareRoot) => add(
                CheckKind::SquareRoot,
                "L1110",
                proved(Obligation::Root, span),
            ),
            (Op::RangeCheck(id), _) => {
                let decision = match &self.ir.ranges[*id as usize].3 {
                    Some(proof) => Decision::Audited(proof.clone()),
                    None => Decision::Kept,
                };
                add(CheckKind::Range, "L1020", decision)
            }
            (_, CheckKind::Index) if !index_spans.is_empty() => {
                for s in index_spans {
                    add(CheckKind::Index, "L1001", proved(Obligation::Index, s));
                }
            }
            (_, kind) => add(kind, code_of(kind), Decision::Kept),
        }
    }

    /// Give every instruction that pushes a value and has no type yet the
    /// type its operation gives.
    fn fill_types(&mut self) {
        let void = self.type_id(&Type::Void);
        let ends: Vec<(u32, u32, Vec<Type>)> =
            std::iter::once((self.ir.init_entry, self.ir.init_end, Vec::new()))
                .chain(self.ir.funcs.iter().map(|f| {
                    let locals = f.locals.iter().map(|s| s.ty.clone()).collect();
                    (f.entry, f.end, locals)
                }))
                .collect();
        for (start, end, locals) in ends {
            let operands = self.ir.operands(start, end);
            for at in start..end {
                let (_, pushes) = self.ir.effect(at);
                if !pushes || self.ir.types[at as usize] != void {
                    continue;
                }
                let args = &operands[(at - start) as usize];
                let t = self.op_type(at, args, &locals);
                self.ir.types[at as usize] = self.type_id(&t);
            }
        }
    }

    /// The type an instruction gives, for one no expression typed.
    fn op_type(&self, at: u32, args: &[u32], locals: &[Type]) -> Type {
        let arg = |k: usize| {
            args.get(k)
                .map_or(Type::Unknown, |&a| self.ir.ty(a).clone())
        };
        let slot = |s: &Slot| match s {
            Slot::Local(k) => locals.get(*k as usize).cloned().unwrap_or(Type::Unknown),
            Slot::Global(k) => self.ir.global_names[*k as usize].ty.clone(),
        };
        match &self.ir.code[at as usize] {
            Op::Const(k) => value_type(&self.ir.consts[*k as usize]),
            Op::Load(s) => slot(s),
            Op::LoadIndex(s, n) => slot(s).indexed(*n as usize),
            Op::IsNull(_) | Op::EachTest(..) => Type::Flag,
            Op::First | Op::Last => Type::Whole,
            Op::LengthOf(..) | Op::LengthTop(_) | Op::LengthDim(_) => Type::Whole,
            Op::Binary(BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) => {
                Type::Flag
            }
            // A narrower operand meets a wider one in its width (LN-1403).
            Op::Binary(_) if matches!(arg(1), Type::Wide(_)) => match (arg(0), arg(1)) {
                (Type::Wide(a), Type::Wide(b)) => Type::Wide(a.max(b)),
                (_, b) => b,
            },
            Op::Binary(_) | Op::LogicEnd(_) | Op::Negate | Op::Not => arg(0),
            Op::Fit(_) => arg(args.len().saturating_sub(1)),
            // A 256-bit number checked against a 128-bit range comes out
            // in 128 bits (LN-1940), as `typed` types it.
            Op::RangeCheck(id) => {
                use crate::types::Width;
                let (low, high, ..) = &self.ir.ranges[*id as usize];
                let to = Width::of_range(*low, *high).map(|w| w.unwrap_or(Width::MAX));
                let narrow = |t: Type| match (t, to) {
                    (Type::Wide(v), Some(w)) if w < v => Type::Wide(w),
                    // Into 64 bits it is narrowed where it is used, as
                    // before (`codegen`'s range check).
                    (t, _) => t,
                };
                match arg(args.len().saturating_sub(1)) {
                    Type::Nullable(b) => Type::Nullable(Box::new(narrow(*b))),
                    t => narrow(t),
                }
            }
            Op::MakeList(n) => arg(0).array(vec![crate::types::Dim::Fixed(*n as u64)]),
            Op::MakeFill(n) => {
                arg(*n as usize).array(vec![crate::types::Dim::Dynamic; *n as usize])
            }
            Op::FillLike | Op::FitLike => arg(0),
            Op::Transpose(id) => match arg(0) {
                Type::Array(elem, dims) => {
                    let order = &self.ir.orders[*id as usize];
                    Type::Array(elem, order.iter().map(|&k| dims[k as usize]).collect())
                }
                t => t,
            },
            Op::MakeRecord(r, _) => Type::Record(
                self.ir.records[*r as usize]
                    .name
                    .to_ascii_lowercase()
                    .into(),
            ),
            Op::Holes(id) => {
                let n = self.ir.holes[*id as usize].1;
                let dim = n.map_or(crate::types::Dim::Dynamic, |n| {
                    crate::types::Dim::Fixed(n.max(1) as u64)
                });
                Type::Text(dim)
            }
            // A stop gives no value: the program ends there (a map's
            // guard, LN-1524, LN-1550, or `arrays::lower`'s).
            Op::Fail(_) => Type::Void,
            _ => Type::Unknown,
        }
    }
}

/// What a for-each walks: an array as it is, a collection's items (a map's
/// keys) in order (R92).
/// The elements an array of type `t` holds, counting text by its capacity
/// (LN-195), when its sizes are known when compiling: what a copy of a
/// view of it needs (LN-1103).
fn capacity_of(t: &Type) -> Option<u64> {
    match t.present() {
        Type::Text(crate::types::Dim::Fixed(n)) => Some(*n),
        Type::Array(e, dims) => {
            let mut n: u64 = 1;
            for d in dims {
                match d {
                    crate::types::Dim::Fixed(k) => n = n.checked_mul(*k)?,
                    crate::types::Dim::Dynamic => return None,
                }
            }
            match e.present() {
                Type::Array(..) | Type::Text(_) => n.checked_mul(capacity_of(e)?),
                _ => Some(n),
            }
        }
        _ => None,
    }
}

fn items_type(t: &Type) -> Type {
    match t.present() {
        Type::Collection(c) => {
            Type::Array(Box::new(c.item.clone()), vec![crate::types::Dim::Dynamic])
        }
        t => t.clone(),
    }
}

/// The static type of a constant.
fn value_type(v: &Value) -> Type {
    match v {
        Value::Int(_) => Type::Whole,
        Value::Wide(_) => Type::Wide(crate::types::Width::W128),
        Value::Huge(h) => crate::typed::whole_type(**h),
        Value::Float(_) => Type::Float,
        Value::Bool(_) => Type::Flag,
        Value::Char(_) => Type::Character,
        Value::Bits { width, .. } => Type::Bits(*width),
        Value::Null => Type::Null,
        Value::Array(items) if items.is_text() => {
            Type::Text(crate::types::Dim::Fixed(items.len() as u64))
        }
        // The bytes of a text literal passed as bytes (LN-405).
        Value::Array(items) => Type::Array(
            Box::new(items.first().map_or(Type::Character, value_type)),
            vec![crate::types::Dim::Fixed(items.len() as u64)],
        ),
        _ => Type::Unknown,
    }
}

/// The error code of an inserted check of this kind.
fn code_of(kind: CheckKind) -> &'static str {
    match kind {
        CheckKind::Index => "L1001",
        CheckKind::Division => "L1002",
        CheckKind::Overflow => "L1009",
        CheckKind::Shift => "L1015",
        CheckKind::Range => "L1020",
        CheckKind::Contract => "L1013",
        CheckKind::Length => "L1011",
        CheckKind::BitsRange => "L1017",
        CheckKind::FullCollection => "L1018",
        CheckKind::CharacterCode => "L1019",
        CheckKind::File => "L1008",
        CheckKind::SquareRoot => "L1110",
    }
}

/// The inserted check an instruction carries (certification.md 4.1).
pub(super) fn site_kind(op: &Op, paths: &[Vec<PStep>]) -> Option<CheckKind> {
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
        Op::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul)
        | Op::Negate
        | Op::Convert(_)
        | Op::ProductConvert(_) => CheckKind::Overflow,
        Op::Binary(BinOp::Div(_) | BinOp::Rem | BinOp::Mod) => CheckKind::Division,
        Op::Binary(
            BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight,
        ) => CheckKind::Shift,
        Op::RangeCheck(_) => CheckKind::Range,
        Op::Check(_) | Op::RecursionEnter(..) => CheckKind::Contract,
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
            Builtin::AbsoluteValue | Builtin::ToWhole(_) | Builtin::FloatToFixed(_) => {
                CheckKind::Overflow
            }
            Builtin::SquareRoot => CheckKind::SquareRoot,
            Builtin::ReadFile | Builtin::FileLength => CheckKind::File,
            _ => return None,
        },
        _ => return None,
    })
}

impl Compiler<'_> {
    fn here(&self) -> u32 {
        self.ir.code.len() as u32
    }

    fn patch(&mut self, at: usize, target: u32) {
        match &mut self.ir.code[at] {
            Op::Jump(t)
            | Op::JumpIfFalse(t)
            | Op::JumpIfTrue(t)
            | Op::LogicStart(_, t)
            | Op::CounterReset(_, t)
            | Op::OnTest(_, _, t) => *t = target,
            _ => unreachable!("patching a non-jump"),
        }
    }

    /// Push `e`; a bit-pattern literal going where `width` bits are held
    /// (a parameter, a variable, a result) takes that width, as a
    /// declaration sizes it, so every engine holds it at that width.
    fn expr_sized(&mut self, e: &Expr, width: Option<u8>) {
        if let (ExprKind::Bits(v), Some(w)) = (&e.kind, width) {
            let literal = Value::Bits {
                value: *v,
                width: 0,
            };
            if let Ok(sized) = crate::value::size_bits(literal, w, e.span) {
                self.constant(sized, e.span);
                return;
            }
        }
        self.expr(e);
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

    /// A new local slot for the symbol `name` declares.
    fn declare_local(&mut self, name: &Name) -> u32 {
        let info = self.slot_info(name);
        let slot = self.new_slot(info);
        self.bind_local(name, slot);
        slot
    }

    /// A new local slot the lowering makes for itself.
    fn new_local(&mut self, name: &str, ty: Type) -> u32 {
        self.new_slot(SlotInfo::internal(name, ty))
    }

    fn new_slot(&mut self, info: SlotInfo) -> u32 {
        let slot = self.next_local;
        self.next_local += 1;
        self.local_names.push(info);
        slot
    }

    /// What a declared name's slot is: its name and static type.
    fn slot_info(&self, name: &Name) -> SlotInfo {
        let sym = self.table.sym(name);
        SlotInfo {
            name: name.clone(),
            ty: self.decl_type(name),
            dims: Vec::new(),
            dim_spans: Vec::new(),
            no_value: false,
            konst: sym.and_then(|s| s.value).and_then(|v| v.to_i128()),
            order: None,
            range: None,
        }
    }

    /// A whole number's range as numbers: its declared bounds folded, or
    /// the range the ranges calculated for `range ?` (5.2).
    fn declared_range(&self, range: &Option<RangeSpec>, name: &Name) -> Option<(i128, i128)> {
        let value_of = |n: &Name| {
            self.table
                .sym(n)
                .and_then(|s| s.value)
                .and_then(|v| v.to_i128())
        };
        let fold = |e: &Expr| crate::check::fold_constant(e, &value_of).and_then(|r| r.ok());
        match range {
            Some(RangeSpec::Bounds { low, high, .. }) => Some((fold(low)?, fold(high)?)),
            Some(RangeSpec::Calculated { .. }) => self.calculated.get(&name.span).copied(),
            None => None,
        }
    }

    /// A declaration's slot: its sizes folded when constant (R72).
    fn decl_info(&self, d: &Decl) -> SlotInfo {
        let value_of = |n: &Name| {
            self.table
                .sym(n)
                .and_then(|s| s.value)
                .and_then(|v| v.to_i128())
        };
        let fold = |e: &Expr| crate::check::fold_constant(e, &value_of).and_then(|r| r.ok());
        SlotInfo {
            dims: d.dims.iter().map(fold).collect(),
            dim_spans: d.dims.iter().map(|e| e.span).collect(),
            no_value: d.no_value,
            konst: match (&d.init, d.is_const) {
                (Some(Init::Expr(e)), true) => fold(e),
                _ => None,
            },
            order: d.order.clone(),
            range: self.declared_range(&d.range, &d.name),
            ..self.slot_info(&d.name)
        }
    }

    fn bind_local(&mut self, name: &Name, slot: u32) {
        if let Some(s) = self.table.symbol_of(name) {
            self.locals.insert(s, slot);
        }
    }

    /// The slot of the value `name` refers to, by its symbol.
    fn resolve(&self, name: &Name) -> Slot {
        if let Some(&s) = self.table.symbol_of(name).and_then(|s| self.locals.get(&s)) {
            return Slot::Local(s);
        }
        // The checker has already verified that every name is declared.
        Slot::Global(*self.global_slots.get(&name.norm).expect("checked name"))
    }

    fn function(&mut self, f: &Function) {
        let index = self.ir.func_index[&f.name.norm] as usize;
        self.ir.funcs[index].entry = self.here();
        self.cov_entry(f);
        self.locals.clear();
        self.next_local = 0;
        self.local_names.clear();
        for p in &f.params {
            let value_of = |n: &Name| {
                self.table
                    .sym(n)
                    .and_then(|s| s.value)
                    .and_then(|v| v.to_i128())
            };
            let dims = p
                .dims
                .iter()
                .map(|d| {
                    d.as_ref().and_then(|e| {
                        crate::check::fold_constant(e, &value_of).and_then(|r| r.ok())
                    })
                })
                .collect();
            let info = SlotInfo {
                dims,
                order: p.order.clone(),
                range: self.declared_range(&p.range, &p.name),
                ..self.slot_info(&p.name)
            };
            let slot = self.new_slot(info);
            self.bind_local(&p.name, slot);
        }
        // A single character passed as text is a text of one (R21).
        for (k, p) in f.params.iter().enumerate() {
            if collections::is_text_param(&p.name.norm, p.dims.len()) {
                self.emit(
                    Op::CharAsText(k as u32, names::unit(&p.name.norm) == Some("text")),
                    p.name.span,
                );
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
        // Preconditions, checked on entry by a development build; a proven
        // build proves each at every call instead (LN-150).
        self.cov_quiet(true);
        let proven = self.proven;
        for c in f.requires.iter().filter(|_| !proven) {
            self.expr(c);
            let msg = match &f.generated {
                Some(said) => said.clone(),
                None => format!("precondition of `{}` failed at the call", f.name.text),
            };
            let id = self.failure("L1013", msg, true);
            self.emit(Op::Check(id), c.span);
        }
        self.cov_quiet(false);
        // Postconditions see the result under its own name.
        self.ensures = if f.ensures.is_empty() || self.proven {
            None
        } else {
            let slot = f.result.as_ref().map(|r| self.declare_local(r));
            Some((slot, f.ensures.clone(), f.name.text.clone()))
        };
        self.ir.funcs[index].body = self.here();
        self.recursion_entry(f, index);
        self.result_bits = f.result.as_ref().and(bits_width(&f.name.norm));
        self.block(&f.body);
        self.result_bits = None;
        let id = self.failure(
            "L0504",
            format!("`{}` ended without `return`", f.name.text),
            false,
        );
        // Every path through the body ends in `return` (the checker,
        // L0504): the stop for "ended without `return`" can never run.
        if crate::check::terminates(&f.body) {
            let at = self.here();
            self.omit(
                at,
                "L0504 end of function",
                f.body.close,
                "every path ends in `return` (checked, L0504): no stop after the body".into(),
            );
        }
        self.emit(Op::FallOff(id), f.body.close);
        self.ir.funcs[index].slots = self.next_local;
        self.ir.funcs[index].end = self.here();
        self.ir.funcs[index].locals = std::mem::take(&mut self.local_names);
        self.ensures = None;
    }

    /// A recursive routine's entry, as a development build checks it (R5,
    /// LN-065): its measure at least 0, smaller than its caller's when a
    /// routine of its cycle called it, and the cycle's depth not yet used
    /// up (L1040, L1041). One statement, the first of the body; a proven
    /// build proves these instead (the ranges, L0917).
    fn recursion_entry(&mut self, f: &Function, index: usize) {
        let (Some(cycle), Some(measure), false) =
            (self.ir.funcs[index].cycle, f.decreases.first(), self.proven)
        else {
            return;
        };
        let depth = self.ir.cycles[cycle as usize].depth;
        let name = &f.name.text;
        let first = self.failure(
            "L1040",
            format!("the measure of `{name}` is below 0 as it is called"),
            true,
        );
        let smaller = if f.decreases.len() > 1 {
            "the measures of `{name}` aren't smaller in order than its caller's (the first smaller, or equal and the next smaller, and so on), which is in the same cycle"
        } else {
            "the measure of `{name}` isn't smaller than its caller's, which is in the same cycle"
        };
        self.failure("L1040", smaller.replace("{name}", name), true);
        self.failure(
            "L1041",
            format!(
                "`{name}` recurses deeper than its stated depth, {depth} calls below the first"
            ),
            true,
        );
        self.cov_quiet(true);
        let span = f.recursion.as_ref().map_or(measure.span, |e| e.span);
        let mark = self.stmt_start(span, "proof line");
        // Each measure, in order (LN-773).
        for m in &f.decreases {
            self.expr(m);
        }
        self.emit(Op::RecursionEnter(cycle, first), measure.span);
        self.stmt_end(mark);
        self.cov_quiet(false);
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
        self.cov_quiet(true);
        for c in &ensures {
            self.expr(c);
            let id = self.failure("L1014", format!("postcondition of `{fname}` failed"), true);
            self.emit(Op::Check(id), c.span);
        }
        self.cov_quiet(false);
        if let (true, Some(slot)) = (has_value, slot) {
            self.emit(Op::Load(Slot::Local(slot)), span);
        }
    }

    fn block(&mut self, b: &Block) {
        let start = self.here();
        self.loop_proofs(b);
        let mut declared = Vec::new();
        for (k, s) in b.stmts.iter().enumerate() {
            if let StmtKind::Decl(d) = &s.kind {
                self.view_copy = match (d.holds_view, &d.init) {
                    // A local the shape of a parameter (LN-058) is written,
                    // so it is always a copy, in its stated room.
                    (true, Some(Init::Expr(_))) if d.copy_room.is_some() => Some(d.copy_room),
                    (true, Some(Init::Expr(e))) => Some(self.view_copy(e, &b.stmts[k + 1..])),
                    _ => None,
                };
                let preds: Vec<Expr> = b.predicates_of(d).map(|p| p.expr.clone()).collect();
                if !preds.is_empty() && !self.proven {
                    self.predicates
                        .insert(d.name.norm.clone(), (d.name.text.clone(), preds));
                    declared.push(d.name.norm.clone());
                }
            }
            self.stmt(s);
        }
        for n in declared {
            self.predicates.remove(&n);
        }
        let owner = self.stmt_stack.last().map_or(u32::MAX, |&k| k as u32);
        self.ir.blocks.push((start, self.here(), owner));
    }

    /// A loop's proof lines, first in its block (LN-206), as a development
    /// build checks them each time the block starts: the invariant holds
    /// (L1023), and the measure is at least 0 (L1024) and is kept for the
    /// `restart`s to compare with.
    fn loop_proofs(&mut self, b: &Block) {
        if self.proven {
            return;
        }
        let context = self
            .contexts
            .last()
            .map(|l| l.name.clone())
            .unwrap_or_default();
        self.cov_quiet(true);
        for p in b.loop_proofs() {
            let slot = self
                .contexts
                .last()
                .and_then(|l| l.measure.as_ref())
                .map(|m| m.1);
            // Each line is a statement of its own, so every engine runs it.
            let mark = self.stmt_start(p.span, "proof line");
            match (p.kind, slot) {
                (ProofKind::Invariant, _) => {
                    self.expr(&p.expr);
                    let id = self.failure(
                        "L1023",
                        format!("the loop invariant of `{context}` failed"),
                        false,
                    );
                    self.emit(Op::Check(id), p.expr.span);
                }
                (ProofKind::Decreases, None) => {}
                (ProofKind::Decreases, Some(slot)) => {
                    self.expr(&p.expr);
                    self.emit(Op::Set(Slot::Local(slot)), p.expr.span);
                    self.emit(Op::Load(Slot::Local(slot)), p.expr.span);
                    self.constant(Value::Int(0), p.expr.span);
                    self.emit(Op::Binary(BinOp::Ge), p.expr.span);
                    let id = self.failure(
                        "L1024",
                        format!("the measure of `{context}` is below 0 as its pass starts"),
                        false,
                    );
                    self.emit(Op::Check(id), p.expr.span);
                }
            }
            self.stmt_end(mark);
        }
        self.cov_quiet(false);
    }

    /// At a `restart` of a loop with a measure: the measure is smaller
    /// than when the pass started (LN-012, L1024). A measure that reads
    /// `.restarts()` of the loop is the next pass's, so the counter steps
    /// first (LN-1102); then `restart` jumps past its own step, to the
    /// instruction this gives.
    fn measure_check(&mut self, target: &Name, span: Span) -> Option<u32> {
        let (e, slot, restart, counter) = self
            .contexts
            .iter()
            .rev()
            .find(|l| l.name == target.norm)
            .and_then(|l| l.measure.clone().map(|(e, s)| (e, s, l.restart, l.counter)))?;
        let mut top = None;
        if counter != u32::MAX && analysis::expr_uses_restarts(&e, &target.norm) {
            self.emit_plain(Op::CounterStep(counter), span);
            top = Some(restart + 1);
        }
        self.cov_quiet(true);
        self.expr(&e);
        self.emit(Op::Load(Slot::Local(slot)), span);
        self.emit(Op::Binary(BinOp::Lt), span);
        let id = self.failure(
            "L1024",
            format!(
                "the measure of `{}` isn't smaller at this `restart` than when the pass started",
                target.text
            ),
            false,
        );
        self.emit(Op::Check(id), e.span);
        self.cov_quiet(false);
        top
    }

    /// After a store into a variable with a predicate (LN-546): each holds
    /// (L1025).
    fn predicate_checks(&mut self, name: &Name, span: Span) {
        let Some((text, preds)) = self.predicates.get(&name.norm).cloned() else {
            return;
        };
        self.cov_quiet(true);
        for p in &preds {
            self.expr(p);
            let id = self.failure(
                "L1025",
                format!("the predicate of `{text}` failed after a store"),
                false,
            );
            self.emit(Op::Check(id), span);
        }
        self.cov_quiet(false);
    }

    /// A context's restart counter and its `restart` path: (where
    /// `restart` jumps, the counter's local slot). A context with no
    /// counter (`used` false) restarts by checking its arms again (R100).
    fn counter(&mut self, name: &Name, used: bool, span: Span) -> (u32, u32) {
        if !used {
            let top = self.here();
            self.omit(
                top,
                "restart counter",
                name.span,
                format!("`{}.restarts()` is never read", name.text),
            );
            return (top, u32::MAX);
        }
        let counter = self.new_local(&format!("{}.restarts()", name.text), Type::Whole);
        let reset = self.emit_plain(Op::CounterReset(counter, 0), span);
        let restart = self.here();
        self.emit_plain(Op::CounterStep(counter), span);
        let top = self.here();
        self.patch(reset, top);
        (restart, counter)
    }

    /// Record code left out before instruction `at` (R100).
    fn omit(&mut self, at: u32, what: &'static str, span: Span, reason: String) {
        self.ir.omitted.push(super::Omission {
            at,
            what,
            span,
            reason,
        });
    }

    /// Whether a for-each's body may change the array or collection it
    /// walks, so the walk must see a copy taken first: it assigns the
    /// variable (an array) or mentions it (a collection), or the variable
    /// is module-level and the body calls a procedure. Parameters and
    /// for-each items are never changed; a call's result is a copy.
    fn body_changes(&self, array: &Expr, body: Option<&Block>) -> bool {
        let (Some(base), Some(body)) = (analysis::root(array), body) else {
            return false;
        };
        let Some(sym) = self.table.sym(base) else {
            return false;
        };
        if matches!(sym.kind, SymKind::Param | SymKind::Item) {
            return false;
        }
        let is_coll = matches!(self.table.ty(array).present(), Type::Collection(_));
        let touches = if is_coll {
            analysis::stmts_mention(&body.stmts, &base.norm)
        } else {
            analysis::assigns(&body.stmts, &base.norm)
        };
        let procedure = |norm: &str| {
            self.table.global(norm).is_some_and(|s| {
                matches!(
                    self.table.symbol(s).kind,
                    SymKind::Function { procedure: true }
                )
            })
        };
        touches || (sym.global && analysis::calls_procedure(&body.stmts, &procedure))
    }

    /// Whether a constant holding the view `view` (LN-1103) needs a copy:
    /// the rest of its block, `rest`, may write the array it views (it
    /// assigns the variable, or the variable is module-level and the rest
    /// calls a procedure), as for a for-each's array. Then the copy holds
    /// as many elements as what is viewed (the variable's, when that size
    /// isn't known here). Parameters, constants and for-each items are
    /// never written, and a call's result is the view's own.
    fn view_copy(&self, view: &Expr, rest: &[Stmt]) -> Option<u64> {
        let base = analysis::root(view)?;
        let sym = self.table.sym(base)?;
        if matches!(sym.kind, SymKind::Param | SymKind::Item | SymKind::Constant) {
            return None;
        }
        let procedure = |norm: &str| {
            self.table.global(norm).is_some_and(|s| {
                matches!(
                    self.table.symbol(s).kind,
                    SymKind::Function { procedure: true }
                )
            })
        };
        let writes = analysis::assigns(rest, &base.norm)
            || (sym.global && analysis::calls_procedure(rest, &procedure));
        if !writes {
            return None;
        }
        let viewed = match &view.kind {
            ExprKind::View { base: v, .. } => capacity_of(self.table.ty(v)),
            _ => None,
        };
        Some(viewed.or_else(|| capacity_of(&sym.ty)).unwrap_or(u64::MAX))
    }

    /// The collection a value name holds, with a set's order (R103),
    /// numbered for `MakeCollection`.
    fn spec(&mut self, norm: &str, order: &Option<OrderSpec>) -> Option<u32> {
        let spec = collections::spec_with_order(norm, order, &self.texts, &self.record_infos)?;
        self.ir.specs.push(spec);
        Some((self.ir.specs.len() - 1) as u32)
    }

    /// Text stored where text is held (LN-232): the store checks that it
    /// fits the capacity, unless the stored text's own capacity is no
    /// larger, which its type proves. A proven build lists the check
    /// kept (L0853).
    fn text_fit_site(&mut self, at: u32, target: &Expr, value: &Expr) {
        let Type::Text(dest) = self.table.ty(target).present().clone() else {
            return;
        };
        let decision = match (dest, self.table.ty(value).present()) {
            // `--keep-checks` (LN-1129) keeps every check.
            _ if crate::ranges::keep_checks() => Decision::Kept,
            (Dim::Fixed(d), Type::Text(Dim::Fixed(v))) if *v <= d => Decision::Omitted(format!(
                "the text stored holds at most {v} characters, and `{}` holds {d}",
                crate::units::show(target)
            )),
            (Dim::Fixed(_), Type::Character) => {
                Decision::Omitted("a character is a text of one".to_string())
            }
            _ => Decision::Kept,
        };
        self.ir.sites.push(Site {
            at,
            kind: CheckKind::Length,
            code: "L1011",
            decision,
        });
    }

    /// `base.capacity()` (`used` false) or `base.used()`.
    fn length(&mut self, base: &Expr, used: bool, span: Span) {
        match &base.kind {
            ExprKind::Name(n) => {
                let slot = self.resolve(n);
                self.emit(Op::LengthOf(slot, 0, used), span);
            }
            ExprKind::Index { base: arr, indices } => {
                for i in indices {
                    self.expr(i);
                }
                let slot = self.resolve(arr);
                self.emit_indexed(Op::LengthOf(slot, indices.len() as u8, used), base, span);
            }
            _ => {
                self.expr(base);
                self.emit(Op::LengthTop(used), span);
            }
        }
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
        // A constant holding a view (LN-1103): the view, made and checked
        // once, then copied or read in place.
        if let (Some(copy), Some(Init::Expr(e)), Slot::Local(_)) =
            (self.view_copy.take(), &d.init, slot)
        {
            self.expr(e);
            self.emit(Op::DeclareView(slot, copy), d.span);
            return;
        }
        if let Some(spec) = self.spec(&d.name.norm, &d.order) {
            self.collection_value(spec, &d.dims, d.value(), d.span);
            let ty = self.decl_type(&d.name);
            self.typed(&ty);
            let info = DeclInfo {
                sizes: 0,
                as_text: false,
                bits: None,
                text: None,
            };
            self.emit(Op::Declare(slot, info), d.span);
            return;
        }
        let mut info = DeclInfo {
            sizes: 0,
            as_text: false,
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
                    // Declared text takes its capacity from the size
                    // (LN-195); any other array has exactly its size.
                    info.as_text = d.dims.len() == 1 && names::is_text_unit(&d.name.norm);
                }
                self.expr(e);
            }
        }
        self.emit(Op::Declare(slot, info), d.span);
    }

    /// Push the starting value of record field `norm` (with array sizes
    /// `dims`), fitted as a declaration would be.
    fn field_value(&mut self, norm: &str, dims: &[Expr], init: &Init, span: Span) {
        // A collection, an outcome's payload (LN-1105): copied into one of
        // the payload's own capacity, as a declaration copies one.
        if let Some(spec) = self.spec(norm, &None) {
            self.collection_value(spec, dims, init, span);
            return;
        }
        let mut info = DeclInfo {
            sizes: 0,
            as_text: false,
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
                    info.as_text = dims.len() == 1 && names::is_text_unit(norm);
                }
                self.expr(e);
            }
        }
        self.emit(Op::Fit(info), span);
    }

    /// The spans of the indices `path_parts` compiles for `e`, in order:
    /// where the ranges' proofs of their bounds checks are (R100).
    fn path_index_spans(&self, e: &Expr, out: &mut Vec<Span>) {
        match &e.kind {
            ExprKind::Index { indices, .. } => out.extend(indices.iter().map(|i| i.span)),
            ExprKind::Field { base, .. } => self.path_index_spans(base, out),
            ExprKind::Element { base, indices } => {
                self.path_index_spans(base, out);
                out.extend(indices.iter().map(|i| i.span));
            }
            _ => {}
        }
    }

    /// Emit an instruction that indexes along the path of `e` (or `e`'s
    /// own indices), recording each index's bounds-check decision.
    fn emit_indexed(&mut self, op: Op, e: &Expr, span: Span) -> usize {
        let mut spans = Vec::new();
        self.path_index_spans(e, &mut spans);
        self.index_spans = spans;
        let at = self.emit(op, span);
        self.index_spans.clear();
        at
    }

    /// Compile the indices of a path expression (`a[i].b.c[j]`) from the
    /// root outward, recording its steps. Returns the variable it starts
    /// from, or `None` after pushing the computed value it starts from.
    fn path_parts(&mut self, e: &Expr, steps: &mut Vec<(PStep, Span)>) -> Option<Slot> {
        match &e.kind {
            ExprKind::Name(n) if !self.members.contains_key(&n.norm) => Some(self.resolve(n)),
            ExprKind::Index { base, indices } => {
                for i in indices {
                    self.expr(i);
                }
                steps.push((PStep::Index(indices.len()), e.span));
                Some(self.resolve(base))
            }
            ExprKind::Field { base, field } => {
                let root = self.path_parts(base, steps);
                // The field's position in its record, from its symbol.
                let at = match self.table.sym(field).map(|s| &s.kind) {
                    Some(SymKind::Field { position }) => Some(*position),
                    _ => None,
                };
                steps.push((PStep::Field(field.norm.clone(), at), e.span));
                root
            }
            ExprKind::Element { base, indices } => {
                let root = self.path_parts(base, steps);
                for i in indices {
                    self.expr(i);
                }
                steps.push((PStep::Index(indices.len()), e.span));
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
        self.emit_indexed(Op::ViewStore(slot, id, shape), base, target.span);
    }

    fn add_path(&mut self, steps: Vec<(PStep, Span)>) -> u32 {
        let (steps, spans) = steps.into_iter().unzip();
        self.ir.path_spans.push(spans);
        self.ir.paths.push(steps);
        (self.ir.paths.len() - 1) as u32
    }

    /// Push the value `grid := { all := 0 };` or `row := { a, b, };` stores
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
    /// Each item is fitted to the sizes below its level, as a declaration
    /// does: every row must have its length (a named text's are fitted
    /// by the declaration, R95).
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
                        as_text: false,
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
        let what = match &s.kind {
            StmtKind::Decl(_) => "declaration",
            StmtKind::Assign { .. } | StmtKind::AssignList { .. } => "assignment",
            StmtKind::Call(_) | StmtKind::Discard(_) => "call",
            StmtKind::Return { .. } => "return",
            StmtKind::Leave { .. } => "leave",
            StmtKind::Restart { .. } => "restart",
            StmtKind::Context { .. } | StmtKind::On { .. } => "start",
        };
        let mark = self.stmt_start(s.span, what);
        self.stmt_stack.push(mark);
        self.stmt_kind(s);
        // A variable's predicate holds after every store into it (LN-546).
        match &s.kind {
            StmtKind::Decl(d) if d.init.is_some() && !d.no_value => {
                self.predicate_checks(&d.name, s.span);
            }
            StmtKind::Assign { target, .. } | StmtKind::AssignList { target, .. } => {
                if let Some(root) = analysis::root(target) {
                    let root = root.clone();
                    self.predicate_checks(&root, s.span);
                }
            }
            _ => {}
        }
        self.stmt_stack.pop();
        self.stmt_end(mark);
    }

    fn stmt_kind(&mut self, s: &Stmt) {
        self.cov_statement(s);
        match &s.kind {
            StmtKind::Decl(d) => {
                // The initializer is compiled before the name exists.
                let info = self.decl_info(d);
                let slot = self.new_slot(info);
                self.decl(d, Slot::Local(slot));
                self.bind_local(&d.name, slot);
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
                let slot = self.resolve(x);
                self.emit(Op::MethodInPlace(slot, m, args.len() as u8), value.span);
            }
            StmtKind::Assign { target, value } => {
                match &target.kind {
                    ExprKind::Index { base, indices } if self.is_collection(&base.norm) => {
                        // `m[key] := value;` (R92): the value, then the key.
                        self.expr(value);
                        self.expr(&indices[0]);
                        let slot = self.resolve(base);
                        self.emit(Op::MapStore(slot), target.span);
                    }
                    ExprKind::Name(n) => {
                        self.expr_sized(value, bits_width(&n.norm));
                        let slot = self.resolve(n);
                        let at = self.emit(Op::Store(slot), target.span);
                        self.text_fit_site(at as u32, target, value);
                    }
                    ExprKind::View { .. } => {
                        self.expr(value);
                        self.view_store(target);
                    }
                    ExprKind::Index { base, indices } => {
                        for i in indices {
                            self.expr(i);
                        }
                        self.expr_sized(value, bits_width(&base.norm));
                        let slot = self.resolve(base);
                        self.emit_indexed(
                            Op::StoreIndex(slot, indices.len() as u8),
                            target,
                            target.span,
                        );
                    }
                    _ => {
                        // A field or an element of a field: the value, then
                        // the path's indices. A nullable text field that
                        // holds null keeps its capacity in its type, so the
                        // text is fitted to it first (LN-205).
                        match self.table.ty(target) {
                            Type::Nullable(t) if matches!(**t, Type::Text(Dim::Fixed(_))) => {
                                let Type::Text(Dim::Fixed(c)) = **t else {
                                    unreachable!()
                                };
                                self.constant(Value::Int(c as i64), value.span);
                                self.expr(value);
                                let info = DeclInfo {
                                    sizes: 1,
                                    as_text: true,
                                    bits: None,
                                    text: None,
                                };
                                self.emit(Op::Fit(info), value.span);
                            }
                            _ => self.expr(value),
                        }
                        let mut steps = Vec::new();
                        let slot = self
                            .path_parts(target, &mut steps)
                            .expect("checked assignment target");
                        let id = self.add_path(steps);
                        self.emit_indexed(Op::StorePath(slot, id), target, target.span);
                    }
                }
            }
            StmtKind::AssignList { target, init } => match &target.kind {
                ExprKind::Name(n) => {
                    self.list_value(target, init, s.span);
                    let slot = self.resolve(n);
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
                    let slot = self.resolve(base);
                    self.emit_indexed(
                        Op::StoreIndex(slot, indices.len() as u8),
                        target,
                        target.span,
                    );
                }
                _ => {
                    // An array field: the value, then the path's indices.
                    self.list_value(target, init, s.span);
                    let mut steps = Vec::new();
                    let slot = self
                        .path_parts(target, &mut steps)
                        .expect("checked assignment target");
                    let id = self.add_path(steps);
                    self.emit_indexed(Op::StorePath(slot, id), target, target.span);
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
                // Layout (R81):
                //     [counter := 0; jump top; restart: counter + 1;] top:
                //     temp := value
                //     each branch but the last: if a label matches, jump to
                //       its body, else to the next branch;
                //     body: ... (jump end, unless it never reaches its end)
                //   end:
                // Every case has exactly one branch (the checker, L0811),
                // so the last is taken without a compare, and nothing
                // follows the branches (R100).
                let used = branches
                    .iter()
                    .any(|b| analysis::block_uses_restarts(&b.body, &name.norm));
                let restart = self.counter(name, used, s.span);
                self.contexts.push(ContextLabel {
                    name: name.norm.clone(),
                    restart: restart.0,
                    counter: restart.1,
                    leaves: Vec::new(),
                    measure: None,
                });
                // A nullable choice known present whose branches name
                // members is dispatched on its member (LN-980): the
                // temporary's type says which (native code reads the
                // member, not the presence byte).
                let ty = match self.table.ty(value).clone() {
                    Type::Nullable(inner) if crate::check::on_members(branches) => *inner,
                    ty => ty,
                };
                self.expr(value);
                let temp = self.new_local(&format!("{} value", name.text), ty);
                self.emit(Op::OnValue(temp), value.span);
                let bp = self.cov_on(s, name, branches);
                let mut to_end = Vec::new();
                let last = branches.len().saturating_sub(1);
                for (k, b) in branches.iter().enumerate() {
                    self.ir.label_sets.push(b.labels.clone());
                    let set = (self.ir.label_sets.len() - 1) as u32;
                    let mut skip = None;
                    if k < last {
                        let mut tests = Vec::new();
                        for l in &b.labels {
                            self.ir.label_sets.push(vec![l.clone()]);
                            let one = (self.ir.label_sets.len() - 1) as u32;
                            tests.push(self.emit(Op::OnTest(temp, one, 0), value.span));
                        }
                        skip = Some(self.emit(Op::Jump(0), value.span));
                        let body = self.here();
                        for at in tests {
                            self.patch(at, body);
                        }
                    }
                    self.cov_on_branch(bp, k, set, temp, value.span);
                    self.block(&b.body);
                    if k < last && !crate::check::terminates(&b.body) {
                        to_end.push(self.emit(Op::Jump(0), b.body.close));
                    }
                    if let Some(at) = skip {
                        let next = self.here();
                        self.patch(at, next);
                    }
                }
                let end = self.here();
                let compares = branches.last().map_or(0, |b| b.labels.len());
                self.omit(
                    end,
                    "L1005 `on`",
                    value.span,
                    format!(
                        "every case has a branch (L0811): the last branch is taken without a \
                         compare, and there is no stop after the branches ({compares} compare(s) \
                         left out)"
                    ),
                );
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
                        self.expr_sized(e, self.result_bits);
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
                let measured = !is_leave
                    && self
                        .contexts
                        .iter()
                        .rev()
                        .find(|l| l.name == target.norm)
                        .is_some_and(|l| l.measure.is_some());
                let (at, stepped) = match (cond, measured) {
                    (Some(_), false) => (self.emit(Op::JumpIfTrue(0), s.span), None),
                    (None, false) => (self.emit(Op::Jump(0), s.span), None),
                    // A loop with a measure checks it before restarting.
                    (Some(_), true) => {
                        let skip = self.emit(Op::JumpIfFalse(0), s.span);
                        let stepped = self.measure_check(target, s.span);
                        let at = self.emit(Op::Jump(0), s.span);
                        let next = self.here();
                        self.patch(skip, next);
                        (at, stepped)
                    }
                    (None, true) => {
                        let stepped = self.measure_check(target, s.span);
                        (self.emit(Op::Jump(0), s.span), stepped)
                    }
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
                    let restart = stepped.unwrap_or(label.restart);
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
                //     [items := array;] [counter := 0; jump top;
                //   restart: counter + 1;] top:
                //     arms: if not cond, jump next; body (jump end); next: ...
                //     or a for-each: if no item at counter, jump end;
                //       item := items[counter]; body
                //   end:
                // A for-each walks by its counter; any other context has
                // one only if `.restarts()` is read (R100): `restart` just
                // checks the arms again.
                let array = each.as_ref().map(|fe| {
                    let ty = items_type(self.table.ty(&fe.array));
                    let changes = self.body_changes(&fe.array, default.as_ref());
                    self.expr(&fe.array);
                    let slot = self.new_local(&format!("{} items", name.text), ty);
                    // A collection's items, in order (R92).
                    self.emit(Op::EachStart(slot, changes), fe.array.span);
                    slot
                });
                let used = each.is_some()
                    || arms.iter().any(|a| {
                        analysis::expr_uses_restarts(&a.cond, &name.norm)
                            || analysis::block_uses_restarts(&a.body, &name.norm)
                    })
                    || default
                        .as_ref()
                        .is_some_and(|d| analysis::block_uses_restarts(d, &name.norm));
                let (restart, counter) = self.counter(name, used, s.span);
                let top = self.here();
                // A loop's measure (LN-012): its value at the start of each
                // pass, kept for the `restart`s.
                let measure = arms
                    .iter()
                    .map(|a| &a.body)
                    .chain(default.as_ref())
                    .flat_map(|b| b.loop_proofs())
                    .find(|p| p.kind == ProofKind::Decreases && !self.proven)
                    .map(|p| p.expr.clone())
                    .map(|e| {
                        let slot = self.new_local(&format!("{} measure", name.text), Type::Whole);
                        (e, slot)
                    });
                self.contexts.push(ContextLabel {
                    name: name.norm.clone(),
                    restart,
                    counter,
                    leaves: Vec::new(),
                    measure,
                });
                let mut to_end = Vec::new();
                if let (Some(fe), Some(array)) = (each, array) {
                    // R76: stop when the items run out; otherwise bind the item.
                    self.emit(Op::EachTest(array, counter), fe.item.span);
                    self.cov_for_each(name, s.span);
                    to_end.push(self.emit(Op::JumpIfFalse(0), fe.item.span));
                    let info = self.slot_info(&fe.item);
                    let item = self.new_slot(info);
                    self.emit_plain(Op::EachItem(array, counter, item), fe.item.span);
                    self.bind_local(&fe.item, item);
                    if let Some(d) = default {
                        // Falling off the body leaves the for-each.
                        self.block(d);
                    }
                } else {
                    for (k, arm) in arms.iter().enumerate() {
                        self.cov_condition(&arm.cond, || crate::taster::DecisionKind::Arm {
                            context: name.text.clone(),
                            index: k,
                        });
                        let skip = self.emit(Op::JumpIfFalse(0), arm.cond.span);
                        self.block(&arm.body);
                        // After the last arm with no `else`, `end` is next;
                        // a body that never reaches its end needs no jump.
                        let last = k + 1 == arms.len();
                        if (default.is_some() || !last) && !crate::check::terminates(&arm.body) {
                            to_end.push(self.emit(Op::Jump(0), arm.body.close));
                        }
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
                self.ir.loops.push(super::LoopMark {
                    name: name.clone(),
                    restart,
                    top,
                    end,
                    items: array,
                });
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
            ExprKind::Name(n) if !self.members.contains_key(&n.norm) => Some(self.resolve(n)),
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
        let process = receiver.is_none() && crate::process::NAMES.contains(&callee.norm.as_str());
        let widths = self
            .param_bits
            .get(&callee.norm)
            .cloned()
            .unwrap_or_default();
        let bytes = self
            .param_bytes
            .get(&callee.norm)
            .cloned()
            .unwrap_or_default();
        let first = usize::from(receiver.is_some());
        for (k, a) in args.iter().enumerate() {
            match &a.kind {
                // Text with holes is written exactly (LN-253).
                ExprKind::Holes { parts, .. } if process => self.holes(parts, None, a.span),
                // A text literal where bytes are held is its bytes (LN-405).
                ExprKind::Str(text) if bytes.get(first + k) == Some(&true) => {
                    let items = text
                        .bytes()
                        .map(|b| Value::Bits {
                            value: u64::from(b),
                            width: 8,
                        })
                        .collect();
                    self.constant(Value::array(items), a.span);
                }
                _ => self.expr_sized(a, widths.get(first + k).copied().flatten()),
            }
        }
        let argc = args.len() + usize::from(receiver.is_some());
        if let (Some(b), None) = (Builtin::from_name(&callee.norm), receiver) {
            self.emit(Op::CallBuiltin(b, args.len() as u8), span);
        } else {
            let f = self.ir.func_index[&callee.norm];
            self.emit(Op::Call(f, argc as u8, receiver.is_some()), span);
        }
    }

    /// Push a text literal with holes (LN-253): each hole's value, then
    /// `Op::Holes` formats them, as text of capacity `cap` if given.
    fn holes(&mut self, parts: &[HolePart], cap: Option<usize>, span: Span) {
        let mut texts = Vec::new();
        let mut plans = Vec::new();
        for p in parts {
            match p {
                HolePart::Text(t) => texts.push(Some(t.clone())),
                HolePart::Value(v) | HolePart::Fixed(v, _) => {
                    self.expr(v);
                    texts.push(None);
                    plans.push(None);
                }
                // A format (LN-484): found and checked before lowering.
                HolePart::Formatted(v, hf) => {
                    self.expr(v);
                    texts.push(None);
                    plans.push(
                        hf.format
                            .as_ref()
                            .map(|f| crate::formats::Plan::new(f, hf.convert)),
                    );
                }
            }
        }
        self.ir.holes.push((texts, cap, HolePart::dens(parts)));
        self.ir.hole_plans.push(plans);
        let id = (self.ir.holes.len() - 1) as u32;
        self.emit(Op::Holes(id), span);
    }

    /// Push the value of `e`, typed from the type table.
    fn expr(&mut self, e: &Expr) {
        self.expr_value(e);
        let mut at = e;
        let mut checks = Vec::new();
        while let ExprKind::RangeCheck {
            value, low, high, ..
        } = &at.kind
        {
            checks.push((*low, *high));
            at = value;
        }
        let t = self.table.ty(at);
        if *t != Type::Unknown {
            // A 256-bit number checked against a 128-bit range comes out
            // in 128 bits (LN-1940), as `typed` types it; into 64 bits it
            // is narrowed where it is used.
            let mut t = t.clone();
            for (low, high) in checks.into_iter().rev() {
                use crate::types::Width;
                if let Some(Some(w)) = Width::of_range(low, high) {
                    t = match t {
                        Type::Wide(v) if w < v => Type::Wide(w),
                        Type::Nullable(b) if matches!(*b, Type::Wide(v) if w < v) => {
                            Type::Nullable(Box::new(Type::Wide(w)))
                        }
                        t => t,
                    };
                }
            }
            self.typed(&t);
        }
    }

    fn expr_value(&mut self, e: &Expr) {
        if self.cov.is_some() && self.cov_value(e) {
            return;
        }
        match &e.kind {
            ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
            ExprKind::Holes { parts, cap } => self.holes(parts, *cap, e.span),
            // An array operation's lengths differ (`arrays::lower`).
            ExprKind::Stop { code, message } => {
                let id = self.failure(code, message.clone(), false);
                self.emit(Op::Fail(id), e.span);
            }
            ExprKind::Convert {
                value,
                num,
                add,
                den,
                rounding,
                from,
                to,
                width,
            } => {
                // A fixed-point product converted: one operation (LN-1746).
                let fused = crate::fixed::fused_product(e);
                match fused {
                    Some((lhs, rhs)) => {
                        self.expr(lhs);
                        self.expr(rhs);
                    }
                    None => self.expr(value),
                }
                self.ir.conversions.push((
                    *num,
                    *add,
                    *den,
                    *rounding,
                    from.clone(),
                    to.clone(),
                    *width,
                ));
                let id = (self.ir.conversions.len() - 1) as u32;
                if fused.is_some() {
                    self.emit(Op::ProductConvert(id), e.span);
                } else {
                    self.emit(Op::Convert(id), e.span);
                }
            }
            ExprKind::RangeCheck {
                value,
                low,
                high,
                dest,
                audit,
                den,
            } => {
                self.expr(value);
                self.ir
                    .ranges
                    .push((*low, *high, dest.clone(), audit.clone(), *den));
                let id = (self.ir.ranges.len() - 1) as u32;
                self.emit(Op::RangeCheck(id), e.span);
            }
            ExprKind::Int(s) => match crate::semantics::literal(s) {
                Some(v) => self.constant(Value::Int(v), e.span),
                // Beyond 64 bits: a 128-bit or 256-bit literal (LN-1403,
                // LN-1940).
                None if crate::semantics::huge::literal(s).is_some() => {
                    let v = crate::semantics::huge::literal(s).expect("checked");
                    self.constant(Value::of_whole(v), e.span)
                }
                None => {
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
            ExprKind::Float {
                digits,
                single: true,
            } => match crate::floats::literal32(digits) {
                Some(v) => self.constant(Value::Float32(v), e.span),
                // Too large for binary32, or too near zero (L0106 when
                // checking).
                None => {
                    let id = self.failure("L1009", "number too large".into(), false);
                    self.emit(Op::Fail(id), e.span);
                }
            },
            ExprKind::Float { digits, .. } => {
                let v = crate::floats::literal(digits).expect("checked by the lexer");
                self.constant(Value::Float(v), e.span)
            }
            ExprKind::Decimal(_) => {
                let id = self.failure(
                    "L1012",
                    "decimal numbers are not supported by the stage 0 interpreter yet".into(),
                    false,
                );
                self.emit(Op::Fail(id), e.span);
            }
            ExprKind::Str(s) => {
                // A one-character literal is a character, except where it
                // is compared with text (`typed.rs`).
                let v = if s.len() == 1 && !matches!(self.table.ty(e), Type::Text(_)) {
                    Value::Char(s.as_bytes()[0])
                } else {
                    Value::text_of(s.as_bytes())
                };
                self.constant(v, e.span);
            }
            ExprKind::Name(n) => {
                if let Some(v) = self.members.get(&n.norm).cloned() {
                    self.constant(v, e.span);
                } else {
                    let slot = self.resolve(n);
                    self.emit(Op::Load(slot), e.span);
                }
            }
            ExprKind::Null => self.constant(Value::Null, e.span),
            ExprKind::Field { .. } | ExprKind::Element { .. } => {
                let mut steps = Vec::new();
                let root = self.path_parts(e, &mut steps);
                let id = self.add_path(steps);
                match root {
                    Some(slot) => self.emit_indexed(Op::LoadPath(slot, id), e, e.span),
                    None => self.emit_indexed(Op::PathTop(id), e, e.span),
                };
            }
            // A float rounded by one of the five methods: a whole number
            // (R25, LN-202).
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } if args.is_empty()
                && matches!(
                    self.table.ty(receiver).present(),
                    Type::Float | Type::Float32
                )
                && Rounding::from_method(&method.norm).is_some() =>
            {
                let r = Rounding::from_method(&method.norm).expect("checked");
                self.expr(receiver);
                self.emit(Op::CallBuiltin(Builtin::ToWhole(r), 1), e.span);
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
                // followed last.
                let op = match &base.kind {
                    ExprKind::Name(n) if !self.members.contains_key(&n.norm) => {
                        Some(Op::ViewAt(self.resolve(n), 0))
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
                self.emit_indexed(op, base, e.span);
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
                self.emit(Op::IsNull(*negated), e.span);
            }
            // R99: the first position.
            ExprKind::First => {
                self.emit(Op::First, e.span);
            }
            // R99: the last position, the length of what is indexed less
            // one (a length is never negative, so this can't overflow).
            // Text's last position is its last character in use (LN-231).
            ExprKind::Last { length } => {
                match &length.kind {
                    ExprKind::Length { base, used: false }
                        if matches!(self.table.ty(base).present(), Type::Text(_)) =>
                    {
                        self.length(base, true, length.span)
                    }
                    _ => self.expr(length),
                }
                self.emit_plain(Op::Last, e.span);
            }
            ExprKind::Index { base, indices } if self.is_collection(&base.norm) => {
                // `m[key]`: the value, or null (R92).
                self.expr(&indices[0]);
                let slot = self.resolve(base);
                self.emit(Op::MapLoad(slot), e.span);
            }
            ExprKind::Index { base, indices } => {
                for i in indices {
                    self.expr(i);
                }
                let slot = self.resolve(base);
                self.emit_indexed(Op::LoadIndex(slot, indices.len() as u8), e, e.span);
            }
            ExprKind::Length { base, used } => self.length(base, *used, e.span),
            // No row is indexed: an empty earlier dimension still has the
            // later ones (LN-430, LN-433).
            // An argument with its dimensions mapped (LN-475): reordered
            // unless the order is the array's own.
            ExprKind::Transposed { base, order, .. } => {
                self.expr(base);
                if order.iter().enumerate().any(|(k, &d)| k != d) {
                    self.ir
                        .orders
                        .push(order.iter().map(|&d| d as u8).collect());
                    let id = (self.ir.orders.len() - 1) as u32;
                    self.emit(Op::Transpose(id), e.span);
                }
            }
            ExprKind::DimLength { base, dim, .. } => {
                self.expr(base);
                let dim = u8::try_from(*dim).expect("at most 8 dimensions (L0870)");
                self.emit(Op::LengthDim(dim), e.span);
            }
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
                // `-9_223_372_036_854_775_808`: the smallest whole number,
                // whose digits alone don't fit.
                if let (UnOp::Neg, ExprKind::Int(s)) = (op, &operand.kind) {
                    if let Some(v) = crate::semantics::negative_literal(s) {
                        self.constant(Value::Int(v), e.span);
                        return;
                    }
                    // `-170_141_183_460_469_231_731_687_303_715_884_105_728`,
                    // the smallest 128-bit number (LN-1403), and the
                    // smallest of 256 bits (LN-1940).
                    if crate::semantics::wide::literal(s).is_none() {
                        if let Some(v) = crate::semantics::huge::negative_literal(s) {
                            self.constant(Value::of_whole(v), e.span);
                            return;
                        }
                    }
                }
                self.expr(operand);
                let op = match op {
                    UnOp::Neg => Op::Negate,
                    UnOp::Not => Op::Not,
                };
                self.emit(op, e.span);
            }
            // A chain from its left end, in a loop (LN-758): the operators
            // are emitted in the order the recursion emitted them.
            ExprKind::Binary { .. } => {
                let (base, nodes) = e.chain();
                self.expr(base);
                for n in nodes {
                    let ExprKind::Binary { op, rhs, .. } = &n.kind else {
                        continue;
                    };
                    if matches!(op, BinOp::And | BinOp::Or) {
                        let start = self.emit(Op::LogicStart(*op, 0), n.span);
                        self.expr(rhs);
                        self.emit(Op::LogicEnd(*op), n.span);
                        let end = self.here();
                        self.patch(start, end);
                    } else {
                        self.expr(rhs);
                        self.emit(Op::Binary(*op), n.span);
                        // Each step its own type from the table: one done
                        // in 128 bits because its result is stored there
                        // (LN-1572) has 64-bit operands.
                        let t = self.table.ty(n);
                        if *t != Type::Unknown {
                            let t = t.clone();
                            self.typed(&t);
                        }
                    }
                }
            }
        }
    }
}
