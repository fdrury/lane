//! `lane debug --dap` (LN-1584, design notes 13.9): Lane's own debugger.
//! It speaks the Debug Adapter Protocol (DAP) on standard input and
//! output, so any editor with a DAP client uses it (VS Code through the
//! Lane extension's `lane` launch type; Neovim, Emacs, Helix and Zed
//! through theirs), and runs the program on the VM, loaded exactly as
//! `lane run` loads it.
//!
//! Two threads. A reader thread reads the client's requests and passes
//! them on over a channel; this thread builds the program and the VM
//! (values share with `Rc`, so they stay on one thread) and answers every
//! request. The VM asks the debugger at the start of each statement
//! (`vm::Debugger`), only in its debugging instance of the loop, so
//! `lane run` is not slowed (LN-1582). While the program runs, the
//! debugger takes the requests that make sense then (a new breakpoint,
//! `pause`, `disconnect`) at each statement; while it is stopped, it waits
//! for requests and answers them from the VM as it stands (the call
//! stack, the locals and module values, `evaluate`).
//!
//! It steps backwards too (`stepBack`, `reverseContinue`, LN-1585): the
//! run is replayed from a snapshot of the VM, with what it read from
//! outside recorded the first time (`replay.rs`). `stepBack` steps back
//! over a call (LN-1602 (b)); `stepBackInto`, a request of Lane's own
//! that DAP doesn't have, steps back into one (LN-1620), as gdb's
//! `reverse-step`, Delve's `rev step` and WinDbg's `t-` do; and
//! `stepBackOut`, another, back out of the routine to the statement that
//! called it (LN-1642), as gdb's `reverse-finish`, Delve's `rev
//! stepout` and WinDbg's `g-u` do.
//!
//! A test program that drives a program with tasks through a scenario
//! (LN-1265) is debugged as `lane run` runs it (LN-1590): each task is a
//! DAP thread of its own, named as the bakery names it, and the scenario
//! is thread 1. A job's frames are under its task's thread, above the
//! scenario's, which waits at its `run_until`; a task with no job running
//! shows one frame that says when it is next released, and its state.
//! A stop holds logical time: nothing runs while the program is stopped,
//! and going on runs the jobs in the order and at the times `lane run`
//! would, so the output is the same. Every stop says the time and whose
//! job it is in, and a `Logical time` scope shows the time, each task's
//! state and next release, and each connection. Step Over at a job's last
//! statement goes where logical time goes next: the next job's first
//! statement (at this instant or a later one), or the scenario's
//! statement after its `run_until`. Step Out of a job goes back to the
//! scenario, after the `run_until`. A step asked on another thread than
//! the one stopped is taken on that thread: on the scenario's, to its
//! next statement; on an idle task's, to its next job. Stepping back
//! crosses jobs (`replay.rs`).
//!
//! Compared: Go's Delve (`dlv dap`) and Python's debugpy speak DAP
//! themselves, as this does, and an editor's extension only starts
//! them; C, Rust and Ada leave debugging to gdb or LLDB reading DWARF
//! (LN-1586), which can't show a unit, a fixed-point delta or a failed
//! check as Lane means them.

mod eval;
pub mod json;
mod replay;
pub(crate) mod values;

#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};

use crate::diag::{self, Diagnostic, Severity};
use crate::ir::{Builtin, Op, Program as Ir, Slot};
use crate::process::Process;
use crate::span::Span;
use crate::tasks::run::Live;
use crate::types::Type;
use crate::value::{rt, Value, R};
use crate::vm::{Debugger, Vm};
use json::Json;
use replay::{Outputs, Snapshot, Snapshots, Tape};
use values::Dens;

/// `lane debug --dap`: serve one debugging session on standard input
/// and output.
pub fn command(args: &[String]) -> ExitCode {
    if args.len() != 1 || args[0] != "--dap" {
        eprintln!("usage: lane debug --dap   (an editor starts it: it speaks the Debug Adapter Protocol on standard input and output)");
        return ExitCode::from(diag::exit::USAGE);
    }
    let input = Box::new(std::io::stdin());
    let output = Box::new(std::io::stdout());
    ExitCode::from(serve(input, output))
}

/// Serve one session: read requests from `input`, write responses and
/// events to `output`, until the client disconnects or `input` ends.
pub fn serve(input: Box<dyn Read + Send>, output: Box<dyn Write>) -> u8 {
    let wire = Rc::new(Wire {
        out: RefCell::new(output),
        seq: Cell::new(1),
    });
    let (tx, rx) = channel();
    std::thread::spawn(move || read_requests(input, tx));
    let session = Rc::new(RefCell::new(Session::new(wire.clone(), rx)));
    let configured = session.borrow_mut().configure();
    match configured {
        None => return 0,
        Some(Prepared::Ended { stderr, code }) => {
            wire.output("stderr", &stderr);
            wire.event(
                "exited",
                Json::obj([("exitCode", Json::from(i64::from(code)))]),
            );
            wire.event("terminated", Json::obj([]));
        }
        Some(Prepared::Run(launch)) => run(&session, &wire, &launch),
    }
    session.borrow_mut().wind_down();
    0
}

/// One message from the client, or the end of its input.
enum Incoming {
    Request(Json),
    Closed,
}

fn read_requests(input: Box<dyn Read + Send>, tx: Sender<Incoming>) {
    let mut input = BufReader::new(input);
    loop {
        match json::read_message(&mut input) {
            Ok(Some(text)) => {
                // A message that isn't JSON can't be answered: it has no
                // `seq` to answer.
                if let Ok(message) = json::parse(&text) {
                    if tx.send(Incoming::Request(message)).is_err() {
                        return;
                    }
                }
            }
            Ok(None) | Err(_) => {
                let _ = tx.send(Incoming::Closed);
                return;
            }
        }
    }
}

/// Where responses and events go: each is numbered (`seq`) and framed.
struct Wire {
    out: RefCell<Box<dyn Write>>,
    seq: Cell<i64>,
}

impl Wire {
    fn send(&self, mut message: Json) {
        let seq = self.seq.get();
        self.seq.set(seq + 1);
        message.set("seq", Json::from(seq));
        // The client is gone if this fails; the reader sees its input end.
        let _ = json::write_message(&mut **self.out.borrow_mut(), &message);
    }

    fn respond(&self, request: &Json, body: Json) {
        self.send(Json::obj([
            ("seq", Json::Null),
            ("type", Json::from("response")),
            (
                "request_seq",
                request.get("seq").cloned().unwrap_or(Json::Null),
            ),
            ("success", Json::from(true)),
            (
                "command",
                request.get("command").cloned().unwrap_or(Json::Null),
            ),
            ("body", body),
        ]));
    }

    fn fail(&self, request: &Json, message: &str) {
        self.send(Json::obj([
            ("seq", Json::Null),
            ("type", Json::from("response")),
            (
                "request_seq",
                request.get("seq").cloned().unwrap_or(Json::Null),
            ),
            ("success", Json::from(false)),
            (
                "command",
                request.get("command").cloned().unwrap_or(Json::Null),
            ),
            ("message", Json::from(message)),
            (
                "body",
                Json::obj([(
                    "error",
                    Json::obj([("id", Json::from(1i64)), ("format", Json::from(message))]),
                )]),
            ),
        ]));
    }

    fn event(&self, event: &str, body: Json) {
        self.send(Json::obj([
            ("seq", Json::Null),
            ("type", Json::from("event")),
            ("event", Json::from(event)),
            ("body", body),
        ]));
    }

    fn output(&self, category: &str, text: &str) {
        if text.is_empty() {
            return;
        }
        self.event(
            "output",
            Json::obj([
                ("category", Json::from(category)),
                ("output", Json::from(text)),
            ]),
        );
    }
}

