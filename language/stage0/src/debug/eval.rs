//! `evaluate` of any Lane expression (LN-1591): `a__count_i +
//! 1__count_i`, `x__text.used()`, `grid__count_i[last]`, a comparison, a
//! conversion, a call of one of the program's functions.
//!
//! There is no second evaluator: the expression goes through the checker,
//! the lowering and the VM that `lane run` uses. The debugger makes up a
//! routine for it, a copy of the stopped frame's routine with the
//! statement `null := <expression>;` put just before the statement the
//! frame is at, and checks the program with it added. So the expression
//! is checked where it would stand if it were written there: it sees the
//! names in scope there, with their declared types, and Lane's rules all
//! apply (arithmetic is explicit, units agree, R112's not assigned yet),
//! and an expression Lane refuses is refused with the checker's own code
//! and message. The checker shows that statement's value instead of
//! discarding it, and checks it as a function's body (`Program::evaluate`,
//! R37): it calls functions, which are free of side effects, but no
//! procedure, and nothing that reads or changes the world outside the
//! program (L0622), so it can't write a file or output, or touch what the
//! replay recorded (`replay.rs`).
//!
//! In a routine of a module the program imports, the copy goes in that
//! module's check, so the expression sees the module's private names
//! (LN-1720). The program is loaded from the files as the launch read
//! them (`project::Kept`, LN-1722), and the modules the first expression
//! checked serve each later one whose routine isn't in a module
//! (LN-1721): only the program's own file is checked again.
//!
//! The lowered program is run on a VM of its own: the copy's locals and
//! the module values are given the stopped frame's values (shared, and
//! copied when written, so the program's are never changed), the VM starts
//! at the made-up statement and stops after it with its value. A check
//! that fails there (an index past the end, a function's `-- requires`, a
//! range) is the evaluate's error, and the program is where it was; at most
//! [`STEPS`] statements run, so a loop in a called function can't hang the
//! debugger. That VM runs the debugging instance of the VM's loop, so `lane
//! run`'s loop is unchanged (LN-1582).
//!
//! What each context of DAP's `evaluate` takes: `hover` stays cheap: a name
//! or a path is read from the frame directly (`Session::evaluate`), and any
//! other expression is run only if it calls none of the program's
//! routines. `watch`, `repl` (the Debug Console), `clipboard` and
//! `variables` take any expression, calls of the program's functions
//! included.
//!
//! Compared: gdb's `print` and LLDB's `expression` run calls in the stopped
//! program itself, side effects and all; Delve evaluates its expressions
//! without calls and runs a call only when asked (`call`, an experimental
//! command); debugpy evaluates any Python, calls included, in the stopped
//! frame, so a watch can change the program. A Lane function can't change
//! anything (R37), so calling one needs no asking, and running it on a VM
//! of its own keeps even a failed check out of the program.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use super::json::Json;
use super::{values, Session};
use crate::ast::{Block, Function, Item, Name, NodeId, Program, Stmt, StmtKind};
use crate::diag::{Diagnostic, Severity};
use crate::ir::{Builtin, Op, Program as Ir};
use crate::process::Process;
use crate::span::Span;
use crate::types::Type;
use crate::value::{rt, Value, R};
use crate::vm::{Debugger, Vm};

/// The most statements an evaluate runs: enough for a function over a
/// puzzle's input, few enough that a loop that never ends is stopped in
/// well under a second.
pub(super) const STEPS: u64 = 1_000_000;

/// The routine the expression is parsed in, written after the program's
/// own text. Its name can't clash with a value's: it has no unit.
const WRAPPER: &str = "lane_debugger_value";

/// What the copy of a routine is called: its own name after this.
const COPY: &str = "lane_debugger_";

/// The plain context the statements after the expression go in when the
/// frame is at a declaration (`wrap`).
const CONTEXT: &str = "context_lane_debugger";

/// The most expressions kept checked and lowered at once.
const CACHED: usize = 64;

