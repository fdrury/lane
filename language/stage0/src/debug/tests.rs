//! Tests of `lane debug --dap` (LN-1584): a client drives the server
//! over pipes, as an editor does, request by request, waiting for each
//! response and event, on small programs written to a folder of their own.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use super::json::{self, Json};

/// A fresh folder of files, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, files: &[(&str, &str)]) -> Folder {
        let dir = std::env::temp_dir().join(format!("lane-debug-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Folder(dir)
    }

    fn path(&self, file: &str) -> String {
        self.0.join(file).display().to_string()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The server's standard input: what the client sends.
struct PipeIn {
    rx: Receiver<Vec<u8>>,
    buf: Vec<u8>,
    at: usize,
}

impl Read for PipeIn {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.buf.len() {
            match self.rx.recv() {
                Ok(b) => {
                    self.buf = b;
                    self.at = 0;
                }
                Err(_) => return Ok(0),
            }
        }
        let n = out.len().min(self.buf.len() - self.at);
        out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// The server's standard output: each framed message, read back.
struct PipeOut {
    tx: Sender<Json>,
    buf: Vec<u8>,
}

impl Write for PipeOut {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(b);
        // Each whole message: `Content-Length: N`, a blank line, N bytes.
        while let Some(end) = self.buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let header = String::from_utf8_lossy(&self.buf[..end]).into_owned();
            let n: usize = header
                .trim()
                .strip_prefix("Content-Length: ")
                .and_then(|n| n.parse().ok())
                .expect("a Content-Length header");
            if self.buf.len() < end + 4 + n {
                break;
            }
            let body: Vec<u8> = self.buf.drain(..end + 4 + n).skip(end + 4).collect();
            let text = String::from_utf8(body).unwrap();
            let _ = self
                .tx
                .send(json::parse(&text).expect("the server writes JSON"));
        }
        Ok(b.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// An editor's side of a session.
struct Client {
    tx: Option<Sender<Vec<u8>>>,
    rx: Receiver<Json>,
    seq: i64,
    /// Events not yet waited for, and every event seen.
    pending: VecDeque<Json>,
    events: Vec<Json>,
    server: Option<std::thread::JoinHandle<u8>>,
}

impl Client {
    fn start() -> Client {
        let (to_server, server_in) = channel::<Vec<u8>>();
        let (server_out, from_server) = channel::<Json>();
        let server = std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || {
                super::serve(
                    Box::new(PipeIn {
                        rx: server_in,
                        buf: Vec::new(),
                        at: 0,
                    }),
                    Box::new(PipeOut {
                        tx: server_out,
                        buf: Vec::new(),
                    }),
                )
            })
            .unwrap();
        Client {
            tx: Some(to_server),
            rx: from_server,
            seq: 0,
            pending: VecDeque::new(),
            events: Vec::new(),
            server: Some(server),
        }
    }

    fn receive(&mut self) -> Json {
        // Only a backstop for a server that never answers: far above any
        // wait a loaded machine makes (LN-2303).
        match self.rx.recv_timeout(Duration::from_secs(600)) {
            Ok(m) => m,
            Err(RecvTimeoutError::Timeout) => panic!(
                "no message from the server; events so far: {:?}",
                self.events
            ),
            Err(RecvTimeoutError::Disconnected) => {
                panic!("the server ended; events: {:?}", self.events)
            }
        }
    }

    fn send(&mut self, command: &str, args: Json) -> i64 {
        self.seq += 1;
        let m = Json::obj([
            ("seq", Json::from(self.seq)),
            ("type", Json::from("request")),
            ("command", Json::from(command)),
            ("arguments", args),
        ]);
        let mut framed = Vec::new();
        json::write_message(&mut framed, &m).unwrap();
        self.tx.as_ref().unwrap().send(framed).unwrap();
        self.seq
    }

    /// Send a request and wait for its response.
    fn request(&mut self, command: &str, args: Json) -> Json {
        let seq = self.send(command, args);
        loop {
            let m = self.receive();
            match m.str_at("type") {
                Some("response") if m.int_at("request_seq") == Some(seq) => return m,
                Some("event") => {
                    self.events.push(m.clone());
                    self.pending.push_back(m);
                }
                _ => panic!("unexpected message {}", m.text()),
            }
        }
    }

    /// The body of a request's successful response.
    fn ok(&mut self, command: &str, args: Json) -> Json {
        let r = self.request(command, args);
        assert_eq!(
            r.get("success"),
            Some(&Json::Bool(true)),
            "{command} failed: {}",
            r.text()
        );
        r.get("body").cloned().unwrap_or(Json::Null)
    }

    /// Wait for the event `name`, skipping output events: its body.
    fn event(&mut self, name: &str) -> Json {
        loop {
            while let Some(e) = self.pending.pop_front() {
                match e.str_at("event") {
                    Some(n) if n == name => return e.get("body").cloned().unwrap_or(Json::Null),
                    Some("output") => {}
                    _ => panic!("expected the event `{name}`, got {}", e.text()),
                }
            }
            let m = self.receive();
            assert_eq!(m.str_at("type"), Some("event"), "unexpected {}", m.text());
            self.events.push(m.clone());
            self.pending.push_back(m);
        }
    }

    /// Everything written to `category` (stdout or stderr) so far.
    fn output(&self, category: &str) -> String {
        self.events
            .iter()
            .filter(|e| e.str_at("event") == Some("output"))
            .filter_map(|e| e.get("body"))
            .filter(|b| b.str_at("category") == Some(category))
            .filter_map(|b| b.str_at("output"))
            .collect()
    }

    /// Initialize and launch `program` with `args` (members of the launch
    /// request's arguments besides `program`).
    fn launch(program: &str, more: &[(&str, Json)]) -> Client {
        let mut c = Client::start();
        let caps = c.ok("initialize", Json::obj([("adapterID", Json::from("lane"))]));
        assert_eq!(
            caps.get("supportsConfigurationDoneRequest"),
            Some(&Json::Bool(true))
        );
        let mut args = Json::obj([("program", Json::from(program))]);
        for (k, v) in more {
            args.set(k, v.clone());
        }
        c.ok("launch", args);
        c.event("initialized");
        c
    }

    /// Set breakpoints on `lines` of `file`: each one's line and whether
    /// it is verified.
    fn breakpoints(&mut self, file: &str, lines: &[i64]) -> Vec<(i64, bool)> {
        let bps = lines
            .iter()
            .map(|&l| Json::obj([("line", Json::from(l))]))
            .collect();
        let body = self.ok(
            "setBreakpoints",
            Json::obj([
                ("source", Json::obj([("path", Json::from(file))])),
                ("breakpoints", Json::Arr(bps)),
            ]),
        );
        body.get("breakpoints")
            .and_then(Json::as_arr)
            .unwrap()
            .iter()
            .map(|b| {
                (
                    b.int_at("line").unwrap(),
                    b.get("verified") == Some(&Json::Bool(true)),
                )
            })
            .collect()
    }

    /// The stack: each frame's name and line, the innermost first.
    fn stack(&mut self) -> Vec<(String, i64)> {
        let body = self.ok("stackTrace", Json::obj([("threadId", Json::from(1i64))]));
        body.get("stackFrames")
            .and_then(Json::as_arr)
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f.str_at("name").unwrap().to_string(),
                    f.int_at("line").unwrap(),
                )
            })
            .collect()
    }

    /// A scope's variables reference: `Locals` or `Module values`.
    fn scope(&mut self, frame: i64, name: &str) -> i64 {
        let body = self.ok("scopes", Json::obj([("frameId", Json::from(frame))]));
        body.get("scopes")
            .and_then(Json::as_arr)
            .unwrap()
            .iter()
            .find(|s| s.str_at("name") == Some(name))
            .and_then(|s| s.int_at("variablesReference"))
            .unwrap_or_else(|| panic!("no scope {name}"))
    }

    /// The variables of a reference: each one's name, value, type and
    /// reference.
    fn variables(&mut self, reference: i64) -> Vec<Var> {
        let body = self.ok(
            "variables",
            Json::obj([("variablesReference", Json::from(reference))]),
        );
        body.get("variables")
            .and_then(Json::as_arr)
            .unwrap()
            .iter()
            .map(|v| Var {
                name: v.str_at("name").unwrap().to_string(),
                value: v.str_at("value").unwrap().to_string(),
                ty: v.str_at("type").unwrap_or("").to_string(),
                reference: v.int_at("variablesReference").unwrap_or(0),
            })
            .collect()
    }

    fn go(&mut self, command: &str) {
        self.ok(command, Json::obj([("threadId", Json::from(1i64))]));
    }

    /// Step back out (LN-1642): the `continued` event, then the stop's
    /// body.
    fn back_out(&mut self) -> Json {
        self.go("stepBackOut");
        let continued = self.event("continued");
        assert_eq!(continued.int_at("threadId"), Some(1));
        self.event("stopped")
    }

    /// A request refused while stopped: its message.
    fn refused(&mut self, command: &str) -> String {
        let r = self.request(command, Json::obj([("threadId", Json::from(1i64))]));
        assert_eq!(r.get("success"), Some(&Json::Bool(false)), "{}", r.text());
        r.str_at("message").unwrap_or("").to_string()
    }

    /// Step back into (LN-1620): the `continued` event the client is told
    /// of, then the stop's body.
    fn back_into(&mut self) -> Json {
        self.go("stepBackInto");
        let continued = self.event("continued");
        assert_eq!(continued.int_at("threadId"), Some(1));
        self.event("stopped")
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(s) = self.server.take() {
            if !std::thread::panicking() {
                assert_eq!(s.join().unwrap(), 0);
            }
        }
    }
}

#[derive(Debug)]
struct Var {
    name: String,
    value: String,
    ty: String,
    reference: i64,
}

fn find<'v>(vars: &'v [Var], name: &str) -> &'v Var {
    vars.iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("no variable {name} in {vars:?}"))
}

const RECIPE: &str = "unit metres;
unit seconds;

choice colour {
    RED__COLOUR,
    GREEN__COLOUR,
    BLUE__COLOUR,
}

record probe {
    level__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.05;
    at__seconds_i range 0 .. 100__seconds_i;
}
";

/// The program most tests debug; the line numbers matter.
const VALUES: &str = "constant LIMIT__COUNT_I := 3__count_i;

function twice__metres_i(distance__metres_i range 0 .. 1_000__metres_i) range 0 .. 2_000__metres_i {
    variable doubled__metres_i range 0 .. 2_000__metres_i := distance__metres_i * 2__count_i;
    return doubled__metres_i;
} end twice__metres_i;

