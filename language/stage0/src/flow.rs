//! Information flow (LN-016, LN-543, LN-544): for every function, which
//! parameters its result is derived from, by data (the value is computed
//! from them) or by control (they decide a condition on the way to the
//! value, or whether the function returns early). `-- derives x from (a,
//! b);` lines are checked against it, and `lane flow` prints it.
//!
//! **How others do it.** SPARK's flow analysis (GNATprove's "bronze"
//! level) computes the same two kinds of dependence on its own program
//! graph and checks `Depends` and `Global` contracts against them; it is a
//! program analysis with no solver. Frama-C's "From" plugin computes, for
//! each function, the locations each output is computed from, and its
//! "Inout" plugin the inputs read; neither checks a written contract.
//! Rust and C have nothing of the kind in the language. Lane follows
//! SPARK: derived for every routine, checked where a line is written, and
//! required (in a proven build) on a package's public routines (LN-544).
//! Lane needs less than SPARK: parameters are read-only and passed by
//! value (R37), so the only outputs are the result and its fields, and no
//! `global` contract is needed (LN-545).
//!
//! **The analysis** walks the syntax tree once per function, with the
//! dependences of each local as a set of inputs (`p`, or `p.f` for one
//! field of a record parameter). A store replaces the set of what it
//! stores whole and adds to it otherwise; a condition adds its inputs to
//! everything stored under it; arms are analysed apart and joined; a
//! loop is analysed until its sets stop growing (they only grow, and are
//! finite). `leave`, `restart`, and `return` make what follows depend on
//! whether they were taken: their condition joins a set of inputs added to
//! everything after them in the function (sound, and coarser than SPARK's
//! post-dominators). A call of a function maps the callee's own flow onto
//! its arguments; a built-in, or a function with no flow known, depends
//! on all its arguments.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::span::Span;

/// A set of inputs: parameter names (lower case), or `parameter.field`.
pub type Deps = BTreeSet<String>;

/// One function's derived flow.
#[derive(Debug, Clone)]
pub struct Flow {
    /// The routine's name as written, and where.
    pub name: String,
    pub span: Span,
    pub is_procedure: bool,
    /// The result's name, if it gives one.
    pub result: Option<String>,
    /// What the whole result is derived from.
    pub whole: Deps,
    /// For a result that is always a record literal: each field's.
    pub fields: Option<BTreeMap<String, Deps>>,
    /// Module-level variables it reads (being removed, LN-545).
    pub globals: Deps,
    /// Whether it writes its own `-- derives` lines.
    pub written: bool,
}

impl Flow {
    /// What the output `field` (or the whole result) is derived from.
    pub fn of(&self, field: Option<&str>) -> &Deps {
        match (field, &self.fields) {
            (Some(f), Some(fields)) => fields.get(f).unwrap_or(&self.whole),
            _ => &self.whole,
        }
    }
}

/// Every routine's flow, in program order, and the problems with written
/// `-- derives` lines (L0913, L0914, L0915).
pub fn analyse(program: &Program) -> (Vec<Flow>, Vec<Diagnostic>) {
    let mut a = Analysis {
        funcs: HashMap::new(),
        done: HashMap::new(),
        busy: Vec::new(),
        records: HashMap::new(),
        globals: HashMap::new(),
    };
    for item in program
        .imported
        .iter()
        .map(|i| &i.item)
        .chain(&program.items)
    {
        match item {
            Item::Function(f) => {
                a.funcs.insert(f.name.norm.clone(), f);
            }
            Item::Record(r) => {
                a.records.insert(
                    r.name.norm.clone(),
                    r.fields.iter().map(|f| f.name.norm.clone()).collect(),
                );
            }
            Item::Decl(d) if !d.is_const => {
                a.globals.insert(d.name.norm.clone(), d.name.text.clone());
            }
            _ => {}
        }
    }
    let mut flows = Vec::new();
    let mut diags = Vec::new();
    for item in &program.items {
        let Item::Function(f) = item else { continue };
        let flow = a.flow(f);
        diags.extend(a.check(f, &flow));
        flows.push(flow);
    }
    (flows, diags)
}

struct Analysis<'p> {
    funcs: HashMap<String, &'p Function>,
    done: HashMap<String, Flow>,
    busy: Vec<String>,
    /// Each record's fields, by the record's name (lower case).
    records: HashMap<String, Vec<String>>,
    /// Module-level variables, lower case to as written.
    globals: HashMap<String, String>,
}

