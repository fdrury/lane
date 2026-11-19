//! Semantic checks for stage 0: names, scopes, control flow, arrays, calls.
//! Types, units, and proofs need recipe files and are not checked yet.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::builtins::{self, Builtin};
use crate::diag::Diagnostic;
use crate::names;
use crate::span::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SymKind {
    Constant,
    Variable,
    Param,
    Function,
}

#[derive(Debug, Clone)]
struct Sym {
    kind: SymKind,
    dims: usize,
    is_global: bool,
    /// For functions and procedures.
    is_procedure: bool,
    arity: usize,
    /// For functions: the array dimensions of each parameter (empty for
    /// built-ins, whose arguments aren't checked this way).
    param_dims: Vec<usize>,
    /// For integer constants: the value (used for array sizes).
    int_value: Option<i128>,
}

impl Sym {
    fn value(kind: SymKind, dims: usize, is_global: bool, int_value: Option<i128>) -> Sym {
        Sym {
            kind,
            dims,
            is_global,
            is_procedure: false,
            arity: 0,
            param_dims: Vec::new(),
            int_value,
        }
    }
    fn callable(is_procedure: bool, arity: usize) -> Sym {
        Sym {
            kind: SymKind::Function,
            dims: 0,
            is_global: true,
            is_procedure,
            arity,
            param_dims: Vec::new(),
            int_value: None,
        }
    }
}

pub struct Checker {
    globals: HashMap<String, Sym>,
    scopes: Vec<HashMap<String, Sym>>,
    contexts: Vec<String>,
    /// Inside a function that returns a value (must be side-effect free).
    in_function: bool,
    current: String,
    calls: HashMap<String, Vec<(String, Span)>>,
    comment_lines: Vec<u32>,
    pub diags: Vec<Diagnostic>,
}

impl Checker {
    pub fn new(comment_lines: Vec<u32>) -> Self {
        let mut globals = HashMap::new();
        for b in builtins::ALL {
            globals.insert(b.name.to_string(), Sym::callable(b.is_procedure, b.arity));
        }
        Checker {
            globals,
            scopes: Vec::new(),
            contexts: Vec::new(),
            in_function: false,
            current: String::new(),
            calls: HashMap::new(),
            comment_lines,
            diags: Vec::new(),
        }
    }

    fn has_comment(&self, b: &Block) -> bool {
        self.comment_lines
            .iter()
            .any(|&l| l >= b.open.line && l <= b.close.line)
    }

    fn err(&mut self, code: &'static str, span: Span, msg: impl Into<String>) {
        self.diags.push(Diagnostic::error(code, span, msg));
    }

    fn lookup(&self, norm: &str) -> Option<&Sym> {
        for scope in self.scopes.iter().rev() {
            if let Some(s) = scope.get(norm) {
                return Some(s);
            }
        }
        self.globals.get(norm)
    }

    fn check_value_name(&mut self, name: &Name, is_constant: bool) {
        if names::check_shape(&name.text, name.span, &mut self.diags)
            && name.norm.starts_with(names::CONTEXT_PREFIX)
        {
            self.err(
                "L0402",
                name.span,
                format!(
                    "`{}` uses the `context_` prefix, which is reserved for contexts",
                    name.text
                ),
            );
        }
        names::check_case(&name.text, is_constant, name.span, &mut self.diags);
        self.check_representation(name);
    }

    /// R70: numeric names carry a representation letter.
    fn check_representation(&mut self, name: &Name) {
        if let Some(msg) = names::representation_problem(&name.norm) {
            self.diags.push(
                Diagnostic::error("L0409", name.span, msg)
                    .with_help("e.g. `steps__count_i`, `altitude__feet_q`, `drag__newtons_f`"),
            );
        }
    }

    fn declare_global(&mut self, name: &Name, sym: Sym) {
        if builtins::find(&name.norm).is_some() {
            self.err(
                "L0604",
                name.span,
                format!("`{}` is a built-in name", name.text),
            );
            return;
        }
        if sym.kind != SymKind::Function && self.function_name_clash(name) {
            return;
        }
        if self.globals.contains_key(&name.norm) {
            self.err(
                "L0604",
                name.span,
                format!("`{}` is already declared", name.text),
            );
            return;
        }
        self.globals.insert(name.norm.clone(), sym);
    }