procedure main(void) {
    variable distance__metres_i range 0 .. 1_000__metres_i := 1_500__metres_i / 10__count_i;
    variable level__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.05 := 2.35__metres_q;
    variable sample__probe := probe {
        level__metres_q := -1.5__metres_q,
        at__seconds_i := 7__seconds_i,
    };
    variable counts__count_i[LIMIT__COUNT_I] range 0 .. 9__count_i := {
        4__count_i,
        5__count_i,
        6__count_i,
    };
    variable hue__colour := GREEN__COLOUR;
    variable far__metres_i range 0 .. 2_000__metres_i := twice__metres_i(distance__metres_i);
    write_output(\"{far__metres_i}\\n\");
    write_output(\"{level__metres_q} {counts__count_i[first + 1__count_i]}\\n\");
    return;
} end main;
";

/// A range check that fails in a function when the program has two
/// arguments.
const FAILS: &str = "function bumped__count_i(start__count_i range 0 .. 9__count_i, step__count_i range 0 .. 100__count_i) range 0 .. 9__count_i {
    variable next__count_i range 0 .. 9__count_i := start__count_i + step__count_i;
    return next__count_i;
} end bumped__count_i;

procedure main(void) {
    variable small__count_i range 0 .. 9__count_i := 5__count_i;
    write_output(\"before\\n\");
    small__count_i := bumped__count_i(small__count_i, argument_count() * 3__count_i);
    write_output(\"after {small__count_i}\\n\");
    return;
} end main;
";

fn values_folder(name: &str) -> Folder {
    Folder::new(name, &[("main.lane", VALUES), ("types.recipe", RECIPE)])
}

fn main_arg() -> (&'static str, Json) {
    ("main", Json::from("main"))
}

#[test]
fn a_program_runs_to_its_end_with_its_output_and_exit_code() {
    let f = values_folder("end");
    let mut c = Client::launch(&f.path("main.lane"), &[main_arg()]);
    c.ok("configurationDone", Json::obj([]));
    let exited = c.event("exited");
    assert_eq!(exited.int_at("exitCode"), Some(0));
    c.event("terminated");
    assert_eq!(c.output("stdout"), "300\n2.35 5\n");
    c.ok("disconnect", Json::obj([]));
}

#[test]
fn a_breakpoint_shows_the_stack_and_every_value_as_written() {
    let f = values_folder("values");
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    assert_eq!(c.breakpoints(&file, &[22]), vec![(22, true)]);
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.event("stopped").str_at("reason"), Some("breakpoint"));
    assert_eq!(c.stack(), vec![("main".to_string(), 22)]);
    let locals = c.scope(0, "Locals");
    let vars = c.variables(locals);
    // A unit comes with its name; a whole number shows its range.
    let d = find(&vars, "distance__metres_i");
    assert_eq!(
        (d.value.as_str(), d.ty.as_str()),
        ("150", "whole range 0 .. 1000")
    );
    // Fixed point shows its real value.
    let l = find(&vars, "level__metres_q");
    assert_eq!(
        (l.value.as_str(), l.ty.as_str()),
        ("2.35", "fixed point, delta 0.05")
    );
    let h = find(&vars, "hue__colour");
    assert_eq!(
        (h.value.as_str(), h.ty.as_str()),
        ("GREEN__COLOUR", "choice colour")
    );
    assert_eq!(find(&vars, "far__metres_i").value, "300");
    // A record opens field by field, its fields at their own delta.
    let s = find(&vars, "sample__probe");
    assert_eq!(s.ty, "record probe");
    let fields = c.variables(s.reference);
    assert_eq!(find(&fields, "level__metres_q").value, "-1.50");
    assert_eq!(find(&fields, "at__seconds_i").value, "7");
    // An array opens element by element.
    let a = find(&vars, "counts__count_i");
    assert_eq!((a.value.as_str(), a.ty.as_str()), ("{4, 5, 6}", "whole[3]"));
    let elements = c.variables(a.reference);
    let shown: Vec<(&str, &str)> = elements
        .iter()
        .map(|v| (v.name.as_str(), v.value.as_str()))
        .collect();
    assert_eq!(
        shown,
        vec![("[first]", "4"), ("[first + 1]", "5"), ("[first + 2]", "6")]
    );
    let module = c.scope(0, "Module values");
    let globals = c.variables(module);
    assert_eq!(find(&globals, "LIMIT__COUNT_I").value, "3");
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
}

#[test]
fn stepping_goes_over_into_and_out_of_a_call() {
    let f = values_folder("steps");
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[21]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 21)]);
    // Into the call: the callee's first statement, its caller at the call.
    c.go("stepIn");
    assert_eq!(c.event("stopped").str_at("reason"), Some("step"));
    assert_eq!(
        c.stack(),
        vec![("twice__metres_i".to_string(), 4), ("main".to_string(), 21)]
    );
    let scope = c.scope(0, "Locals");
    let vars = c.variables(scope);
    assert_eq!(find(&vars, "distance__metres_i").value, "150");
    // The caller's locals are those declared before the call's statement.
    let scope = c.scope(1, "Locals");
    let callers = c.variables(scope);
    assert!(
        callers.iter().all(|v| v.name != "far__metres_i"),
        "{callers:?}"
    );
    c.go("next");
    c.event("stopped");
    assert_eq!(c.stack()[0], ("twice__metres_i".to_string(), 5));
    // Out of the call: the caller's next statement.
    c.go("stepOut");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 22)]);
    // Over: the next statement at this depth.
    c.go("next");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 23)]);
    assert_eq!(c.output("stdout"), "300\n");
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
}

#[test]
fn a_failed_check_stops_where_it_failed_then_ends_as_lane_run_does() {
    let f = Folder::new("fails", &[("main.lane", FAILS)]);
    let file = f.path("main.lane");
    let args = ("args", Json::Arr(vec![Json::from("a"), Json::from("b")]));
    let mut c = Client::launch(&file, &[main_arg(), args]);
    c.ok("configurationDone", Json::obj([]));
    let stopped = c.event("stopped");
    assert_eq!(stopped.str_at("reason"), Some("exception"));
    let text = stopped.str_at("text").unwrap().to_string();
    assert!(
        text.starts_with("error[L1020]: 11 is outside the range 0 to 9 of `next__count_i`\n  --> "),
        "{text}"
    );
    assert!(text.contains("main.lane:2:53\n"), "{text}");
    assert!(text.contains("2 |     variable next__count_i range 0 .. 9__count_i := start__count_i + step__count_i;"), "{text}");
    assert_eq!(
        stopped.str_at("description"),
        Some("[L1020] 11 is outside the range 0 to 9 of `next__count_i`")
    );
    let info = c.ok("exceptionInfo", Json::obj([("threadId", Json::from(1i64))]));
    assert_eq!(info.str_at("exceptionId"), Some("L1020"));
    // The frames are still there to look at.
    assert_eq!(
        c.stack(),
        vec![("bumped__count_i".to_string(), 2), ("main".to_string(), 9)]
    );
    let scope = c.scope(0, "Locals");
    let vars = c.variables(scope);
    assert_eq!(find(&vars, "start__count_i").value, "5");
    assert_eq!(find(&vars, "step__count_i").value, "6");
    assert_eq!(c.output("stdout"), "before\n");
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(70));
    assert_eq!(c.output("stderr"), text);
    c.event("terminated");
}

#[test]
fn stop_on_entry_stops_at_the_main_procedures_first_statement() {
    let f = values_folder("entry");
    let mut c = Client::launch(
        &f.path("main.lane"),
        &[main_arg(), ("stopOnEntry", Json::from(true))],
    );
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.event("stopped").str_at("reason"), Some("entry"));
    assert_eq!(c.stack(), vec![("main".to_string(), 9)]);
    c.go("next");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 10)]);
    c.ok("disconnect", Json::obj([]));
}

#[test]
fn a_breakpoint_on_a_line_with_no_statement_moves_or_is_refused() {
    let f = values_folder("lines");
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    // Line 7 is between routines; line 12 is inside the record on line
    // 11, and line 16 inside the list on line 15, so each stops where its
    // statement starts (LN-1596); line 25 is `main`'s closing brace.
    assert_eq!(
        c.breakpoints(&file, &[7, 12, 16, 25]),
        vec![(7, false), (11, true), (15, true), (25, false)]
    );
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 11)]);
    c.go("continue");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 15)]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
}

/// A loop with a blank line, a statement over two lines, and its end.
const LOOP: &str = "constant COUNT__COUNT_I := 3__count_i;
procedure main(void) {
    variable items__count_i[COUNT__COUNT_I] range 0 .. 9__count_i := { all := 1__count_i };
    variable total__count_i range 0 .. 100__count_i := 0__count_i;
    start loop_add for item__count_i in items__count_i {

        total__count_i := total__count_i
            + item__count_i;
        restart loop_add;
    } end loop_add;
    write_output(\"{total__count_i}\\n\");
    return;
} end main;
";

#[test]
fn a_breakpoint_in_a_context_goes_to_the_statement_that_runs_each_time() {
    let f = Folder::new("loop", &[("main.lane", LOOP)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    // Line 6 is blank in the loop's body and line 8 the second line of
    // the sum on 7: both stop at the sum each time round, not at the
    // loop's start (LN-1596). Line 10 is the loop's end: the next
    // statement is on 11.
    assert_eq!(
        c.breakpoints(&file, &[6, 8, 10]),
        vec![(7, true), (7, true), (11, true)]
    );
    c.ok("configurationDone", Json::obj([]));
    for _ in 0..3 {
        c.event("stopped");
        assert_eq!(c.stack(), vec![("main".to_string(), 7)]);
        c.go("continue");
    }
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 11)]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
}

#[test]
fn evaluate_shows_a_name_or_a_path_into_one() {
    let f = values_folder("evaluate");
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[22]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    let eval = |c: &mut Client, e: &str| {
        c.request(
            "evaluate",
            Json::obj([
                ("expression", Json::from(e)),
                ("frameId", Json::from(0i64)),
                ("context", Json::from("hover")),
            ]),
        )
    };
    let r = eval(&mut c, "Distance__Metres_I");
    assert_eq!(r.get("body").unwrap().str_at("result"), Some("150"));
    let r = eval(&mut c, "sample__probe.level__metres_q");
    assert_eq!(r.get("body").unwrap().str_at("result"), Some("-1.50"));
    let r = eval(&mut c, "counts__count_i[first + 2]");
    assert_eq!(r.get("body").unwrap().str_at("result"), Some("6"));
    let r = eval(&mut c, "LIMIT__COUNT_I");
    assert_eq!(r.get("body").unwrap().str_at("result"), Some("3"));
    let r = eval(&mut c, "missing__count_i");
    assert_eq!(r.get("success"), Some(&Json::Bool(false)));
    c.ok("disconnect", Json::obj([]));
}

#[test]
fn a_program_that_doesnt_check_ends_as_lane_run_ends_it() {
    let f = Folder::new(
        "broken",
        &[(
            "main.lane",
            "procedure main(void) {\n    write_output(missing__count_i);\n    return;\n} end main;\n",
        )],
    );
    let mut c = Client::start();
    c.ok("initialize", Json::obj([]));
    c.ok(
        "launch",
        Json::obj([("program", Json::from(f.path("main.lane"))), main_arg()]),
    );
    assert_eq!(c.event("exited").int_at("exitCode"), Some(65));
    assert!(
        c.output("stderr").contains("error[L0605]"),
        "{}",
        c.output("stderr")
    );
    c.ok("disconnect", Json::obj([]));
}

/// The value of `expression` in the innermost frame, as hovering shows it.
fn value_of(c: &mut Client, expression: &str) -> String {
    let body = c.ok(
        "evaluate",
        Json::obj([
            ("expression", Json::from(expression)),
            ("frameId", Json::from(0i64)),
            ("context", Json::from("hover")),
        ]),
    );
    body.str_at("result").unwrap().to_string()
}

/// The names of the innermost frame's locals.
fn local_names(c: &mut Client) -> Vec<String> {
    let scope = c.scope(0, "Locals");
    c.variables(scope).into_iter().map(|v| v.name).collect()
}

/// A loop over an array, an element changed by a call's result, and a
/// variable declared with no value; the line numbers matter.
const STEPS: &str = "constant SIZE__COUNT_I := 3__count_i;
function squared__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 81__count_i {
    variable result__count_i range 0 .. 81__count_i := n__count_i * n__count_i;
    return result__count_i;
} end squared__count_i;

procedure main(void) {
    variable cells__count_i[SIZE__COUNT_I] range 0 .. 99__count_i := { all := 1__count_i };
    variable total__count_i range 0 .. 999__count_i := 0__count_i;
    variable spare__count_i range 0 .. 9__count_i;
    start loop_add for cell__count_i in cells__count_i {
        total__count_i := total__count_i + cell__count_i;
        write_output(\"{total__count_i}\\n\");
        restart loop_add;
    } end loop_add;
    cells__count_i[first + 1__count_i] := squared__count_i(3__count_i);
    write_output(\"{cells__count_i[first + 1__count_i]}\\n\");
    spare__count_i := 4__count_i;
    return;
} end main;
";

#[test]
fn stepping_back_goes_over_a_call_as_step_over_does() {
    let f = Folder::new("back", &[("main.lane", STEPS)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    let caps = c.ok("initialize", Json::obj([]));
    assert_eq!(caps.get("supportsStepBack"), Some(&Json::Bool(true)));
    c.breakpoints(&file, &[17]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 17)]);
    assert_eq!(value_of(&mut c, "cells__count_i[first + 1]"), "9");
    // Back from the statement after a call: over the call, to the
    // statement that makes it (LN-1602 (b)), where the element it changes
    // still has its old value.
    c.go("stepBack");
    assert_eq!(c.event("stopped").str_at("reason"), Some("step"));
    assert_eq!(c.stack(), vec![("main".to_string(), 16)]);
    assert_eq!(value_of(&mut c, "cells__count_i[first + 1]"), "1");
    let scope = c.scope(0, "Locals");
    let vars = c.variables(scope);
    assert_eq!(find(&vars, "cells__count_i").value, "{1, 1, 1}");
    // Forward again, the same run: the change is made again.
    c.go("next");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 17)]);
    assert_eq!(value_of(&mut c, "cells__count_i[first + 1]"), "9");
    // Back to a breakpoint in the callee, then back from its first
    // statement: out to the statement that called it.
    c.breakpoints(&file, &[3]);
    c.go("reverseContinue");
    assert_eq!(c.event("stopped").str_at("reason"), Some("breakpoint"));
    assert_eq!(
        c.stack(),
        vec![
            ("squared__count_i".to_string(), 3),
            ("main".to_string(), 16)
        ]
    );
    c.go("stepBack");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 16)]);
    c.breakpoints(&file, &[]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    // Each line once, though some were written again by the replay.
    assert_eq!(c.output("stdout"), "1\n2\n3\n9\n");
}