/// What `evaluate` needs from the launch, and what it has checked.
#[derive(Default)]
pub(super) struct Evaluator {
    /// The program's file, as launched.
    path: PathBuf,
    /// Where the program runs, and its arguments.
    base: PathBuf,
    arguments: Vec<Vec<u8>>,
    /// Each expression checked and lowered, by its text, the frame's
    /// routine and the statement it is at.
    cache: HashMap<(String, Option<u32>, Span), Rc<Compiled>>,
    /// For a test program, the file of the program it tests, checked with
    /// it as one program (LN-1265): a routine there takes an expression
    /// as one of the program's own file does (LN-1590).
    pub(super) merged: Option<u16>,
    /// What the launch read from the file system: the modules, recipes and
    /// bakery as the running program was built from them (LN-1722); and
    /// the modules as checked for the first expression, for each later one
    /// that changes none (LN-1721).
    pub(super) kept: Option<crate::project::Kept>,
    /// The launch's target (LN-1595), which the expression is checked for
    /// too.
    pub(super) options: crate::project::Options,
}

/// An expression checked and lowered, ready to run.
struct Compiled {
    ir: Ir,
    /// The routine made up for it, and the statement's first instruction.
    func: u32,
    pc: u32,
    /// For each of that routine's locals, the frame's local it takes its
    /// value from; for each module value, the program's.
    locals: Vec<Option<usize>>,
    globals: Vec<Option<usize>>,
    /// The value's static type, its unit (empty if it isn't a
    /// measurement) and its delta's N.
    ty: Type,
    unit: String,
    den: u64,
    /// It calls one of the program's routines.
    calls: bool,
}

impl Evaluator {
    pub(super) fn new(path: PathBuf, base: PathBuf, arguments: Vec<Vec<u8>>) -> Evaluator {
        Evaluator {
            path,
            base,
            arguments,
            cache: HashMap::new(),
            merged: None,
            kept: None,
            options: crate::project::Options::default(),
        }
    }
}

/// The debugger's own refusals, which the VM's error carries out.
#[derive(Default)]
struct Guard {
    left: u64,
    out_of_steps: bool,
    outside: Option<Builtin>,
}

impl Debugger for Guard {
    fn statement(&mut self, _vm: &mut Vm<'_>, pc: usize) -> R<usize> {
        if self.left == 0 {
            self.out_of_steps = true;
            return Err(rt("L0000", Span::default(), "too many statements"));
        }
        self.left -= 1;
        Ok(pc)
    }

    /// The checker lets no built-in that touches the outside into an
    /// expression (L0622); were one there, it would not run.
    fn replayed(&mut self, b: Builtin) -> Option<R<Option<Value>>> {
        self.outside = Some(b);
        Some(Err(rt("L0000", Span::default(), "outside")))
    }
}

/// Evaluate `expression` in frame `frame` of the stopped program, as
/// `context` asks: the body of `evaluate`'s response. A fault of the
/// compiler's on a routine it was never meant to see is the evaluate's
/// error, not the end of the session.
pub(super) fn evaluate(
    s: &mut Session,
    vm: &Vm<'_>,
    frame: usize,
    expression: &str,
    context: &str,
) -> Result<Json, String> {
    let run = std::panic::AssertUnwindSafe(|| evaluate_here(s, vm, frame, expression, context));
    std::panic::catch_unwind(run).unwrap_or_else(|_| {
        Err(format!(
            "the debugger failed while evaluating `{}`, a fault of its own (LN-1591); the program is where it was",
            expression.trim()
        ))
    })
}