/// The program's standard output or error: each write is an `output`
/// event, which the editor shows in its debug console, of the bytes it
/// hasn't shown yet (a replay writes them again, LN-1585).
struct Stream {
    wire: Rc<Wire>,
    category: &'static str,
    /// 0 for standard output, 1 for standard error.
    which: usize,
    outputs: Rc<RefCell<Outputs>>,
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let new = self.outputs.borrow_mut().write(self.which, buf.len());
        if new > 0 {
            let text = String::from_utf8_lossy(&buf[buf.len() - new..]);
            self.wire.output(self.category, &text);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What a `launch` made of its program.
enum Prepared {
    /// A program to run.
    Run(Box<Launch>),
    /// A program that ended before it ran (it doesn't check): what `lane
    /// run` writes on standard error, and its exit code.
    Ended { stderr: String, code: u8 },
}

/// A program loaded and lowered, ready to run.
struct Launch {
    ir: Ir,
    entry: String,
    base: PathBuf,
    arguments: Vec<Vec<u8>>,
    input: Vec<u8>,
    exit_codes: Vec<u8>,
    warnings: Vec<Diagnostic>,
    stop_on_entry: bool,
    /// What the ranges proved, for `auditChecks`: a check left out as
    /// proved that fails is a soundness failure (L1090), as `lane run
    /// --audit-checks` reports it.
    ranges: crate::ranges::Report,
    /// For a test program, the scenario that drives the tasks (LN-1590).
    scenario: Option<Scenario>,
}

/// A test program's scenario, ready to drive its system (LN-1265,
/// LN-1590).
struct Scenario {
    system: crate::tasks::System,
    /// The scenario's routine, and the connections it is given.
    index: u32,
    conns: Vec<usize>,
}

/// Standard input, read from the launch's `input` file: shared by every
/// VM a session starts, so a run started again for a replay reads on
/// from where the first stopped.
struct SharedInput(Rc<RefCell<std::io::Cursor<Vec<u8>>>>);

impl Read for SharedInput {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().read(buf)
    }
}

/// What a stop at the start of the run says, when stepping back found
/// nothing before it.
const START: &str = "the start of the program: nothing ran before it";

/// How the program goes on from a stop.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    /// To the next breakpoint.
    Run,
    /// To the next statement at the depth given or shallower (`next`).
    Over(usize),
    /// To the next statement anywhere (`stepIn`, `pause`).
    In(&'static str),
    /// To the main procedure's first statement (`stopOnEntry`): the
    /// module-level values are given theirs first.
    Entry(u32),
    /// To the next statement shallower than the depth given (`stepOut`).
    Out(usize),
    /// To the first statement of task `k`'s next job (a step asked on
    /// the thread of a task with no job running, LN-1590).
    Job(usize),
    /// Back to the position given (`stepBack`, LN-1585), stopping there
    /// for the reason given and nowhere before it.
    To(u64, &'static str),
    /// Looking for the last breakpoint hit before position `to`
    /// (`reverseContinue`), in the stretch that starts at the snapshot at
    /// position `from`: the latest found so far.
    Scan {
        from: u64,
        to: u64,
        found: Option<u64>,
    },
}

/// A frame of the stopped program, the innermost first.
struct FrameInfo {
    name: String,
    /// The routine (an index into `Program::funcs`); `None` for the code
    /// that gives module-level values theirs.
    func: Option<u32>,
    base: usize,
    /// Where it is: the statement it stopped at, or the call it is in.
    span: Span,
    /// Where the statement it is in starts: a local declared before it
    /// is shown.
    from: Span,
    /// The instruction it is at: the statement's first, or its call; a
    /// local is shown if its declaration's block holds it (LN-1593).
    pc: Option<u32>,
    /// The DAP thread it is on: 1 for the main procedure or the scenario,
    /// 2 and on for the tasks (LN-1590).
    thread: i64,
    /// For a task with no job running, the task: the frame is a label that
    /// says when it is next released, with no source.
    idle: Option<usize>,
}

/// What a variables reference opens.
enum Node {
    Locals(usize),
    Module,
    /// The system's time, tasks and connections (LN-1590).
    Time,
    /// A task's state and releases.
    Task(usize),
    Value {
        value: Value,
        ty: Option<crate::types::Type>,
        den: u64,
        path: String,
    },
}

/// A breakpoint as set: the statements it stops at.
struct Breakpoint {
    pcs: Vec<u32>,
}

struct Session {
    wire: Rc<Wire>,
    rx: Receiver<Incoming>,
    /// Requests read but not yet answered: while the program runs, those
    /// that wait for it to stop.
    deferred: VecDeque<Incoming>,
    /// Each source file's path, absolute, numbered as spans number them.
    files: Vec<String>,
    sources: crate::project::Sources,
    dens: Dens,
    /// Each statement start, and the span of the innermost statement
    /// that starts there.
    starts: HashMap<u32, Span>,
    breakpoints: HashMap<String, Vec<Breakpoint>>,
    stop_at: HashSet<u32>,
    next_id: i64,
    mode: Mode,
    /// The client's lines and columns start at 1 (DAP's default).
    lines_from_1: bool,
    columns_from_1: bool,
    /// The person ended the run (`terminate`, `disconnect`), and whether
    /// the client has gone too.
    ended: bool,
    disconnected: bool,
    /// While stopped: the frames, the variables references handed out,
    /// the depth, and the failed check stopped at, if that is why.
    frames: Vec<FrameInfo>,
    refs: Vec<Node>,
    exception: Option<(Diagnostic, String)>,
    /// Each routine's locals: where each is declared and the block it
    /// is declared in (`scopes_of`).
    scopes: Vec<Vec<Option<Scope>>>,
    /// Stepping backwards (LN-1585): the results from outside, the
    /// snapshots, the outputs shown, how many statements have started,
    /// the position stopped at, and the statement each frame was last at.
    tape: Tape,
    snapshots: Snapshots,
    outputs: Rc<RefCell<Outputs>>,
    count: u64,
    here: u64,
    at_depth: Vec<u32>,
    /// At each depth (`level`), the position of the last statement that
    /// started at that depth or shallower: where Step Back goes, as Step
    /// Over goes forward (LN-1602 (b)).
    latest: Vec<Option<u64>>,
    /// That position for the statement stopped at, before it started.
    over_back: Option<u64>,
    /// A stop asked to go back: the position to go back to by restoring
    /// the snapshot before it.
    back: Option<u64>,
    /// The run was started again to go back to this position, whose
    /// snapshot is in the other part of the run (module values or the
    /// main procedure); and whether this run is ending to start again.
    pending: Option<u64>,
    restarting: bool,
    /// The next stop's description.
    note: Option<&'static str>,
    /// `evaluate` of an expression (LN-1591, `eval.rs`).
    evaluator: eval::Evaluator,
    /// Each DAP thread's name, thread 1 first: the main procedure or the
    /// scenario, then each task, as the bakery names it (LN-1590); and the
    /// thread stopped.
    threads: Vec<String>,
    stopped: i64,
    /// The program is a test program driving a program with tasks.
    logical: bool,
}

/// Where a local is declared, and the block its name means something in:
/// its first instruction and one past its last.
#[derive(Debug, Clone, Copy)]
struct Scope {
    declared: u32,
    start: u32,
    end: u32,
}

/// What a variable declared with no value (R112) shows until it is
/// assigned (LN-1592).
const UNASSIGNED: &str = "not assigned yet";

/// A variable not assigned yet, as the variables view shows it.
fn unassigned(name: &str, ty: String) -> Json {
    Json::obj([
        ("name", Json::from(name)),
        ("value", Json::from(UNASSIGNED)),
        ("type", Json::from(ty)),
        ("evaluateName", Json::from(name)),
        ("variablesReference", Json::from(0i64)),
    ])
}

/// The error that ends a run the person ended: never shown.
fn ended_by_debugger() -> Diagnostic {
    rt("L0000", Span::default(), "the debugger ended the program")
}

impl Session {
    fn new(wire: Rc<Wire>, rx: Receiver<Incoming>) -> Session {
        Session {
            wire,
            rx,
            deferred: VecDeque::new(),
            files: Vec::new(),
            sources: crate::project::Sources::default(),
            dens: Dens::default(),
            starts: HashMap::new(),
            breakpoints: HashMap::new(),
            stop_at: HashSet::new(),
            next_id: 1,
            mode: Mode::Run,
            lines_from_1: true,
            columns_from_1: true,
            ended: false,
            disconnected: false,
            frames: Vec::new(),
            refs: Vec::new(),
            exception: None,
            scopes: Vec::new(),
            tape: Tape::default(),
            snapshots: Snapshots::default(),
            outputs: Rc::new(RefCell::new(Outputs::default())),
            count: 0,
            here: 0,
            at_depth: Vec::new(),
            latest: Vec::new(),
            over_back: None,
            back: None,
            pending: None,
            restarting: false,
            note: None,
            evaluator: eval::Evaluator::default(),
            threads: vec!["main".to_string()],
            stopped: 1,
            logical: false,
        }
    }

    /// The next message: one put aside first, then the client's.
    fn next(&mut self) -> Incoming {
        if let Some(m) = self.deferred.pop_front() {
            return m;
        }
        self.rx.recv().unwrap_or(Incoming::Closed)
    }

    /// Answer requests until the program is launched and configured:
    /// `None` if the client left first.
    fn configure(&mut self) -> Option<Prepared> {
        let mut launched: Option<Box<Launch>> = None;
        let mut configured = false;
        loop {
            let request = match self.next() {
                Incoming::Closed => return None,
                Incoming::Request(r) => r,
            };
            let args = request.get("arguments").cloned().unwrap_or(Json::obj([]));
            match request.str_at("command").unwrap_or("") {
                "initialize" => {
                    self.lines_from_1 =
                        args.get("linesStartAt1").and_then(Json::as_bool) != Some(false);
                    self.columns_from_1 =
                        args.get("columnsStartAt1").and_then(Json::as_bool) != Some(false);
                    self.wire.respond(&request, capabilities());
                }
                "launch" => match self.launch(&args) {
                    Err(message) => self.wire.fail(&request, &message),
                    Ok(Prepared::Run(l)) => {
                        self.wire.respond(&request, Json::obj([]));
                        launched = Some(l);
                        self.wire.event("initialized", Json::obj([]));
                        if configured {
                            return launched.map(Prepared::Run);
                        }
                    }
                    Ok(ended) => {
                        self.wire.respond(&request, Json::obj([]));
                        return Some(ended);
                    }
                },
                "configurationDone" => {
                    self.wire.respond(&request, Json::obj([]));
                    configured = true;
                    if launched.is_some() {
                        return launched.map(Prepared::Run);
                    }
                }
                "disconnect" => {
                    self.wire.respond(&request, Json::obj([]));
                    return None;
                }
                _ => {
                    let ir = launched.as_ref().map(|l| &l.ir);
                    self.common(&request, ir);
                }
            }
        }
    }

    /// Answer the requests that need no stopped program: `threads`,
    /// breakpoints, and anything not known.
    fn common(&mut self, request: &Json, ir: Option<&Ir>) {
        let args = request.get("arguments").cloned().unwrap_or(Json::obj([]));
        match request.str_at("command").unwrap_or("") {
            "threads" => {
                let threads = self
                    .threads
                    .iter()
                    .enumerate()
                    .map(|(k, name)| {
                        Json::obj([
                            ("id", Json::from(k as i64 + 1)),
                            ("name", Json::from(name.clone())),
                        ])
                    })
                    .collect();
                self.wire
                    .respond(request, Json::obj([("threads", Json::Arr(threads))]));
            }
            "setBreakpoints" => {
                let body = self.set_breakpoints(&args, ir);
                self.wire.respond(request, body);
            }
            "setExceptionBreakpoints" => self.wire.respond(request, Json::obj([])),
            "pause" | "configurationDone" => self.wire.respond(request, Json::obj([])),
            "stackTrace" | "scopes" | "variables" | "evaluate" | "exceptionInfo" | "continue"
            | "next" | "stepIn" | "stepOut" | "stepBack" | "stepBackInto" | "stepBackOut"
            | "reverseContinue" => self.wire.fail(request, "the program is not stopped"),
            other => self
                .wire
                .fail(request, &format!("`{other}` is not supported")),
        }
    }

    /// Load the program `launch` names, as `lane run` loads it.
    fn launch(&mut self, args: &Json) -> Result<Prepared, String> {
        let Some(program) = args.str_at("program") else {
            return Err("the launch names no `program` (a .lane file)".into());
        };
        let path = Path::new(program);
        let source =
            std::fs::read_to_string(path).map_err(|e| format!("cannot read `{program}`: {e}"))?;
        let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
        // `lane run --target`, `--keep-checks` and `--audit-checks`
        // (LN-1595): the same options, read where `lane run` reads them.
        // The two checks options are set for this thread alone, the one
        // that loads, lowers and runs the program, so a session's choice
        // is its own.
        let flag = |key: &str| -> Result<bool, String> {
            match args.get(key) {
                None | Some(Json::Null) => Ok(false),
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| format!("the launch's `{key}` is true or false")),
            }
        };
        let keep_checks = flag("keepChecks")?;
        let audit_checks = flag("auditChecks")?;
        let target =
            match args.get("target") {
                None | Some(Json::Null) => None,
                Some(t) => match t.as_str() {
                    Some("") => None,
                    Some(t) => Some(t.to_string()),
                    None => return Err(
                        "the launch's `target` is a target's name, as `lane run --target` takes"
                            .into(),
                    ),
                },
            };
        // How much stepping back may keep (LN-1603), in MiB.
        let budget = match args.get("stepBackMemory") {
            None | Some(Json::Null) => replay::BUDGET,
            Some(m) => match m.as_i64() {
                Some(m @ 1..=replay::MAX_BUDGET_MEBIBYTES) => (m as usize) << 20,
                _ => {
                    return Err(format!(
                        "the launch's `stepBackMemory` is a whole number of MiB from 1 to {}; without it, {}",
                        replay::MAX_BUDGET_MEBIBYTES,
                        replay::BUDGET >> 20
                    ))
                }
            },
        };
        self.snapshots.set_budget(budget);
        crate::ranges::set_keep_checks_here(keep_checks);
        crate::ranges::set_audit_here(audit_checks);
        let options = crate::project::Options {
            target,
            proven: false,
        };
        let mut loaded = match crate::project::load_with(path, &source, &options) {
            Ok(l) => l,
            Err(e) => {
                return Ok(Prepared::Ended {
                    stderr: format!("{e}\n"),
                    code: e.exit_code(),
                })
            }
        };
        let main = args.str_at("main").filter(|m| !m.is_empty());
        // A program with tasks has no main of its own: its test program's
        // scenario drives it, as `lane run` says (LN-1265).
        if loaded.has_tasks && loaded.tests.is_none() && main.is_none() {
            let name = loaded.name.as_deref().unwrap_or("?");
            return Err(format!("program `{name}` has tasks, and no main: its steps run in logical time when a test program drives them. Debug its test program, the one the bakery declares with `tests: {name},`, which runs its scenario (LN-1590)"));
        }
        let Some(entry) = loaded.entry(main) else {
            return Err(crate::no_main_of(&loaded, "lane debug"));
        };
        let render = |diags: &[Diagnostic]| -> String {
            diags.iter().map(|d| loaded.sources.render(d)).collect()
        };
        if loaded.diags.iter().any(|d| d.severity == Severity::Error) {
            return Ok(Prepared::Ended {
                stderr: render(&loaded.diags),
                code: diag::exit::of_failure(&loaded.diags),
            });
        }
        // A test program's scenario, checked against the system it drives,
        // as `lane run` checks it (LN-1265).
        let mut scenario = None;
        let found = match (&loaded.tests, &loaded.system) {
            (Some(_), None) => {
                return Ok(Prepared::Ended {
                    stderr: render(&loaded.diags),
                    code: diag::exit::COMPILE,
                })
            }
            (Some(_), Some(system)) => crate::tasks::run::scenario(&loaded.program, system, &entry)
                .map(|(f, conns)| {
                    scenario = Some((system.clone(), f.name.norm.clone(), conns));
                    self.threads = vec![f.name.text.clone()];
                    self.logical = true;
                    self.threads
                        .extend(system.tasks.iter().map(|t| t.name.clone()));
                    f
                }),
            (None, _) => crate::start::find(&loaded.program, &entry),
        };
        let exit_codes = match found {
            Ok(f) if loaded.tests.is_some() && f.result.is_none() => Vec::new(),
            Ok(f) => crate::start::exit_codes(&loaded.program, f).unwrap_or_default(),
            Err(d) => {
                let d = [d];
                return Ok(Prepared::Ended {
                    stderr: render(&d),
                    code: diag::exit::of_failure(&d),
                });
            }
        };
        let ir = crate::ir::lower(&loaded.program);
        let scenario = scenario.map(|(system, name, conns)| Scenario {
            index: ir.func_index[&name],
            system,
            conns,
        });
        let input = match args.str_at("input").filter(|i| !i.is_empty()) {
            None => Vec::new(),
            Some(i) => {
                let at = base.join(i);
                std::fs::read(&at)
                    .map_err(|e| format!("cannot read the input `{}`: {e}", at.display()))?
            }
        };
        let arguments: Vec<Vec<u8>> = args
            .get("args")
            .and_then(Json::as_arr)
            .unwrap_or(&[])
            .iter()
            .map(|a| a.as_str().unwrap_or("").as_bytes().to_vec())
            .collect();
        self.dens = Dens::of(&loaded.program);
        self.files = loaded
            .sources
            .files
            .iter()
            .map(|f| absolute(&f.path))
            .collect();
        self.starts.clear();
        for s in &ir.stmts {
            self.starts.insert(s.start, s.span);
        }
        self.scopes = scopes_of(&ir);
        let ranges = std::mem::take(&mut loaded.program.ranges);
        self.sources = loaded.sources;
        self.evaluator = eval::Evaluator::new(path.to_path_buf(), base.clone(), arguments.clone());
        // A test program is checked with the program it tests as one
        // program, that program's file second (`project::load_with`), so
        // an expression goes in a job's routine as in the scenario's.
        self.evaluator.merged = loaded.tests.as_ref().map(|_| 1);
        self.evaluator.kept = Some(crate::project::Kept::new(loaded.reads.clone()));
        self.evaluator.options = options;
        Ok(Prepared::Run(Box::new(Launch {
            ir,
            entry,
            base,
            arguments,
            input,
            exit_codes,
            warnings: loaded.diags,
            stop_on_entry: args.get("stopOnEntry").and_then(Json::as_bool) == Some(true),
            ranges,
            scenario,
        })))
    }

    /// `setBreakpoints`: each line asked for, moved to the statement that
    /// starts on it, or the next line of its routine that has one.
    fn set_breakpoints(&mut self, args: &Json, ir: Option<&Ir>) -> Json {
        let path = args
            .get("source")
            .and_then(|s| s.str_at("path"))
            .unwrap_or("")
            .to_string();
        let key = comparable(&absolute(&path));
        let file = self.files.iter().position(|f| comparable(f) == key);
        let asked: Vec<u32> = match args.get("breakpoints").and_then(Json::as_arr) {
            Some(bps) => bps
                .iter()
                .filter_map(|b| b.int_at("line"))
                .map(|l| self.line_in(l))
                .collect(),
            None => args
                .get("lines")
                .and_then(Json::as_arr)
                .unwrap_or(&[])
                .iter()
                .filter_map(Json::as_i64)
                .map(|l| self.line_in(l))
                .collect(),
        };
        let mut set = Vec::new();
        let mut shown = Vec::new();
        for line in asked {
            let id = self.next_id;
            self.next_id += 1;
            let found = match (ir, file) {
                (Some(ir), Some(file)) => statements_at(ir, file as u16, line),
                _ => None,
            };
            match found {
                Some((at, pcs)) => {
                    shown.push(Json::obj([
                        ("id", Json::from(id)),
                        ("verified", Json::from(true)),
                        ("line", Json::from(i64::from(self.line_out(at)))),
                    ]));
                    set.push(Breakpoint { pcs });
                }
                None => {
                    let message = match (ir, file) {
                        (None, _) => "the program isn't loaded yet".to_string(),
                        (_, None) => {
                            "this file isn't part of the program being debugged".to_string()
                        }
                        _ => "no statement starts on this line or after it in its routine"
                            .to_string(),
                    };
                    shown.push(Json::obj([
                        ("id", Json::from(id)),
                        ("verified", Json::from(false)),
                        ("line", Json::from(i64::from(self.line_out(line)))),
                        ("message", Json::from(message)),
                    ]));
                }
            }
        }
        self.breakpoints.insert(key, set);
        self.stop_at = self
            .breakpoints
            .values()
            .flatten()
            .flat_map(|b| b.pcs.iter().copied())
            .collect();
        Json::obj([("breakpoints", Json::Arr(shown))])
    }

    fn line_in(&self, line: i64) -> u32 {
        let line = if self.lines_from_1 { line } else { line + 1 };
        u32::try_from(line).unwrap_or(0)
    }

    fn line_out(&self, line: u32) -> u32 {
        if self.lines_from_1 {
            line
        } else {
            line.saturating_sub(1)
        }
    }

    fn column_out(&self, col: u32) -> u32 {
        if self.columns_from_1 {
            col
        } else {
            col.saturating_sub(1)
        }
    }

    /// While the program runs: answer the requests that don't wait for a
    /// stop, in order, up to the first that does.
    fn poll(&mut self) {
        loop {
            if self.deferred.is_empty() {
                match self.rx.try_recv() {
                    Ok(m) => self.deferred.push_back(m),
                    Err(_) => return,
                }
            }
            let command = match self.deferred.front() {
                Some(Incoming::Request(r)) => r.str_at("command").unwrap_or("").to_string(),
                Some(Incoming::Closed) => {
                    self.ended = true;
                    self.disconnected = true;
                    return;
                }
                None => return,
            };
            if !matches!(
                command.as_str(),
                "setBreakpoints"
                    | "setExceptionBreakpoints"
                    | "threads"
                    | "pause"
                    | "disconnect"
                    | "terminate"
                    | "configurationDone"
            ) {
                return;
            }
            let Some(Incoming::Request(request)) = self.deferred.pop_front() else {
                return;
            };
            match command.as_str() {
                "pause" => {
                    self.wire.respond(&request, Json::obj([]));
                    self.mode = Mode::In("pause");
                }
                "disconnect" => {
                    self.wire.respond(&request, Json::obj([]));
                    self.ended = true;
                    self.disconnected = true;
                    return;
                }
                "terminate" => {
                    self.wire.respond(&request, Json::obj([]));
                    self.ended = true;
                    return;
                }
                // Breakpoints are set against the program as lowered,
                // which the VM holds: `statement` sets them with it.
                "setBreakpoints" => {
                    self.deferred.push_front(Incoming::Request(request));
                    return;
                }
                _ => self.common(&request, None),
            }
        }
    }

    /// Stop the program: tell the client why, then answer its requests
    /// until it says to go on.
    fn stop(&mut self, vm: &Vm<'_>, reason: &str, top: Span, exception: Option<&Diagnostic>) {
        let top_pc = self
            .at_depth
            .get(vm.debug_depth())
            .copied()
            .filter(|&pc| pc != u32::MAX);
        let job = job_of(vm);
        self.stopped = job.map_or(1, |(k, _)| k as i64 + 2);
        self.frames = frames_of(vm, top, top_pc, job, &self.at_depth, &self.starts);
        if let Some(live) = vm.process.tasks.as_deref() {
            for k in (0..live.system().tasks.len()).filter(|&k| live.job() != Some(k)) {
                self.frames.push(FrameInfo {
                    name: idle_label(live, k),
                    func: None,
                    base: 0,
                    span: Span::default(),
                    from: Span::default(),
                    pc: None,
                    thread: k as i64 + 2,
                    idle: Some(k),
                });
            }
        }
        self.refs.clear();
        let mut body = Json::obj([
            ("reason", Json::from(reason)),
            ("threadId", Json::from(self.stopped)),
            ("allThreadsStopped", Json::from(true)),
        ]);
        let mut description = self.note.take().map(str::to_string);
        self.exception = exception.map(|d| (d.clone(), self.sources.render(d)));
        if let Some((d, text)) = &self.exception {
            description = Some(format!("[{}] {}", d.code, d.message));
            body.set("text", Json::from(text.clone()));
        }
        // In a program with tasks, when and where in logical time.
        if let Some(live) = vm.process.tasks.as_deref() {
            let said = description.unwrap_or_else(|| format!("Paused on {reason}"));
            description = Some(format!("{said}, {}", whereabouts(live)));
        }
        if let Some(description) = description {
            body.set("description", Json::from(description));
        }
        self.wire.event("stopped", body);
        let depth = level(vm);
        loop {
            let request = match self.next() {
                Incoming::Closed => {
                    self.ended = true;
                    self.disconnected = true;
                    return;
                }
                Incoming::Request(r) => r,
            };
            let args = request.get("arguments").cloned().unwrap_or(Json::obj([]));
            let go = |s: &mut Session, mode: Mode, body: Json| {
                s.mode = mode;
                s.wire.respond(&request, body);
            };
            match request.str_at("command").unwrap_or("") {
                "continue" => {
                    go(
                        self,
                        Mode::Run,
                        Json::obj([("allThreadsContinued", Json::from(true))]),
                    );
                    break;
                }
                // A step asked on a thread that isn't the one stopped
                // (LN-1590): on the scenario's, waiting at its `run_until`,
                // to its next statement; on a task's with no job running,
                // to its next job's first statement.
                command @ ("next" | "stepIn" | "stepOut")
                    if args.int_at("threadId").is_some_and(|t| t != self.stopped) =>
                {
                    let thread = args.int_at("threadId").unwrap_or(1);
                    let idle = usize::try_from(thread - 2)
                        .ok()
                        .filter(|&k| k + 1 < self.threads.len());
                    match (idle, job_of(vm)) {
                        (Some(k), _) if command != "stepOut" => {
                            go(self, Mode::Job(k), Json::obj([]));
                            break;
                        }
                        (Some(k), _) => self.wire.fail(
                            &request,
                            &format!(
                                "`{}` has no job running to step out of: Step Over or Step Into on its thread goes to its next job",
                                self.threads[k + 1]
                            ),
                        ),
                        (None, Some((_, split))) if thread == 1 && command != "stepIn" => {
                            let mode = match command {
                                "next" => Mode::Over(split),
                                _ => Mode::Out(split),
                            };
                            go(self, mode, Json::obj([]));
                            break;
                        }
                        (None, _) if thread == 1 => {
                            go(self, Mode::In("step"), Json::obj([]));
                            break;
                        }
                        _ => self.wire.fail(&request, "there is no such thread"),
                    }
                }
                "next" => {
                    go(self, Mode::Over(depth), Json::obj([]));
                    break;
                }
                "stepIn" => {
                    go(self, Mode::In("step"), Json::obj([]));
                    break;
                }
                "stepOut" => {
                    go(self, Mode::Out(depth), Json::obj([]));
                    break;
                }
                "stepBack" | "stepBackInto" | "stepBackOut" | "reverseContinue"
                    if self.snapshots.len() == 0 =>
                {
                    self.wire.fail(
                        &request,
                        "nothing ran before this: there is nowhere to go back to",
                    );
                }
                // Back out of the routine (`stepBackOut`, Lane's own
                // request, LN-1642), as Step Out goes forward out of it: to
                // the statement in the caller that called it, the last
                // that started at the caller's depth. In the main
                // procedure, or the module values' code, nothing called
                // it: refused, as gdb's `reverse-finish` is in the
                // outermost frame.
                "stepBackOut" if depth <= 1 => {
                    let message = if vm.debug_in_module_values() {
                        "this is the code that gives module values theirs, which no routine called: there is no call to go back out to"
                    } else {
                        "this is the main procedure, which no routine called: there is no call to go back out to (Step Back and Reverse Continue go back in it)"
                    };
                    self.wire.fail(&request, message);
                }
                // Back over a call, as Step Over goes forward over one
                // (LN-1602 (b)): the last statement started at this depth
                // or shallower. Back into one (`stepBackInto`, Lane's own
                // request, LN-1620), as Step Into goes forward into one:
                // the statement that started just before, wherever it is,
                // so into the end of a call that just returned. From a
                // failed check, both go to the statement that failed.
                command @ ("stepBack" | "stepBackInto" | "stepBackOut") => {
                    let target = match (&self.exception, command) {
                        (_, "stepBackOut") => {
                            self.latest.get(depth - 1).copied().flatten().unwrap_or(0)
                        }
                        (Some(_), _) | (None, "stepBackInto") => self.here.saturating_sub(1),
                        (None, _) => self.over_back.unwrap_or(0),
                    };
                    if self.here == 0 {
                        self.note = Some(START);
                    }
                    go(self, Mode::To(target, "step"), Json::obj([]));
                    // A client knows `stepBack` sets the program going; a
                    // request of Lane's own it doesn't, so it is told, as
                    // DAP's `continued` event is for: otherwise VS Code
                    // keeps the old stop on screen and its buttons live
                    // while the run is replayed.
                    if command != "stepBack" {
                        self.wire.event(
                            "continued",
                            Json::obj([
                                ("threadId", Json::from(self.stopped)),
                                ("allThreadsContinued", Json::from(true)),
                            ]),
                        );
                    }
                    self.back = Some(target);
                    break;
                }
                // Back to the last place before this one a breakpoint
                // would have stopped: each stretch between snapshots is
                // replayed, the latest first, until one has a hit.
                "reverseContinue" => {
                    let (mode, back) = match self.here.checked_sub(1) {
                        None => {
                            self.note = Some(START);
                            (Mode::To(0, "step"), 0)
                        }
                        Some(last) => {
                            let from = self.snapshots.before(last).pos;
                            let mode = Mode::Scan {
                                from,
                                to: self.here,
                                found: None,
                            };
                            (mode, from)
                        }
                    };
                    go(self, mode, Json::obj([]));
                    self.back = Some(back);
                    break;
                }
                "disconnect" => {
                    self.wire.respond(&request, Json::obj([]));
                    self.ended = true;
                    self.disconnected = true;
                    break;
                }
                "terminate" => {
                    self.wire.respond(&request, Json::obj([]));
                    self.ended = true;
                    break;
                }
                "stackTrace" => {
                    let body = self.stack_trace(&args);
                    self.wire.respond(&request, body);
                }
                "scopes" => {
                    let body = self.scopes(&args);
                    self.wire.respond(&request, body);
                }
                "variables" => match self.variables(vm, &args) {
                    Ok(body) => self.wire.respond(&request, body),
                    Err(m) => self.wire.fail(&request, &m),
                },
                "evaluate" => match self.evaluate(vm, &args) {
                    Ok(body) => self.wire.respond(&request, body),
                    Err(m) => self.wire.fail(&request, &m),
                },
                "exceptionInfo" => match &self.exception {
                    Some((d, text)) => self.wire.respond(
                        &request,
                        Json::obj([
                            ("exceptionId", Json::from(d.code)),
                            ("description", Json::from(d.message.clone())),
                            ("breakMode", Json::from("always")),
                            (
                                "details",
                                Json::obj([
                                    ("message", Json::from(text.clone())),
                                    ("typeName", Json::from(d.code)),
                                ]),
                            ),
                        ]),
                    ),
                    None => self
                        .wire
                        .fail(&request, "the program didn't stop at a failed check"),
                },
                "setBreakpoints" => {
                    let body = self.set_breakpoints(&args, Some(vm.ir()));
                    self.wire.respond(&request, body);
                }
                "pause" => self.wire.respond(&request, Json::obj([])),
                _ => self.common(&request, Some(vm.ir())),
            }
        }
        self.frames.clear();
        self.refs.clear();
    }

    fn stack_trace(&self, args: &Json) -> Json {
        let start = args.int_at("startFrame").unwrap_or(0).max(0) as usize;
        let levels = match args.int_at("levels").unwrap_or(0) {
            n if n > 0 => n as usize,
            _ => usize::MAX,
        };
        // Each thread's frames (LN-1590), numbered across all threads so a
        // frame's number says which it is.
        let thread = args.int_at("threadId").unwrap_or(self.stopped);
        let theirs: Vec<(usize, &FrameInfo)> = self
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| f.thread == thread)
            .collect();
        let total = theirs.len();
        let frames: Vec<Json> = theirs
            .into_iter()
            .skip(start)
            .take(levels)
            .map(|(k, f)| {
                if f.idle.is_some() {
                    return Json::obj([
                        ("id", Json::from(k)),
                        ("name", Json::from(f.name.clone())),
                        ("line", Json::from(0i64)),
                        ("column", Json::from(0i64)),
                        ("presentationHint", Json::from("label")),
                    ]);
                }
                let mut frame = Json::obj([
                    ("id", Json::from(k)),
                    ("name", Json::from(f.name.clone())),
                    ("line", Json::from(self.line_out(f.span.line))),
                    ("column", Json::from(self.column_out(f.span.col))),
                ]);
                if let Some(path) = self.files.get(f.span.file as usize) {
                    let name = Path::new(path)
                        .file_name()
                        .map_or(path.clone(), |n| n.to_string_lossy().into_owned());
                    frame.set(
                        "source",
                        Json::obj([
                            ("name", Json::from(name)),
                            ("path", Json::from(path.clone())),
                        ]),
                    );
                }
                frame
            })
            .collect();
        Json::obj([
            ("stackFrames", Json::Arr(frames)),
            ("totalFrames", Json::from(total)),
        ])
    }