/// The state inside one function.
#[derive(Clone, Default, PartialEq)]
struct Env {
    vars: HashMap<String, Deps>,
    /// Each context's own control: what decides whether, and how many
    /// times, its arms run (`.restarts()` reads it).
    contexts: HashMap<String, Deps>,
}

struct Walk<'a, 'p> {
    a: &'a mut Analysis<'p>,
    /// Record parameters: their fields are inputs of their own.
    record_params: Vec<String>,
    /// What decides whether the code after an early exit runs.
    sticky: Deps,
    returns: Deps,
    fields: Option<BTreeMap<String, Deps>>,
    globals: Deps,
}

impl<'p> Analysis<'p> {
    fn flow(&mut self, f: &'p Function) -> Flow {
        if let Some(flow) = self.done.get(&f.name.norm) {
            return flow.clone();
        }
        self.busy.push(f.name.norm.clone());
        let params: Vec<String> = f.params.iter().map(|p| p.name.norm.clone()).collect();
        let record_params = f
            .params
            .iter()
            .filter(|p| p.dims.is_empty() && self.records.contains_key(&unit_of(&p.name.norm)))
            .map(|p| p.name.norm.clone())
            .collect();
        let mut w = Walk {
            a: self,
            record_params,
            sticky: Deps::new(),
            returns: Deps::new(),
            fields: Some(BTreeMap::new()),
            globals: Deps::new(),
        };
        let mut env = Env::default();
        for p in &params {
            env.vars.insert(p.clone(), Deps::from([p.clone()]));
        }
        w.block(&f.body, &mut env, &Deps::new());
        let (whole, fields, globals) = (w.returns, w.fields, w.globals);
        self.busy.pop();
        let flow = Flow {
            name: f.name.text.clone(),
            span: f.name.span,
            is_procedure: f.is_procedure,
            result: f.result.as_ref().map(|r| r.text.clone()),
            whole,
            fields: fields.filter(|m| !m.is_empty()),
            globals,
            written: !f.derives.is_empty(),
        };
        self.done.insert(f.name.norm.clone(), flow.clone());
        flow
    }

    /// The flow of the callee `norm`, if known: derived for one of the
    /// program, or written for an imported one (`None`: depend on every
    /// argument).
    fn callee(&mut self, norm: &str) -> Option<(Vec<String>, Deps)> {
        let f = *self.funcs.get(norm)?;
        let params = f.params.iter().map(|p| p.name.norm.clone()).collect();
        if !f.body.stmts.is_empty() && !self.busy.iter().any(|b| b == norm) {
            let flow = self.flow(f);
            return Some((params, flow.whole));
        }
        // A signature only (an imported routine): its written lines.
        let whole = f.derives.iter().find(|d| d.output.field.is_none())?;
        let deps = whole
            .inputs
            .iter()
            .map(|p| match &p.field {
                Some(fl) => format!("{}.{}", p.base.norm, fl.norm),
                None => p.base.norm.clone(),
            })
            .collect();
        Some((params, deps))
    }