fn evaluate_here(
    s: &mut Session,
    vm: &Vm<'_>,
    frame: usize,
    expression: &str,
    context: &str,
) -> Result<Json, String> {
    let expression = expression.trim();
    if expression.is_empty() {
        return Err("there is no expression to evaluate".into());
    }
    let Some(f) = s.frames.get(frame) else {
        return Err("that frame is gone: the program has gone on since".into());
    };
    let (func, base, at) = (f.func, f.base, f.from);
    let key = (expression.to_string(), func, at);
    let compiled = match s.evaluator.cache.get(&key) {
        Some(c) => c.clone(),
        None => {
            let c = Rc::new(compile(s, vm, func, at, expression)?);
            if s.evaluator.cache.len() >= CACHED {
                s.evaluator.cache.clear();
            }
            s.evaluator.cache.insert(key, c.clone());
            c
        }
    };
    if context == "hover" && compiled.calls {
        return Err(format!("hovering shows a value without running the program's routines, and `{expression}` calls one: evaluate it in the Debug Console or a watch"));
    }
    let locals = compiled
        .locals
        .iter()
        .map(|from| {
            from.and_then(|j| vm.debug_local(base, j).cloned())
                .unwrap_or(Value::Int(0))
        })
        .collect();
    let running = vm.debug_globals();
    let globals = compiled
        .globals
        .iter()
        .map(|from| {
            from.and_then(|j| running.get(j).cloned())
                .unwrap_or(Value::Int(0))
        })
        .collect();
    let guard = Rc::new(RefCell::new(Guard {
        left: STEPS,
        ..Guard::default()
    }));
    let mut out = std::io::sink();
    let result = {
        let mut machine = Vm::new(&compiled.ir, s.evaluator.base.clone(), &mut out);
        machine.process = Process::new(
            s.evaluator.arguments.clone(),
            Box::new(std::io::empty()),
            Box::new(std::io::sink()),
        );
        machine.attach(guard.clone());
        machine.debug_evaluate(compiled.func, compiled.pc, locals, globals)
    };
    let guard = guard.borrow();
    let value = match result {
        Ok(Some(v)) => v,
        Ok(None) => return Err(format!("`{expression}` gave no value")),
        Err(_) if guard.out_of_steps => {
            return Err(format!("evaluating `{expression}` stopped after {STEPS} statements, so that a loop that doesn't end can't hold up the debugger; the program is where it was"));
        }
        Err(_) if guard.outside.is_some() => {
            return Err(format!(
                "`{expression}` reads or changes the world outside the program, which evaluating doesn't do"
            ));
        }
        Err(d) => {
            return Err(format!(
                "evaluating `{expression}` failed a check: [{}] {}; the program is where it was",
                d.code, d.message
            ))
        }
    };
    let ty = values::type_name(Some(&compiled.ty), &value, compiled.den, None, &s.dens);
    let ty = match compiled.unit.as_str() {
        "" => ty,
        unit => format!("{ty}, {unit}"),
    };
    let mut body = Json::obj([
        (
            "result",
            Json::from(s.result(&value, compiled.den, context)),
        ),
        ("type", Json::from(ty)),
        ("variablesReference", Json::from(0i64)),
    ]);
    s.open(
        &mut body,
        value,
        Some(compiled.ty.clone()),
        compiled.den,
        expression.to_string(),
    );
    Ok(body)
}