#[test]
fn stepping_back_into_goes_into_the_end_of_a_call_that_just_returned() {
    let f = Folder::new("back-into", &[("main.lane", STEPS)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[17]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 17)]);
    // Back into the call that just returned (LN-1620): its last
    // statement, with its result made and not yet given back.
    assert_eq!(c.back_into().str_at("reason"), Some("step"));
    assert_eq!(
        c.stack(),
        vec![
            ("squared__count_i".to_string(), 4),
            ("main".to_string(), 16)
        ]
    );
    assert_eq!(value_of(&mut c, "result__count_i"), "9");
    c.back_into();
    assert_eq!(
        c.stack(),
        vec![
            ("squared__count_i".to_string(), 3),
            ("main".to_string(), 16)
        ]
    );
    // From a routine's first statement, out to its call, as Step Back.
    c.back_into();
    assert_eq!(c.stack(), vec![("main".to_string(), 16)]);
    assert_eq!(value_of(&mut c, "cells__count_i[first + 1]"), "1");
    // Forward to the line after the call again: Step Back goes over the
    // call to its line, where Step Back Into went into it.
    c.go("next");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 17)]);
    c.go("stepBack");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 16)]);
    // A breakpoint between does not stop it: it goes one statement back,
    // to the loop's last statement, which has run three times.
    c.breakpoints(&file, &[12, 13]);
    assert_eq!(c.back_into().str_at("reason"), Some("step"));
    assert_eq!(c.stack(), vec![("main".to_string(), 14)]);
    assert_eq!(value_of(&mut c, "total__count_i"), "3");
    c.breakpoints(&file, &[]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "1\n2\n3\n9\n");
}

#[test]
fn stepping_back_into_from_a_failed_check_and_at_the_start_as_stepping_back_does() {
    let f = Folder::new("back-into-fails", &[("main.lane", FAILS)]);
    let file = f.path("main.lane");
    let args = ("args", Json::Arr(vec![Json::from("a"), Json::from("b")]));
    let mut c = Client::launch(&file, &[main_arg(), args]);
    // Not stopped yet: refused as Step Back is.
    let r = c.request("stepBackInto", Json::obj([("threadId", Json::from(1i64))]));
    assert_eq!(r.get("success"), Some(&Json::Bool(false)));
    assert_eq!(r.str_at("message"), Some("the program is not stopped"));
    let r = c.request("stepBackOut", Json::obj([("threadId", Json::from(1i64))]));
    assert_eq!(r.str_at("message"), Some("the program is not stopped"));
    // A request Lane doesn't know is still refused by name.
    let r = c.request("stepBackOver", Json::obj([("threadId", Json::from(1i64))]));
    assert_eq!(r.get("success"), Some(&Json::Bool(false)));
    assert_eq!(r.str_at("message"), Some("`stepBackOver` is not supported"));
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.event("stopped").str_at("reason"), Some("exception"));
    // From a failed check: the statement that failed, before it ran.
    assert_eq!(c.back_into().str_at("reason"), Some("step"));
    assert_eq!(
        c.stack(),
        vec![("bumped__count_i".to_string(), 2), ("main".to_string(), 9)]
    );
    assert_eq!(value_of(&mut c, "step__count_i"), "6");
    for line in [9, 8, 7] {
        c.back_into();
        assert_eq!(c.stack(), vec![("main".to_string(), line)]);
    }
    // The first statement: nothing ran before it, so it stays there and
    // says so.
    let stopped = c.back_into();
    assert_eq!(stopped.str_at("reason"), Some("step"));
    assert!(
        stopped.str_at("description").unwrap().contains("start"),
        "{}",
        stopped.text()
    );
    assert_eq!(c.stack(), vec![("main".to_string(), 7)]);
    // Forward: the same failure, then the end as `lane run` ends it.
    c.go("continue");
    assert_eq!(c.event("stopped").str_at("reason"), Some("exception"));
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(70));
    assert_eq!(c.output("stdout"), "before\n");
}

#[test]
fn reverse_continue_goes_to_the_last_breakpoint_hit_then_the_start() {
    let f = Folder::new("reverse", &[("main.lane", STEPS)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[16]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 16)]);
    // The loop's line had no breakpoint when the run went through it: it
    // is the one set now that counts.
    c.breakpoints(&file, &[12]);
    for total in ["2", "1", "0"] {
        c.go("reverseContinue");
        assert_eq!(c.event("stopped").str_at("reason"), Some("breakpoint"));
        assert_eq!(c.stack(), vec![("main".to_string(), 12)]);
        assert_eq!(value_of(&mut c, "total__count_i"), total);
    }
    // No hit before the first: the start of the program.
    c.go("reverseContinue");
    let stopped = c.event("stopped");
    assert_eq!(stopped.str_at("reason"), Some("step"));
    assert!(
        stopped.str_at("description").unwrap().contains("start"),
        "{}",
        stopped.text()
    );
    // Stepping back from the start stays there.
    c.go("stepBack");
    let stopped = c.event("stopped");
    assert!(
        stopped.str_at("description").is_some(),
        "{}",
        stopped.text()
    );
    c.go("continue");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 12)]);
    assert_eq!(value_of(&mut c, "total__count_i"), "0");
    c.breakpoints(&file, &[]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "1\n2\n3\n9\n");
}

#[test]
fn stepping_back_from_a_failed_check_shows_how_it_came_about() {
    let f = Folder::new("back-fails", &[("main.lane", FAILS)]);
    let file = f.path("main.lane");
    let args = ("args", Json::Arr(vec![Json::from("a"), Json::from("b")]));
    let mut c = Client::launch(&file, &[main_arg(), args]);
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.event("stopped").str_at("reason"), Some("exception"));
    // Back to the start of the statement that failed, before it ran.
    c.go("stepBack");
    assert_eq!(c.event("stopped").str_at("reason"), Some("step"));
    assert_eq!(
        c.stack(),
        vec![("bumped__count_i".to_string(), 2), ("main".to_string(), 9)]
    );
    assert_eq!(value_of(&mut c, "step__count_i"), "6");
    c.go("stepBack");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 9)]);
    assert_eq!(value_of(&mut c, "small__count_i"), "5");
    // Forward: the same failure, then the end as `lane run` ends it.
    c.go("continue");
    assert_eq!(c.event("stopped").str_at("reason"), Some("exception"));
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(70));
    assert_eq!(c.output("stdout"), "before\n");
    assert_eq!(c.output("stderr").matches("error[L1020]").count(), 1);
}

/// Reads standard input and a file.
const READS: &str = "procedure main(void) {
    variable got__read_result := read_chunk(standard_input());
    variable data__text[64__count_i] := read_file(\"data.txt\");
    start context_got on got__read_result {
        DATA__READ_RESULT {
            write_output(\"{got__read_result.size__count_i} {data__text}\\n\");
            leave context_got;
        }
        ENDED__READ_RESULT, FAILED__READ_RESULT {
            write_output(\"none\\n\");
            leave context_got;
        }
    } end context_got;
    return;
} end main;
";

#[test]
fn a_replay_reads_what_the_run_read_without_reading_again() {
    let f = Folder::new(
        "back-reads",
        &[
            ("main.lane", READS),
            ("data.txt", "hello"),
            ("input.txt", "abcde"),
        ],
    );
    let file = f.path("main.lane");
    let input = ("input", Json::from("input.txt"));
    let mut c = Client::launch(&file, &[main_arg(), input]);
    c.breakpoints(&file, &[6]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(value_of(&mut c, "data__text"), "\"hello\"");
    // Neither standard input (read to its end) nor the file is read again.
    std::fs::remove_file(f.path("data.txt")).unwrap();
    c.go("reverseContinue");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 2)]);
    c.go("next");
    c.event("stopped");
    c.go("next");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 4)]);
    assert_eq!(value_of(&mut c, "got__read_result.size__count_i"), "5");
    assert_eq!(value_of(&mut c, "data__text"), "\"hello\"");
    c.go("continue");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 6)]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "5 hello\n");
}

/// Appends a line to the file `out.txt` names (replaced by its path).
const WRITES: &str = "procedure main(void) {
    variable result__open_result := append_file(\"out.txt\");
    start context_opened on result__open_result {
        OPENED__OPEN_RESULT {
            variable outcome__write_result := write_file(result__open_result.file__count_i, \"one\\n\");
            close_file(result__open_result.file__count_i);
            leave context_opened;
        }
        FAILED__OPEN_RESULT {
            leave context_opened;
        }
    } end context_opened;
    write_output(\"done\\n\");
    return;
} end main;
";

#[test]
fn a_replay_writes_no_file_twice() {
    let f = Folder::new("back-writes", &[]);
    let out = f.path("out.txt").replace('\\', "/");
    let program = WRITES.replace("out.txt", &out);
    std::fs::write(f.path("main.lane"), program).unwrap();
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[13]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "one\n");
    // Back to the start, then forward through the write again.
    c.go("reverseContinue");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 2)]);
    for _ in 0..3 {
        c.go("stepIn");
        c.event("stopped");
    }
    // An outcome by its member (LN-1600).
    assert_eq!(
        value_of(&mut c, "outcome__write_result"),
        "WRITTEN__WRITE_RESULT"
    );
    c.go("continue");
    c.event("stopped");
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "one\n");
    assert_eq!(c.output("stdout"), "done\n");
}

/// Enough statements for several snapshots.
const LONG: &str = "procedure main(void) {
    variable total__count_i range 0 .. 100_000__count_i := 0__count_i;
    start loop_count if loop_count.restarts() < 25_000__count_i {
        total__count_i := total__count_i + 1__count_i;
        restart loop_count;
    } end loop_count;
    write_output(\"{total__count_i}\\n\");
    return;
} end main;
";

#[test]
fn stepping_back_crosses_snapshots() {
    let f = Folder::new("back-long", &[("main.lane", LONG)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[3, 7]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    c.go("continue");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 7)]);
    // Back through every stretch between snapshots to the one hit.
    c.go("reverseContinue");
    assert_eq!(c.event("stopped").str_at("reason"), Some("breakpoint"));
    assert_eq!(c.stack(), vec![("main".to_string(), 3)]);
    assert_eq!(value_of(&mut c, "total__count_i"), "0");
    c.go("continue");
    c.event("stopped");
    c.go("stepBack");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 5)]);
    assert_eq!(value_of(&mut c, "total__count_i"), "25000");
    c.go("stepBack");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 4)]);
    assert_eq!(value_of(&mut c, "total__count_i"), "24999");
    c.go("continue");
    c.event("stopped");
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "25000\n");
}

#[test]
fn a_variable_declared_with_no_value_shows_it_is_not_assigned_yet() {
    let f = Folder::new("unassigned", &[("main.lane", STEPS)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[18]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    let scope = c.scope(0, "Locals");
    let vars = c.variables(scope);
    let s = find(&vars, "spare__count_i");
    assert_eq!(
        (s.value.as_str(), s.ty.as_str()),
        ("not assigned yet", "whole range 0 .. 9")
    );
    assert_eq!(value_of(&mut c, "spare__count_i"), "not assigned yet");
    c.go("next");
    c.event("stopped");
    assert_eq!(value_of(&mut c, "spare__count_i"), "4");
    // Back before the assignment: not assigned again.
    c.go("stepBack");
    c.event("stopped");
    assert_eq!(value_of(&mut c, "spare__count_i"), "not assigned yet");
    c.ok("disconnect", Json::obj([]));
}

#[test]
fn a_local_shows_only_where_its_name_means_something() {
    let f = Folder::new("scopes", &[("main.lane", STEPS)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[9, 12, 16]);
    c.ok("configurationDone", Json::obj([]));
    // Before its declaration has run, a local isn't there.
    c.event("stopped");
    assert_eq!(local_names(&mut c), vec!["cells__count_i"]);
    // In the loop, its item is.
    c.go("continue");
    c.event("stopped");
    let names = local_names(&mut c);
    assert!(names.iter().any(|n| n == "cell__count_i"), "{names:?}");
    c.breakpoints(&file, &[16]);
    c.go("continue");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 16)]);
    // After the loop, it isn't.
    let names = local_names(&mut c);
    assert_eq!(
        names,
        vec!["cells__count_i", "total__count_i", "spare__count_i"]
    );
    c.ok("disconnect", Json::obj([]));
}

/// Three routines deep; the line numbers matter.
const NESTED: &str =
    "function inner__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {
    variable kept__count_i range 0 .. 9__count_i := n__count_i;
    return kept__count_i;
} end inner__count_i;

function outer__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {
    variable given__count_i range 0 .. 9__count_i := n__count_i;
    variable got__count_i range 0 .. 9__count_i := inner__count_i(given__count_i);
    return got__count_i;
} end outer__count_i;