    /// L0913, L0914, L0915: the written `-- derives` lines against the
    /// flow.
    fn check(&self, f: &Function, flow: &Flow) -> Vec<Diagnostic> {
        let mut diags = Vec::new();
        let mut outputs: Vec<String> = Vec::new();
        for d in &f.derives {
            let Some(result) = &f.result else {
                diags.push(
                    Diagnostic::error(
                        "L0913",
                        d.span,
                        format!("`{}` gives no result, so it has nothing to derive", f.name.text),
                    )
                    .with_help("a `-- derives` line names a result, or one of its fields; a procedure's effects on the outside world are reported, not written"),
                );
                continue;
            };
            if d.output.base.norm != result.norm {
                diags.push(
                    Diagnostic::error(
                        "L0913",
                        d.output.base.span,
                        format!(
                            "`{}` isn't the result: a `-- derives` line names `{}`, or one of its fields",
                            d.output.base.text, result.text
                        ),
                    )
                    .with_help("the result is named by the function's name (R66)"),
                );
                continue;
            }
            if let Some(field) = &d.output.field {
                if !self.has_field(&result.norm, &field.norm) {
                    diags.push(Diagnostic::error(
                        "L0913",
                        field.span,
                        format!("the result has no field `{}`", field.text),
                    ));
                    continue;
                }
            }
            let out = d.output.show().to_ascii_lowercase();
            if outputs.contains(&out) {
                diags.push(
                    Diagnostic::error(
                        "L0913",
                        d.output.span(),
                        format!("a second `-- derives` line for `{}`", d.output.show()),
                    )
                    .with_help("each output has one line, listing all its inputs"),
                );
                continue;
            }
            outputs.push(out);
            let mut written: Vec<String> = Vec::new();
            let mut bad = false;
            for p in &d.inputs {
                let Some(param) = f.params.iter().find(|q| q.name.norm == p.base.norm) else {
                    diags.push(
                        Diagnostic::error(
                            "L0913",
                            p.base.span,
                            format!("`{}` isn't a parameter of `{}`", p.base.text, f.name.text),
                        )
                        .with_help("the inputs of a `-- derives` line are parameters, or their fields; `(void)` for none"),
                    );
                    bad = true;
                    continue;
                };
                if let Some(field) = &p.field {
                    if !self.has_field(&param.name.norm, &field.norm) {
                        diags.push(Diagnostic::error(
                            "L0913",
                            field.span,
                            format!("`{}` has no field `{}`", p.base.text, field.text),
                        ));
                        bad = true;
                        continue;
                    }
                }
                let key = path(&p.base.norm, p.field.as_ref().map(|n| n.norm.as_str()));
                if written.contains(&key) {
                    diags.push(Diagnostic::error(
                        "L0913",
                        p.span(),
                        format!("`{}` is listed twice", p.show()),
                    ));
                    bad = true;
                    continue;
                }
                written.push(key);
            }
            if bad {
                continue;
            }
            let derived = flow.of(d.output.field.as_ref().map(|n| n.norm.as_str()));
            let covered = |c: &str| {
                written
                    .iter()
                    .any(|w| w == c || c.split_once('.').is_some_and(|(base, _)| base == w))
            };
            let missing: Vec<&String> = derived.iter().filter(|c| !covered(c)).collect();
            if !missing.is_empty() {
                let shown: Vec<String> = missing.iter().map(|m| format!("`{m}`")).collect();
                diags.push(
                    Diagnostic::error(
                        "L0914",
                        d.span,
                        format!(
                            "`{}` is derived from {} too, which this line doesn't list",
                            d.output.show(),
                            shown.join(", ")
                        ),
                    )
                    .with_help("list every input the result is computed from or decided by (`lane flow` prints the flow), or change the code so it doesn't use it"),
                );
            }
            for w in &written {
                let used = derived.iter().any(|c| {
                    c == w
                        || c.split_once('.').is_some_and(|(base, _)| base == w)
                        || w.split_once('.').is_some_and(|(base, _)| base == c)
                });
                if !used {
                    diags.push(
                        Diagnostic::warning(
                            "L0915",
                            d.span,
                            format!("`{}` doesn't depend on `{w}`, which this line lists", d.output.show()),
                        )
                        .with_help("the line is wider than the code: remove the input, or keep it if callers should not rely on its absence"),
                    );
                }
            }
        }
        diags
    }

    /// Does the record that `norm`'s unit names have the field?
    fn has_field(&self, norm: &str, field: &str) -> bool {
        self.records
            .get(&unit_of(norm))
            .is_some_and(|fs| fs.iter().any(|f| f == field))
    }
}

/// The unit part of a name (`front__wheel_state` gives `wheel_state`).
fn unit_of(norm: &str) -> String {
    norm.split_once("__")
        .map_or(String::new(), |(_, u)| u.to_string())
}

/// `p` or `p.f`.
fn path(base: &str, field: Option<&str>) -> String {
    match field {
        Some(f) => format!("{base}.{f}"),
        None => base.to_string(),
    }
}

fn join(into: &mut Env, other: &Env) {
    for (k, v) in &other.vars {
        into.vars
            .entry(k.clone())
            .or_default()
            .extend(v.iter().cloned());
    }
    for (k, v) in &other.contexts {
        into.contexts
            .entry(k.clone())
            .or_default()
            .extend(v.iter().cloned());
    }
}

impl Walk<'_, '_> {
    fn block(&mut self, b: &Block, env: &mut Env, pc: &Deps) {
        let mut declared = Vec::new();
        for s in &b.stmts {
            if let StmtKind::Decl(d) = &s.kind {
                declared.push(d.name.norm.clone());
            }
            self.stmt(s, env, pc);
        }
        for n in declared {
            env.vars.remove(&n);
        }
    }