    fn reference(&mut self, node: Node) -> i64 {
        self.refs.push(node);
        self.refs.len() as i64
    }

    fn scopes(&mut self, args: &Json) -> Json {
        let frame = args.int_at("frameId").unwrap_or(0).max(0) as usize;
        let mut scopes = Vec::new();
        if self.frames.get(frame).is_some_and(|f| f.func.is_some()) {
            let r = self.reference(Node::Locals(frame));
            scopes.push(Json::obj([
                ("name", Json::from("Locals")),
                ("presentationHint", Json::from("locals")),
                ("variablesReference", Json::from(r)),
                ("expensive", Json::from(false)),
            ]));
        }
        if let Some(k) = self.frames.get(frame).and_then(|f| f.idle) {
            let r = self.reference(Node::Task(k));
            scopes.push(Json::obj([
                ("name", Json::from("Task")),
                ("variablesReference", Json::from(r)),
                ("expensive", Json::from(false)),
            ]));
        }
        if self.logical {
            let r = self.reference(Node::Time);
            scopes.push(Json::obj([
                ("name", Json::from("Logical time")),
                ("variablesReference", Json::from(r)),
                ("expensive", Json::from(false)),
            ]));
        }
        let r = self.reference(Node::Module);
        scopes.push(Json::obj([
            ("name", Json::from("Module values")),
            ("variablesReference", Json::from(r)),
            ("expensive", Json::from(false)),
        ]));
        Json::obj([("scopes", Json::Arr(scopes))])
    }