procedure main(void) {
    variable result__count_i range 0 .. 9__count_i := outer__count_i(3__count_i);
    write_output(\"{result__count_i}\\n\");
    return;
} end main;
";

#[test]
fn stepping_back_out_goes_to_the_statement_that_called_the_routine() {
    let f = Folder::new("back-out", &[("main.lane", NESTED)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[3]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(
        c.stack(),
        vec![
            ("inner__count_i".to_string(), 3),
            ("outer__count_i".to_string(), 8),
            ("main".to_string(), 13)
        ]
    );
    // Back out one routine at a time (LN-1642): to the caller's statement
    // that made the call, before it ran, so what it declares isn't there.
    assert_eq!(c.back_out().str_at("reason"), Some("step"));
    assert_eq!(
        c.stack(),
        vec![("outer__count_i".to_string(), 8), ("main".to_string(), 13)]
    );
    let names = local_names(&mut c);
    assert_eq!(names, vec!["n__count_i", "given__count_i"]);
    assert_eq!(value_of(&mut c, "given__count_i"), "3");
    c.back_out();
    assert_eq!(c.stack(), vec![("main".to_string(), 13)]);
    // In the main procedure nothing called it: refused, as gdb's
    // `reverse-finish` is in the outermost frame, and the program stays.
    let message = c.refused("stepBackOut");
    assert!(message.contains("main procedure"), "{message}");
    assert_eq!(c.stack(), vec![("main".to_string(), 13)]);
    // Forward again: the same run, to the breakpoint and the end.
    c.go("continue");
    c.event("stopped");
    assert_eq!(c.stack()[0], ("inner__count_i".to_string(), 3));
    c.breakpoints(&file, &[]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "3\n");
}

#[test]
fn stepping_back_out_from_a_failed_check_and_after_a_call_returned() {
    let f = Folder::new("back-out-fails", &[("main.lane", FAILS)]);
    let file = f.path("main.lane");
    let args = ("args", Json::Arr(vec![Json::from("a"), Json::from("b")]));
    let mut c = Client::launch(&file, &[main_arg(), args]);
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.event("stopped").str_at("reason"), Some("exception"));
    // From a failed check in a routine: the statement that called it.
    assert_eq!(c.back_out().str_at("reason"), Some("step"));
    assert_eq!(c.stack(), vec![("main".to_string(), 9)]);
    assert_eq!(value_of(&mut c, "small__count_i"), "5");
    c.go("continue");
    assert_eq!(c.event("stopped").str_at("reason"), Some("exception"));
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(70));
    assert_eq!(c.output("stdout"), "before\n");

    // Deep in a routine, past a call it made: out to its own caller, not
    // to the call it made.
    let f = Folder::new("back-out-steps", &[("main.lane", STEPS)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[4]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(c.stack()[0], ("squared__count_i".to_string(), 4));
    c.back_out();
    assert_eq!(c.stack(), vec![("main".to_string(), 16)]);
    assert_eq!(value_of(&mut c, "cells__count_i[first + 1]"), "1");
    c.ok("disconnect", Json::obj([]));
}

const PROBE_RECIPE: &str = "unit metres;

outcome probe_read {
    LEVEL__PROBE_READ gives level__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.05,
    PAIR__PROBE_READ gives (low__count_i range 0 .. 9__count_i, high__count_i range 0 .. 9__count_i),
    MISSING__PROBE_READ,
}
";

/// A program's own outcome, and a module value a routine gives; the line
/// numbers matter.
const OUTCOMES: &str =
    "function doubled__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 18__count_i {
    variable twice__count_i range 0 .. 18__count_i := n__count_i * 2__count_i;
    return twice__count_i;
} end doubled__count_i;

constant BASE__COUNT_I := doubled__count_i(4__count_i);

procedure main(void) {
    variable depth__probe_read := LEVEL__PROBE_READ(2.35__metres_q);
    variable span__probe_read := PAIR__PROBE_READ(3__count_i, 4__count_i);
    variable lost__probe_read := MISSING__PROBE_READ;
    write_output(\"{BASE__COUNT_I}\\n\");
    return;
} end main;
";

#[test]
fn an_outcome_shows_by_its_member_opened_into_its_payloads() {
    let f = Folder::new(
        "outcomes",
        &[("main.lane", OUTCOMES), ("types.recipe", PROBE_RECIPE)],
    );
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[12]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    let scope = c.scope(0, "Locals");
    let vars = c.variables(scope);
    // By its member, its payloads as a call gives them, not as the record
    // it is lowered to (LN-1600); its fixed-point payload at its delta.
    let depth = find(&vars, "depth__probe_read");
    assert_eq!(
        (depth.value.as_str(), depth.ty.as_str()),
        ("LEVEL__PROBE_READ(2.35)", "outcome probe_read")
    );
    let payloads = c.variables(depth.reference);
    let shown: Vec<(&str, &str)> = payloads
        .iter()
        .map(|v| (v.name.as_str(), v.value.as_str()))
        .collect();
    assert_eq!(shown, vec![("level__metres_q", "2.35")]);
    let span = find(&vars, "span__probe_read");
    assert_eq!(span.value, "PAIR__PROBE_READ(3, 4)");
    let payloads = c.variables(span.reference);
    let shown: Vec<(&str, &str)> = payloads
        .iter()
        .map(|v| (v.name.as_str(), v.value.as_str()))
        .collect();
    assert_eq!(shown, vec![("low__count_i", "3"), ("high__count_i", "4")]);
    // A member with no payload doesn't open.
    let lost = find(&vars, "lost__probe_read");
    assert_eq!(
        (lost.value.as_str(), lost.reference),
        ("MISSING__PROBE_READ", 0)
    );
    // Hovering and the Debug Console show it the same; another member's
    // payload isn't there, as an `on` arm can't read it.
    let body = c.ok(
        "evaluate",
        Json::obj([
            ("expression", Json::from("span__probe_read")),
            ("frameId", Json::from(0i64)),
            ("context", Json::from("hover")),
        ]),
    );
    assert_eq!(body.str_at("result"), Some("PAIR__PROBE_READ(3, 4)"));
    assert_eq!(body.str_at("type"), Some("outcome probe_read"));
    assert!(body.int_at("variablesReference").unwrap() > 0);
    assert_eq!(value_of(&mut c, "span__probe_read.high__count_i"), "4");
    let r = c.request(
        "evaluate",
        Json::obj([
            ("expression", Json::from("span__probe_read.level__metres_q")),
            ("frameId", Json::from(0i64)),
            ("context", Json::from("repl")),
        ]),
    );
    assert_eq!(r.get("success"), Some(&Json::Bool(false)));
    let message = r.str_at("message").unwrap();
    assert!(
        message.contains("isn't a payload of PAIR__PROBE_READ"),
        "{message}"
    );
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
}

#[test]
fn a_built_in_outcome_shows_its_members_payloads_only() {
    let f = Folder::new(
        "outcomes-built-in",
        &[
            ("main.lane", READS),
            ("data.txt", "hello"),
            ("input.txt", "abcde"),
        ],
    );
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg(), ("input", Json::from("input.txt"))]);
    c.breakpoints(&file, &[6]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    let scope = c.scope(0, "Locals");
    let vars = c.variables(scope);
    let got = find(&vars, "got__read_result");
    assert!(got.value.starts_with("DATA__READ_RESULT({"), "{got:?}");
    assert!(got.value.ends_with(", 5)"), "{got:?}");
    assert_eq!(got.ty, "outcome read_result");
    // Its member's payloads, not the hidden member field nor
    // `read_error__file_error`, which only FAILED__READ_RESULT gives.
    let names: Vec<String> = c
        .variables(got.reference)
        .into_iter()
        .map(|v| v.name)
        .collect();
    assert_eq!(names, vec!["data__byte", "size__count_i"]);
    let r = c.request(
        "evaluate",
        Json::obj([
            (
                "expression",
                Json::from("got__read_result.read_error__file_error"),
            ),
            ("frameId", Json::from(0i64)),
            ("context", Json::from("hover")),
        ]),
    );
    assert_eq!(r.get("success"), Some(&Json::Bool(false)));
    c.ok("disconnect", Json::obj([]));
}

#[test]
fn a_routine_a_module_value_calls_is_one_level_deeper() {
    let f = Folder::new(
        "module-calls",
        &[("main.lane", OUTCOMES), ("types.recipe", PROBE_RECIPE)],
    );
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[3]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    assert_eq!(
        c.stack(),
        vec![
            ("doubled__count_i".to_string(), 3),
            ("module values".to_string(), 6)
        ]
    );
    // Back out to the module value's statement that called it (LN-1642),
    // and no further: no routine called that code.
    c.back_out();
    assert_eq!(c.stack(), vec![("module values".to_string(), 6)]);
    let message = c.refused("stepBackOut");
    assert!(message.contains("module values"), "{message}");
    // Into the routine again, then out of it (LN-1700): the next statement
    // shallower than the routine, the main procedure's first, where before
    // Step Out ran on to the end.
    c.breakpoints(&file, &[]);
    c.go("stepIn");
    c.event("stopped");
    assert_eq!(c.stack()[0], ("doubled__count_i".to_string(), 2));
    c.go("stepOut");
    c.event("stopped");
    assert_eq!(c.stack(), vec![("main".to_string(), 9)]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "8\n");
}

/// A store the ranges prove in range: `wide__count_i` holds the sum.
const PROVED: &str = "procedure main(void) {
    variable small__count_i range 0 .. 9__count_i := 3__count_i;
    variable wide__count_i range 0 .. 20__count_i := small__count_i + small__count_i;
    write_output(\"{wide__count_i}\\n\");
    return;
} end main;
";

/// A session that has read the launch `args`, and what it made of them.
fn launched(args: Json) -> (super::Session, Result<super::Prepared, String>) {
    use std::cell::{Cell, RefCell};
    let wire = std::rc::Rc::new(super::Wire {
        out: RefCell::new(Box::new(std::io::sink())),
        seq: Cell::new(1),
    });
    let (_tx, rx) = channel();
    let mut s = super::Session::new(wire, rx);
    let r = s.launch(&args);
    (s, r)
}

/// The program `args` launches, lowered.
fn lowered(args: Json) -> crate::ir::Program {
    match launched(args).1 {
        Ok(super::Prepared::Run(l)) => l.ir,
        Ok(super::Prepared::Ended { stderr, .. }) => panic!("ended: {stderr}"),
        Err(m) => panic!("refused: {m}"),
    }
}

#[test]
fn keep_checks_and_audit_checks_lower_as_lane_run_does() {
    let f = Folder::new("checks", &[("main.lane", PROVED)]);
    let program = |more: &[(&str, Json)]| {
        let mut args = Json::obj([("program", Json::from(f.path("main.lane"))), main_arg()]);
        for (k, v) in more {
            args.set(k, v.clone());
        }
        args
    };
    use crate::ir::Decision;
    // As `lane run`: the store the ranges prove has no check.
    let plain = lowered(program(&[]));
    // `keepChecks` (LN-1595), as `lane run --keep-checks`: every check
    // kept, that store's among them.
    let kept = lowered(program(&[("keepChecks", Json::from(true))]));
    assert!(kept.ranges.len() > plain.ranges.len());
    assert!(kept.ranges.iter().all(|r| r.3.is_none()));
    assert!(kept.sites.iter().all(|s| s.decision == Decision::Kept));
    assert!(plain.sites.iter().any(|s| s.decision != Decision::Kept));
    // `auditChecks`, as `lane run --audit-checks`: the proved store's
    // check is in, audited, so a failure would be a soundness failure.
    let audited = lowered(program(&[("auditChecks", Json::from(true))]));
    assert!(audited.ranges.iter().any(|r| r.3.is_some()));
    assert!(audited
        .sites
        .iter()
        .any(|s| matches!(s.decision, Decision::Audited(_))));
    // Each launch sets both for its own thread: none is left on.
    let again = lowered(program(&[]));
    assert_eq!(again.ranges.len(), plain.ranges.len());
    assert!(!crate::ranges::keep_checks() && !crate::ranges::audit());
    // A field of the wrong kind is refused, saying what it takes.
    let Err(m) = launched(program(&[("keepChecks", Json::from("yes"))])).1 else {
        panic!("a text keepChecks was taken");
    };
    assert!(m.contains("true or false"), "{m}");
}

#[test]
fn step_back_memory_sets_the_budget_in_mebibytes() {
    let f = Folder::new("memory", &[("main.lane", PROVED)]);
    let args = |memory: Option<Json>| {
        let mut a = Json::obj([("program", Json::from(f.path("main.lane"))), main_arg()]);
        if let Some(m) = memory {
            a.set("stepBackMemory", m);
        }
        a
    };
    let (s, r) = launched(args(None));
    assert!(r.is_ok());
    assert_eq!(s.snapshots.budget(), 256 << 20);
    let (s, r) = launched(args(Some(Json::from(64i64))));
    assert!(r.is_ok());
    assert_eq!(s.snapshots.budget(), 64 << 20);
    for wrong in [Json::from(0i64), Json::Num(1.5), Json::from("64")] {
        let Err(m) = launched(args(Some(wrong))).1 else {
            panic!("a wrong stepBackMemory was taken");
        };
        assert!(m.contains("whole number of MiB"), "{m}");
    }
}

#[test]
fn a_launch_target_is_chosen_as_lane_run_chooses_it() {
    let host = crate::native::target::Target::host().name();
    // The first target for this system is the one without `target`; the
    // second has too little memory for the program's array.
    let bakery = format!(
        "target roomy {{\n    system: \"{host}\",\n}}\n\ntarget tiny {{\n    system: \"{host}\",\n    memory__mebibytes: 1,\n}}\n"
    );
    let program = "procedure main(void) {
    variable cells__count_i[200_000__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    write_output(\"{cells__count_i[first]}\\n\");
    return;
} end main;
";
    let f = Folder::new(
        "target",
        &[("main.lane", program), ("lane.bakery", bakery.as_str())],
    );
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "1\n");
    c.ok("disconnect", Json::obj([]));
    drop(c);
    // `target: tiny`, as `lane run --target tiny`: the array doesn't fit.
    let mut c = Client::start();
    c.ok("initialize", Json::obj([]));
    c.ok(
        "launch",
        Json::obj([
            ("program", Json::from(file.as_str())),
            main_arg(),
            ("target", Json::from("tiny")),
        ]),
    );
    assert_eq!(c.event("exited").int_at("exitCode"), Some(65));
    assert!(
        c.output("stderr").contains("L0871"),
        "{}",
        c.output("stderr")
    );
    c.ok("disconnect", Json::obj([]));
    drop(c);
    // A target nobody declared, as `lane run` refuses it.
    let mut c = Client::start();
    c.ok("initialize", Json::obj([]));
    c.ok(
        "launch",
        Json::obj([
            ("program", Json::from(file.as_str())),
            main_arg(),
            ("target", Json::from("nowhere")),
        ]),
    );
    c.event("exited");
    assert!(
        c.output("stderr").contains("unknown target `nowhere`"),
        "{}",
        c.output("stderr")
    );
    c.ok("disconnect", Json::obj([]));
}

#[test]
fn keep_checks_and_audit_checks_run_the_program_alike() {
    let f = values_folder("checks-run");
    let more = [
        main_arg(),
        ("keepChecks", Json::from(true)),
        ("auditChecks", Json::from(true)),
    ];
    let mut c = Client::launch(&f.path("main.lane"), &more);
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "300\n2.35 5\n");
    c.ok("disconnect", Json::obj([]));
}

/// Values, a function that loops as long as it is asked to, and a
/// procedure that writes; the line numbers matter.
const EVALS: &str = "function spin__count_i(n__count_i range 0 .. 10_000_000__count_i) range 0 .. 10_000_000__count_i {
    variable k__count_i range 0 .. 10_000_000__count_i := 0;
    start loop_spin if k__count_i < n__count_i {
        k__count_i := k__count_i + 1__count_i;
        restart loop_spin;
    } end loop_spin;
    return k__count_i;
} end spin__count_i;