    /// R73: a value may not share a name with a function, even though the
    /// compiler could tell them apart by the `( )`.
    fn function_name_clash(&mut self, name: &Name) -> bool {
        let is_function = self
            .globals
            .get(&name.norm)
            .is_some_and(|s| s.kind == SymKind::Function);
        if is_function {
            self.diags.push(
                Diagnostic::error(
                    "L0410",
                    name.span,
                    format!(
                        "`{}` has the same name as a function (names ignore case)",
                        name.text
                    ),
                )
                .with_help("name the value after what it holds, e.g. `move_x__count_i` for the result of `step_x__count_i(...)`"),
            );
        }
        is_function
    }

    fn declare_local(&mut self, name: &Name, sym: Sym) {
        if self.function_name_clash(name) {
            return;
        }
        if self.lookup(&name.norm).is_some() {
            let in_same = self
                .scopes
                .last()
                .is_some_and(|s| s.contains_key(&name.norm));
            if in_same {
                self.err(
                    "L0604",
                    name.span,
                    format!("`{}` is already declared", name.text),
                );
            } else {
                self.diags.push(
                    Diagnostic::error(
                        "L0607",
                        name.span,
                        format!("`{}` shadows a name from an enclosing scope", name.text),
                    )
                    .with_help("choose a different name"),
                );
            }
            return;
        }
        self.scopes
            .last_mut()
            .expect("scope")
            .insert(name.norm.clone(), sym);
    }

    fn const_int(init: &Init, is_const: bool) -> Option<i128> {
        match (init, is_const) {
            (
                Init::Expr(Expr {
                    kind: ExprKind::Int(s),
                    ..
                }),
                true,
            ) => s.parse().ok(),
            _ => None,
        }
    }

    pub fn check_program(&mut self, program: &Program) {
        // Pass 1: declare all globals so functions can be used before their
        // definition.
        for item in &program.items {
            match item {
                Item::Decl(d) => {
                    self.check_value_name(&d.name, d.is_const);
                    let kind = if d.is_const {
                        SymKind::Constant
                    } else {
                        SymKind::Variable
                    };
                    let sym = Sym::value(
                        kind,
                        d.dims.len(),
                        true,
                        Self::const_int(&d.init, d.is_const),
                    );
                    self.declare_global(&d.name, sym);
                }
                Item::Function(f) => {
                    names::check_shape(&f.name.text, f.name.span, &mut self.diags);
                    names::check_case(&f.name.text, false, f.name.span, &mut self.diags);
                    // R66: functions carry their result's unit; procedures
                    // return nothing, so they carry none.
                    let has_unit = f.name.norm.contains("__");
                    if has_unit && f.result.is_some() {
                        self.check_representation(&f.name);
                    }
                    if f.result.is_some() && !has_unit {
                        self.diags.push(
                            Diagnostic::error(
                                "L0405",
                                f.name.span,
                                format!("function `{}` must carry its result's unit", f.name.text),
                            )
                            .with_help(format!(
                                "e.g. `{}__count` or `{}__flag`",
                                f.name.text, f.name.text
                            )),
                        );
                    }
                    if f.result.is_none() && has_unit {
                        self.diags.push(
                            Diagnostic::error(
                                "L0405",
                                f.name.span,
                                format!(
                                    "procedure `{}` returns nothing, so it has no unit",
                                    f.name.text
                                ),
                            )
                            .with_help("remove the `__unit` part, or make it a function"),
                        );
                    }
                    if f.name.norm.starts_with(names::CONTEXT_PREFIX) {
                        self.err(
                            "L0402",
                            f.name.span,
                            "the `context_` prefix is reserved for contexts",
                        );
                    }
                    let mut sym = Sym::callable(f.result.is_none(), f.params.len());
                    sym.param_dims = f.params.iter().map(|p| p.dims.len()).collect();
                    self.declare_global(&f.name, sym);
                }
            }
        }
        // Pass 2: check bodies and initializers.
        for item in &program.items {
            match item {
                Item::Decl(d) => self.check_decl_body(d),
                Item::Function(f) => self.check_function(f),
            }
        }
        self.check_recursion(program);
    }