    /// The locals of frame `frame` whose names mean something where it
    /// is: its parameters, and each local declared before it in a block
    /// that holds it (LN-1593), a for-each's item only in its loop. Each
    /// with its value, or `None` if it was declared with no value and
    /// hasn't been assigned (LN-1592).
    fn locals(&self, vm: &Vm<'_>, frame: usize) -> Vec<(usize, Option<Value>)> {
        let Some(f) = self.frames.get(frame) else {
            return Vec::new();
        };
        let Some(func) = f.func else {
            return Vec::new();
        };
        let Some(info) = vm.ir().funcs.get(func as usize) else {
            return Vec::new();
        };
        let scopes = self.scopes.get(func as usize);
        info.locals
            .iter()
            .enumerate()
            .filter(|(k, slot)| {
                let at = slot.name.span;
                // A slot the lowering made for itself has no place in the
                // source.
                if at.line == 0 {
                    return false;
                }
                if *k < info.params as usize {
                    return true;
                }
                match (scopes.and_then(|s| s.get(*k)).copied().flatten(), f.pc) {
                    (Some(s), Some(pc)) => s.start <= pc && pc < s.end && s.declared < pc,
                    // No declaring instruction found, or no instruction to
                    // compare with: by position in the source.
                    _ => at.file != f.span.file || (at.line, at.col) < (f.from.line, f.from.col),
                }
            })
            .filter_map(|(k, _)| {
                let v = vm.debug_local(f.base, k)?;
                Some((k, (!vm.debug_unassigned(f.base, k)).then(|| v.clone())))
            })
            .collect()
    }