function pair__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {
    variable out__count_i[2__count_i] range 0 .. 9__count_i := { all := n__count_i };
    return out__count_i;
} end pair__count_i;

procedure shout(void) {
    write_output(\"loud\\n\");
    return;
} end shout;

procedure main(void) {
    variable name__text[10__count_i] := \"Lane\";
    variable distance__metres_i range 0 .. 1_000__metres_i := 150__metres_i;
    variable time__seconds_i range 0 .. 100__seconds_i := 10__seconds_i;
    variable level__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.05 := 2.35__metres_q;
    variable counts__count_i[3__count_i] range 0 .. 9__count_i := {
        4__count_i,
        5__count_i,
        6__count_i,
    };
    variable sample__probe := probe {
        level__metres_q := -1.5__metres_q,
        at__seconds_i := 7__seconds_i,
    };
    shout();
    write_output(\"{name__text} {distance__metres_i} {level__metres_q} {spin__count_i(3__count_i)}\\n\");
    return;
} end main;
";

/// Launch `EVALS` and stop at `shout();`, before anything is written.
fn evals(name: &str) -> (Folder, Client) {
    let f = Folder::new(name, &[("main.lane", EVALS), ("types.recipe", RECIPE)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[34]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    (f, c)
}

/// `evaluate` in the innermost frame, in `context`: the whole response.
fn evaluate_in(c: &mut Client, expression: &str, context: &str) -> Json {
    c.request(
        "evaluate",
        Json::obj([
            ("expression", Json::from(expression)),
            ("frameId", Json::from(0i64)),
            ("context", Json::from(context)),
        ]),
    )
}

/// The result and type of a successful evaluate in the Debug Console.
fn console(c: &mut Client, expression: &str) -> (String, String) {
    let r = evaluate_in(c, expression, "repl");
    assert_eq!(
        r.get("success"),
        Some(&Json::Bool(true)),
        "`{expression}`: {}",
        r.text()
    );
    let body = r.get("body").unwrap();
    (
        body.str_at("result").unwrap().to_string(),
        body.str_at("type").unwrap_or("").to_string(),
    )
}

/// The message of a failed evaluate.
fn refused(c: &mut Client, expression: &str, context: &str) -> String {
    let r = evaluate_in(c, expression, context);
    assert_eq!(
        r.get("success"),
        Some(&Json::Bool(false)),
        "`{expression}` was evaluated: {}",
        r.text()
    );
    r.str_at("message").unwrap().to_string()
}

#[test]
fn evaluate_takes_any_expression_with_its_units() {
    let (_f, mut c) = evals("eval-expressions");
    let (v, ty) = console(&mut c, "distance__metres_i + 1__metres_i");
    assert_eq!((v.as_str(), ty.as_str()), ("151", "whole, metres"));
    // Fixed point shows at its delta, with its unit.
    let (v, ty) = console(&mut c, "level__metres_q + level__metres_q");
    assert_eq!(
        (v.as_str(), ty.as_str()),
        ("4.70", "fixed point, delta 0.05, metres")
    );
    assert_eq!(
        console(&mut c, "level__metres_q + 0.05__metres_q").0,
        "2.40"
    );
    assert_eq!(
        console(&mut c, "distance__metres_i > 100__metres_i").0,
        "true"
    );
    // A conversion, and a quotient with its rounding written (R104).
    assert_eq!(
        console(&mut c, "to_float(distance__metres_i)"),
        ("150.0".to_string(), "float, metres".to_string())
    );
    assert_eq!(
        console(
            &mut c,
            "(distance__metres_i / 4__count_i).round_toward_zero()"
        )
        .0,
        "37"
    );
    // `last`, a method, a field of a record.
    assert_eq!(console(&mut c, "counts__count_i[last]").0, "6");
    assert_eq!(console(&mut c, "name__text.used()").0, "4");
    assert_eq!(
        console(&mut c, "sample__probe.at__seconds_i + time__seconds_i").0,
        "17"
    );
    // An array opens element by element, as a variable does.
    let r = evaluate_in(&mut c, "pair__count_i(4__count_i)", "watch");
    let body = r.get("body").cloned().unwrap_or(Json::Null);
    assert_eq!(body.str_at("result"), Some("{4, 4}"), "{}", r.text());
    let elements = c.variables(body.int_at("variablesReference").unwrap());
    let shown: Vec<(&str, &str)> = elements
        .iter()
        .map(|v| (v.name.as_str(), v.value.as_str()))
        .collect();
    assert_eq!(shown, vec![("[first]", "4"), ("[first + 1]", "4")]);
    assert_eq!(
        console(&mut c, "(counts__count_i + counts__count_i).sum()").0,
        "30"
    );
    // A view is read where it is written (L0823), as in the program.
    let m = refused(
        &mut c,
        "counts__count_i[first + 1__count_i .. last]",
        "watch",
    );
    assert!(m.contains("[L0823]"), "{m}");
    // The program goes on as it would have.
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "loud\nLane 150 2.35 3\n");
}

#[test]
fn evaluate_refuses_what_lane_refuses_with_its_code() {
    let (_f, mut c) = evals("eval-refused");
    // Units must agree.
    let m = refused(&mut c, "distance__metres_i + time__seconds_i", "repl");
    assert!(m.starts_with("[L0"), "{m}");
    assert!(m.contains("seconds"), "{m}");
    // Every number but 0 carries its unit.
    let m = refused(&mut c, "distance__metres_i + 1", "repl");
    assert!(m.contains("[L0311]"), "{m}");
    // A name that isn't there.
    let m = refused(&mut c, "distance__metres_i + nowhere__metres_i", "repl");
    assert!(m.contains("[L0605]"), "{m}");
    // No precedence: operators of two kinds take parentheses.
    let m = refused(
        &mut c,
        "level__metres_q - 0.05__metres_q > 0.0__metres_q",
        "repl",
    );
    assert!(m.contains("[L0301]"), "{m}");
    // Not an expression at all.
    let m = refused(&mut c, "distance__metres_i +", "repl");
    assert!(m.contains("[L0"), "{m}");
    let m = refused(
        &mut c,
        "1__count_i; procedure p(void) { return; } end p;",
        "repl",
    );
    assert!(
        m.contains("[L0") || m.contains("isn't an expression"),
        "{m}"
    );
    c.ok("disconnect", Json::obj([]));
}

#[test]
fn evaluate_calls_a_function_and_a_failed_check_leaves_the_program_as_it_was() {
    let f = Folder::new("eval-calls", &[("main.lane", FAILS)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[8]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    let (v, ty) = console(&mut c, "bumped__count_i(small__count_i, 1__count_i)");
    assert_eq!((v.as_str(), ty.as_str()), ("6", "whole, count"));
    // 5 + 7 is past the local's range of 0 to 9: the check fails in the
    // function, and only the evaluate says so.
    let m = refused(
        &mut c,
        "bumped__count_i(small__count_i, 7__count_i)",
        "watch",
    );
    assert!(m.contains("failed a check: [L1"), "{m}");
    assert!(m.contains("the program is where it was"), "{m}");
    assert_eq!(value_of(&mut c, "small__count_i"), "5");
    assert_eq!(c.stack(), vec![("main".to_string(), 8)]);
    c.go("next");
    assert_eq!(c.event("stopped").str_at("reason"), Some("step"));
    assert_eq!(c.stack(), vec![("main".to_string(), 9)]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "before\nafter 5\n");
}

#[test]
fn evaluate_runs_nothing_that_writes() {
    let (_f, mut c) = evals("eval-writes");
    // A procedure may write or change the program's values: an
    // expression is checked as a function's body is, which calls none.
    let m = refused(&mut c, "shout()", "repl");
    assert!(m.contains("[L06"), "{m}");
    let m = refused(&mut c, "argument_count()", "repl");
    assert!(m.contains("[L0622]"), "{m}");
    assert_eq!(c.output("stdout"), "");
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    // Written once, by the program.
    assert_eq!(c.output("stdout"), "loud\nLane 150 2.35 3\n");
}

#[test]
fn hovering_shows_an_expression_but_runs_no_routine() {
    let (_f, mut c) = evals("eval-hover");
    let r = evaluate_in(&mut c, "counts__count_i[last]", "hover");
    assert_eq!(r.get("body").unwrap().str_at("result"), Some("6"));
    let r = evaluate_in(&mut c, "distance__metres_i * 2__count_i", "hover");
    assert_eq!(r.get("body").unwrap().str_at("result"), Some("300"));
    let m = refused(&mut c, "spin__count_i(3__count_i)", "hover");
    assert!(m.contains("Debug Console"), "{m}");
    assert_eq!(console(&mut c, "spin__count_i(3__count_i)").0, "3");
    // A word that names no value is answered at once.
    let m = refused(&mut c, "loop_spin", "hover");
    assert!(m.contains("is not a value here"), "{m}");
    c.ok("disconnect", Json::obj([]));
}

#[test]
fn an_evaluated_loop_stops_after_its_steps() {
    let (_f, mut c) = evals("eval-steps");
    let m = refused(&mut c, "spin__count_i(5_000_000__count_i)", "repl");
    assert!(
        m.contains(&format!("stopped after {} statements", super::eval::STEPS)),
        "{m}"
    );
    assert_eq!(console(&mut c, "spin__count_i(1_000__count_i)").0, "1000");
    assert_eq!(value_of(&mut c, "distance__metres_i"), "150");
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), "loud\nLane 150 2.35 3\n");
}

/// `evaluate` in frame `frame`, in the Debug Console: the whole response.
fn evaluate_at(c: &mut Client, frame: i64, expression: &str) -> Json {
    c.request(
        "evaluate",
        Json::obj([
            ("expression", Json::from(expression)),
            ("frameId", Json::from(frame)),
            ("context", Json::from("repl")),
        ]),
    )
}

#[test]
fn evaluate_sees_the_names_in_scope_where_each_frame_is() {
    let f = Folder::new("eval-frames", &[("main.lane", STEPS)]);
    let file = f.path("main.lane");
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[12]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    // In the loop, its item is a name.
    assert_eq!(
        console(&mut c, "cell__count_i + total__count_i"),
        ("1".to_string(), "whole, count".to_string())
    );
    // A variable declared with no value is read only once it has one
    // (R112), as the checker says where it would be written.
    let m = refused(&mut c, "spare__count_i + 1__count_i", "repl");
    assert!(m.starts_with("[L0"), "{m}");
    // A context's count of its restarts, the lowering's own slot.
    assert_eq!(console(&mut c, "loop_add.restarts()").0, "0");
    c.go("continue");
    c.event("stopped");
    assert_eq!(console(&mut c, "loop_add.restarts()").0, "1");
    assert_eq!(console(&mut c, "cell__count_i + total__count_i").0, "2");
    // In a call, each frame sees its own names.
    c.breakpoints(&file, &[3]);
    c.go("continue");
    c.event("stopped");
    assert_eq!(
        c.stack(),
        vec![
            ("squared__count_i".to_string(), 3),
            ("main".to_string(), 16)
        ]
    );
    let r = evaluate_at(&mut c, 0, "n__count_i * 2__count_i");
    assert_eq!(
        r.get("body").unwrap().str_at("result"),
        Some("6"),
        "{}",
        r.text()
    );
    let r = evaluate_at(&mut c, 1, "total__count_i + 1__count_i");
    assert_eq!(
        r.get("body").unwrap().str_at("result"),
        Some("4"),
        "{}",
        r.text()
    );
    // After the loop, its item is not.
    let r = evaluate_at(&mut c, 1, "cell__count_i + 1__count_i");
    assert_eq!(r.get("success"), Some(&Json::Bool(false)), "{}", r.text());
    c.ok("disconnect", Json::obj([]));
}

#[test]
fn evaluate_at_a_failed_check_shows_how_it_came_about() {
    let f = Folder::new("eval-fails", &[("main.lane", FAILS)]);
    let file = f.path("main.lane");
    let args = ("args", Json::Arr(vec![Json::from("a"), Json::from("b")]));
    let mut c = Client::launch(&file, &[main_arg(), args]);
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.event("stopped").str_at("reason"), Some("exception"));
    // The failed declaration's value, worked out again where it failed.
    assert_eq!(console(&mut c, "start__count_i + step__count_i").0, "11");
    let r = evaluate_at(&mut c, 1, "argument_count() * 3__count_i");
    assert_eq!(r.get("success"), Some(&Json::Bool(false)), "{}", r.text());
    let r = evaluate_at(&mut c, 1, "small__count_i * 2__count_i");
    assert_eq!(
        r.get("body").unwrap().str_at("result"),
        Some("10"),
        "{}",
        r.text()
    );
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(70));
}

// ---------------------------------------------------------------------------
// Programs with tasks (LN-1590)
// ---------------------------------------------------------------------------

/// The bakery of a program with two tasks, `sensor` every 1 ms and
/// `control` every 2 ms, and its test program `test`, whose scenario is
/// `scenario` (LN-1265).
const TASKS_BAKERY: &str = "program sys {
    clock: release_microseconds,
}