    /// Recursion is not allowed (R5: the stack must be statically bounded).
    fn check_recursion(&mut self, program: &Program) {
        fn visit(
            node: &str,
            calls: &HashMap<String, Vec<(String, Span)>>,
            path: &mut Vec<String>,
            done: &mut HashSet<String>,
            found: &mut Vec<(String, Span, Vec<String>)>,
        ) {
            if done.contains(node) {
                return;
            }
            path.push(node.to_string());
            for (callee, span) in calls.get(node).map(|v| v.as_slice()).unwrap_or(&[]) {
                if let Some(pos) = path.iter().position(|p| p == callee) {
                    let mut cycle: Vec<String> = path[pos..].to_vec();
                    cycle.push(callee.clone());
                    found.push((node.to_string(), *span, cycle));
                } else {
                    visit(callee, calls, path, done, found);
                }
            }
            path.pop();
            done.insert(node.to_string());
        }
        let mut found = Vec::new();
        let mut done = HashSet::new();
        for item in &program.items {
            if let Item::Function(f) = item {
                visit(
                    &f.name.norm,
                    &self.calls,
                    &mut Vec::new(),
                    &mut done,
                    &mut found,
                );
            }
        }
        for (_, span, cycle) in found {
            self.diags.push(
                Diagnostic::error("L0619", span, format!("recursion: {}", cycle.join(" -> ")))
                    .with_help("rewrite with a restartable context; recursion is not allowed"),
            );
        }
    }

    fn check_decl_body(&mut self, d: &Decl) {
        let mut sizes = Vec::new();
        for dim in &d.dims {
            self.expr(dim);
            let size = match &dim.kind {
                ExprKind::Int(s) => s.parse::<i128>().ok(),
                ExprKind::Name(n) => self.lookup(&n.norm).and_then(|s| s.int_value),
                _ => None,
            };
            match size {
                Some(v) if v > 0 => sizes.push(v as usize),
                _ => {
                    self.err("L0615", dim.span, "array size must be a positive constant");
                    return;
                }
            }
        }
        self.check_init(&d.init, &sizes);
    }

    fn check_init(&mut self, init: &Init, sizes: &[usize]) {
        match (init, sizes.first()) {
            (Init::Expr(e), None) => self.expr(e),
            // A string literal initializes a one-dimensional character array.
            (
                Init::Expr(
                    e @ Expr {
                        kind: ExprKind::Str(s),
                        ..
                    },
                ),
                Some(&n),
            ) if sizes.len() == 1 => {
                if s.len() > n {
                    self.err(
                        "L0620",
                        e.span,
                        format!("the text is {} characters but the array holds {n}", s.len()),
                    );
                }
            }
            // An array may be initialized from a call or another array; the
            // sizes must match (checked at run time in stage 0).
            (
                Init::Expr(
                    e @ Expr {
                        kind: ExprKind::Call { .. } | ExprKind::Name(_),
                        ..
                    },
                ),
                Some(_),
            ) => self.arg(e),
            (Init::Expr(e), Some(_)) => {
                self.err("L0617", e.span, "an array needs a `{ ... }` initializer");
            }
            (Init::Fill { value, .. }, Some(_)) => self.expr(value),
            (Init::Fill { span, .. }, None) | (Init::List { open: span, .. }, None) => {
                self.err("L0616", *span, "only arrays take `{ ... }` initializers");
            }
            (Init::List { items, open, close }, Some(&n)) => {
                if items.len() != n {
                    self.diags.push(
                        Diagnostic::error(
                            "L0601",
                            open.to(*close),
                            format!(
                                "declared size is {n} but the initializer has {} items",
                                items.len()
                            ),
                        )
                        .with_help("list every item, or use a fill form such as `{ all 0 }`"),
                    );
                }
                // Layout (R42): one item per line, closing brace on its own line.
                let mut prev_line = open.line;
                for item in items {
                    let s = item.span();
                    if s.line == prev_line {
                        self.diags.push(Diagnostic::error(
                            "L0603",
                            s,
                            "each array item goes on its own line",
                        ));
                    }
                    prev_line = s.end_line;
                }
                if !items.is_empty() && close.line == prev_line {
                    self.err("L0603", *close, "the closing `}` goes on its own line");
                }
                for item in items {
                    self.check_init(item, &sizes[1..]);
                }
            }
        }
    }