    fn variables(&mut self, vm: &Vm<'_>, args: &Json) -> Result<Json, String> {
        let r = args.int_at("variablesReference").unwrap_or(0);
        let start = args.int_at("start").unwrap_or(0).max(0) as usize;
        let count = match args.int_at("count").unwrap_or(0) {
            n if n > 0 => n as usize,
            _ => usize::MAX,
        };
        let Some(node) = usize::try_from(r - 1).ok().and_then(|k| self.refs.get(k)) else {
            return Err("that variable is gone: the program has gone on since".into());
        };
        let mut shown = Vec::new();
        match node {
            Node::Locals(frame) => {
                let frame = *frame;
                let func = self.frames[frame].func.unwrap_or(0) as usize;
                for (k, v) in self.locals(vm, frame) {
                    let slot = &vm.ir().funcs[func].locals[k];
                    let den = self.dens.at(slot.name.span);
                    let range = slot.range;
                    let Some(v) = v else {
                        shown.push(unassigned(
                            &slot.name.text,
                            values::type_name(Some(&slot.ty), &Value::Null, den, range, &self.dens),
                        ));
                        continue;
                    };
                    // A connection is passed as its number in the system:
                    // shown as the connection, not the number (LN-1751).
                    if let Some(i) = connection_of(&slot.ty, &v, vm) {
                        let name = slot.name.text.clone();
                        let live = vm.process.tasks.as_deref().expect("a system");
                        shown.push(self.connection(vm, live, i, &name));
                        continue;
                    }
                    shown.push(self.variable(
                        &slot.name.text,
                        slot.name.text.clone(),
                        v,
                        Some(slot.ty.clone()),
                        den,
                        range,
                    ));
                }
            }
            Node::Module => {
                let globals = vm.debug_globals().to_vec();
                for (slot, v) in vm.ir().global_names.iter().zip(globals) {
                    if slot.name.span.line == 0 {
                        continue;
                    }
                    let den = self.dens.at(slot.name.span);
                    shown.push(self.variable(
                        &slot.name.text,
                        slot.name.text.clone(),
                        v,
                        Some(slot.ty.clone()),
                        den,
                        slot.range,
                    ));
                }
            }
            Node::Time => {
                if let Some(live) = vm.process.tasks.as_deref() {
                    shown = self.logical_time(vm, live);
                }
            }
            Node::Task(k) => {
                let k = *k;
                if let Some(live) = vm.process.tasks.as_deref() {
                    shown = self.task(vm, live, k);
                }
            }
            Node::Value {
                value,
                ty,
                den,
                path,
            } => {
                let (value, ty, den, path) = (value.clone(), ty.clone(), *den, path.clone());
                for part in values::parts_of(&value, ty.as_ref(), den, &self.dens, start, count) {
                    let name = part.name.clone();
                    shown.push(self.variable(
                        &name,
                        format!("{path}{}", part.path),
                        part.value,
                        part.ty,
                        part.den,
                        None,
                    ));
                }
            }
        }
        Ok(Json::obj([("variables", Json::Arr(shown))]))
    }

    /// One variable as the variables view shows it.
    fn variable(
        &mut self,
        name: &str,
        path: String,
        value: Value,
        ty: Option<crate::types::Type>,
        den: u64,
        range: Option<(i128, i128)>,
    ) -> Json {
        let mut v = Json::obj([
            ("name", Json::from(name)),
            ("value", Json::from(values::show(&value, den, &self.dens))),
            (
                "type",
                Json::from(values::type_name(
                    ty.as_ref(),
                    &value,
                    den,
                    range,
                    &self.dens,
                )),
            ),
            ("evaluateName", Json::from(path.clone())),
            ("variablesReference", Json::from(0i64)),
        ]);
        self.open(&mut v, value, ty, den, path);
        v
    }

    /// The `Logical time` scope (LN-1590): the time, which job runs, each
    /// task's next release (opening into its state), and each connection
    /// as a job released now would read it.
    fn logical_time(&mut self, vm: &Vm<'_>, live: &Live) -> Vec<Json> {
        let system = live.system();
        let mut shown = vec![
            label(
                &format!("now__{}_i", system.clock),
                &live.now().to_string(),
                &format!(
                    "the clock, {}: {}",
                    system.clock,
                    match live.job() {
                        Some(_) => "the running job's release",
                        None => "the scenario's time",
                    }
                ),
            ),
            label(
                "running",
                &match live.job() {
                    Some(k) => format!("`{}`'s job", system.tasks[k].name),
                    None => format!("the scenario `{}`", self.threads[0]),
                },
                "",
            ),
        ];
        for (k, task) in system.tasks.iter().enumerate() {
            let kind = if let Some((period, _)) = task.every {
                format!("task, every {period} {}", system.base)
            } else if task.interrupt {
                format!(
                    "interrupt, at least {} {} apart",
                    task.separation, system.base
                )
            } else if task.on.is_some() && task.on == system.health {
                "health step".to_string()
            } else {
                let on = task.on.map_or("", |c| system.conns[c].name.as_str());
                format!("event task on {on}")
            };
            let mut v = label(&task.name, &releases(live, k), &kind);
            let r = self.reference(Node::Task(k));
            v.set("variablesReference", Json::from(r));
            shown.push(v);
        }
        for (i, c) in system.conns.iter().enumerate() {
            // The health step's own fault channel has no name in the
            // program.
            if c.name.starts_with('#') {
                continue;
            }
            let v = self.connection(vm, live, i, &c.name);
            shown.push(v);
        }
        shown
    }

    /// The parameter a routine takes connection `name` by (lowercased):
    /// its item's type, its delta's N and its range (LN-1742). The system
    /// keeps neither the type nor the delta: only a step's, a scenario's or
    /// a procedure's parameter declares them, each the same (L0858).
    fn connection_item(&self, ir: &Ir, name: &str) -> Option<(Type, u64, Option<(i128, i128)>)> {
        ir.funcs.iter().find_map(|f| {
            f.locals[..(f.params as usize).min(f.locals.len())]
                .iter()
                .find_map(|slot| match &slot.ty {
                    Type::Connection(_, item) if slot.name.norm == name => {
                        Some(((**item).clone(), self.dens.at(slot.name.span), slot.range))
                    }
                    _ => None,
                })
        })
    }