/// Check and lower `expression` at the statement that starts at `at` in
/// routine `func` (`None`: the code that gives module values theirs).
fn compile(
    s: &Session,
    vm: &Vm<'_>,
    func: Option<u32>,
    at: Span,
    expression: &str,
) -> Result<Compiled, String> {
    let running = vm.ir();
    let original = func.map(|f| running.funcs[f as usize].fname.span);
    // The file whose check the copy goes in: the program's own (with a
    // test program's tested file, LN-1590), or the body of the module the
    // routine is in, checked with its own private names (LN-1720).
    let home = match original {
        Some(o) if o.file != 0 && Some(o.file) != s.evaluator.merged => o.file,
        _ => 0,
    };
    let Some(file) = s.sources.files.first() else {
        return Err("the program isn't loaded".into());
    };
    // The expression, in a routine of its own after the program's text:
    // every line past `lines` is the debugger's.
    let lines = file.source.matches('\n').count() as u32 + 1;
    let text = format!(
        "{}\nprocedure {WRAPPER}(void) {{\n    null := {expression};\n    return;\n}} end {WRAPPER};\n",
        file.source
    );
    let mut made: Result<(Span, String), String> = Err(String::new());
    let mut parsed: Option<Function> = None;
    let mut add = |program: &mut Program, file: u16| {
        if file == 0 {
            parsed = take(program, lines);
        }
        if file == home {
            if let Some(wrapper) = parsed.take() {
                made = splice(program, wrapper, original, at);
            }
        }
    };
    let loaded = crate::project::load_spliced(
        &s.evaluator.path,
        &text,
        &s.evaluator.options,
        s.evaluator
            .kept
            .as_ref()
            .map(|kept| crate::project::Earlier {
                kept,
                same_modules: home == 0,
            }),
        &mut add,
    )
    .map_err(|e| format!("cannot check `{expression}`: {}", e.message))?;
    let ours = |d: &Diagnostic| d.file.is_none() && d.span.file == 0 && d.span.line > lines;
    let errors: Vec<&Diagnostic> = loaded
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    let own: Vec<&Diagnostic> = errors.iter().copied().filter(|d| ours(d)).collect();
    if !own.is_empty() {
        return Err(own.iter().map(|d| shown(d)).collect::<Vec<_>>().join("\n"));
    }
    let (statement, routine) = made.map_err(|m| match m.as_str() {
        "" if home != 0 => format!("the debugger couldn't find the module `{expression}` is to be checked in (has a file changed since the launch?)"),
        "" => format!("`{expression}` isn't an expression"),
        _ => m,
    })?;
    if let Some(d) = errors.first() {
        return Err(format!(
            "the debugger couldn't check `{expression}` where the program stopped: {} (line {})",
            shown(d),
            d.span.line
        ));
    }
    let mut ir = crate::ir::lower(&loaded.program);
    // A module's private routine is renamed `module:name` in the merged
    // program (`project.rs`).
    let renamed = format!(":{routine}");
    let found = ir
        .func_index
        .iter()
        .find(|(name, _)| **name == routine || name.ends_with(&renamed))
        .map(|(_, &k)| k);
    let Some(index) = found else {
        return Err(format!(
            "the debugger lost the routine it made for `{expression}`"
        ));
    };
    let Some(mark) = ir.stmts.iter().find(|m| m.span == statement) else {
        return Err(format!(
            "the debugger lost the statement it made for `{expression}`"
        ));
    };
    let (start, end) = (mark.start, mark.end);
    if end < start + 2 || !matches!(ir.code[end as usize - 1], Op::Pop) {
        return Err(format!("`{expression}` gave no value"));
    }
    // The statement's value is left for the debugger, not dropped.
    ir.code[end as usize - 1] = Op::Return;
    let ty = ir.ty(end - 2).clone();
    // A routine the lowering made (an array operation's loop) is the
    // expression's own code.
    let calls = (start..end).any(|k| match ir.code[k as usize] {
        Op::Call(f, ..) => !ir.funcs[f as usize].name.starts_with('#'),
        _ => false,
    });
    // A name by where it is declared; a slot of the lowering's own (a
    // context's `.restarts()`) by its name, which its context gives.
    let locals = match func {
        None => Vec::new(),
        Some(f) => {
            let theirs = &running.funcs[f as usize].locals;
            ir.funcs[index as usize]
                .locals
                .iter()
                .map(|slot| {
                    let mut same = theirs.iter().enumerate().filter(|(_, t)| {
                        t.name.norm == slot.name.norm
                            && (slot.name.span.line == 0 || t.name.span == slot.name.span)
                    });
                    match (same.next(), same.next()) {
                        (Some((j, _)), None) => Some(j),
                        _ => None,
                    }
                })
                .collect()
        }
    };
    let globals = ir
        .global_names
        .iter()
        .map(|g| {
            running
                .global_names
                .iter()
                .position(|t| t.name.span == g.name.span && t.name.norm == g.name.norm)
        })
        .collect();
    let (unit, den) = loaded.program.evaluated.clone().unwrap_or_default();
    Ok(Compiled {
        ir,
        func: index,
        pc: start,
        locals,
        globals,
        ty,
        unit,
        den,
        calls,
    })
}

/// A diagnostic as the debugger reports it.
fn shown(d: &Diagnostic) -> String {
    match &d.help {
        Some(help) => format!("[{}] {}\nhelp: {help}", d.code, d.message),
        None => format!("[{}] {}", d.code, d.message),
    }
}

/// Take out of the program's own file the routine the expression was
/// parsed in (`WRAPPER`, the one item past line `lines`), if it is there.
fn take(program: &mut Program, lines: u32) -> Option<Function> {
    let past = |i: &Item| item_span(i).is_some_and(|s| s.file == 0 && s.line > lines);
    let ours: Vec<usize> = (0..program.items.len())
        .filter(|&k| past(&program.items[k]))
        .collect();
    let &[k] = ours.as_slice() else {
        return None;
    };
    match program.items.remove(k) {
        Item::Function(f) => Some(f),
        _ => None,
    }
}

