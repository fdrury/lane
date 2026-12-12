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
//! Compared: Go's Delve (`dlv dap`) and Python's debugpy speak DAP
//! themselves, as this does, and an editor's extension only starts
//! them; C, Rust and Ada leave debugging to gdb or LLDB reading DWARF
//! (LN-1586), which can't show a unit, a fixed-point delta or a failed
//! check as Lane means them.

pub mod json;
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
use crate::ir::Program as Ir;
use crate::span::Span;
use crate::value::{rt, Value, R};
use crate::vm::{Debugger, Vm};
use json::Json;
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
/// event, which the editor shows in its debug console.
struct Stream {
    wire: Rc<Wire>,
    category: &'static str,
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.wire
            .output(self.category, &String::from_utf8_lossy(buf));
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
}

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
}

/// What a variables reference opens.
enum Node {
    Locals(usize),
    Module,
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
            "threads" => self.wire.respond(
                request,
                Json::obj([(
                    "threads",
                    Json::Arr(vec![Json::obj([
                        ("id", Json::from(1i64)),
                        ("name", Json::from("main")),
                    ])]),
                )]),
            ),
            "setBreakpoints" => {
                let body = self.set_breakpoints(&args, ir);
                self.wire.respond(request, body);
            }
            "setExceptionBreakpoints" => self.wire.respond(request, Json::obj([])),
            "pause" | "configurationDone" => self.wire.respond(request, Json::obj([])),
            "stackTrace" | "scopes" | "variables" | "evaluate" | "exceptionInfo" | "continue"
            | "next" | "stepIn" | "stepOut" => {
                self.wire.fail(request, "the program is not stopped")
            }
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
        let options = crate::project::Options {
            target: None,
            proven: false,
        };
        let loaded = match crate::project::load_with(path, &source, &options) {
            Ok(l) => l,
            Err(e) => {
                return Ok(Prepared::Ended {
                    stderr: format!("{e}\n"),
                    code: e.exit_code(),
                })
            }
        };
        if loaded.tests.is_some() || loaded.has_tasks {
            return Err("a program with tasks can't be debugged yet: its test program runs its steps in logical time (LN-1590)".into());
        }
        let main = args.str_at("main").filter(|m| !m.is_empty());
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
        let exit_codes = match crate::start::find(&loaded.program, &entry) {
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
        let input = match args.str_at("input").filter(|i| !i.is_empty()) {
            None => Vec::new(),
            Some(i) => {
                let at = base.join(i);
                std::fs::read(&at)
                    .map_err(|e| format!("cannot read the input `{}`: {e}", at.display()))?
            }
        };
        let arguments = args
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
        self.sources = loaded.sources;
        Ok(Prepared::Run(Box::new(Launch {
            ir,
            entry,
            base,
            arguments,
            input,
            exit_codes,
            warnings: loaded.diags,
            stop_on_entry: args.get("stopOnEntry").and_then(Json::as_bool) == Some(true),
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
        self.frames = frames_of(vm, top);
        self.refs.clear();
        let mut body = Json::obj([
            ("reason", Json::from(reason)),
            ("threadId", Json::from(1i64)),
            ("allThreadsStopped", Json::from(true)),
        ]);
        self.exception = exception.map(|d| (d.clone(), self.sources.render(d)));
        if let Some((d, text)) = &self.exception {
            body.set(
                "description",
                Json::from(format!("[{}] {}", d.code, d.message)),
            );
            body.set("text", Json::from(text.clone()));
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
        let frames: Vec<Json> = self
            .frames
            .iter()
            .enumerate()
            .skip(start)
            .take(levels)
            .map(|(k, f)| {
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
            ("totalFrames", Json::from(self.frames.len())),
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
        let r = self.reference(Node::Module);
        scopes.push(Json::obj([
            ("name", Json::from("Module values")),
            ("variablesReference", Json::from(r)),
            ("expensive", Json::from(false)),
        ]));
        Json::obj([("scopes", Json::Arr(scopes))])
    }

    /// The locals of frame `frame` that are declared by where it is: its
    /// parameters, and each local whose declaration comes before it.
    fn locals(&self, vm: &Vm<'_>, frame: usize) -> Vec<(usize, Value)> {
        let Some(f) = self.frames.get(frame) else {
            return Vec::new();
        };
        let Some(info) = f.func.and_then(|i| vm.ir().funcs.get(i as usize)) else {
            return Vec::new();
        };
        info.locals
            .iter()
            .enumerate()
            .filter(|(k, slot)| {
                let at = slot.name.span;
                // A slot the lowering made for itself has no place in the
                // source.
                at.line > 0
                    && (*k < info.params as usize
                        || at.file != f.span.file
                        || (at.line, at.col) < (f.from.line, f.from.col))
            })
            .filter_map(|(k, _)| vm.debug_local(f.base, k).map(|v| (k, v.clone())))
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
                Json::from(values::type_name(ty.as_ref(), &value, den, range)),
            ),
            ("evaluateName", Json::from(path.clone())),
            ("variablesReference", Json::from(0i64)),
        ]);
        self.open(&mut v, value, ty, den, path);
        v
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
        let parts = values::parts(&value);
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
    /// value. Enough for hovering.
    fn evaluate(&mut self, vm: &Vm<'_>, args: &Json) -> Result<Json, String> {
        let expression = args.str_at("expression").unwrap_or("").to_string();
        let frame = args.int_at("frameId").unwrap_or(0).max(0) as usize;
        let Some((name, steps)) = values::parse_path(&expression) else {
            return Err(format!("`{expression}` isn't a name or a path into one: only those are shown yet (LN-1591)"));
        };
        let mut found = None;
        if let Some(func) = self.frames.get(frame).and_then(|f| f.func) {
            for (k, v) in self.locals(vm, frame) {
                let slot = &vm.ir().funcs[func as usize].locals[k];
                if slot.name.norm == name {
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
        let Some((value, ty, den, range)) = found else {
            return Err(format!("`{expression}` is not a value here"));
        };
        let range = if steps.is_empty() { range } else { None };
        let Some((value, ty, den)) = values::follow(value, ty, den, &steps, &self.dens) else {
            return Err(format!("`{expression}` is not in the value"));
        };
        let mut body = Json::obj([
            ("result", Json::from(values::show(&value, den, &self.dens))),
            (
                "type",
                Json::from(values::type_name(ty.as_ref(), &value, den, range)),
            ),
            ("variablesReference", Json::from(0i64)),
        ]);
        self.open(&mut body, value, ty, den, expression.trim().to_string());
        Ok(body)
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

impl Debugger for Session {
    fn statement(&mut self, vm: &Vm<'_>, pc: usize) -> R<()> {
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
        let depth = level(vm);
        let at = pc as u32;
        let reason = if self.stop_at.contains(&at) {
            Some("breakpoint")
        } else {
            match self.mode {
                Mode::Run => None,
                Mode::In(reason) => Some(reason),
                Mode::Entry(main) => vm
                    .debug_frames()
                    .first()
                    .is_some_and(|f| f.func == main)
                    .then_some("entry"),
                Mode::Over(d) => (depth <= d).then_some("step"),
                Mode::Out(d) => (depth < d).then_some("step"),
            }
        };
        if let Some(reason) = reason {
            let span = self.starts.get(&at).copied().unwrap_or(vm.ir().spans[pc]);
            self.stop(vm, reason, span, None);
            if self.ended {
                return Err(ended_by_debugger());
            }
        }
        Ok(())
    }
}

/// Run the launched program under the session, then report how it ended
/// as `lane run` would.
fn run(session: &Rc<RefCell<Session>>, wire: &Rc<Wire>, launch: &Launch) {
    let mut out = Stream {
        wire: wire.clone(),
        category: "stdout",
    };
    let mut process = crate::process::Process::new(
        launch.arguments.clone(),
        Box::new(std::io::Cursor::new(launch.input.clone())),
        Box::new(Stream {
            wire: wire.clone(),
            category: "stderr",
        }),
    );
    process.exit_codes = launch.exit_codes.clone();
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
    let (diags, code) = {
        let mut vm = Vm::new(&launch.ir, launch.base.clone(), &mut out);
        vm.process = process;
        vm.attach(session.clone());
        match vm.run_entry(&launch.entry) {
            Ok(()) => (launch.warnings.clone(), Some(vm.process.exit_status)),
            Err(_) if session.borrow().ended => (Vec::new(), None),
            Err(d) => {
                // A failed check stops the program where it failed, with
                // its frames still there to look at, before it ends.
                let d = d.at_run_time();
                session
                    .borrow_mut()
                    .stop(&vm, "exception", d.span, Some(&d));
                if session.borrow().ended {
                    (Vec::new(), None)
                } else {
                    let code = diag::exit::of_failure(std::slice::from_ref(&d));
                    (vec![d], Some(code))
                }
            }
        }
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
/// values theirs counts as the main procedure's level.
fn level(vm: &Vm<'_>) -> usize {
    vm.debug_depth().max(1)
}

/// The stopped program's frames, the innermost first: each at the call
/// it is in, and the innermost at `top`.
fn frames_of(vm: &Vm<'_>, top: Span) -> Vec<FrameInfo> {
    let running = vm.debug_frames();
    if running.is_empty() {
        return vec![FrameInfo {
            name: "module values".into(),
            func: None,
            base: 0,
            span: top,
            from: top,
        }];
    }
    let mut frames = Vec::new();
    for (k, f) in running.iter().enumerate().rev() {
        let (span, from) = match running.get(k + 1) {
            // A caller is at its call, in the innermost statement that
            // holds the call.
            Some(inner) => {
                let call = inner.return_pc.saturating_sub(1);
                let from = vm
                    .ir()
                    .stmts
                    .iter()
                    .filter(|s| s.start <= call && call < s.end)
                    .max_by_key(|s| s.start)
                    .map_or(inner.call_span, |s| s.span);
                (inner.call_span, from)
            }
            None => (top, top),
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
        });
    }
    frames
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
        ("supportsExceptionInfoRequest", Json::from(true)),
        ("supportsTerminateRequest", Json::from(true)),
        ("supportsSteppingGranularity", Json::from(false)),
        ("supportsStepBack", Json::from(false)),
        ("exceptionBreakpointFilters", Json::Arr(Vec::new())),
    ])
}

/// A path made absolute and plain: from the current folder, with `.` and
/// `..` taken out, as an editor names a file.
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