    /// Connection `i`, named `shown`, as a variable: a shared value's value
    /// with what is published and not seen yet, or a channel's items,
    /// each as a local of its item's type shows (a fixed-point one as its
    /// real value), with the connection's kind and the item's type
    /// (LN-1742).
    fn connection(&mut self, vm: &Vm<'_>, live: &Live, i: usize, shown: &str) -> Json {
        let c = &live.system().conns[i];
        let found = self.connection_item(vm.ir(), &c.name.to_ascii_lowercase());
        let (item, den, range) = match found {
            Some((item, den, range)) => (Some(item), den, range.or(c.range)),
            None => (None, 0, c.range),
        };
        let (capacity, outside) = (c.capacity, c.outside);
        match c.kind {
            crate::names::ConnKind::Shared => {
                let now = live.shared(i).clone();
                let mut value = values::show(&now, den, &self.dens);
                for (at, v) in live.publishing(i) {
                    value.push_str(&format!(
                        "; {} seen at {at}",
                        values::show(v, den, &self.dens)
                    ));
                }
                let of = values::type_name(item.as_ref(), &now, den, range, &self.dens);
                let ty = if outside {
                    format!("shared value of {of}, written from outside")
                } else {
                    format!("shared value of {of}")
                };
                let mut v = label(shown, &value, &ty);
                v.set("evaluateName", Json::from(shown));
                self.open(&mut v, now, item, den, shown.to_string());
                v
            }
            crate::names::ConnKind::Channel => {
                let (queue, dropped) = live.channel(i);
                let items = Value::array(queue.iter().cloned().collect());
                let of = match &item {
                    Some(t) => values::type_name(Some(t), &Value::Null, den, range, &self.dens),
                    None => "items".to_string(),
                };
                let ty = format!("channel of {of}, capacity {capacity}, {dropped} dropped");
                let mut v = label(shown, &values::show(&items, den, &self.dens), &ty);
                v.set("evaluateName", Json::from(shown));
                let array =
                    item.map(|t| Type::Array(Box::new(t), vec![crate::types::Dim::Dynamic]));
                self.open(&mut v, items, array, den, shown.to_string());
                v
            }
            // A register (LN-561): the simulated device's word.
            crate::names::ConnKind::Device => {
                let (word, bytes) = live.device(i);
                let shown_word = crate::devices::target::hex(word, (bytes * 2) as usize);
                let mut v = label(
                    shown,
                    &shown_word,
                    &format!("device register, {} bits", bytes * 8),
                );
                v.set("evaluateName", Json::from(shown));
                v
            }
        }
    }

    /// A task's state, as its next job is given it, and its releases.
    fn task(&mut self, vm: &Vm<'_>, live: &Live, k: usize) -> Vec<Json> {
        let mut shown = Vec::new();
        if let Some(state) = live.state(k) {
            let step = &vm.ir().funcs[live.step(k) as usize];
            match step.locals.first() {
                Some(slot) => {
                    let den = self.dens.at(slot.name.span);
                    shown.push(self.variable(
                        &slot.name.text,
                        slot.name.text.clone(),
                        state.clone(),
                        Some(slot.ty.clone()),
                        den,
                        slot.range,
                    ));
                }
                None => shown.push(label("state", &values::show(state, 0, &self.dens), "")),
            }
        }
        let last = live
            .last_release(k)
            .map_or("not yet".to_string(), |t| t.to_string());
        shown.push(label("last release", &last, ""));
        shown.push(label("next", &releases(live, k), ""));
        let task = &live.system().tasks[k];
        shown.push(label(
            "priority",
            &task.priority.to_string(),
            "0 is the highest (LN-506)",
        ));
        shown
    }

    /// Give `v` a reference to open its value by, if it opens.
    fn open(
        &mut self,
        v: &mut Json,
        value: Value,
        ty: Option<crate::types::Type>,
        den: u64,
        path: String,
    ) {
        let parts = values::parts(&value, &self.dens);
        if parts == 0 {
            return;
        }
        let indexed = values::indexed(&value);
        let r = self.reference(Node::Value {
            value,
            ty,
            den,
            path,
        });
        v.set("variablesReference", Json::from(r));
        v.set(
            if indexed {
                "indexedVariables"
            } else {
                "namedVariables"
            },
            Json::from(parts),
        );
    }

    /// `evaluate`: a name, or a path into one (`probe.level__metres_q`,
    /// `grid__count_i[first + 2]`), of a local of the frame or a module
    /// value, read from the frame; any other expression is checked and
    /// run as Lane runs it (`eval.rs`, LN-1591).
    fn evaluate(&mut self, vm: &Vm<'_>, args: &Json) -> Result<Json, String> {
        let expression = args.str_at("expression").unwrap_or("").to_string();
        let frame = args.int_at("frameId").unwrap_or(0).max(0) as usize;
        let context = args.str_at("context").unwrap_or("repl").to_string();
        let Some((name, steps)) = values::parse_path(&expression) else {
            return eval::evaluate(self, vm, frame, &expression, &context);
        };
        let mut found = None;
        if let Some(func) = self.frames.get(frame).and_then(|f| f.func) {
            for (k, v) in self.locals(vm, frame) {
                let slot = &vm.ir().funcs[func as usize].locals[k];
                if slot.name.norm == name {
                    let Some(v) = v else {
                        let den = self.dens.at(slot.name.span);
                        let ty = values::type_name(
                            Some(&slot.ty),
                            &Value::Null,
                            den,
                            slot.range,
                            &self.dens,
                        );
                        return Ok(Json::obj([
                            ("result", Json::from(UNASSIGNED)),
                            ("type", Json::from(ty)),
                            ("variablesReference", Json::from(0i64)),
                        ]));
                    };
                    // A connection parameter, as the connection (LN-1751).
                    if let (Some(i), true) = (connection_of(&slot.ty, &v, vm), steps.is_empty()) {
                        let name = slot.name.text.clone();
                        let live = vm.process.tasks.as_deref().expect("a system");
                        let shown = self.connection(vm, live, i, &name);
                        let mut body = Json::obj([("result", Json::Null)]);
                        for (from, to) in [
                            ("value", "result"),
                            ("type", "type"),
                            ("variablesReference", "variablesReference"),
                            ("indexedVariables", "indexedVariables"),
                            ("namedVariables", "namedVariables"),
                        ] {
                            if let Some(v) = shown.get(from) {
                                body.set(to, v.clone());
                            }
                        }
                        return Ok(body);
                    }
                    found = Some((
                        v,
                        Some(slot.ty.clone()),
                        self.dens.at(slot.name.span),
                        slot.range,
                    ));
                }
            }
        }
        if found.is_none() {
            let ir = vm.ir();
            if let Some(at) = ir.global_names.iter().position(|g| g.name.norm == name) {
                let slot = &ir.global_names[at];
                if let Some(v) = vm.debug_globals().get(at) {
                    found = Some((
                        v.clone(),
                        Some(slot.ty.clone()),
                        self.dens.at(slot.name.span),
                        slot.range,
                    ));
                }
            }
        }
        // Not a value's name (a member, a constant expression), or a step
        // the frame can't take (an index past the end): Lane says what it
        // is. Hovering a word that isn't a value's name stays cheap.
        let Some((value, ty, den, range)) = found else {
            if context == "hover" && steps.is_empty() {
                return Err(format!("`{expression}` is not a value here"));
            }
            return eval::evaluate(self, vm, frame, &expression, &context);
        };
        let range = if steps.is_empty() { range } else { None };
        let (value, ty, den) = match values::follow(value, ty, den, &steps, &self.dens) {
            Ok(found) => found,
            Err(Some(why)) => return Err(format!("`{expression}`: {why}")),
            // Not a step the value takes: Lane says what the text is.
            Err(None) => return eval::evaluate(self, vm, frame, &expression, &context),
        };
        let mut body = Json::obj([
            ("result", Json::from(self.result(&value, den, &context))),
            (
                "type",
                Json::from(values::type_name(
                    ty.as_ref(),
                    &value,
                    den,
                    range,
                    &self.dens,
                )),
            ),
            ("variablesReference", Json::from(0i64)),
        ]);
        self.open(&mut body, value, ty, den, expression.trim().to_string());
        Ok(body)
    }

    /// An evaluated value as `context` shows it: Copy Value (`clipboard`)
    /// takes every item of an array or a collection, up to
    /// `values::CLIPBOARD_ITEMS` in all, where the views show the first 8
    /// (LN-1726).
    fn result(&self, value: &Value, den: u64, context: &str) -> String {
        match context {
            "clipboard" => values::show_all(value, den, &self.dens),
            _ => values::show(value, den, &self.dens),
        }
    }

    /// The program ended: answer until the client disconnects.
    fn wind_down(&mut self) {
        while !self.disconnected {
            let request = match self.next() {
                Incoming::Closed => return,
                Incoming::Request(r) => r,
            };
            match request.str_at("command").unwrap_or("") {
                "disconnect" => {
                    self.wire.respond(&request, Json::obj([]));
                    return;
                }
                "terminate" => self.wire.respond(&request, Json::obj([])),
                _ => self.common(&request, None),
            }
        }
    }
}

impl Session {
    /// A run (the first, or one started again to go back) begins: nothing
    /// has started, read or been written yet.
    fn begin_run(&mut self) {
        self.count = 0;
        self.tape.at = 0;
        self.outputs.borrow_mut().written = [0, 0];
        self.at_depth.clear();
        self.latest.clear();
    }

    /// Put the VM back as it was at the snapshot before position
    /// `target`: the instruction to go on from.
    fn restore(&mut self, vm: &mut Vm<'_>, target: u64) -> usize {
        let snap = self.snapshots.before(target);
        vm.debug_restore(&snap.state);
        // The system's tasks, connections and time too (LN-1590).
        vm.process.tasks.clone_from(&snap.live);
        self.count = snap.pos + 1;
        self.tape.at = snap.tape_at;
        self.outputs.borrow_mut().written = snap.written;
        self.at_depth.clone_from(&snap.starts);
        self.latest.clone_from(&snap.latest);
        snap.pc
    }