/// Put the expression where the frame is: take it out of `wrapper`, the
/// routine it was parsed in, and put it in a copy of the routine whose
/// name is at `original` in `program` (the program's own file, or the
/// module the routine is in, LN-1720), before the statement that starts at
/// `at`; for the module values' code, the routine it was parsed in is its
/// own. The statement's place and the routine's name, or why not.
fn splice(
    program: &mut Program,
    mut wrapper: Function,
    original: Option<Span>,
    at: Span,
) -> Result<(Span, String), String> {
    let statement = match &wrapper.body.stmts[..] {
        [Stmt {
            kind: StmtKind::Discard(e),
            span,
        }, Stmt {
            kind:
                StmtKind::Return {
                    value: None,
                    cond: None,
                },
            ..
        }] if wrapper.name.norm == WRAPPER => {
            program.evaluate = Some(e.span);
            *span
        }
        _ => return Err(String::new()),
    };
    let Some(original) = original else {
        program.items.push(Item::Function(wrapper));
        return Ok((statement, WRAPPER.to_string()));
    };
    let Some(mut copy) = program.items.iter().find_map(|i| match i {
        Item::Function(f) if f.name.span == original => Some(f.clone()),
        _ => None,
    }) else {
        return Err("the debugger can't find the stopped routine in the program's text (has the file changed since the launch?)".into());
    };
    let stmt = wrapper.body.stmts.swap_remove(0);
    // The copy is never called, and its result is named by its own name:
    // what it promises (`-- ensures`), how its recursion ends and its
    // proof lines would only be checked again. What it may assume (`--
    // requires`) stays, since the body's checks rest on it, as a call's
    // that needs `x.used() > 0` does (LN-1750).
    copy.name.text = format!("{COPY}{}", copy.name.text);
    copy.name.norm = format!("{COPY}{}", copy.name.norm);
    if let Some(r) = &mut copy.result {
        r.text.clone_from(&copy.name.text);
        r.norm.clone_from(&copy.name.norm);
    }
    copy.ensures.clear();
    copy.decreases.clear();
    copy.recursion = None;
    copy.derives.clear();
    let mut stmt = Some(stmt);
    if !insert(&mut copy.body, at, &mut stmt) {
        // Before the body (an entry check): at its start.
        if let Some(stmt) = stmt.take() {
            copy.body.stmts.insert(0, stmt);
        }
    }
    let name = copy.name.norm.clone();
    program.items.push(Item::Function(copy));
    Ok((statement, name))
}

fn item_span(i: &Item) -> Option<Span> {
    match i {
        Item::Function(f) => Some(f.span),
        Item::Decl(d) => Some(d.span),
        _ => None,
    }
}

/// Put `stmt` before the innermost statement of `block` that the place
/// `at` starts in.
fn insert(block: &mut Block, at: Span, stmt: &mut Option<Stmt>) -> bool {
    let starts_in = |s: Span| {
        s.file == at.file
            && (s.line, s.col) <= (at.line, at.col)
            && (at.line, at.col) < (s.end_line, s.end_col)
    };
    for k in 0..block.stmts.len() {
        if !starts_in(block.stmts[k].span) {
            continue;
        }
        let inner: Vec<&mut Block> = match &mut block.stmts[k].kind {
            StmtKind::Context { arms, default, .. } => arms
                .iter_mut()
                .map(|a| &mut a.body)
                .chain(default.iter_mut())
                .collect(),
            StmtKind::On { branches, .. } => branches.iter_mut().map(|b| &mut b.body).collect(),
            _ => Vec::new(),
        };
        for b in inner {
            if starts_in(b.open.to(b.close)) && insert(b, at, stmt) {
                return true;
            }
        }
        if let Some(stmt) = stmt.take() {
            if matches!(block.stmts[k].kind, StmtKind::Decl(_)) {
                wrap(block, k);
            }
            block.stmts.insert(k, stmt);
        }
        return true;
    }
    false
}

/// Put the statements of `block` from the `k`th, a declaration, in a
/// plain context of their own, so the statement put before them leaves
/// them first in their block, as declarations must be (R97).
fn wrap(block: &mut Block, k: usize) {
    let rest: Vec<Stmt> = block.stmts.drain(k..).collect();
    let (Some(first), Some(last)) = (rest.first(), rest.last()) else {
        return;
    };
    let (open, close) = (first.span, last.span);
    let declared: Vec<String> = rest
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Decl(d) => Some(d.name.norm.clone()),
            _ => None,
        })
        .collect();
    // A declaration's predicates go with it (LN-546).
    let (proofs, kept) = std::mem::take(&mut block.proofs)
        .into_iter()
        .partition(|p| p.of.as_ref().is_some_and(|n| declared.contains(&n.norm)));
    block.proofs = kept;
    let name = Name {
        text: CONTEXT.to_string(),
        norm: CONTEXT.to_string(),
        span: open,
        id: NodeId::NONE,
    };
    block.stmts.push(Stmt {
        kind: StmtKind::Context {
            name: name.clone(),
            each: None,
            arms: Vec::new(),
            default: Some(Block {
                stmts: rest,
                open,
                close,
                proofs,
            }),
            end_name: name,
        },
        span: open.to(close),
    });
}