program test {
    tests: sys,
    main: scenario,
}

shared raw__rpm_i_shared {
    program: sys,
    initial: 0,
    outside: true,
}

shared speed__rpm_i_shared {
    program: sys,
    initial: 0,
}

task sensor {
    program: sys,
    step: sensed,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}

task control {
    program: sys,
    step: controlled__count_i,
    initial: 0,
    every: 2__milliseconds_i,
    deadline: 2__milliseconds_i,
    budget: 10__microseconds_i,
}
";

const TASKS_RECIPE: &str = "unit microseconds;
unit milliseconds equals 1_000 * microseconds;
unit release_microseconds is reading of microseconds;
unit rpm;
";

/// The program with tasks; the line numbers matter.
const TASKS_SYS: &str = "constant MOST__COUNT_I := 1_000__count_i;

procedure sensed(raw__rpm_i_shared range 0 .. 9_000__rpm_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i) {
    constant RAW__RPM_I := latest(raw__rpm_i_shared);
    publish(speed__rpm_i_shared, RAW__RPM_I);
    return;
} end sensed;

procedure controlled__count_i(old__count_i range 0 .. 1_000__count_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i) range 0 .. 1_000__count_i {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant SPEED__RPM_I := latest(speed__rpm_i_shared);
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: job {old__count_i} sees {SPEED__RPM_I}\\n\");
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end controlled__count_i;
";

/// Its test program's scenario; the line numbers matter.
const TASKS_TEST: &str = "constant LOW__RPM_I := 700__rpm_i;
constant HIGH__RPM_I := 900__rpm_i;
constant CHANGE__RELEASE_MICROSECONDS_I := 2_500__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 7_000__release_microseconds_i;

procedure scenario(raw__rpm_i_shared range 0 .. 9_000__rpm_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i) {
    watch(speed__rpm_i_shared);
    publish(raw__rpm_i_shared, LOW__RPM_I);
    run_until(CHANGE__RELEASE_MICROSECONDS_I);
    publish(raw__rpm_i_shared, HIGH__RPM_I);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

/// What `lane run test.lane` writes.
const TASKS_OUTPUT: &str = "0: job 0 sees 0
1000 microseconds: speed__rpm_i_shared := 700
2000 microseconds: speed__rpm_i_shared := 700
2000: job 1 sees 700
3000 microseconds: speed__rpm_i_shared := 700
4000 microseconds: speed__rpm_i_shared := 900
4000: job 2 sees 900
5000 microseconds: speed__rpm_i_shared := 900
6000 microseconds: speed__rpm_i_shared := 900
6000: job 3 sees 900
";

/// What `evaluate` in frame `frame` shows of `expression`.
fn evaluated(c: &mut Client, frame: i64, expression: &str) -> String {
    let r = evaluate_at(c, frame, expression);
    assert_eq!(r.get("success"), Some(&Json::Bool(true)), "{}", r.text());
    r.get("body")
        .and_then(|b| b.str_at("result"))
        .unwrap()
        .to_string()
}

fn tasks_folder(name: &str) -> Folder {
    Folder::new(
        name,
        &[
            ("lane.bakery", TASKS_BAKERY),
            ("sys.recipe", TASKS_RECIPE),
            ("sys.lane", TASKS_SYS),
            ("test.lane", TASKS_TEST),
        ],
    )
}

/// What `lane run` writes for the test program at `path`, running
/// scenario `entry`.
fn lane_run(path: &str, entry: &str) -> String {
    let source = std::fs::read_to_string(path).unwrap();
    let l = crate::project::load(std::path::Path::new(path), &source).unwrap();
    // LN-511: Oven, the native kernel, writes what the VM does.
    crate::native::kernel::tests::agree(&l, entry);
    let mut out = Vec::new();
    let process = crate::process::Process::new(
        Vec::new(),
        Box::new(std::io::empty()),
        Box::new(std::io::sink()),
    );
    crate::tasks::run::run_scenario(
        &l.program,
        l.system.as_ref().expect("a system"),
        entry,
        std::env::temp_dir(),
        &mut out,
        process,
    )
    .unwrap();
    String::from_utf8(out).unwrap()
}

impl Client {
    /// The threads: each one's id and name.
    fn threads(&mut self) -> Vec<(i64, String)> {
        let body = self.ok("threads", Json::obj([]));
        body.get("threads")
            .and_then(Json::as_arr)
            .unwrap()
            .iter()
            .map(|t| {
                (
                    t.int_at("id").unwrap(),
                    t.str_at("name").unwrap().to_string(),
                )
            })
            .collect()
    }

    /// Thread `thread`'s stack: each frame's id, name and line.
    fn stack_of(&mut self, thread: i64) -> Vec<(i64, String, i64)> {
        let body = self.ok("stackTrace", Json::obj([("threadId", Json::from(thread))]));
        body.get("stackFrames")
            .and_then(Json::as_arr)
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f.int_at("id").unwrap(),
                    f.str_at("name").unwrap().to_string(),
                    f.int_at("line").unwrap(),
                )
            })
            .collect()
    }

    /// A step asked on thread `thread`.
    fn go_on(&mut self, command: &str, thread: i64) {
        self.ok(command, Json::obj([("threadId", Json::from(thread))]));
    }

    /// The next event but output: its name and body.
    fn event_any(&mut self) -> (String, Json) {
        loop {
            while let Some(e) = self.pending.pop_front() {
                match e.str_at("event") {
                    Some("output") => {}
                    Some(n) => {
                        return (n.to_string(), e.get("body").cloned().unwrap_or(Json::Null))
                    }
                    None => {}
                }
            }
            let m = self.receive();
            assert_eq!(m.str_at("type"), Some("event"), "unexpected {}", m.text());
            self.events.push(m.clone());
            self.pending.push_back(m);
        }
    }

    /// The next stop: its thread, and its description.
    fn stopped(&mut self) -> (i64, String) {
        let body = self.event("stopped");
        (
            body.int_at("threadId").unwrap(),
            body.str_at("description").unwrap_or("").to_string(),
        )
    }
}

#[test]
fn a_program_with_tasks_has_a_thread_for_each_task() {
    let f = tasks_folder("threads");
    let test = f.path("test.lane");
    let sys = f.path("sys.lane");
    let mut c = Client::launch(&test, &[("stopOnEntry", Json::from(true))]);
    // A breakpoint in `control`'s job, which every second millisecond
    // releases.
    assert_eq!(c.breakpoints(&sys, &[13]), vec![(13, true)]);
    c.ok("configurationDone", Json::obj([]));
    // The scenario is thread 1, each task one after it, by its name.
    let (thread, description) = c.stopped();
    assert_eq!(thread, 1);
    assert_eq!(
        description,
        "Paused on entry, at 0 microseconds, in the scenario"
    );
    assert_eq!(
        c.threads(),
        vec![
            (1, "scenario".to_string()),
            (2, "sensor".to_string()),
            (3, "control".to_string())
        ]
    );
    c.go("continue");
    // The job stops with its task's thread, at its release.
    let (thread, description) = c.stopped();
    assert_eq!(thread, 3);
    assert_eq!(
        description,
        "Paused on breakpoint, at 0 microseconds, in `control`'s job"
    );
    // Its frames are on its thread; the scenario's on thread 1, at the
    // `run_until` that runs the job; a task with no job running shows when
    // it is next released.
    let job = c.stack_of(3);
    assert_eq!(job.len(), 1);
    assert_eq!((job[0].1.as_str(), job[0].2), ("controlled__count_i", 13));
    let scenario = c.stack_of(1);
    assert_eq!(scenario.len(), 1);
    assert_eq!((scenario[0].1.as_str(), scenario[0].2), ("scenario", 10));
    let idle = c.stack_of(2);
    assert_eq!(idle.len(), 1);
    assert_eq!(idle[0].1, "no job running: next released at 1000");
    // The job's locals, and the scenario's, each by its own frame.
    let locals = c.scope(job[0].0, "Locals");
    let vars = c.variables(locals);
    assert_eq!(find(&vars, "old__count_i").value, "0");
    assert_eq!(find(&vars, "NOW__RELEASE_MICROSECONDS_I").value, "0");
    assert_eq!(evaluated(&mut c, job[0].0, "old__count_i"), "0");
    // An expression in the job's step, which is in the program's file
    // and not the test program's.
    assert_eq!(
        evaluated(&mut c, job[0].0, "old__count_i + 1__count_i"),
        "1"
    );
    assert_eq!(
        evaluated(&mut c, job[0].0, "NOW__RELEASE_MICROSECONDS_I"),
        "0"
    );
    let locals = c.scope(scenario[0].0, "Locals");
    let vars = c.variables(locals);
    assert!(
        vars.iter().any(|v| v.name == "raw__rpm_i_shared"),
        "{vars:?}"
    );
    assert_eq!(
        evaluated(&mut c, scenario[0].0, "LOW__RPM_I + 1__rpm_i"),
        "701"
    );
    // Logical time: the time, which job runs, each task's next release,
    // and each connection as a job released now reads it, with what is
    // published and not seen yet (LN-503).
    let time = c.scope(job[0].0, "Logical time");
    let vars = c.variables(time);
    assert_eq!(find(&vars, "now__release_microseconds_i").value, "0");
    assert_eq!(find(&vars, "running").value, "`control`'s job");
    assert_eq!(find(&vars, "sensor").value, "next released at 1000");
    assert_eq!(find(&vars, "control").value, "running, released at 0");
    assert_eq!(find(&vars, "raw__rpm_i_shared").value, "700");
    assert_eq!(
        find(&vars, "speed__rpm_i_shared").value,
        "0; 700 seen at 1000"
    );
    let control = find(&vars, "control").reference;
    let task = c.variables(control);
    assert_eq!(find(&task, "old__count_i").value, "0");
    assert_eq!(find(&task, "last release").value, "0");
    // The idle task's frame has its state and releases.
    let state = c.scope(idle[0].0, "Task");
    let task = c.variables(state);
    assert_eq!(find(&task, "last release").value, "0");
    assert_eq!(find(&task, "next").value, "next released at 1000");
    c.go("continue");
    let (thread, description) = c.stopped();
    assert_eq!(thread, 3);
    assert!(
        description.ends_with("at 2000 microseconds, in `control`'s job"),
        "{description}"
    );
    let job = c.stack_of(3);
    let locals = c.scope(job[0].0, "Locals");
    assert_eq!(find(&c.variables(locals), "old__count_i").value, "1");
    c.breakpoints(&sys, &[]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), TASKS_OUTPUT);
}