    /// What control reaches here: the conditions around, and the early
    /// exits before.
    fn control(&self, pc: &Deps) -> Deps {
        pc.union(&self.sticky).cloned().collect()
    }

    fn stmt(&mut self, s: &Stmt, env: &mut Env, pc: &Deps) {
        match &s.kind {
            StmtKind::Decl(d) => {
                let mut deps = self.control(pc);
                for e in &d.dims {
                    deps.extend(self.expr(e, env));
                }
                if let Some(init) = &d.init {
                    deps.extend(self.init(init, env));
                }
                env.vars.insert(d.name.norm.clone(), deps);
            }
            StmtKind::Assign { target, value } => {
                let deps = self.expr(value, env);
                self.store(target, deps, env, pc);
            }
            StmtKind::AssignList { target, init } => {
                let deps = self.init(init, env);
                self.store(target, deps, env, pc);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => {
                self.expr(e, env);
            }
            StmtKind::Return { value, cond } => {
                let mut deps = self.control(pc);
                if let Some(c) = cond {
                    deps.extend(self.expr(c, env));
                }
                if let Some(v) = value {
                    let whole = self.expr(v, env);
                    // A record literal keeps each field's inputs apart.
                    match (&v.kind, self.fields.as_mut()) {
                        (ExprKind::RecordLit { fields, .. }, Some(_)) => {
                            let per: Vec<(String, Deps)> = fields
                                .iter()
                                .map(|fi| {
                                    let mut d = deps.clone();
                                    d.extend(self.init(&fi.init, env));
                                    (fi.name.norm.clone(), d)
                                })
                                .collect();
                            if let Some(map) = self.fields.as_mut() {
                                for (k, d) in per {
                                    map.entry(k).or_default().extend(d);
                                }
                            }
                        }
                        _ => self.fields = None,
                    }
                    deps.extend(whole);
                }
                self.returns.extend(deps.iter().cloned());
                if let Some(c) = cond {
                    let c = self.expr(c, env);
                    self.sticky.extend(c);
                    self.sticky.extend(pc.iter().cloned());
                }
            }
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                self.sticky.extend(pc.iter().cloned());
                if let Some(c) = cond {
                    let c = self.expr(c, env);
                    self.sticky.extend(c);
                }
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                ..
            } => {
                // A loop runs its arms again with what they stored: until
                // nothing grows.
                loop {
                    let before = (env.clone(), self.sticky.clone(), self.returns.clone());
                    let mut ctl = self.control(pc);
                    let mut item = None;
                    if let Some(fe) = each {
                        let deps = self.expr(&fe.array, env);
                        ctl.extend(deps.iter().cloned());
                        item = Some((fe.item.norm.clone(), deps));
                    }
                    let mut out = env.clone();
                    let mut arm_ctl = ctl.clone();
                    for arm in arms {
                        arm_ctl.extend(self.expr(&arm.cond, env));
                        env.contexts
                            .entry(name.norm.clone())
                            .or_default()
                            .extend(arm_ctl.iter().cloned());
                        let mut inner = env.clone();
                        self.block(&arm.body, &mut inner, &arm_ctl);
                        join(&mut out, &inner);
                    }
                    if let Some(d) = default {
                        env.contexts
                            .entry(name.norm.clone())
                            .or_default()
                            .extend(arm_ctl.iter().cloned());
                        let mut inner = env.clone();
                        if let Some((n, deps)) = &item {
                            let mut d2 = deps.clone();
                            d2.extend(arm_ctl.iter().cloned());
                            inner.vars.insert(n.clone(), d2);
                        }
                        self.block(d, &mut inner, &arm_ctl);
                        if let Some((n, _)) = &item {
                            inner.vars.remove(n);
                        }
                        join(&mut out, &inner);
                    }
                    *env = out;
                    if (env.clone(), self.sticky.clone(), self.returns.clone()) == before {
                        break;
                    }
                }
            }
            StmtKind::On {
                name,
                value,
                branches,
                ..
            } => loop {
                let before = (env.clone(), self.sticky.clone(), self.returns.clone());
                let mut ctl = self.control(pc);
                ctl.extend(self.expr(value, env));
                env.contexts
                    .entry(name.norm.clone())
                    .or_default()
                    .extend(ctl.iter().cloned());
                let mut out = env.clone();
                for b in branches {
                    let mut inner = env.clone();
                    self.block(&b.body, &mut inner, &ctl);
                    join(&mut out, &inner);
                }
                *env = out;
                if (env.clone(), self.sticky.clone(), self.returns.clone()) == before {
                    break;
                }
            },
        }
    }