    fn check_function(&mut self, f: &Function) {
        self.scopes.push(HashMap::new());
        self.in_function = f.result.is_some();
        self.current = f.name.norm.clone();
        for p in &f.params {
            self.check_value_name(&p.name, false);
            for d in p.dims.iter().flatten() {
                self.expr(d);
            }
            let sym = Sym::value(SymKind::Param, p.dims.len(), false, None);
            self.declare_local(&p.name, sym);
        }
        for e in &f.requires {
            self.expr(e);
        }
        // `ensures` may name the result (e.g. `ensures total__count >= 0;`).
        self.scopes.push(HashMap::new());
        if let Some(r) = &f.result {
            // The function's own name stands for its result here (it
            // intentionally hides the function itself).
            self.scopes.last_mut().expect("scope").insert(
                r.norm.clone(),
                Sym::value(SymKind::Constant, usize::MAX, false, None),
            );
        }
        for e in &f.ensures {
            self.expr(e);
        }
        self.scopes.pop();
        self.block(&f.body);
        if !terminates(&f.body) {
            self.diags.push(
                Diagnostic::error(
                    "L0504",
                    f.body.close,
                    format!("`{}` can reach its end without `return`", f.name.text),
                )
                .with_help("end every path with `return`, even in procedures"),
            );
        }
        self.check_returns(&f.body, f.result.is_some());
        self.scopes.pop();
        self.in_function = false;
    }