#[test]
fn a_stop_holds_logical_time_and_the_output_is_lane_runs() {
    let f = tasks_folder("held");
    let test = f.path("test.lane");
    let sys = f.path("sys.lane");
    assert_eq!(lane_run(&test, "scenario"), TASKS_OUTPUT);
    let mut c = Client::launch(&test, &[]);
    // Every job of both tasks stops, and nothing runs while it is stopped.
    c.breakpoints(&sys, &[5, 13]);
    c.ok("configurationDone", Json::obj([]));
    let mut stops = Vec::new();
    loop {
        let m = loop {
            let m = c.event_any();
            if matches!(m.0.as_str(), "stopped" | "exited") {
                break m;
            }
        };
        if m.0 == "exited" {
            break;
        }
        let shown = c.output("stdout");
        let description = m.1.str_at("description").unwrap_or("").to_string();
        stops.push((m.1.int_at("threadId").unwrap(), description));
        // While stopped, the output is what came before this job.
        assert!(TASKS_OUTPUT.starts_with(&shown), "{shown}");
        c.go("continue");
    }
    let at = |t: i64, task: &str, thread: i64| {
        (
            thread,
            format!("Paused on breakpoint, at {t} microseconds, in `{task}`'s job"),
        )
    };
    let mut expected = Vec::new();
    for t in 0..7 {
        expected.push(at(t * 1000, "sensor", 2));
        if t % 2 == 0 {
            expected.push(at(t * 1000, "control", 3));
        }
    }
    assert_eq!(stops, expected);
    assert_eq!(c.output("stdout"), TASKS_OUTPUT);
}

#[test]
fn stepping_off_a_jobs_end_goes_where_logical_time_goes_next() {
    let f = tasks_folder("off-end");
    let test = f.path("test.lane");
    let sys = f.path("sys.lane");
    let mut c = Client::launch(&test, &[]);
    c.breakpoints(&sys, &[15]);
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.stopped().0, 3);
    c.breakpoints(&sys, &[]);
    assert_eq!(c.stack_of(3)[0].2, 15);
    // Step Over at the job's last statement: the next job, `sensor`'s at
    // 1 ms, its first statement.
    c.go_on("next", 3);
    let (thread, description) = c.stopped();
    assert_eq!(thread, 2);
    assert!(
        description.ends_with("at 1000 microseconds, in `sensor`'s job"),
        "{description}"
    );
    assert_eq!(c.stack_of(2)[0].2, 5);
    // Step Out of a job: back to the scenario, after its `run_until`, the
    // jobs before 2.5 ms run.
    c.go_on("stepOut", 2);
    let (thread, description) = c.stopped();
    assert_eq!(thread, 1);
    assert!(
        description.ends_with("at 2500 microseconds, in the scenario"),
        "{description}"
    );
    assert_eq!(c.stack_of(1)[0].2, 11);
    assert!(c.output("stdout").ends_with("2000: job 1 sees 700\n"));
    // A step on an idle task's thread: to its next job.
    c.go_on("next", 3);
    let (thread, description) = c.stopped();
    assert_eq!(thread, 3);
    assert!(
        description.ends_with("at 4000 microseconds, in `control`'s job"),
        "{description}"
    );
    assert_eq!(c.stack_of(3)[0].2, 12);
    // Step Over on the scenario's thread while a job runs: the scenario's
    // next statement.
    c.go_on("next", 1);
    let (thread, description) = c.stopped();
    assert_eq!(thread, 1);
    assert!(
        description.ends_with("at 7000 microseconds, in the scenario"),
        "{description}"
    );
    assert_eq!(c.stack_of(1)[0].2, 13);
    // Step Over the scenario's `run_until`... is behind; Step Out on an
    // idle task's thread is refused.
    let r = c.request("stepOut", Json::obj([("threadId", Json::from(2i64))]));
    assert_eq!(r.get("success"), Some(&Json::Bool(false)), "{}", r.text());
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), TASKS_OUTPUT);
}

#[test]
fn stepping_over_run_until_runs_the_jobs_and_into_it_goes_to_the_first() {
    let f = tasks_folder("over-run-until");
    let test = f.path("test.lane");
    let mut c = Client::launch(&test, &[]);
    c.breakpoints(&test, &[10]);
    c.ok("configurationDone", Json::obj([]));
    assert_eq!(c.stopped().0, 1);
    c.breakpoints(&test, &[]);
    // Into: the first job, `sensor`'s at 0.
    c.go("stepIn");
    let (thread, description) = c.stopped();
    assert_eq!(thread, 2);
    assert!(
        description.ends_with("at 0 microseconds, in `sensor`'s job"),
        "{description}"
    );
    // Back over the job's start: the scenario's `run_until`, before it ran.
    c.go("stepBack");
    let (thread, description) = c.stopped();
    assert_eq!(thread, 1);
    assert!(
        description.ends_with("at 0 microseconds, in the scenario"),
        "{description}"
    );
    assert_eq!(c.stack_of(1)[0].2, 10);
    // Back out of a job: the `run_until` that ran it, as Step Back Out
    // goes back to a routine's call.
    c.go("stepIn");
    assert_eq!(c.stopped().0, 2);
    assert_eq!(c.stack_of(2)[0].2, 5);
    c.go_on("next", 2);
    assert_eq!(c.stopped().0, 2);
    c.go_on("next", 2);
    assert_eq!(c.stopped().0, 2);
    assert_eq!(c.stack_of(2)[0].2, 7);
    c.go_on("stepBackOut", 2);
    assert_eq!(c.event("continued").int_at("threadId"), Some(2));
    let body = c.event("stopped");
    assert_eq!(body.int_at("threadId"), Some(1));
    assert_eq!(c.stack_of(1)[0].2, 10);
    // Over: every job before 2.5 ms runs.
    c.go("next");
    let (thread, description) = c.stopped();
    assert_eq!(thread, 1);
    assert!(
        description.ends_with("at 2500 microseconds, in the scenario"),
        "{description}"
    );
    assert_eq!(c.stack_of(1)[0].2, 11);
    assert_eq!(
        c.output("stdout"),
        "0: job 0 sees 0\n1000 microseconds: speed__rpm_i_shared := 700\n2000 microseconds: speed__rpm_i_shared := 700\n2000: job 1 sees 700\n"
    );
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), TASKS_OUTPUT);
}

#[test]
fn stepping_back_crosses_jobs_and_the_run_goes_on_as_lane_runs() {
    let f = tasks_folder("back-jobs");
    let test = f.path("test.lane");
    let sys = f.path("sys.lane");
    let mut c = Client::launch(&test, &[]);
    c.breakpoints(&sys, &[13]);
    c.ok("configurationDone", Json::obj([]));
    c.stopped();
    c.go("continue");
    // `control`'s second job, at 2 ms.
    let (thread, description) = c.stopped();
    assert_eq!(thread, 3);
    assert!(
        description.ends_with("at 2000 microseconds, in `control`'s job"),
        "{description}"
    );
    c.breakpoints(&sys, &[]);
    // Back within the job.
    c.go("stepBack");
    let (thread, _) = c.stopped();
    assert_eq!(thread, 3);
    assert_eq!(c.stack_of(3)[0].2, 12);
    // Back across its start: the last statement before it at its depth,
    // `sensor`'s job's `return` at the same instant (it has the higher
    // priority).
    c.go("stepBack");
    let (thread, description) = c.stopped();
    assert_eq!(thread, 2);
    assert!(
        description.ends_with("at 2000 microseconds, in `sensor`'s job"),
        "{description}"
    );
    assert_eq!(c.stack_of(2)[0].2, 7);
    // Back over two more statements and into the job before: `sensor`'s
    // at 1 ms, its `return`.
    let mut stop = (0, String::new());
    for _ in 0..3 {
        c.go("stepBack");
        stop = c.stopped();
    }
    let (thread, description) = stop;
    assert_eq!(thread, 2);
    assert!(
        description.ends_with("at 1000 microseconds, in `sensor`'s job"),
        "{description}"
    );
    assert_eq!(c.stack_of(2)[0].2, 7);
    // The state is as it was then: what the job reads.
    let frame = c.stack_of(2)[0].0;
    let time = c.scope(frame, "Logical time");
    let vars = c.variables(time);
    assert_eq!(find(&vars, "now__release_microseconds_i").value, "1000");
    assert_eq!(
        find(&vars, "speed__rpm_i_shared").value,
        "700; 700 seen at 2000"
    );
    let control = find(&vars, "control").reference;
    assert_eq!(find(&c.variables(control), "old__count_i").value, "1");
    // Reverse Continue to the last breakpoint hit before here: `control`'s
    // job at 0.
    c.breakpoints(&sys, &[13]);
    c.go("reverseContinue");
    let (thread, description) = c.stopped();
    assert_eq!(thread, 3);
    assert!(
        description.ends_with("at 0 microseconds, in `control`'s job"),
        "{description}"
    );
    // Going on replays the run: each line written once, as `lane run`
    // writes it.
    c.breakpoints(&sys, &[]);
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(0));
    assert_eq!(c.output("stdout"), TASKS_OUTPUT);
}

#[test]
fn a_program_with_tasks_alone_is_refused_and_its_test_program_named() {
    let f = tasks_folder("alone");
    let mut c = Client::start();
    c.ok("initialize", Json::obj([("adapterID", Json::from("lane"))]));
    let r = c.request(
        "launch",
        Json::obj([("program", Json::from(f.path("sys.lane")))]),
    );
    assert_eq!(r.get("success"), Some(&Json::Bool(false)), "{}", r.text());
    let message = r.str_at("message").unwrap();
    assert!(message.contains("`tests: sys,`"), "{message}");
    c.ok("disconnect", Json::obj([]));
}

/// The idle speed example's test program, `lane run`'s output for each
/// scenario the same under the debugger, stopped at every job of the
/// control law or not (LN-1590).
#[test]
fn the_idle_speed_examples_scenarios_debug_as_lane_runs_them() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../projects/examples/idle-speed");
    if !dir.is_dir() {
        return;
    }
    let test = dir.join("idle_speed_test.lane").display().to_string();
    let lane = dir.join("idle_speed.lane").display().to_string();
    let source = std::fs::read_to_string(&lane).unwrap();
    let line = source
        .lines()
        .position(|l| l.contains("constant ERROR__RPM_I :="))
        .unwrap() as i64
        + 1;
    for (scenario, expected) in [
        ("idled", "idle_speed.expected"),
        ("faulted", "idle_speed_faults.expected"),
    ] {
        let expected = std::fs::read_to_string(dir.join(expected))
            .unwrap()
            .replace("\r\n", "\n");
        assert_eq!(lane_run(&test, scenario), expected);
        let mut c = Client::launch(&test, &[("main", Json::from(scenario))]);
        assert_eq!(c.breakpoints(&lane, &[line]), vec![(line, true)]);
        c.ok("configurationDone", Json::obj([]));
        let names: Vec<String> = c.threads().into_iter().map(|t| t.1).collect();
        assert_eq!(
            names,
            vec![
                scenario,
                "overspeed_switch",
                "speed_input",
                "idle_control",
                "throttle_actuator",
                "fault_logger",
                "monitor"
            ]
        );
        let mut stops = 0;
        loop {
            let (event, body) = loop {
                let m = c.event_any();
                if matches!(m.0.as_str(), "stopped" | "exited") {
                    break m;
                }
            };
            if event == "exited" {
                assert_eq!(body.int_at("exitCode"), Some(0));
                break;
            }
            stops += 1;
            let thread = body.int_at("threadId").unwrap();
            assert_eq!(names[thread as usize - 1], "idle_control");
            c.go("continue");
        }
        assert!(stops >= 6, "{stops}");
        assert_eq!(c.output("stdout"), expected, "{scenario}");
    }
}

#[test]
fn a_check_that_fails_in_a_job_stops_on_its_tasks_thread() {
    // `control`'s count may not pass 2: its third job, at 4 ms, fails.
    let sys = TASKS_SYS
        .replace(
            "    write_output(",
            "    variable next__count_i range 0 .. 2__count_i := 0;\n    write_output(",
        )
        .replace(
            "    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);",
            "    next__count_i := old__count_i + 1__count_i;\n    return next__count_i;",
        );
    let f = Folder::new(
        "job-fails",
        &[
            ("lane.bakery", TASKS_BAKERY),
            ("sys.recipe", TASKS_RECIPE),
            ("sys.lane", &sys),
            ("test.lane", TASKS_TEST),
        ],
    );
    let mut c = Client::launch(&f.path("test.lane"), &[]);
    c.ok("configurationDone", Json::obj([]));
    let body = c.event("stopped");
    assert_eq!(body.str_at("reason"), Some("exception"));
    assert_eq!(body.int_at("threadId"), Some(3));
    let description = body.str_at("description").unwrap();
    assert!(
        description.ends_with(", at 4000 microseconds, in `control`'s job"),
        "{description}"
    );
    let job = c.stack_of(3);
    assert_eq!((job[0].1.as_str(), job[0].2), ("controlled__count_i", 16));
    assert_eq!(c.stack_of(1)[0].2, 12);
    // Back to the start of the statement that failed, as the job saw it.
    c.go("stepBack");
    assert_eq!(c.stopped().0, 3);
    assert_eq!(c.stack_of(3)[0].2, 16);
    let frame = c.stack_of(3)[0].0;
    let locals = c.scope(frame, "Locals");
    assert_eq!(find(&c.variables(locals), "old__count_i").value, "2");
    c.go("continue");
    let body = c.event("stopped");
    assert_eq!(body.str_at("reason"), Some("exception"));
    c.go("continue");
    assert_eq!(c.event("exited").int_at("exitCode"), Some(70));
    assert!(c.output("stdout").ends_with("3000 microseconds: speed__rpm_i_shared := 700\n4000 microseconds: speed__rpm_i_shared := 900\n4000: job 2 sees 900\n"), "{}", c.output("stdout"));
}