    /// A store into `target` of a value derived from `deps`: a whole
    /// variable is replaced; an element, field, or view adds to it.
    fn store(&mut self, target: &Expr, mut deps: Deps, env: &mut Env, pc: &Deps) {
        deps.extend(self.control(pc));
        let whole = matches!(target.kind, ExprKind::Name(_));
        let root = root(target);
        // The indices of the place decide where the value goes.
        if !whole {
            deps.extend(self.expr(target, env));
        }
        let Some(root) = root else { return };
        if whole {
            env.vars.insert(root, deps);
        } else {
            env.vars.entry(root).or_default().extend(deps);
        }
    }

    fn init(&mut self, init: &Init, env: &Env) -> Deps {
        match init {
            Init::Expr(e) | Init::Fill { value: e, .. } => self.expr(e, env),
            Init::List { items, .. } => {
                let mut deps = Deps::new();
                for i in items {
                    deps.extend(self.init(i, env));
                }
                deps
            }
        }
    }

    /// What the value of `e` is derived from.
    fn expr(&mut self, e: &Expr, env: &Env) -> Deps {
        match &e.kind {
            ExprKind::Name(n) => self.name(n, env),
            ExprKind::Field { base, field } => match &base.kind {
                ExprKind::Name(n) if self.record_params.contains(&n.norm) => {
                    Deps::from([path(&n.norm, Some(&field.norm))])
                }
                _ => self.expr(base, env),
            },
            ExprKind::Restarts(ctx) => env.contexts.get(&ctx.norm).cloned().unwrap_or_default(),
            ExprKind::Call { callee, args } => {
                let args: Vec<&Expr> = args.iter().collect();
                self.call(&callee.norm, &args, env)
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                let mut all: Vec<&Expr> = vec![receiver];
                all.extend(args.iter());
                if crate::builtins::Method::find(&method.norm).is_some() {
                    let mut deps = Deps::new();
                    for a in all {
                        deps.extend(self.expr(a, env));
                    }
                    deps
                } else {
                    self.call(&method.norm, &all, env)
                }
            }
            ExprKind::Index { base, indices } => {
                let mut deps = self.name(base, env);
                for i in indices {
                    deps.extend(self.expr(i, env));
                }
                deps
            }
            _ => {
                let mut deps = Deps::new();
                each_child(e, &mut |c| deps.extend(self.expr(c, env)));
                deps
            }
        }
    }

    fn name(&mut self, n: &Name, env: &Env) -> Deps {
        match env.vars.get(&n.norm) {
            Some(d) => d.clone(),
            None => {
                if let Some(text) = self.a.globals.get(&n.norm) {
                    self.globals.insert(text.clone());
                }
                Deps::new()
            }
        }
    }

    /// A call: the callee's own flow mapped onto the arguments, or every
    /// argument.
    fn call(&mut self, callee: &str, args: &[&Expr], env: &Env) -> Deps {
        let each: Vec<Deps> = args.iter().map(|a| self.expr(a, env)).collect();
        let Some((params, flow)) = self.a.callee(callee) else {
            return each.into_iter().flatten().collect();
        };
        let mut deps = Deps::new();
        for (k, p) in params.iter().enumerate() {
            let used = flow
                .iter()
                .any(|d| d == p || d.split_once('.').is_some_and(|(base, _)| base == p));
            if used {
                if let Some(d) = each.get(k) {
                    deps.extend(d.iter().cloned());
                }
            }
        }
        deps
    }
}

/// The variable a place stores into.
fn root(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) | ExprKind::Index { base: n, .. } => Some(n.norm.clone()),
        ExprKind::Field { base, .. }
        | ExprKind::Element { base, .. }
        | ExprKind::View { base, .. } => root(base),
        _ => None,
    }
}