    fn check_returns(&mut self, b: &Block, valued: bool) {
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Return(v) => match (v, valued) {
                    (None, true) => self.err("L0506", s.span, "this function must return a value"),
                    (Some(e), false) => {
                        self.err("L0507", e.span, "a procedure returns with a bare `return;`")
                    }
                    _ => {}
                },
                StmtKind::Context { arms, default, .. } => {
                    for arm in arms {
                        self.check_returns(&arm.body, valued);
                    }
                    if let Some(d) = default {
                        self.check_returns(d, valued);
                    }
                }
                _ => {}
            }
        }
    }

    fn block(&mut self, b: &Block) {
        self.scopes.push(HashMap::new());
        let mut terminated = false;
        for s in &b.stmts {
            if terminated {
                self.diags.push(
                    Diagnostic::error("L0508", s.span, "unreachable code")
                        .with_help("remove it; nothing after `leave`, `restart`, or `return` runs"),
                );
                terminated = false; // report once per run of dead code
            }
            self.stmt(s);
            if is_terminator(s) {
                terminated = true;
            }
        }
        self.scopes.pop();
    }

    fn check_target(&mut self, target: &Name) {
        if !self.contexts.iter().any(|c| *c == target.norm) {
            self.diags.push(
                Diagnostic::error(
                    "L0501",
                    target.span,
                    format!("`{}` is not an enclosing context", target.text),
                )
                .with_help("`leave`/`restart` must name a context this statement is inside"),
            );
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Decl(d) => {
                self.check_value_name(&d.name, d.is_const);
                self.check_decl_body(d);
                let kind = if d.is_const {
                    SymKind::Constant
                } else {
                    SymKind::Variable
                };
                let sym = Sym::value(
                    kind,
                    d.dims.len(),
                    false,
                    Self::const_int(&d.init, d.is_const),
                );
                self.declare_local(&d.name, sym);
            }
            StmtKind::Assign { target, value } => {
                self.place(target);
                // A whole array may be assigned (`b := a;`), as from a call.
                self.arg(value);
            }
            StmtKind::Call(e) => {
                if let ExprKind::Call { callee, args } = &e.kind {
                    self.call(callee, args, e.span, true);
                }
            }
            StmtKind::Return(v) => {
                if let Some(e) = v {
                    // A whole array may be returned (result slot, R37).
                    self.arg(e);
                }
            }
            StmtKind::Leave { target, cond } | StmtKind::Restart { target, cond } => {
                self.check_target(target);
                if let Some(c) = cond {
                    self.expr(c);
                }
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                end_name,
            } => {
                if !names::is_context_name(&name.norm) {
                    self.diags.push(
                        Diagnostic::error(
                            "L0401",
                            name.span,
                            format!("context name `{}` must start with `context_`", name.text),
                        )
                        .with_help(format!("rename it `context_{}`", name.text)),
                    );
                } else {
                    names::check_shape(&name.text, name.span, &mut self.diags);
                }
                if end_name.norm != name.norm {
                    self.err(
                        "L0404",
                        end_name.span,
                        format!(
                            "`end {}` does not match `start {}`",
                            end_name.text, name.text
                        ),
                    );
                }
                if self.contexts.contains(&name.norm) || self.lookup(&name.norm).is_some() {
                    self.err(
                        "L0607",
                        name.span,
                        format!("`{}` reuses a name from an enclosing scope", name.text),
                    );
                }
                if !arms.is_empty() {
                    match default {
                        // R49 (narrowed): only chains with `else if` need a final `else`.
                        None if arms.len() == 1 => {}
                        None => self.diags.push(
                            Diagnostic::error(
                                "L0211",
                                end_name.span,
                                format!("`else if` chain in `{}` has no final `else`", name.text),
                            )
                            .with_help(
                                "add an `else` arm with a comment saying why nothing happens",
                            ),
                        ),
                        Some(d) if exit_only(d) && !self.has_comment(d) => self.diags.push(
                            Diagnostic::error(
                                "L0210",
                                d.open,
                                "an `else` arm that only exits must say why in a comment",
                            )
                            .with_help("add a comment such as `// nothing to do: input finished`"),
                        ),
                        Some(_) => {}
                    }
                }
                self.contexts.push(name.norm.clone());
                let bodies: Vec<&Block> =
                    arms.iter().map(|a| &a.body).chain(default.iter()).collect();
                for arm in arms {
                    self.expr(&arm.cond);
                }
                // R76: the item of a for-each is a read-only copy of each
                // element, visible only inside the body.
                if let Some(fe) = each {
                    self.arg(&fe.array);
                    let dims = self.arg_dims(&fe.array);
                    if dims == Some(0) {
                        self.err("L0412", fe.array.span, "`for ... in` needs an array");
                    }
                    self.check_value_name(&fe.item, false);
                    self.scopes.push(HashMap::new());
                    let item_dims = dims.map_or(0, |d| d.saturating_sub(1));
                    self.declare_local(
                        &fe.item,
                        Sym::value(SymKind::Constant, item_dims, false, None),
                    );
                }
                for body in &bodies {
                    self.block(body);
                    if !terminates(body) {
                        self.diags.push(
                            Diagnostic::error("L0502", body.close, format!(
                                "context `{}` can reach the end of this block without `leave` or `restart`",
                                name.text
                            ))
                            .with_help(format!(
                                "end every path with `leave {0};` or `restart {0};`",
                                name.text
                            )),
                        );
                    }
                }
                if each.is_some() {
                    self.scopes.pop();
                }
                self.contexts.pop();
            }
        }
    }

    /// A writable place: an assignment target.
    fn place(&mut self, target: &Expr) {
        let (name, indices) = match &target.kind {
            ExprKind::Name(n) => (n, &[][..]),
            ExprKind::Index { base, indices } => (base, &indices[..]),
            _ => {
                self.err(
                    "L0621",
                    target.span,
                    "this must be a variable or an array element",
                );
                return;
            }
        };
        for i in indices {
            self.expr(i);
        }
        let Some(sym) = self.lookup(&name.norm).cloned() else {
            self.err(
                "L0605",
                name.span,
                format!("`{}` is not declared", name.text),
            );
            return;
        };
        match sym.kind {
            SymKind::Constant | SymKind::Param => {
                self.diags.push(
                    Diagnostic::error("L0606", name.span, format!("`{}` is read-only", name.text))
                        .with_help("parameters are read-only copies; declare a local variable"),
                );
            }
            SymKind::Function => {
                self.err("L0608", name.span, format!("`{}` is a function", name.text));
            }
            _ => {}
        }
        if sym.is_global && self.in_function {
            self.diags.push(
                Diagnostic::error(
                    "L0614",
                    name.span,
                    format!("a function cannot write global `{}`", name.text),
                )
                .with_help("use a `procedure`, or keep the state local"),
            );
        }
        // Assigning a whole array (`grid := step(grid);`) is allowed.
        if !indices.is_empty() {
            self.check_index_count(name, &sym, indices.len());
        }
    }

    fn check_index_count(&mut self, name: &Name, sym: &Sym, count: usize) {
        if sym.kind == SymKind::Function || sym.dims == usize::MAX || sym.dims == count {
            return;
        }
        if sym.dims == 0 {
            self.err(
                "L0609",
                name.span,
                format!("`{}` is not an array", name.text),
            );
        } else {
            self.err(
                "L0609",
                name.span,
                format!(
                    "`{}` has {} dimension(s) but {} index(es) were given",
                    name.text, sym.dims, count
                ),
            );
        }
    }

    fn call(&mut self, callee: &Name, args: &[Expr], span: Span, as_statement: bool) {
        let Some(sym) = self.lookup(&callee.norm).cloned() else {
            for a in args {
                self.arg(a);
            }
            self.err(
                "L0605",
                callee.span,
                format!("`{}` is not declared", callee.text),
            );
            return;
        };
        if sym.kind != SymKind::Function {
            self.err(
                "L0608",
                callee.span,
                format!("`{}` is not a function", callee.text),
            );
            return;
        }
        self.calls
            .entry(self.current.clone())
            .or_default()
            .push((callee.norm.clone(), callee.span));
        if sym.arity != args.len() {
            self.err(
                "L0618",
                span,
                format!(
                    "`{}` takes {} argument(s) but {} were given",
                    callee.text,
                    sym.arity,
                    args.len()
                ),
            );
        }
        for (i, a) in args.iter().enumerate() {
            self.arg(a);
            let (Some(&want), Some(got)) = (sym.param_dims.get(i), self.arg_dims(a)) else {
                continue;
            };
            if want != got {
                let what = |n: usize| match n {
                    0 => "a single value".to_string(),
                    1 => "an array".to_string(),
                    n => format!("a {n}-dimensional array"),
                };
                self.diags.push(
                    Diagnostic::error(
                        "L0411",
                        a.span,
                        format!(
                            "argument {} of `{}` is {}, but the parameter expects {}",
                            i + 1,
                            callee.text,
                            what(got),
                            what(want)
                        ),
                    )
                    .with_help("array parameters are declared `name[]` (any length) or `name[32]` (exactly 32)"),
                );
            }
        }
        if sym.is_procedure && self.in_function {
            self.diags.push(
                Diagnostic::error(
                    "L0622",
                    span,
                    format!("a function cannot call procedure `{}`", callee.text),
                )
                .with_help("functions are free of side effects; only procedures call procedures"),
            );
        }
        if as_statement && !sym.is_procedure {
            self.diags.push(
                Diagnostic::error(
                    "L0612",
                    span,
                    format!("the result of `{}` is discarded", callee.text),
                )
                .with_help("assign the result to a variable"),
            );
        }
        if !as_statement && sym.is_procedure {
            self.err(
                "L0611",
                span,
                format!("procedure `{}` has no value", callee.text),
            );
        }
    }

    /// How many array dimensions an argument has, if known.
    fn arg_dims(&self, e: &Expr) -> Option<usize> {
        match &e.kind {
            ExprKind::Name(n) => self
                .lookup(&n.norm)
                .filter(|s| s.kind != SymKind::Function && s.dims != usize::MAX)
                .map(|s| s.dims),
            ExprKind::Index { base, indices } => self
                .lookup(&base.norm)
                .filter(|s| s.dims != usize::MAX)
                .and_then(|s| s.dims.checked_sub(indices.len())),
            ExprKind::Str(t) => Some(if t.len() == 1 { 0 } else { 1 }),
            ExprKind::Call { .. } => None,
            _ => Some(0),
        }
    }

    /// A by-value argument: any expression, or a whole array by name.
    fn arg(&mut self, a: &Expr) {
        if let ExprKind::Name(n) = &a.kind {
            if let Some(sym) = self.lookup(&n.norm) {
                if sym.dims > 0 && sym.kind != SymKind::Function {
                    return;
                }
            }
        }
        self.expr(a);
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Int(_)
            | ExprKind::Bits(_)
            | ExprKind::Bool(_)
            | ExprKind::Decimal(_)
            | ExprKind::Str(_) => {}
            ExprKind::Name(n) => match self.lookup(&n.norm).cloned() {
                None => self.err("L0605", n.span, format!("`{}` is not declared", n.text)),
                Some(sym) if sym.kind == SymKind::Function => self.err(
                    "L0608",
                    n.span,
                    format!("`{}` is a function; call it with `( )`", n.text),
                ),
                Some(sym) if sym.dims > 0 && sym.dims != usize::MAX => self.err(
                    "L0609",
                    n.span,
                    format!("`{}` is an array; index it", n.text),
                ),
                Some(_) => {}
            },
            ExprKind::Index { base, indices } => {
                for i in indices {
                    self.expr(i);
                }
                match self.lookup(&base.norm).cloned() {
                    None => self.err(
                        "L0605",
                        base.span,
                        format!("`{}` is not declared", base.text),
                    ),
                    Some(sym) => self.check_index_count(base, &sym, indices.len()),
                }
            }
            ExprKind::Call { callee, args } => self.call(callee, args, e.span, false),
            ExprKind::Restarts(ctx) => {
                if !self.contexts.iter().any(|c| *c == ctx.norm) {
                    self.diags.push(
                        Diagnostic::error(
                            "L0501",
                            ctx.span,
                            format!("`{}` is not an enclosing context", ctx.text),
                        )
                        .with_help("`.restarts()` belongs to a context this expression is inside"),
                    );
                }
            }
            ExprKind::Length { base, .. } => match &base.kind {
                // A bare array name is allowed here (it is not indexed).
                ExprKind::Name(n) => match self.lookup(&n.norm).cloned() {
                    None => self.err("L0605", n.span, format!("`{}` is not declared", n.text)),
                    Some(sym) if sym.dims == 0 => self.err(
                        "L0609",
                        n.span,
                        format!("`{}` is not an array, so it has no length", n.text),
                    ),
                    Some(_) => {}
                },
                // A partly indexed array (a row of a grid) also has a length.
                ExprKind::Index { base: arr, indices } => {
                    for i in indices {
                        self.expr(i);
                    }
                    match self.lookup(&arr.norm).cloned() {
                        None => {
                            self.err("L0605", arr.span, format!("`{}` is not declared", arr.text))
                        }
                        Some(sym) if sym.dims != usize::MAX && indices.len() >= sym.dims => self
                            .err(
                                "L0609",
                                arr.span,
                                format!(
                                    "`{}` has {} dimension(s); index fewer to take a length",
                                    arr.text, sym.dims
                                ),
                            ),
                        Some(_) => {}
                    }
                }
                _ => self.expr(base),
            },
            ExprKind::Unary { operand, .. } => self.expr(operand),
            ExprKind::Binary { op, lhs, rhs } => {
                // `x.restarts() <= N` runs N + 1 times: a classic off-by-one.
                let restarts_le = (*op == BinOp::Le && matches!(lhs.kind, ExprKind::Restarts(_)))
                    || (*op == BinOp::Ge && matches!(rhs.kind, ExprKind::Restarts(_)));
                if restarts_le {
                    self.diags.push(
                        Diagnostic::warning(
                            "L0905",
                            e.span,
                            "`restarts() <= N` runs N + 1 times",
                        )
                        .with_help("`restarts() < N` runs exactly N times; if N + 1 is intended, write `< N + 1`"),
                    );
                }
                self.expr(lhs);
                self.expr(rhs);
            }
        }
    }
}