/// A project with a module: the module's spec and body, whose routines
/// have private names of their own; the line numbers matter.
const SHAPES_LINER: &str = "function area__count_i(width__count_i range 0 .. 100__count_i,
        height__count_i range 0 .. 100__count_i) range 0 .. 10_000__count_i;
";

const SHAPES: &str = "constant SCALE__COUNT_I := 2__count_i;

function scaled__count_i(n__count_i range 0 .. 100__count_i) range 0 .. 200__count_i {
    return n__count_i * SCALE__COUNT_I;
} end scaled__count_i;

function area__count_i(width__count_i range 0 .. 100__count_i,
        height__count_i range 0 .. 100__count_i) range 0 .. 10_000__count_i {
    variable result__count_i range 0 .. 10_000__count_i := width__count_i * height__count_i;
    return result__count_i;
} end area__count_i;
";

/// The program that imports it; a routine whose body rests on its
/// `-- requires`.
const SHAPES_MAIN: &str = "use local common::shapes { area__count_i };

function initial__character(word__text[])
-- requires word__text.used() > 0;
{
    return word__text[first];
} end initial__character;

procedure greet(word__text[])
-- requires word__text.used() > 0;
{
    constant LETTER__CHARACTER := initial__character(word__text);
    write_output(\"{LETTER__CHARACTER}\\n\");
    return;
} end greet;

procedure main(void) {
    variable total__count_i range 0 .. 10_000__count_i := area__count_i(3__count_i, 4__count_i);
    greet(\"Lane\");
    write_output(\"{total__count_i}\\n\");
    return;
} end main;
";

/// The project, stopped at the breakpoint on `line` of `file`.
fn shapes(name: &str, file: &str, line: i64) -> (Folder, Client) {
    let f = Folder::new(
        name,
        &[
            ("lane.bakery", ""),
            ("main.lane", SHAPES_MAIN),
            ("common/shapes.liner", SHAPES_LINER),
            ("common/shapes.lane", SHAPES),
        ],
    );
    let mut c = Client::launch(&f.path("main.lane"), &[main_arg()]);
    assert_eq!(c.breakpoints(&f.path(file), &[line]), vec![(line, true)]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    (f, c)
}

/// The message of a failed evaluate in frame `frame`.
fn refused_at(c: &mut Client, frame: i64, expression: &str) -> String {
    let r = evaluate_at(c, frame, expression);
    assert_eq!(r.get("success"), Some(&Json::Bool(false)), "{}", r.text());
    r.str_at("message").unwrap().to_string()
}

/// LN-1750: the copy of the routine an expression is checked in keeps
/// what the routine may assume, so a call in its body that needs it
/// still checks.
#[test]
fn evaluate_in_a_routine_assumes_what_it_requires() {
    let (_f, mut c) = shapes("eval-requires", "main.lane", 13);
    assert_eq!(c.stack()[0], ("greet".to_string(), 13));
    assert_eq!(
        console(&mut c, "word__text.used() + 1__count_i"),
        ("5".to_string(), "whole, count".to_string())
    );
    assert_eq!(console(&mut c, "initial__character(word__text)").0, "'L'");
    c.ok("disconnect", Json::obj([]));
}

/// LN-1720: in a routine of a module, an expression is checked in the
/// module, with its private names, and the program's frames with theirs.
#[test]
fn evaluate_in_a_modules_routine_sees_the_modules_names() {
    let (_f, mut c) = shapes("eval-module", "common/shapes.lane", 10);
    assert_eq!(
        c.stack(),
        vec![("area__count_i".to_string(), 10), ("main".to_string(), 18)]
    );
    assert_eq!(
        evaluated(&mut c, 0, "(width__count_i * height__count_i) + 1__count_i"),
        "13"
    );
    // The module's private function and constant.
    assert_eq!(
        evaluated(&mut c, 0, "scaled__count_i(height__count_i)"),
        "8"
    );
    assert_eq!(evaluated(&mut c, 0, "SCALE__COUNT_I + 1__count_i"), "3");
    assert_eq!(evaluated(&mut c, 0, "result__count_i + 0__count_i"), "12");
    // The program's names aren't the module's.
    let m = refused_at(&mut c, 0, "total__count_i + 1__count_i");
    assert!(m.starts_with("[L0"), "{m}");
    // The program's frame: its imported function, and not the module's
    // private one.
    assert_eq!(
        evaluated(&mut c, 1, "area__count_i(2__count_i, 2__count_i)"),
        "4"
    );
    let m = refused_at(&mut c, 1, "scaled__count_i(1__count_i)");
    assert!(m.starts_with("[L0"), "{m}");
    c.ok("disconnect", Json::obj([]));
}

/// LN-1722: an expression is checked against the files as the launch read
/// them, not as they are now: the module, the bakery and a new recipe
/// written since change nothing.
#[test]
fn evaluate_reads_the_files_as_the_launch_read_them() {
    let (f, mut c) = shapes("eval-launch-files", "common/shapes.lane", 10);
    assert_eq!(
        evaluated(&mut c, 0, "scaled__count_i(height__count_i)"),
        "8"
    );
    std::fs::write(
        f.0.join("common").join("shapes.lane"),
        SHAPES.replace("2__count_i;", "5__count_i;"),
    )
    .unwrap();
    std::fs::write(f.0.join("common").join("shapes.liner"), "this is not Lane").unwrap();
    std::fs::write(f.0.join("lane.bakery"), "program {").unwrap();
    std::fs::write(f.0.join("clash.recipe"), "unit count;\n").unwrap();
    assert_eq!(evaluated(&mut c, 0, "scaled__count_i(width__count_i)"), "6");
    assert_eq!(evaluated(&mut c, 0, "SCALE__COUNT_I * 1__count_i"), "2");
    assert_eq!(
        evaluated(&mut c, 1, "area__count_i(1__count_i, 5__count_i)"),
        "5"
    );
    c.ok("disconnect", Json::obj([]));
}

/// Arrays longer than the summary shows; the line numbers matter.
const ITEMS: &str =
    "function filled__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {
    variable out__count_i[10__count_i] range 0 .. 9__count_i := { all := n__count_i };
    return out__count_i;
} end filled__count_i;

procedure main(void) {
    variable sevens__count_i[12__count_i] range 0 .. 9__count_i := { all := 7__count_i };
    write_output(\"{sevens__count_i[first]}\\n\");
    return;
} end main;
";

/// LN-1726: the debugger says it answers Copy Value (`clipboard`), and
/// gives it every item where the views show the first 8.
#[test]
fn copy_value_copies_every_item() {
    let f = Folder::new("clipboard", &[("main.lane", ITEMS)]);
    let file = f.path("main.lane");
    let mut c = Client::start();
    let caps = c.ok("initialize", Json::obj([("adapterID", Json::from("lane"))]));
    assert_eq!(
        caps.get("supportsClipboardContext"),
        Some(&Json::Bool(true))
    );
    drop(c);
    let mut c = Client::launch(&file, &[main_arg()]);
    c.breakpoints(&file, &[8]);
    c.ok("configurationDone", Json::obj([]));
    c.event("stopped");
    let result = |c: &mut Client, expression: &str, context: &str| -> String {
        let r = evaluate_in(c, expression, context);
        r.get("body")
            .and_then(|b| b.str_at("result"))
            .unwrap_or_else(|| panic!("{}", r.text()))
            .to_string()
    };
    assert_eq!(
        result(&mut c, "sevens__count_i", "watch"),
        "{7, 7, 7, 7, 7, 7, 7, 7, ... (12 items)}"
    );
    assert_eq!(
        result(&mut c, "sevens__count_i", "clipboard"),
        "{7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7}"
    );
    // An expression's value, checked and run, the same.
    assert_eq!(
        result(&mut c, "filled__count_i(3__count_i)", "repl"),
        "{3, 3, 3, 3, 3, 3, 3, 3, ... (10 items)}"
    );
    assert_eq!(
        result(&mut c, "filled__count_i(3__count_i)", "clipboard"),
        "{3, 3, 3, 3, 3, 3, 3, 3, 3, 3}"
    );
    c.ok("disconnect", Json::obj([]));
}

/// A program with tasks whose connections carry a record with a
/// fixed-point field and whole numbers in a range; the line numbers
/// matter.
const CONNS_BAKERY: &str = "program sys {
    clock: release_microseconds,
}

program test {
    tests: sys,
    main: scenario,
}

shared sample__probe_shared {
    initial: START__PROBE,
    program: sys,
}

channel ticks__count_i_channel {
    program: sys,
    capacity: 4,
}

task sampler {
    program: sys,
    step: sampled,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
    above: logger,
}

task logger {
    program: sys,
    step: logged,
    on: ticks__count_i_channel,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}
";

const CONNS_RECIPE: &str = "unit microseconds;
unit milliseconds equals 1_000 * microseconds;
unit release_microseconds is reading of microseconds;
unit volts;

record probe {
    level__volts_q range 0.0__volts_q .. 10.0__volts_q delta 0.05;
}
";

const CONNS_SYS: &str = "constant START__PROBE := probe {
    level__volts_q := 0.5__volts_q,
};

procedure sampled(sample__probe_shared, ticks__count_i_channel range 0 .. 100__count_i) {
    publish(sample__probe_shared, probe {
        level__volts_q := 2.35__volts_q,
    });
    send(ticks__count_i_channel, 7__count_i);
    send(ticks__count_i_channel, 8__count_i);
    return;
} end sampled;

procedure logged(tick__count_i range 0 .. 100__count_i, sample__probe_shared,
        ticks__count_i_channel range 0 .. 100__count_i) {
    constant SAMPLE__PROBE := latest(sample__probe_shared);
    write_output(\"{tick__count_i} {SAMPLE__PROBE.level__volts_q}\\n\");
    return;
} end logged;
";

const CONNS_TEST: &str = "constant END__RELEASE_MICROSECONDS_I := 3_500__release_microseconds_i;

procedure scenario(sample__probe_shared, ticks__count_i_channel range 0 .. 100__count_i) {
    watch(sample__probe_shared);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

/// LN-1742, LN-1751: the `Logical time` scope shows each connection with
/// its item's type and its values as a local of that type shows them, and
/// a step's connection parameter shows as the connection, not as the
/// number the system passes it by.
#[test]
fn connections_show_with_their_items_types() {
    let f = Folder::new(
        "connections",
        &[
            ("lane.bakery", CONNS_BAKERY),
            ("sys.recipe", CONNS_RECIPE),
            ("sys.lane", CONNS_SYS),
            ("test.lane", CONNS_TEST),
        ],
    );
    let test = f.path("test.lane");
    let sys = f.path("sys.lane");
    let mut c = Client::launch(&test, &[]);
    assert_eq!(c.breakpoints(&sys, &[11]), vec![(11, true)]);
    c.ok("configurationDone", Json::obj([]));
    let (thread, _) = c.stopped();
    assert_eq!(thread, 2);
    let job = c.stack_of(2);
    let time = c.scope(job[0].0, "Logical time");
    let vars = c.variables(time);
    let sample = find(&vars, "sample__probe_shared");
    assert_eq!(
        sample.value,
        "probe { level__volts_q := 0.50 }; probe { level__volts_q := 2.35 } seen at 1000"
    );
    assert_eq!(sample.ty, "shared value of record probe");
    let opened = c.variables(sample.reference);
    assert_eq!(find(&opened, "level__volts_q").value, "0.50");
    assert_eq!(
        find(&opened, "level__volts_q").ty,
        "fixed point, delta 0.05"
    );
    let ticks = find(&vars, "ticks__count_i_channel");
    assert_eq!(ticks.value, "{7, 8}");
    assert_eq!(
        ticks.ty,
        "channel of whole range 0 .. 100, capacity 4, 0 dropped"
    );
    let items = c.variables(ticks.reference);
    assert_eq!(find(&items, "[first + 1]").value, "8");
    assert_eq!(find(&items, "[first + 1]").ty, "whole");
    // The step's parameters, as the connections.
    let locals = c.scope(job[0].0, "Locals");
    let vars = c.variables(locals);
    assert_eq!(find(&vars, "ticks__count_i_channel").value, "{7, 8}");
    assert_eq!(
        find(&vars, "sample__probe_shared").ty,
        "shared value of record probe"
    );
    assert_eq!(
        evaluated(&mut c, job[0].0, "ticks__count_i_channel"),
        "{7, 8}"
    );
    c.ok("disconnect", Json::obj([]));
}