    /// At position `pos`, the statement at `pc`: stop if the mode says
    /// to, and answer the person. A position to go back to, if that is
    /// what they asked for.
    fn decide(&mut self, vm: &Vm<'_>, pc: usize, pos: u64) -> Option<u64> {
        let at = pc as u32;
        let depth = level(vm);
        let reason = match self.mode {
            Mode::To(target, reason) => (pos >= target).then_some(reason),
            Mode::Scan { from, to, found } => {
                let found = match self.stop_at.contains(&at) && pos < to {
                    true => Some(pos),
                    false => found,
                };
                if pos + 1 < to {
                    self.mode = Mode::Scan { from, to, found };
                    return None;
                }
                // The stretch is replayed: go to its last hit, or look in
                // the stretch before it.
                let (target, reason) = match found {
                    Some(p) => (p, "breakpoint"),
                    None if from == 0 => {
                        self.note = Some(START);
                        (0, "step")
                    }
                    None => {
                        let before = self.snapshots.before(from - 1).pos;
                        self.mode = Mode::Scan {
                            from: before,
                            to: from,
                            found: None,
                        };
                        return Some(before);
                    }
                };
                if target != pos {
                    self.mode = Mode::To(target, reason);
                    return Some(target);
                }
                Some(reason)
            }
            _ if self.stop_at.contains(&at) => Some("breakpoint"),
            Mode::Run => None,
            Mode::In(reason) => Some(reason),
            Mode::Entry(main) => vm
                .debug_frames()
                .first()
                .is_some_and(|f| f.func == main)
                .then_some("entry"),
            Mode::Over(d) => (depth <= d).then_some("step"),
            Mode::Out(d) => (depth < d).then_some("step"),
            Mode::Job(k) => job_of(vm).is_some_and(|(j, _)| j == k).then_some("step"),
        };
        let reason = reason?;
        self.here = pos;
        let span = self.starts.get(&at).copied().unwrap_or(vm.ir().spans[pc]);
        self.stop(vm, reason, span, None);
        self.back.take()
    }

    /// The run failed a check: stop where it failed. A position to go back
    /// to, if the person asked to.
    fn failed(&mut self, vm: &Vm<'_>, d: &Diagnostic) -> Option<u64> {
        self.here = self.count;
        self.stop(vm, "exception", d.span, Some(d));
        self.back.take()
    }
}

impl Debugger for Session {
    fn statement(&mut self, vm: &mut Vm<'_>, pc: usize) -> R<usize> {
        self.poll();
        // A breakpoint set while running waits in `deferred` for the
        // program it is set against.
        while let Some(Incoming::Request(r)) = self.deferred.front() {
            if r.str_at("command") != Some("setBreakpoints") {
                break;
            }
            let Some(Incoming::Request(r)) = self.deferred.pop_front() else {
                break;
            };
            let args = r.get("arguments").cloned().unwrap_or(Json::obj([]));
            let body = self.set_breakpoints(&args, Some(vm.ir()));
            self.wire.respond(&r, body);
            self.poll();
        }
        if self.ended {
            return Err(ended_by_debugger());
        }
        let mut pc = pc;
        match self.pending {
            // Started again to go back to a snapshot of a later stretch
            // (`replay.rs`): the run goes there first, silently (the
            // module values' code before the main procedure; in a program
            // with tasks, the jobs and the scenario before that job).
            Some(target) => {
                if self.snapshots.before(target).stretch != stretch(vm) {
                    return Ok(pc);
                }
                self.pending = None;
                pc = self.restore(vm, target);
            }
            None => self.count += 1,
        }
        loop {
            let pos = self.count - 1;
            let depth = vm.debug_depth();
            self.at_depth.resize(depth + 1, u32::MAX);
            self.at_depth[depth] = pc as u32;
            let here = stretch(vm);
            if self.snapshots.due(pos, here) {
                let written = self.outputs.borrow().written;
                self.snapshots.take(
                    Snapshot::new(
                        pos,
                        pc,
                        vm.debug_state(),
                        self.tape.at,
                        written,
                        self.at_depth.clone(),
                        self.latest.clone(),
                        here,
                        vm.process.tasks.clone(),
                    ),
                    self.tape.bytes(),
                );
            }
            // The last statement at this depth or shallower before this
            // one, then this one is it, at this depth and every deeper one.
            let lv = level(vm);
            if self.latest.len() <= lv {
                let fill = self.latest.last().copied().flatten();
                self.latest.resize(lv + 1, fill);
            }
            self.over_back = self.latest[lv];
            for slot in &mut self.latest[lv..] {
                *slot = Some(pos);
            }
            let back = self.decide(vm, pc, pos);
            if self.ended {
                return Err(ended_by_debugger());
            }
            let Some(target) = back else {
                return Ok(pc);
            };
            if self.snapshots.before(target).stretch == here {
                pc = self.restore(vm, target);
                continue;
            }
            // The snapshot is in an earlier stretch (the module values'
            // code, from the main procedure; an earlier job or part of the
            // scenario): start the run again (`run`).
            self.pending = Some(target);
            self.restarting = true;
            return Err(ended_by_debugger());
        }
    }

    fn replayed(&mut self, _b: Builtin) -> Option<R<Option<Value>>> {
        self.tape.replayed()
    }

    fn record(&mut self, b: Builtin, result: &R<Option<Value>>) {
        self.tape.record(b, result);
    }
}

/// Run the launched program under the session, then report how it ended
/// as `lane run` would. A run is started again, its files handed on, when
/// the person goes back to a snapshot the running VM can't be put back to.
fn run(session: &Rc<RefCell<Session>>, wire: &Rc<Wire>, launch: &Launch) {
    let outputs = session.borrow().outputs.clone();
    let stream = |category, which| Stream {
        wire: wire.clone(),
        category,
        which,
        outputs: outputs.clone(),
    };
    let input = Rc::new(RefCell::new(std::io::Cursor::new(launch.input.clone())));
    let main = launch
        .ir
        .func_index
        .get(&launch.entry.to_ascii_lowercase())
        .copied();
    session.borrow_mut().mode = match (launch.stop_on_entry, main) {
        (true, Some(main)) => Mode::Entry(main),
        (true, None) => Mode::In("entry"),
        _ => Mode::Run,
    };
    let mut files: Option<Process<'static>> = None;
    let (diags, code) = loop {
        let mut out = stream("stdout", 0);
        let mut process = Process::new(
            launch.arguments.clone(),
            Box::new(SharedInput(input.clone())),
            Box::new(stream("stderr", 1)),
        );
        process.exit_codes = launch.exit_codes.clone();
        if let Some(mut f) = files.take() {
            f.hand_over_files(&mut process);
        }
        session.borrow_mut().begin_run();
        let mut vm = Vm::new(&launch.ir, launch.base.clone(), &mut out);
        vm.process = process;
        vm.attach(session.clone());
        let result = match &launch.scenario {
            None => vm.run_entry(&launch.entry),
            // A test program: its scenario drives the tasks in logical
            // time, as `lane run` runs it (LN-1590).
            Some(s) => crate::tasks::run::start(&mut vm, &s.system)
                .and_then(|()| crate::tasks::run::drive(&mut vm, s.index, &s.conns))
                .map(|_| ()),
        };
        let again = std::mem::take(&mut session.borrow_mut().restarting);
        let ended = match result {
            _ if again => None,
            Ok(()) => Some((launch.warnings.clone(), Some(vm.process.exit_status))),
            Err(_) if session.borrow().ended => Some((Vec::new(), None)),
            Err(d) => {
                // A failed check stops the program where it failed, with
                // its frames still there to look at, before it ends; with
                // `auditChecks`, one the ranges proved is a soundness
                // failure, as `lane run --audit-checks` says.
                let d = crate::ranges::audit_remap(&launch.ranges, d).at_run_time();
                let back = session.borrow_mut().failed(&vm, &d);
                let mut s = session.borrow_mut();
                match back {
                    _ if s.ended => Some((Vec::new(), None)),
                    Some(target) => {
                        s.pending = Some(target);
                        None
                    }
                    None => {
                        let code = diag::exit::of_failure(std::slice::from_ref(&d));
                        Some((vec![d], Some(code)))
                    }
                }
            }
        };
        if let Some(ended) = ended {
            break ended;
        }
        let mut kept = Process::new(
            Vec::new(),
            Box::new(std::io::empty()),
            Box::new(std::io::sink()),
        );
        vm.process.hand_over_files(&mut kept);
        files = Some(kept);
    };
    let s = session.borrow();
    let stderr: String = diags.iter().map(|d| s.sources.render(d)).collect();
    wire.output("stderr", &stderr);
    if let Some(code) = code {
        wire.event(
            "exited",
            Json::obj([("exitCode", Json::from(i64::from(code)))]),
        );
    }
    wire.event("terminated", Json::obj([]));
}

/// How deep the program is, for stepping: the code that gives module
/// values theirs counts as the main procedure's level, and a routine it
/// calls one deeper, as a routine the main procedure calls is (LN-1700).
fn level(vm: &Vm<'_>) -> usize {
    if vm.debug_in_module_values() {
        vm.debug_depth() + 1
    } else {
        vm.debug_depth().max(1)
    }
}