pub fn is_terminator(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return(_) => true,
        StmtKind::Leave { cond: None, .. } | StmtKind::Restart { cond: None, .. } => true,
        // Control never continues after a context that always runs (it has
        // an `else` or no condition) and that nothing inside leaves.
        // (A for-each context ends when its items run out, so control can
        // always continue after it.)
        StmtKind::Context {
            name,
            each: None,
            arms,
            default: Some(d),
            ..
        } => {
            arms.iter()
                .all(|a| terminates(&a.body) && !leaves(&a.body, &name.norm))
                && terminates(d)
                && !leaves(d, &name.norm)
        }
        _ => false,
    }
}

/// A block whose only statement is a bare `leave`, `restart`, or `return;`.
fn exit_only(b: &Block) -> bool {
    b.stmts.len() == 1
        && matches!(
            b.stmts[0].kind,
            StmtKind::Leave { cond: None, .. }
                | StmtKind::Restart { cond: None, .. }
                | StmtKind::Return(None)
        )
}

/// Does anything in the block `leave` the named context?
fn leaves(b: &Block, name: &str) -> bool {
    b.stmts.iter().any(|s| match &s.kind {
        StmtKind::Leave { target, .. } => target.norm == name,
        StmtKind::Context { arms, default, .. } => {
            arms.iter().any(|a| leaves(&a.body, name))
                || default.as_ref().is_some_and(|d| leaves(d, name))
        }
        _ => false,
    })
}

/// Every path through the block ends in `leave`, `restart`, or `return`.
pub fn terminates(b: &Block) -> bool {
    b.stmts.last().is_some_and(is_terminator)
}

#[allow(dead_code)]
fn _uses(_: Builtin) {}