/// Each expression directly inside `e`.
fn each_child(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    match &e.kind {
        ExprKind::Int(_)
        | ExprKind::Bits(_)
        | ExprKind::Bool(_)
        | ExprKind::Decimal(_)
        | ExprKind::Float { .. }
        | ExprKind::Stop { .. }
        | ExprKind::Str(_)
        | ExprKind::Name(_)
        | ExprKind::Restarts(_)
        | ExprKind::Null
        | ExprKind::First => {}
        ExprKind::Holes { parts, .. } => {
            for h in HolePart::values(parts) {
                f(h);
            }
        }
        ExprKind::Index { indices, .. } => indices.iter().for_each(|i| f(i)),
        ExprKind::Call { args, .. } => args.iter().for_each(|a| f(a)),
        ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. }
        | ExprKind::Transposed { base, .. }
        | ExprKind::Field { base, .. }
        | ExprKind::IsNull { value: base, .. }
        | ExprKind::Last { length: base }
        | ExprKind::Convert { value: base, .. }
        | ExprKind::RangeCheck { value: base, .. } => f(base),
        ExprKind::Unary { operand, .. } => f(operand),
        // A chain's operands, not its nodes: what a chain is derived from
        // is what its operands are, and a node a level up from the next
        // would be a recursion as deep as the chain is long (LN-758).
        ExprKind::Binary { .. } => e.operands().into_iter().for_each(f),
        ExprKind::Element { base, indices } => {
            f(base);
            indices.iter().for_each(|i| f(i));
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            f(receiver);
            args.iter().for_each(|a| f(a));
        }
        ExprKind::RecordLit { fields, .. } => {
            for fi in fields {
                init_exprs(&fi.init, f);
            }
        }
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            f(base);
            f(start);
            if let Some(l) = length {
                f(l);
            }
            for p in rest {
                f(&p.start);
                if let Some(Some(l)) = &p.length {
                    f(l);
                }
            }
        }
        ExprKind::Named { base, parts } => {
            f(base);
            for p in parts {
                for x in p.exprs() {
                    f(x);
                }
            }
        }
    }
}

fn init_exprs(init: &Init, f: &mut dyn FnMut(&Expr)) {
    match init {
        Init::Expr(e) | Init::Fill { value: e, .. } => f(e),
        Init::List { items, .. } => items.iter().for_each(|i| init_exprs(i, f)),
    }
}

/// `lane flow <file.lane>`: every routine's derived flow (LN-544).
pub fn command(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    let [file] = args else {
        eprintln!("usage: lane flow <file.lane>");
        return ExitCode::from(crate::diag::exit::USAGE);
    };
    let source = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    let loaded = match crate::project::load(std::path::Path::new(file), &source) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    for d in &loaded.diags {
        eprint!("{}", loaded.sources.render(d));
    }
    if loaded
        .diags
        .iter()
        .any(|d| d.severity == crate::diag::Severity::Error)
    {
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    let (flows, _) = analyse(&loaded.program);
    print!(
        "{}",
        report(&flows, &|s: Span| loaded
            .sources
            .files
            .get(s.file as usize)
            .map_or(String::new(), |f| f.path.clone()))
    );
    ExitCode::SUCCESS
}

/// The flow of each routine, one line each (and one per field of a
/// result that is always a record literal).
pub fn report(flows: &[Flow], file_of: &dyn Fn(Span) -> String) -> String {
    let mut out = String::from(
        "Information flow (LN-544): what each result is derived from, by data or by control.\n",
    );
    let list = |d: &Deps| {
        if d.is_empty() {
            "(void)".to_string()
        } else {
            format!("({})", d.iter().cloned().collect::<Vec<_>>().join(", "))
        }
    };
    let mut file = String::new();
    for f in flows {
        let here = file_of(f.span);
        if here != file {
            out.push_str(&format!("\n{here}\n"));
            file = here;
        }
        let kind = if f.is_procedure {
            "procedure"
        } else {
            "function"
        };
        let written = if f.written {
            "  [written, checked]"
        } else {
            ""
        };
        match &f.result {
            Some(r) => {
                out.push_str(&format!(
                    "  {}:{} {kind} {}: {r} derives from {}{written}\n",
                    f.span.line,
                    f.span.col,
                    f.name,
                    list(&f.whole)
                ));
                // Outcome members' own fields (named with a space) stay out.
                for (field, deps) in f.fields.iter().flatten().filter(|(k, _)| !k.contains(' ')) {
                    out.push_str(&format!("      {r}.{field} derives from {}\n", list(deps)));
                }
            }
            None => out.push_str(&format!(
                "  {}:{} {kind} {}: no result\n",
                f.span.line, f.span.col, f.name
            )),
        }
        if !f.globals.is_empty() {
            out.push_str(&format!(
                "      reads module-level {} (being removed, LN-545)\n",
                f.globals.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
    }
    out
}