/// The stopped program's frames, the innermost first: each at the call
/// it is in, and the innermost at `top`, in the statement that starts at
/// `top_pc`. Below a routine the module values' code called, that code,
/// at the call (LN-1701). In a program with tasks, while task `k`'s job
/// runs (`job`, its step's frame at `split`), the job's frames are on its
/// thread, and the scenario's below them on thread 1, the innermost at
/// the statement it was last at (`at_depth`), its `run_until` (LN-1590).
fn frames_of(
    vm: &Vm<'_>,
    top: Span,
    top_pc: Option<u32>,
    job: Option<(usize, usize)>,
    at_depth: &[u32],
    starts: &HashMap<u32, Span>,
) -> Vec<FrameInfo> {
    let running = vm.debug_frames();
    if running.is_empty() {
        return vec![FrameInfo {
            name: "module values".into(),
            func: None,
            base: 0,
            span: top,
            from: top,
            pc: top_pc,
            thread: 1,
            idle: None,
        }];
    }
    // A caller is at its call, in the innermost statement that holds the
    // call.
    let at_call = |inner: &crate::vm::FrameView| {
        let call = inner.return_pc.saturating_sub(1);
        let from = vm
            .ir()
            .stmts
            .iter()
            .filter(|s| s.start <= call && call < s.end)
            .max_by_key(|s| s.start)
            .map_or(inner.call_span, |s| s.span);
        (inner.call_span, from)
    };
    let split = job.map(|(_, split)| split);
    let mut frames = Vec::new();
    for (k, f) in running.iter().enumerate().rev() {
        let thread = match job {
            Some((task, split)) if k >= split => task as i64 + 2,
            _ => 1,
        };
        // The scenario's innermost frame waits in the statement that ran
        // the job, which no call of the VM's marks.
        let inner = running.get(k + 1).filter(|_| Some(k + 1) != split);
        let (pc, span, from) = match inner {
            Some(inner) => {
                let (span, from) = at_call(inner);
                (Some(inner.return_pc.saturating_sub(1)), span, from)
            }
            None if Some(k + 1) == split => {
                let pc = at_depth.get(k + 1).copied().filter(|&pc| pc != u32::MAX);
                let span = pc.and_then(|pc| starts.get(&pc)).copied().unwrap_or(top);
                (pc, span, span)
            }
            None => (top_pc, top, top),
        };
        let name = vm
            .ir()
            .funcs
            .get(f.func as usize)
            .map_or("?".to_string(), |info| info.fname.text.clone());
        frames.push(FrameInfo {
            name,
            func: Some(f.func),
            base: f.base,
            span,
            from,
            pc,
            thread,
            idle: None,
        });
    }
    if vm.debug_in_module_values() {
        let (span, from) = at_call(&running[0]);
        frames.push(FrameInfo {
            name: "module values".into(),
            func: None,
            base: 0,
            span,
            from,
            pc: Some(running[0].return_pc.saturating_sub(1)),
            thread: 1,
            idle: None,
        });
    }
    frames
}

/// In a program with tasks, the task whose job is running and the place
/// of its step's frame among the VM's (above the scenario's): the first
/// after the scenario's that no call of the VM's made (LN-1590).
fn job_of(vm: &Vm<'_>) -> Option<(usize, usize)> {
    let k = vm.process.tasks.as_deref()?.job()?;
    let split = vm
        .debug_frames()
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, f)| f.return_pc == u32::MAX)?
        .0;
    Some((k, split))
}

/// Which stretch of the run the VM is in (`replay.rs`): the module values'
/// code is 0; the main procedure is 1, and in a program with tasks each
/// job and each part of the scenario between jobs after it is one more
/// (LN-1590). The VM can be put back to a snapshot of the stretch it is
/// in, and to no other.
fn stretch(vm: &Vm<'_>) -> u64 {
    if vm.debug_in_module_values() {
        return 0;
    }
    1 + vm.process.tasks.as_deref().map_or(0, Live::stretch)
}

/// When and where in logical time the program is, for a stop's
/// description: `at 10000 microseconds, in `idle_control`'s job`.
fn whereabouts(live: &Live) -> String {
    let system = live.system();
    let place = match live.job() {
        Some(k) => format!("in `{}`'s job", system.tasks[k].name),
        None => "in the scenario".to_string(),
    };
    format!("at {} {}, {place}", live.now(), system.base)
}

/// Task `k`'s next release, as the `Logical time` scope says it.
fn releases(live: &Live, k: usize) -> String {
    let system = live.system();
    let task = &system.tasks[k];
    if live.job() == Some(k) {
        return format!("running, released at {}", live.now());
    }
    match (live.next_release(k), task.on) {
        (Some(t), _) => format!("next released at {t}"),
        (None, Some(c)) if Some(c) == system.health => "waiting for a fault".to_string(),
        (None, Some(c)) => format!("waiting for an item on {}", system.conns[c].name),
        (None, None) if task.interrupt => "waiting to be raised".to_string(),
        (None, None) => "not released again".to_string(),
    }
}

/// The frame shown on the thread of a task with no job running.
fn idle_label(live: &Live, k: usize) -> String {
    format!("no job running: {}", releases(live, k))
}

/// The connection a value of type `ty` is, if it is one: a connection
/// parameter holds its number in the running system (`tasks::run`).
fn connection_of(ty: &Type, v: &Value, vm: &Vm<'_>) -> Option<usize> {
    let live = vm.process.tasks.as_deref()?;
    match (ty, v) {
        (Type::Connection(..), Value::Int(i)) => usize::try_from(*i)
            .ok()
            .filter(|&i| i < live.system().conns.len()),
        _ => None,
    }
}

/// A line of the `Logical time` and `Task` scopes: a name, a value and a
/// type, which opens into nothing and is no expression to evaluate.
fn label(name: &str, value: &str, ty: &str) -> Json {
    Json::obj([
        ("name", Json::from(name)),
        ("value", Json::from(value)),
        ("type", Json::from(ty)),
        ("variablesReference", Json::from(0i64)),
    ])
}

/// Each routine's locals: the first instruction that declares each, and
/// the block it is declared in, the innermost of `Program::blocks` that
/// holds the declaration; a for-each's item is declared in its loop's own
/// code, so its block is the loop (LN-1593). `None` for a parameter or a
/// slot no instruction declares.
fn scopes_of(ir: &Ir) -> Vec<Vec<Option<Scope>>> {
    let innermost = |spans: &mut dyn Iterator<Item = (u32, u32)>, at: u32| {
        spans
            .filter(|&(start, end)| start <= at && at < end)
            .min_by_key(|&(start, end)| end - start)
    };
    ir.funcs
        .iter()
        .map(|f| {
            let mut scopes = vec![None; f.locals.len()];
            for at in f.entry..f.end.min(ir.code.len() as u32) {
                let (slot, each) = match ir.code[at as usize] {
                    Op::Declare(Slot::Local(k), _) | Op::DeclareView(Slot::Local(k), _) => {
                        (k, false)
                    }
                    Op::EachItem(_, _, k) => (k, true),
                    _ => continue,
                };
                let Some(scope @ None) = scopes.get_mut(slot as usize) else {
                    continue;
                };
                let block = if each {
                    innermost(&mut ir.stmts.iter().map(|s| (s.start, s.end)), at)
                } else {
                    innermost(&mut ir.blocks.iter().map(|b| (b.0, b.1)), at)
                };
                let (start, end) = block.unwrap_or((f.entry, f.end));
                *scope = Some(Scope {
                    declared: at,
                    start,
                    end,
                });
            }
            scopes
        })
        .collect()
}

/// The statements a breakpoint on `line` of file `file` stops at: those
/// that start on it; or else the statement written over several lines
/// that the line is inside, if no statement is inside that one (LN-1596,
/// decided (b): a record's field, a list's item, a call's argument stops
/// where its statement starts, a line above); or else those on the next
/// line of the same routine that has one (a blank line, a comment, or a
/// line of a context's that no statement of its own starts on). The line
/// it is on, and their first instructions.
fn statements_at(ir: &Ir, file: u16, line: u32) -> Option<(u32, Vec<u32>)> {
    let on = |l: u32| -> Vec<u32> {
        let mut pcs: Vec<u32> = ir
            .stmts
            .iter()
            .filter(|s| s.span.file == file && s.span.line == l)
            .map(|s| s.start)
            .collect();
        pcs.sort_unstable();
        pcs.dedup();
        pcs
    };
    let pcs = on(line);
    if !pcs.is_empty() {
        return Some((line, pcs));
    }
    // The innermost statement written over the line, if it holds no
    // statement of its own: a context's lines go on to the next statement,
    // which runs each time round, not the context's start, which runs once.
    let inside = ir
        .stmts
        .iter()
        .filter(|s| s.span.file == file && s.span.line < line && line <= s.span.end_line)
        .max_by_key(|s| s.start);
    if let Some(s) = inside {
        let holds = ir
            .stmts
            .iter()
            .any(|t| s.start < t.start && t.start < s.end);
        if !holds {
            return Some((s.span.line, on(s.span.line)));
        }
    }
    // The routine the line is in: from its signature to its last
    // statement.
    let func = ir.funcs.iter().find(|f| {
        f.span.file == file
            && f.span.line <= line
            && ir
                .stmts
                .iter()
                .filter(|s| s.span.file == file && f.entry <= s.start && s.start < f.end)
                .any(|s| s.span.line >= line)
    })?;
    let next = ir
        .stmts
        .iter()
        .filter(|s| s.span.file == file && func.entry <= s.start && s.start < func.end)
        .map(|s| s.span.line)
        .filter(|&l| l > line)
        .min()?;
    Some((next, on(next)))
}

/// What the client gets told the debugger does.
fn capabilities() -> Json {
    Json::obj([
        ("supportsConfigurationDoneRequest", Json::from(true)),
        ("supportsEvaluateForHovers", Json::from(true)),
        ("supportsClipboardContext", Json::from(true)),
        ("supportsExceptionInfoRequest", Json::from(true)),
        ("supportsTerminateRequest", Json::from(true)),
        ("supportsSteppingGranularity", Json::from(false)),
        ("supportsStepBack", Json::from(true)),
        ("exceptionBreakpointFilters", Json::Arr(Vec::new())),
    ])
}

/// A path made absolute and plain: from the current folder, with `.` and
/// `..` taken out, as an editor names a file. The loader names every file
/// from the program's path as given (a test program's tested file too,
/// LN-1740), so none is a canonical Windows path (`\\?\C:\...`).
fn absolute(path: &str) -> String {
    let p = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
    let mut plain = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                plain.pop();
            }
            c => plain.push(c.as_os_str()),
        }
    }
    plain.to_string_lossy().into_owned()
}

/// A path as two that name the same file compare: Windows's paths are
/// alike whatever their case and slashes.
fn comparable(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/").to_ascii_lowercase()
    } else {
        path.to_string()
    }
}
