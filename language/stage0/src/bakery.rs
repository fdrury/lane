//! The bakery, `lane.bakery`: a project's build file (R34, R48), read by
//! Lane's own lexer (LN-520, option C of the bakery proposal).
//!
//! A bakery is blocks of `key: value` pairs, one pair per line, each with a
//! comma:
//!
//! ```text
//! project flight_log {
//!     version: "1.4.0",
//!     lane: "0.0.1",
//! }
//! ```
//!
//! A block is its kind, its name (a path written with `::` for a program,
//! none for `limits` and `lints`), and its pairs. A value is a text
//! literal, a whole number, `true` or `false`, or a name. Nothing is
//! computed: there are no expressions, constants, or references to code
//! but a program's main procedure, so the bakery can't become a build
//! script (R34).
//!
//! This module reads and checks one bakery on its own (its form, L0883,
//! and its values, L0884). What needs the file system or the program (a
//! dependency's directory, version and hash, two versions of one
//! package, a program's file) is `project.rs`.
//!
//! How others do it: Cargo and Alire write TOML, npm JSON, Zig a subset
//! of Zig (ZON, read by Zig's own parser), and Go its own one-line-per-
//! dependency grammar. Lane takes Zig's idea of one lexer for code and
//! manifest, and Go's plainness: one shape, `kind name { key: value, }`,
//! and no quoting rules beyond Lane's text literals.

use crate::diag::Diagnostic;
use crate::lexer::{self, Kw, Tok, Token};
use crate::limits;
use crate::native::target::Target;
use crate::span::Span;

/// A value as written, with where it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written<T> {
    pub value: T,
    pub span: Span,
}

/// A whole bakery, checked. Every key has a default, so an empty bakery
/// (or one with only comments) is valid and means the defaults (R34).
#[derive(Debug, Clone, Default)]
pub struct Bakery {
    pub project: Option<Project>,
    pub dependencies: Vec<Dependency>,
    pub formats: Vec<Format>,
    pub targets: Vec<TargetBlock>,
    pub programs: Vec<Program>,
    pub limits: Limits,
    pub lints: Lints,
    /// Tasks and interrupt handlers (LN-500, LN-501, LN-507), in bakery
    /// order; two with one deadline are ordered by `above` (LN-1512).
    pub tasks: Vec<Task>,
    /// Shared values and channels (LN-502), in bakery order.
    pub connections: Vec<Connection>,
    /// Connections between two programs (LN-1360), in bakery order.
    pub links: Vec<Link>,
    /// Time tables of partitions (LN-505, LN-2249): a program's major
    /// frame, and each window of a partition in it, in bakery order.
    pub schedules: Vec<Schedule>,
    pub windows: Vec<Window>,
}

/// `schedule frame { program: sys, major_frame: 20__milliseconds_i, }`
/// (LN-505, LN-2249): the program's tasks run in partitions, each only
/// in its windows of a frame that repeats.
#[derive(Debug, Clone)]
pub struct Schedule {
    pub name: Written<String>,
    pub program: Written<String>,
    pub major_frame: Duration,
}

/// `window control_first { program: sys, partition: control, offset:
/// 0__milliseconds_i, duration: 8__milliseconds_i, }` (LN-2249): one
/// stretch of the major frame in which the partition's tasks run.
#[derive(Debug, Clone)]
pub struct Window {
    pub name: Written<String>,
    pub program: Written<String>,
    pub partition: Written<String>,
    pub offset: Duration,
    pub duration: Duration,
}

impl Bakery {
    /// The `program` block named `shown`, its path (`tools::compare_routes`).
    pub fn program(&self, shown: &str) -> Option<&Program> {
        self.programs.iter().find(|p| p.shown() == shown)
    }

    /// The shared values and channels of the program `shown`, in bakery
    /// order (LN-1261).
    pub fn connections_of<'a>(
        &'a self,
        shown: &'a str,
    ) -> impl Iterator<Item = &'a Connection> + 'a {
        self.connections
            .iter()
            .filter(move |c| c.program.value == shown)
    }
}

/// A time written in the bakery: a whole number of a unit the recipes
/// declare, the unit named in the key, as `memory__mebibytes` names its
/// (`every: 5__milliseconds_i,`). It is converted exactly to the clock's
/// unit when the program is checked (`tasks.rs`, L0863).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Duration {
    pub count: u64,
    /// The unit, as the named number names it (`milliseconds` in
    /// `10__milliseconds_i`, LN-1260); a core's speed's, as its key does.
    pub unit: String,
    /// The key and its value.
    pub span: Span,
}

/// What releases a task's job (LN-507).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Release {
    /// A periodic task: `every`, first released at `offset`.
    Every {
        period: Duration,
        offset: Option<Duration>,
    },
    /// An event task, released by each item of a channel, at least
    /// `separation` apart (section 3.6 of the proposal).
    On {
        channel: Written<String>,
        separation: Duration,
    },
    /// An interrupt handler, released by the hardware's `vector`, at least
    /// `separation` apart (section 3.7).
    Vector {
        vector: Written<String>,
        separation: Duration,
    },
    /// The health step (LN-508): released by each fault the runtime
    /// reports on its built-in fault channel, which holds `capacity`
    /// faults, at least `separation` apart (section 4.4).
    Faults { separation: Duration, capacity: u64 },
}

/// A starting value written in the bakery: a whole number, a flag, or
/// the name of a constant from the program's packages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Initial {
    /// A whole number, named (`5__rpm_i`, LN-1144) or `0`.
    Number(u64, Option<String>),
    Flag(bool),
    Name(String),
}

/// `task brake_control { step: controlled__brake_state, ... }`, or an
/// `interrupt` block: a step procedure, called once per release (LN-500).
#[derive(Debug, Clone)]
pub struct Task {
    pub name: Written<String>,
    /// The program it belongs to (LN-1261): a `program` block with a
    /// `clock`, named by its path.
    pub program: Written<String>,
    /// An interrupt handler, above every task (LN-506, LN-507).
    pub interrupt: bool,
    /// The step: one procedure, given the old state and giving the new.
    pub step: Written<String>,
    /// The state at the first release; none for a step with no state.
    pub initial: Option<Written<Initial>>,
    pub release: Release,
    /// At most the period or separation; priorities come from it (LN-506).
    pub deadline: Duration,
    /// The task of the same deadline this one is above (LN-1512):
    /// `above: throttle_actuator,`. Two tasks with one deadline are an
    /// error unless `above` orders them.
    pub above: Option<Written<String>>,
    /// The longest a job may run (LN-510); enforced by the kernel.
    pub budget: Duration,
    /// The partition it runs in, under a time table (LN-505, LN-2249).
    pub partition: Option<Written<String>>,
}

impl Task {
    /// `task`, `interrupt`, or `health`, as the bakery writes it.
    pub fn kind(&self) -> &'static str {
        if self.interrupt {
            "interrupt"
        } else if matches!(self.release, Release::Faults { .. }) {
            "health"
        } else {
            "task"
        }
    }

    /// The period or separation: the shortest time between releases.
    pub fn spacing(&self) -> &Duration {
        match &self.release {
            Release::Every { period, .. } => period,
            Release::On { separation, .. }
            | Release::Vector { separation, .. }
            | Release::Faults { separation, .. } => separation,
        }
    }
}

/// `shared pedal__pedal_reading_shared { initial: ..., }` or `channel
/// faults__fault_event_channel { capacity: 8, }` (LN-502).
#[derive(Debug, Clone)]
pub struct Connection {
    pub name: Written<String>,
    /// The program it belongs to (LN-1261), as a task's.
    pub program: Written<String>,
    pub kind: crate::names::ConnKind,
    /// A shared value's starting value, seen before the first publish.
    pub initial: Option<Written<Initial>>,
    /// A channel's capacity: a full channel drops its oldest item (LN-504).
    pub capacity: u64,
    /// Written from outside the program (`outside: true`): a register, or
    /// on the VM a test program's scenario (LN-1265), never a step.
    pub outside: bool,
    /// A device's register in the program's target file (LN-561): `device
    /// control__timer1_control_device { register: timer1_control, }`.
    pub register: Option<Written<String>>,
}

/// `link demand { from: ecus::brake::demand__percent_i_shared, to:
/// ecus::engine::demand__percent_i_shared, latency: 2__milliseconds_i, }`
/// (LN-1360): a shared value or channel of one program, carried to the
/// one of the same name in another (`tasks/link.rs`), or `to: outside,`
/// the world outside the project (LN-2163).
#[derive(Debug, Clone)]
pub struct Link {
    pub name: Written<String>,
    /// The writing end: a program's path and its connection's name.
    pub from: Written<String>,
    /// The reading end, or `outside`.
    pub to: Written<String>,
    /// How long after the writer publishes or sends a value it arrives.
    pub latency: Duration,
}

/// `project flight_log { version: "1.4.0", lane: "0.0.1", }`.
#[derive(Debug, Clone)]
pub struct Project {
    pub name: Written<String>,
    /// The project's own version: what a dependency on it pins.
    pub version: Option<Written<String>>,
    /// The exact Lane version it is built with (LN-523).
    pub lane: Option<Written<String>>,
}

/// `dependency geodesy { version: "2.1.0", sha256: "...", }` (LN-521,
/// LN-522), or a second copy of one (`copy_of`, LN-470).
#[derive(Debug, Clone)]
pub struct Dependency {
    /// Its local name: what `use lib geodesy::distance` names.
    pub name: Written<String>,
    pub version: Option<Written<String>>,
    pub sha256: Option<Written<String>>,
    /// The package this is a second copy of, under its own name.
    pub copy_of: Option<Written<String>>,
    /// Where its files are, from the project root.
    pub directory: Option<Written<String>>,
    /// Where `lane fetch` copies it from.
    pub url: Option<Written<String>>,
    /// The block's closing brace, where `lane fetch` adds a hash.
    pub close: Span,
}

impl Dependency {
    /// The package it is: its own name, or the one it is a copy of.
    pub fn package(&self) -> &str {
        self.copy_of
            .as_ref()
            .map_or(self.name.value.as_str(), |c| c.value.as_str())
    }

    /// Its directory, from the project root: `dependencies/<name>` unless
    /// `directory` says otherwise (LN-521).
    pub fn directory(&self) -> String {
        match &self.directory {
            Some(d) => d.value.clone(),
            None => format!("dependencies/{}", self.name.value),
        }
    }
}

/// How a format rounds: R25's five methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    TowardNegative,
    TowardPositive,
    TowardZero,
    AwayFromZero,
    NearestEven,
}

const ROUNDINGS: &[(&str, Rounding)] = &[
    ("toward_negative", Rounding::TowardNegative),
    ("toward_positive", Rounding::TowardPositive),
    ("toward_zero", Rounding::TowardZero),
    ("away_from_zero", Rounding::AwayFromZero),
    ("nearest_even", Rounding::NearestEven),
];

/// Where a value sits in its width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
}

const ALIGNS: &[(&str, Align)] = &[("left", Align::Left), ("right", Align::Right)];

/// Which numbers show a sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// Only negative numbers: `-42`, `42`.
    Negative,
    /// Every number: `-42`, `+42`, `+0`.
    Always,
}

const SIGNS: &[(&str, Sign)] = &[("negative", Sign::Negative), ("always", Sign::Always)];

/// The characters a format's `separator` may be (LN-961): R105's `_`
/// (the default, so the text reads back as a Lane literal), `,`, `'`,
/// and a space. Each is one ASCII character that can't be read as part
/// of a number; `.` is the decimal point, so it is refused.
pub const SEPARATORS: &[u8] = b"_,' ";

/// A named format (LN-236, LN-237), used in a hole as `{x:money}`
/// (LN-484). It applies only to its own project's packages (LN-526):
/// `formats.rs` finds it for each hole, checks it against the value's
/// kind, and shows the value. Every key has a default, written beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    pub name: Written<String>,
    /// Convert to this unit before showing (R25); none by default.
    pub unit: Option<Written<String>>,
    /// 2, 8, 10, or 16; `None` (not written) is 10.
    pub base: Option<u32>,
    /// Digits after the point; `None` shows a float's exact value and a
    /// whole number with no point.
    pub places: Option<u32>,
    /// How the shown value rounds when `places` cuts digits; required
    /// then, never implied.
    pub rounding: Option<Rounding>,
    /// R105's `_` groups; false by default.
    pub grouped: bool,
    /// What goes between groups (LN-961): one of `SEPARATORS`, `_` by
    /// default.
    pub separator: u8,
    /// `negative` by default.
    pub sign: Sign,
    /// The least characters shown, padded with spaces; none by default.
    pub width: Option<u32>,
    /// Where the value sits in its `width`: right for a number, left for
    /// a character or text, by default.
    pub align: Option<Align>,
    /// The least digits before the point, filled with zeros; 1 by default.
    pub digits: u32,
}

/// `target server { system: "linux-x86-64", memory__mebibytes: 1_024, }`:
/// a system, chosen by `--target server`, and its memory (LN-524,
/// LN-525). A target may also give the timing model `lane timing` uses
/// (LN-510, section 4.2 of the concurrency proposal): its core's speed,
/// `cycles_per__microseconds: 100,`, and the cycles of any IR opcode,
/// `cost_div: 40,`, and a budget for any function of the program on this
/// chip, `budget_filtered__rpm_i: 50__microseconds_i,` (LN-1315). A
/// target with a timing model and no `system` is one Lane analyses but
/// has no back end for yet (LN-511).
#[derive(Debug, Clone)]
pub struct TargetBlock {
    pub name: Written<String>,
    pub system: Option<Target>,
    pub memory_mebibytes: u64,
    pub stack_kibibytes: u64,
    /// `cycles_per__<unit>`: the core's cycles in one unit of time, a unit
    /// the recipes declare.
    pub speed: Option<Duration>,
    /// `cost_<opcode>`: an opcode's cycles, changed from the abstract
    /// core's (`timing::COSTS`).
    pub costs: Vec<(Written<String>, u64)>,
    /// `budget_<function>: <time>,`: a function's budget on this chip
    /// (LN-1315), the function's name as written, and the time (its span
    /// the key and value), checked by `lane timing`.
    pub budgets: Vec<(Written<String>, Duration)>,
    /// The chip's target file, from the project root (LN-560): where its
    /// registers are (`devices/target.rs`).
    pub chip: Option<Written<String>>,
    /// `system: "wasi-wasm32"`: a WebAssembly module for WASI (LN-2031).
    /// `system` is then `None`, since the program is checked as for the
    /// machine running the compiler; `stack_kibibytes` is the engine's
    /// call stack the module may use (wasmtime's default when not
    /// written, LN-2034), and `memory_mebibytes` bounds its memory.
    pub wasm: bool,
}

/// `program tools::compare_routes { main: compare__compare_status, }`:
/// a program, named by its file's path from the project root (LN-527),
/// and its main procedure (R45, K10).
#[derive(Debug, Clone)]
pub struct Program {
    /// The path's parts: `tools::compare_routes` is `tools/compare_routes.lane`.
    pub path: Written<Vec<String>>,
    pub main: Option<Written<String>>,
    /// A program with tasks names its clock instead of a main procedure:
    /// the unit, a reading from the recipes, that `release_time()` and
    /// `clock_time()` give (LN-509), and that every bakery time converts
    /// to exactly.
    pub clock: Option<Written<String>>,
    /// A test program names the program with tasks it tests (LN-1265):
    /// its file is compiled with that program's, and its `main` is a
    /// scenario that drives it.
    pub tests: Option<Written<String>>,
    /// A program with devices names the target it runs on (LN-560), whose
    /// `chip` says where each register is.
    pub target: Option<Written<String>>,
    /// A test program may run a program linked to the one it tests beside
    /// it (LN-2164): `with: ecus::brake,`.
    pub with: Option<Written<String>>,
    /// The program's other starts, each with a short name (LN-1107):
    /// `main_example: example,` and `test_check: check__verdict,`, in
    /// bakery order. `--main check` runs the one named `check`, and `lane
    /// test` runs the tests.
    pub starts: Vec<Start>,
}

/// A start the bakery names beside `main` (LN-1107): `main_<name>:
/// <procedure>,` or, for a test, `test_<name>: <procedure>,`.
#[derive(Debug, Clone)]
pub struct Start {
    /// The short name, the key after `main_` or `test_`: what `--main`
    /// takes.
    pub name: Written<String>,
    /// The procedure it runs.
    pub procedure: Written<String>,
    /// A test, which `lane test` runs: it passes when it ends normally
    /// with exit code 0.
    pub test: bool,
}

impl Program {
    /// Its file, from the project root.
    pub fn file(&self) -> String {
        format!("{}.lane", self.path.value.join("/"))
    }

    pub fn shown(&self) -> String {
        self.path.value.join("::")
    }

    /// The start whose short name is `name` (LN-1107), if the block names
    /// one.
    pub fn start(&self, name: &str) -> Option<&Start> {
        self.starts
            .iter()
            .find(|s| s.name.value.eq_ignore_ascii_case(name))
    }

    /// The tests `lane test` runs (LN-1107): a test program's `main`, its
    /// scenario, by its procedure's name, then each `test_<name>` start, as
    /// (what `--main` takes, procedure).
    pub fn tests(&self) -> Vec<(String, String)> {
        let mut all = Vec::new();
        if let (Some(_), Some(m)) = (&self.tests, &self.main) {
            all.push((m.value.clone(), m.value.clone()));
        }
        for s in self.starts.iter().filter(|s| s.test) {
            all.push((s.name.value.clone(), s.procedure.value.clone()));
        }
        all
    }
}

/// The `limits` block (LN-525, LN-582): the parser's nesting, the
/// operators in one expression, and an array's dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub nesting: usize,
    pub operators: usize,
    pub dimensions: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            nesting: limits::MAX_NESTING,
            operators: limits::MAX_CHAIN,
            dimensions: limits::MAX_DIMENSIONS,
        }
    }
}

/// The `lints` block (LN-528): the HIS thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lints {
    pub cyclomatic: u64,
    pub statements: u64,
    pub parameters: u64,
    pub context_depth: u64,
}

impl Default for Lints {
    fn default() -> Self {
        Lints {
            cyclomatic: 10,
            statements: 50,
            parameters: 5,
            context_depth: 4,
        }
    }
}

// ---------------------------------------------------------------------------
// Reading: blocks of pairs
// ---------------------------------------------------------------------------

/// A value as the lexer gave it.
#[derive(Debug, Clone)]
pub(crate) enum Value {
    Text(String),
    Number(u64),
    /// A named whole number (LN-1144, LN-1260): `10__milliseconds_i`, its
    /// count and its unit and letter.
    Quantity(u64, String),
    Flag(bool),
    Name(String),
    /// A bit pattern written in hex or binary, `0x4000_0000`: an address
    /// or a register's reset value in a target file (LN-560).
    Bits(u64),
}

impl Value {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Value::Text(_) => "text",
            Value::Number(_) => "a whole number",
            Value::Quantity(..) => "a named whole number",
            Value::Flag(_) => "a flag",
            Value::Name(_) => "a name",
            Value::Bits(_) => "a bit pattern",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Pair {
    pub key: Written<String>,
    pub value: Written<Value>,
}

#[derive(Debug, Clone)]
pub(crate) struct Block {
    pub kind: Written<String>,
    pub name: Option<Written<Vec<String>>>,
    pub pairs: Vec<Pair>,
    pub close: Span,
}

struct Reader<'a> {
    toks: &'a [Token],
    pos: usize,
    diags: Vec<Diagnostic>,
    /// The numbers read as a folder's or file's name in a program's path
    /// (`2015`, LN-666): they are names, so how code groups a number's
    /// digits (L0107) doesn't apply to them.
    path_numbers: Vec<Span>,
}

const FORM_HELP: &str = "a bakery is blocks of `key: value` pairs, one per line, each with a comma: `format money {` on one line, then `    places: 2,`, then `}`";

impl Reader<'_> {
    fn peek(&self) -> &Token {
        &self.toks[self.pos.min(self.toks.len() - 1)]
    }

    fn next(&mut self) -> Token {
        let t = self.peek().clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn error(&mut self, span: Span, message: String, help: &str) {
        self.diags
            .push(Diagnostic::error("L0883", span, message).with_help(help));
    }

    /// Skip to the end of the pair or block that went wrong: past the next
    /// `,`, or to the next `}`.
    fn skip_pair(&mut self) {
        loop {
            match self.peek().tok {
                Tok::Comma => {
                    self.next();
                    return;
                }
                Tok::RBrace | Tok::Eof => return,
                _ => {
                    self.next();
                }
            }
        }
    }

    /// Skip past the next `}` (a block that can't be read).
    fn skip_block(&mut self) {
        loop {
            match self.next().tok {
                Tok::RBrace | Tok::Eof => return,
                _ => {}
            }
        }
    }

    fn blocks(&mut self) -> Vec<Block> {
        let mut blocks = Vec::new();
        loop {
            let t = self.next();
            let kind = match &t.tok {
                Tok::Eof => return blocks,
                Tok::Ident(s) => Written {
                    value: s.to_ascii_lowercase(),
                    span: t.span,
                },
                // One bad character is one error (LN-358).
                Tok::Error => {
                    self.skip_block();
                    continue;
                }
                other => {
                    self.error(
                        t.span,
                        format!(
                            "a bakery block starts with its kind, such as `project` or `dependency`, not {}",
                            other.describe()
                        ),
                        FORM_HELP,
                    );
                    self.skip_block();
                    continue;
                }
            };
            let name = self.block_name();
            let open = self.next();
            if open.tok != Tok::LBrace {
                if open.tok != Tok::Error {
                    self.error(
                        open.span,
                        format!(
                            "expected `{{` to open the `{}` block, found {}",
                            kind.value,
                            open.tok.describe()
                        ),
                        FORM_HELP,
                    );
                }
                self.skip_block();
                continue;
            }
            let mut pairs: Vec<Pair> = Vec::new();
            // The line the last pair (or the `{`) ended on.
            let mut last_line = open.span.line;
            let close = loop {
                let t = self.peek().clone();
                match &t.tok {
                    Tok::RBrace => {
                        self.next();
                        if !pairs.is_empty() && t.span.line == last_line {
                            self.diags.push(
                                Diagnostic::error(
                                    "L0603",
                                    t.span,
                                    "the closing `}` of a bakery block goes on its own line",
                                )
                                .with_help(FORM_HELP),
                            );
                        }
                        break t.span;
                    }
                    Tok::Eof => {
                        self.error(
                            t.span,
                            format!("the `{}` block has no closing `}}`", kind.value),
                            FORM_HELP,
                        );
                        break t.span;
                    }
                    _ => {}
                }
                if let Some(pair) = self.pair(&kind.value) {
                    if pair.key.span.line == last_line {
                        self.diags.push(
                            Diagnostic::error(
                                "L0603",
                                pair.key.span,
                                format!("`{}` goes on a line of its own", pair.key.value),
                            )
                            .with_help(FORM_HELP),
                        );
                    }
                    last_line = self.toks[self.pos.saturating_sub(1)].span.line;
                    pairs.push(pair);
                } else {
                    last_line = self.toks[self.pos.saturating_sub(1)].span.line;
                }
            };
            blocks.push(Block {
                kind,
                name,
                pairs,
                close,
            });
        }
    }

    /// A block's name: a name, or a program's path, `tools::compare_routes`
    /// (LN-527). `true` and `false` are words too, so `true.lane` can be a
    /// program.
    fn block_name(&mut self) -> Option<Written<Vec<String>>> {
        let first = self.peek().clone();
        let word = |t: &Token| match &t.tok {
            Tok::Ident(s) => Some(s.to_ascii_lowercase()),
            Tok::Keyword(Kw::True) => Some("true".to_string()),
            Tok::Keyword(Kw::False) => Some("false".to_string()),
            // A folder or file named by digits alone, `2015` (LN-666): a
            // path names files, and a folder named by a year is common.
            // Only plain digits, as written: `2_015` or `0x7DF` is no
            // folder's name.
            Tok::Int(n) if n.unit.is_none() && written_digits(t, &n.digits) => {
                Some(n.digits.clone())
            }
            _ => None,
        };
        let w = word(&first)?;
        if matches!(first.tok, Tok::Int(_)) {
            self.path_numbers.push(first.span);
        }
        self.next();
        let mut parts = vec![w];
        let mut span = first.span;
        // The lexer reads `::` with no space as one token (LN-006); two
        // colons with a space between them are an error.
        while matches!(self.peek().tok, Tok::Colon | Tok::PathSep) {
            let a = self.next();
            let adjacent = a.tok == Tok::PathSep;
            let b = if adjacent { a.clone() } else { self.next() };
            if !adjacent {
                self.error(
                    a.span,
                    "a program's path joins its folders and file with `::`, written with no space: `tools::compare_routes`".to_string(),
                    FORM_HELP,
                );
                if b.tok != Tok::Colon {
                    return Some(Written { value: parts, span });
                }
            }
            let seg = self.next();
            match word(&seg) {
                Some(w) => {
                    if matches!(seg.tok, Tok::Int(_)) {
                        self.path_numbers.push(seg.span);
                    }
                    parts.push(w);
                    span = span.to(seg.span);
                }
                None => {
                    self.error(
                        seg.span,
                        format!(
                            "expected a folder or file name after `::`, found {}",
                            seg.tok.describe()
                        ),
                        FORM_HELP,
                    );
                    return Some(Written { value: parts, span });
                }
            }
        }
        Some(Written { value: parts, span })
    }

    /// One `key: value,` pair; `None` (reported, and skipped) if it can't
    /// be read.
    fn pair(&mut self, kind: &str) -> Option<Pair> {
        let k = self.next();
        let key = match &k.tok {
            Tok::Ident(s) => s.to_ascii_lowercase(),
            // A format's unit, the one keyword that is a key; `start`, the
            // key a program's main procedure had before K10, is read so
            // that its error can name `main`.
            Tok::Keyword(Kw::Start) => "start".to_string(),
            Tok::Keyword(Kw::Unit) => "unit".to_string(),
            // An event task's channel, `on: faults__fault_event_channel,`
            // (section 3.3 of the concurrency proposal).
            Tok::Keyword(Kw::On) => "on".to_string(),
            // A periodic task's first release, `offset: 5__milliseconds_i,`
            // (LN-1260), a recipe's word for a reading's zero elsewhere.
            Tok::Keyword(Kw::Offset) => "offset".to_string(),
            // A target file's register names the boundary of its encodings
            // (LN-560), `encoding: timer1_control,`.
            Tok::Keyword(Kw::Encoding) => "encoding".to_string(),
            // A link's reading end (LN-1360), `to: ecus::engine::...,`.
            Tok::Keyword(Kw::To) => "to".to_string(),
            Tok::Error => {
                self.skip_pair();
                return None;
            }
            other => {
                self.error(
                    k.span,
                    format!(
                        "expected a key in the `{kind}` block, found {}",
                        other.describe()
                    ),
                    FORM_HELP,
                );
                self.skip_pair();
                return None;
            }
        };
        let key = Written {
            value: key,
            span: k.span,
        };
        let colon = self.next();
        if colon.tok != Tok::Colon {
            let help = if colon.tok == Tok::Assign {
                "the bakery writes `key: value`, not `:=`: it holds settings, not assignments"
            } else {
                FORM_HELP
            };
            self.error(
                colon.span,
                format!(
                    "expected `:` after `{}`, found {}",
                    key.value,
                    colon.tok.describe()
                ),
                help,
            );
            self.skip_pair();
            return None;
        }
        let v = self.next();
        // A path's span runs to its last part (LN-1360).
        let mut end = v.span;
        let value = match &v.tok {
            Tok::Str(s) => Value::Text(s.clone()),
            Tok::Int(s) => match s.replace('_', "").parse::<u64>() {
                Ok(n) => match &s.unit {
                    Some(u) => Value::Quantity(n, u.clone()),
                    None => Value::Number(n),
                },
                Err(_) => {
                    self.error(
                        v.span,
                        format!("`{s}` is too large for a bakery number"),
                        FORM_HELP,
                    );
                    self.skip_pair();
                    return None;
                }
            },
            Tok::Keyword(Kw::True) => Value::Flag(true),
            Tok::Keyword(Kw::False) => Value::Flag(false),
            Tok::Bits(b) => Value::Bits(*b),
            Tok::Ident(s) => {
                // A program's path, `program: ecus::brake,` (LN-1261).
                let mut name = s.to_ascii_lowercase();
                while self.peek().tok == Tok::PathSep {
                    let part = self.toks.get(self.pos + 1).and_then(|t| match &t.tok {
                        Tok::Ident(p) => Some(p.to_ascii_lowercase()),
                        _ => None,
                    });
                    let Some(part) = part else {
                        break;
                    };
                    end = self.toks[self.pos + 1].span;
                    self.pos += 2;
                    name = format!("{name}::{part}");
                }
                Value::Name(name)
            }
            Tok::Error => {
                self.skip_pair();
                return None;
            }
            other => {
                let why = match other {
                    Tok::Holes(_) => {
                        "a bakery text has no holes: write a brace twice, `{{` or `}}`".to_string()
                    }
                    Tok::Decimal(_) | Tok::Float(_) => {
                        "bakery numbers are whole numbers".to_string()
                    }
                    Tok::Minus => "bakery numbers are never negative".to_string(),
                    _ => format!(
                        "a value is text, a whole number, `true` or `false`, or a name, not {}",
                        other.describe()
                    ),
                };
                self.error(
                    v.span,
                    format!("`{}` has no value it can take: {why}", key.value),
                    "values are data: there are no expressions or constants in the bakery (R34)",
                );
                self.skip_pair();
                return None;
            }
        };
        let value = Written {
            value,
            span: v.span.to(end),
        };
        let comma = self.peek().clone();
        if comma.tok == Tok::Comma {
            self.next();
        } else {
            self.error(
                comma.span,
                format!(
                    "expected `,` after the value of `{}`, found {}",
                    key.value,
                    comma.tok.describe()
                ),
                "every pair ends with a comma, the last one too, as every record's and choice's members do (L0602)",
            );
            self.skip_pair();
            // More on the value's line is an expression, which the bakery
            // never holds: the value is dropped, with one error.
            if comma.span.line == value.span.line {
                return None;
            }
        }
        Some(Pair { key, value })
    }
}

// ---------------------------------------------------------------------------
// Checking: kinds, keys, and values
// ---------------------------------------------------------------------------

/// What a key's value must be.
#[derive(Clone, Copy)]
enum Want {
    Text,
    Name,
    Flag,
    /// A whole number in this range.
    Number(u64, u64),
    /// A time, at least this many of the unit it names (`every:
    /// 5__milliseconds_i,`, LN-1260).
    Duration(u64),
    /// A starting value: a whole number, a flag, or a constant's name.
    Initial,
    /// An opcode's cycles: `cost_<opcode>: 3,`, any opcode of
    /// `timing::COSTS`, at most this many.
    Cost(u64),
    /// A program's start with a short name (LN-1107): `main_example:
    /// example,` or `test_check: check__verdict,`, a procedure's name.
    Start,
    /// A function's budget on a target (LN-1315): `budget_<function>:
    /// 50__microseconds_i,`, a time, as a task's budget is.
    Budget,
}

/// One key a block may hold.
struct Key {
    name: &'static str,
    want: Want,
    required: bool,
}

const fn key(name: &'static str, want: Want) -> Key {
    Key {
        name,
        want,
        required: false,
    }
}

const fn required(name: &'static str, want: Want) -> Key {
    Key {
        name,
        want,
        required: true,
    }
}

/// How a kind is named.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Naming {
    None,
    Name,
    Path,
}

struct Kind {
    name: &'static str,
    naming: Naming,
    /// Whether a bakery may hold more than one.
    many: bool,
    keys: &'static [Key],
}

const LIMIT_MAX: u64 = 10_000;

/// The most items a channel holds (stage 0's own limit).
pub const CHANNEL_MAX: u64 = 65_536;

/// The most cycles a target may give one instruction.
const COST_MAX: u64 = 1_000_000;

const KINDS: &[Kind] = &[
    Kind {
        name: "project",
        naming: Naming::Name,
        many: false,
        keys: &[key("version", Want::Text), key("lane", Want::Text)],
    },
    Kind {
        name: "dependency",
        naming: Naming::Name,
        many: true,
        keys: &[
            required("version", Want::Text),
            key("sha256", Want::Text),
            key("copy_of", Want::Name),
            key("directory", Want::Text),
            key("url", Want::Text),
        ],
    },
    Kind {
        name: "format",
        naming: Naming::Name,
        many: true,
        keys: &[
            key("base", Want::Number(2, 16)),
            key("places", Want::Number(0, 18)),
            key("rounding", Want::Name),
            key("grouped", Want::Flag),
            key("separator", Want::Text),
            key("width", Want::Number(1, 1000)),
            key("align", Want::Name),
            key("sign", Want::Name),
            key("digits", Want::Number(1, 64)),
            key("unit", Want::Name),
        ],
    },
    Kind {
        name: "target",
        naming: Naming::Name,
        many: true,
        // `system`, unless the target gives a timing model (checked in
        // `fill`).
        keys: &[
            key("system", Want::Text),
            key(
                "memory__mebibytes",
                Want::Number(1, limits::MAX_MEMORY_MEBIBYTES),
            ),
            key(
                "stack__kibibytes",
                Want::Number(64, limits::MAX_MEMORY_MEBIBYTES * 1024),
            ),
            key("cycles_per", Want::Duration(1)),
            key("cost", Want::Cost(COST_MAX)),
            key(BUDGET, Want::Budget),
            key("chip", Want::Text),
        ],
    },
    Kind {
        name: "program",
        naming: Naming::Path,
        many: true,
        // `main` or a start, or for a program with tasks `clock`
        // (checked in `fill`).
        keys: &[
            key("main", Want::Name),
            key("clock", Want::Name),
            key("tests", Want::Name),
            key("with", Want::Name),
            key("target", Want::Name),
            key(START, Want::Start),
            key(TEST, Want::Start),
        ],
    },
    Kind {
        name: "limits",
        naming: Naming::None,
        many: false,
        keys: &[
            key("nesting", Want::Number(1, limits::NESTING_CEILING as u64)),
            key(
                "operators",
                Want::Number(1, limits::OPERATORS_CEILING as u64),
            ),
            key("dimensions", Want::Number(1, limits::MAX_DIMENSIONS as u64)),
        ],
    },
    Kind {
        name: "lints",
        naming: Naming::None,
        many: false,
        keys: &[
            key("cyclomatic", Want::Number(1, LIMIT_MAX)),
            key("statements", Want::Number(1, LIMIT_MAX)),
            key("parameters", Want::Number(1, LIMIT_MAX)),
            key("context_depth", Want::Number(1, LIMIT_MAX)),
        ],
    },
    // Concurrency (LN-500 to LN-512): tasks and interrupt handlers are
    // steps, connected by shared values and channels. The times name
    // their unit in the key; which keys a release needs is checked in
    // `fill`.
    Kind {
        name: "task",
        naming: Naming::Name,
        many: true,
        keys: &[
            required("program", Want::Name),
            required("step", Want::Name),
            key("initial", Want::Initial),
            key("every", Want::Duration(1)),
            key("offset", Want::Duration(0)),
            key("on", Want::Name),
            key("separation", Want::Duration(1)),
            required("deadline", Want::Duration(1)),
            required("budget", Want::Duration(1)),
            key("above", Want::Name),
            key("partition", Want::Name),
        ],
    },
    Kind {
        name: "interrupt",
        naming: Naming::Name,
        many: true,
        keys: &[
            required("program", Want::Name),
            required("step", Want::Name),
            key("initial", Want::Initial),
            required("vector", Want::Name),
            required("separation", Want::Duration(1)),
            required("deadline", Want::Duration(1)),
            required("budget", Want::Duration(1)),
            key("above", Want::Name),
        ],
    },
    // The health step (LN-508, section 4.4 of the proposal): an event
    // task on the built-in fault channel, told of each job stopped at its
    // budget, each channel's first drop (LN-504), and each interrupt
    // raised again while one is waiting (LN-1267).
    Kind {
        name: "health",
        naming: Naming::Name,
        // One per program with tasks (checked in `finish`).
        many: true,
        keys: &[
            required("program", Want::Name),
            required("step", Want::Name),
            key("initial", Want::Initial),
            required("capacity", Want::Number(1, CHANNEL_MAX)),
            required("separation", Want::Duration(1)),
            required("deadline", Want::Duration(1)),
            required("budget", Want::Duration(1)),
            key("above", Want::Name),
        ],
    },
    Kind {
        name: "shared",
        naming: Naming::Name,
        many: true,
        keys: &[
            required("program", Want::Name),
            required("initial", Want::Initial),
            key("outside", Want::Flag),
        ],
    },
    Kind {
        name: "channel",
        naming: Naming::Name,
        many: true,
        keys: &[
            required("program", Want::Name),
            required("capacity", Want::Number(1, CHANNEL_MAX)),
            key("outside", Want::Flag),
        ],
    },
    // A connection between two programs (LN-1360): both ends and the
    // medium; `tasks/link.rs`.
    // A time table of partitions (LN-505, LN-2249): the major frame,
    // then each window of a partition in it; `tasks/schedule.rs`.
    Kind {
        name: "schedule",
        naming: Naming::Name,
        many: true,
        keys: &[
            required("program", Want::Name),
            required("major_frame", Want::Duration(1)),
        ],
    },
    Kind {
        name: "window",
        naming: Naming::Name,
        many: true,
        keys: &[
            required("program", Want::Name),
            required("partition", Want::Name),
            required("offset", Want::Duration(0)),
            required("duration", Want::Duration(1)),
        ],
    },
    Kind {
        name: "link",
        naming: Naming::Name,
        many: true,
        keys: &[
            required("from", Want::Name),
            required("to", Want::Name),
            required("latency", Want::Duration(1)),
        ],
    },
    // A memory-mapped register, wired to the step parameter of the same
    // name (LN-561, LN-573): `devices/wire.rs`.
    Kind {
        name: "device",
        naming: Naming::Name,
        many: true,
        keys: &[
            required("program", Want::Name),
            required("register", Want::Name),
        ],
    },
];

/// Whether the number token `t` is written as its plain `digits`, with no
/// `_` and no base prefix: a folder named `2015` (LN-666).
fn written_digits(t: &Token, digits: &str) -> bool {
    !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && t.span.end_line == t.span.line
        && (t.span.end_col.saturating_sub(t.span.col)) as usize == digits.len()
}

/// Whether `written` is `key`: the same word, or for a core's speed the
/// word, `__`, and a unit (`cycles_per__microseconds` is `cycles_per`).
fn is_key(k: &Key, written: &str) -> bool {
    if matches!(k.want, Want::Start | Want::Budget) {
        return written.strip_prefix(k.name).is_some_and(|n| !n.is_empty());
    }
    if matches!(k.want, Want::Cost(_)) {
        return written
            .strip_prefix("cost_")
            .is_some_and(crate::timing::is_opcode);
    }
    if !matches!(k.want, Want::Duration(_)) || k.name != RATE {
        return written == k.name;
    }
    written
        .strip_prefix(k.name)
        .and_then(|r| r.strip_prefix("__"))
        .is_some_and(|u| !u.is_empty())
}

/// A function's budget in a target block, `budget_filtered__rpm_i:
/// 50__microseconds_i,` (LN-1315).
const BUDGET: &str = "budget_";

/// A program's start with a short name, `main_example: example,`, and a
/// test, `test_check: check__verdict,` (LN-1107).
const START: &str = "main_";
const TEST: &str = "test_";

/// The one key that names its unit after `__`: a core's speed,
/// `cycles_per__microseconds: 100,`, cycles in one unit of time, which is
/// not a time of that unit. Every other time is a named number,
/// `every: 10__milliseconds_i,` (LN-1260).
const RATE: &str = "cycles_per";

/// `every__milliseconds` written as a time's key, the form before LN-1260:
/// the key it should be, and the unit.
fn unit_in_key<'a>(kind: &Kind, written: &'a str) -> Option<(&'static str, &'a str)> {
    kind.keys.iter().find_map(|k| {
        if !matches!(k.want, Want::Duration(_)) || k.name == RATE {
            return None;
        }
        let unit = written.strip_prefix(k.name)?.strip_prefix("__")?;
        (!unit.is_empty()).then_some((k.name, unit))
    })
}

/// Kinds that are not blocks, and why.
fn not_a_kind(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "profile" => "there are two profiles only, development and proven, chosen by `--checks none`; the target is chosen by `--target` from the `target` blocks (LN-524)",
        "partition" | "table" => "a partition is named by its `window` blocks and by its tasks' `partition:`; the time table is the `schedule` block (LN-505)",
        "health" => "the health step, told of overruns and of a channel's first drop (LN-504, LN-508), is not built yet",
        "variant" | "workspace" | "double" => "variants, test doubles, and workspaces come later (R34)",
        "recipe" => "recipes apply by folder (4.3); the bakery doesn't list them",
        "encoding" | "command" => "encodings and commands are declared in recipes",
        _ => return None,
    })
}

/// The edit distance between two words (for "did you mean").
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

/// The nearest of `options` to `word`, if it is near enough to be a
/// misspelling.
pub(crate) fn nearest<'a>(word: &str, options: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    options
        .map(|o| (distance(word, o), o))
        .filter(|(d, o)| *d <= 2.max(o.len() / 3))
        .min_by_key(|(d, _)| *d)
        .map(|(_, o)| o)
}

/// A version written in full: `1.4.0`, three whole numbers (R119: no
/// ranges and no `latest`).
pub fn is_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// A SHA-256 hash: 64 lowercase hex digits.
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A directory inside the project: relative, with `/` between its parts,
/// and no `.` or `..` part.
fn is_inside_path(text: &str) -> bool {
    !text.is_empty()
        && !text.contains('\\')
        && !text.contains(':')
        && !text.starts_with('/')
        && text
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

/// Read a file in the bakery's form into its blocks, unchecked: a target
/// file (LN-560, `devices/target.rs`) is read this way and checked by its
/// own rules. Diagnostics carry no file.
pub(crate) fn read_blocks(source: &str) -> (Vec<Block>, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let toks = lexer::lex(source, &mut diags, &mut Vec::new());
    let mut r = Reader {
        toks: &toks,
        pos: 0,
        diags,
        path_numbers: Vec::new(),
    };
    let blocks = r.blocks();
    (blocks, r.diags)
}

/// Read and check a bakery. Diagnostics carry no file: the caller names
/// the bakery's.
pub fn parse(source: &str) -> (Bakery, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let toks = lexer::lex(source, &mut diags, &mut Vec::new());
    let mut r = Reader {
        toks: &toks,
        pos: 0,
        diags,
        path_numbers: Vec::new(),
    };
    let blocks = r.blocks();
    // A folder named `2015` is a name, not a number written in code.
    let numbers = std::mem::take(&mut r.path_numbers);
    r.diags.retain(|d| !numbers.contains(&d.span));
    let mut c = Checker {
        diags: r.diags,
        bakery: Bakery::default(),
    };
    c.blocks(blocks);
    c.finish();
    (c.bakery, c.diags)
}

struct Checker {
    diags: Vec<Diagnostic>,
    bakery: Bakery,
}

/// The values of one block, by key, once each was checked.
struct Values {
    pairs: Vec<Pair>,
}

impl Values {
    fn get(&self, key: &str) -> Option<&Written<Value>> {
        self.pairs
            .iter()
            .find(|p| p.key.value == key)
            .map(|p| &p.value)
    }

    fn text(&self, key: &str) -> Option<Written<String>> {
        self.get(key).and_then(|v| match &v.value {
            Value::Text(s) | Value::Name(s) => Some(Written {
                value: s.clone(),
                span: v.span,
            }),
            _ => None,
        })
    }

    fn number(&self, key: &str) -> Option<u64> {
        self.get(key).and_then(|v| match v.value {
            Value::Number(n) => Some(n),
            _ => None,
        })
    }

    fn flag(&self, key: &str) -> bool {
        self.get(key)
            .is_some_and(|v| matches!(v.value, Value::Flag(true)))
    }

    /// A time: `key: count__<unit>_i,` (LN-1260); a core's speed,
    /// `cycles_per__<unit>: count,`.
    fn duration(&self, key: &str) -> Option<Duration> {
        self.pairs.iter().find_map(|p| {
            if key == RATE {
                let unit = p.key.value.strip_prefix(key)?.strip_prefix("__")?;
                return match p.value.value {
                    Value::Number(count) if !unit.is_empty() => Some(Duration {
                        count,
                        unit: unit.to_string(),
                        span: p.key.span.to(p.value.span),
                    }),
                    _ => None,
                };
            }
            if p.key.value != key {
                return None;
            }
            match &p.value.value {
                Value::Quantity(count, unit) => Some(Duration {
                    count: *count,
                    unit: crate::names::number_unit(unit).unwrap_or(unit).to_string(),
                    span: p.key.span.to(p.value.span),
                }),
                _ => None,
            }
        })
    }

    fn initial(&self, key: &str) -> Option<Written<Initial>> {
        self.get(key).and_then(|v| {
            let value = match &v.value {
                Value::Number(n) => Initial::Number(*n, None),
                Value::Quantity(n, u) => Initial::Number(*n, Some(u.clone())),
                Value::Flag(f) => Initial::Flag(*f),
                Value::Name(n) => Initial::Name(n.clone()),
                Value::Text(_) | Value::Bits(_) => return None,
            };
            Some(Written {
                value,
                span: v.span,
            })
        })
    }
}

impl Checker {
    fn form(&mut self, span: Span, message: String, help: impl Into<String>) {
        self.diags
            .push(Diagnostic::error("L0883", span, message).with_help(help));
    }

    fn value(&mut self, span: Span, message: String, help: impl Into<String>) {
        self.diags
            .push(Diagnostic::error("L0884", span, message).with_help(help));
    }

    fn blocks(&mut self, blocks: Vec<Block>) {
        let mut seen: Vec<(String, String, Span)> = Vec::new();
        for b in blocks {
            let Some(kind) = KINDS.iter().find(|k| k.name == b.kind.value) else {
                let help = match not_a_kind(&b.kind.value) {
                    Some(why) => why.to_string(),
                    None => match nearest(&b.kind.value, KINDS.iter().map(|k| k.name)) {
                        Some(n) => format!("did you mean `{n}`?"),
                        None => "the kinds are project, dependency, format, target, program, limits, lints, task, interrupt, health, shared, channel, link, and device".to_string(),
                    },
                };
                self.form(
                    b.kind.span,
                    format!("`{}` is not a kind of bakery block", b.kind.value),
                    help,
                );
                continue;
            };
            // The name, as the kind wants it.
            let name_text = b.name.as_ref().map(|n| n.value.join("::"));
            match (kind.naming, &b.name) {
                (Naming::None, Some(n)) => {
                    self.form(
                        n.span,
                        format!("a `{}` block has no name", kind.name),
                        format!("write `{} {{`: a bakery has one", kind.name),
                    );
                    continue;
                }
                (Naming::Name | Naming::Path, None) => {
                    let example = match kind.name {
                        "program" => {
                            "`program tools::compare_routes {`, for `tools/compare_routes.lane`"
                        }
                        "dependency" => "`dependency geodesy {`",
                        "format" => "`format money {`",
                        "target" => "`target server {`",
                        _ => "`project flight_log {`",
                    };
                    self.form(
                        b.kind.span,
                        format!("a `{}` block needs a name", kind.name),
                        format!("write {example}"),
                    );
                    continue;
                }
                (Naming::Name, Some(n)) if n.value.len() > 1 => {
                    self.form(
                        n.span,
                        format!("a `{}` block's name is one word, not a path", kind.name),
                        "only a program is named by a path (`tools::compare_routes`)",
                    );
                    continue;
                }
                _ => {}
            }
            // LN-512: the scheduling words are the bakery's own.
            if let Some(n) = b.name.as_ref().filter(|n| n.value.len() == 1) {
                let word = &n.value[0];
                if lexer::KEYWORDS
                    .iter()
                    .any(|e| e.scope == lexer::Scope::Bakery && e.word == word)
                {
                    self.form(
                        n.span,
                        format!("`{word}` is a word of the bakery, so it names no block"),
                        "the scheduling words (`task`, `interrupt`, `step`, `initial`, `every`, `separation`, `deadline`, `budget`, `vector`, `clock`, `core`) are reserved in the bakery (LN-512): choose another name",
                    );
                    continue;
                }
            }
            let id = name_text.clone().unwrap_or_default();
            // A task's or connection's name is its program's own: two
            // programs may each have a `sensor` (checked in `finish`).
            let per_program = matches!(
                kind.name,
                "task" | "interrupt" | "health" | "shared" | "channel" | "device"
            );
            if let Some((_, _, first)) = seen
                .iter()
                .find(|(k, n, _)| !per_program && *k == kind.name && *n == id)
            {
                let what = match &name_text {
                    Some(n) => format!("`{} {n}` is written twice", kind.name),
                    None => format!("the `{}` block is written twice", kind.name),
                };
                let first = first.line;
                self.form(
                    b.kind.span,
                    what,
                    format!("it is first written on line {first}: keep one"),
                );
                continue;
            }
            if !kind.many {
                if let Some((_, _, first)) = seen.iter().find(|(k, _, _)| *k == kind.name) {
                    let first = first.line;
                    self.form(
                        b.kind.span,
                        format!("a bakery has one `{}` block", kind.name),
                        format!("the first is on line {first}: keep one"),
                    );
                    continue;
                }
            }
            seen.push((kind.name.to_string(), id, b.kind.span));
            let values = self.keys(kind, &b);
            self.fill(kind, b, values);
        }
    }

    /// Check each pair's key and value kind; keep those that pass.
    fn keys(&mut self, kind: &Kind, b: &Block) -> Values {
        let mut kept: Vec<Pair> = Vec::new();
        for p in &b.pairs {
            // LN-1260: a time is a named number, not a key that names its
            // unit.
            if let Some((name, unit)) = unit_in_key(kind, &p.key.value) {
                let count = match &p.value.value {
                    Value::Number(n) => crate::lexer::show_int(&n.to_string()),
                    _ => "10".to_string(),
                };
                self.diags.push(
                    Diagnostic::error(
                        "L0314",
                        p.key.span,
                        format!("`{}` names a time's unit in its key", p.key.value),
                    )
                    .with_help(format!(
                        "a time is a named number now (LN-1260): write `{name}: {count}__{unit}_i,`"
                    )),
                );
                continue;
            }
            let Some(k) = kind.keys.iter().find(|k| is_key(k, &p.key.value)) else {
                let renamed = kind.name == "program" && p.key.value == "start";
                let timed = kind
                    .keys
                    .iter()
                    .find(|k| matches!(k.want, Want::Duration(_)) && p.key.value == k.name);
                let help = match nearest(&p.key.value, kind.keys.iter().map(|k| k.name)) {
                    // K10: the entry point is the main procedure.
                    _ if renamed => {
                        "the key is `main:` now (K10): `main: head__head_status,`".to_string()
                    }
                    _ if timed.is_some() => format!(
                        "a time is a named number of a unit the recipes declare: `{}: 5__milliseconds_i,`",
                        p.key.value
                    ),
                    _ if kind.name == "target" && p.key.value.starts_with("cost_") => {
                        let op = &p.key.value["cost_".len()..];
                        match nearest(op, crate::timing::COSTS.iter().map(|(n, _)| *n)) {
                            Some(n) => format!("`{op}` is no IR opcode: did you mean `cost_{n}`? (`lane ir` names each instruction's opcode)"),
                            None => "a cost names an IR opcode, as `lane ir` writes it: `cost_div: 40,`".to_string(),
                        }
                    }
                    _ if p.key.value == "priority" => "there is no priority to write: priorities are computed from deadlines, the shorter deadline first, every interrupt above every task (LN-506); of two with one deadline, `above: other_task,` says which comes first (LN-1512)".to_string(),
                    _ if p.key.value == "core" => "one core first: multicore, each task on a fixed core, comes after (LN-505)".to_string(),
                    // A connection written by another program of the
                    // project (one ECU's value sent to another): a decision
                    // (LN-1360), not built.
                    _ if matches!(kind.name, "shared" | "channel") && matches!(p.key.value.as_str(), "from" | "to") => "a connection between two programs is a `link` block of its own, naming both ends (LN-1360): `link demand {`, then `    from: ecus::brake::demand__percent_i_shared,`, `    to: ecus::engine::demand__percent_i_shared,`, and `    latency: 2__milliseconds_i,`".to_string(),
                    // The medium's other fields wait for buses (LN-035).
                    _ if kind.name == "link" && p.key.value == "frame" => "which frame of which bus carries a link is not built yet (LN-2162): buses and their frames come with registers (LN-035)".to_string(),
                    _ if kind.name == "link" && p.key.value == "loss" => "how a link loses values, and how a test makes it, is not built yet (LN-2165)".to_string(),
                    _ if kind.name == "link" && matches!(p.key.value.as_str(), "stale" | "stale_after" | "fresh" | "fresh_within" | "timeout" | "age") => "how a reader learns that a linked value stopped arriving is not built yet (LN-2167)".to_string(),
                    _ if p.key.value.starts_with("period") => {
                        "a periodic task's period is `every`: `every: 5__milliseconds_i,`".to_string()
                    }
                    Some(n) => format!("did you mean `{n}`?"),
                    None => {
                        let all: Vec<String> =
                            kind.keys.iter().map(|k| format!("`{}`", k.name)).collect();
                        format!("a `{}` block's keys are {}", kind.name, all.join(", "))
                    }
                };
                self.form(
                    p.key.span,
                    format!("a `{}` block has no key `{}`", kind.name, p.key.value),
                    help,
                );
                continue;
            };
            let same = |q: &&Pair| match k.want {
                Want::Cost(_) | Want::Start | Want::Budget => q.key.value == p.key.value,
                _ => is_key(k, &q.key.value),
            };
            if let Some(first) = kept.iter().find(same) {
                let first = first.key.span.line;
                self.form(
                    p.key.span,
                    format!("`{}` is written twice", p.key.value),
                    format!("it is first written on line {first}: keep one"),
                );
                continue;
            }
            // A function's budget is a time, as a task's is (LN-1315):
            // the unit in its key, the form LN-1260 replaced, is L0314.
            if let (Want::Budget, Value::Number(n)) = (k.want, &p.value.value) {
                let (function, unit) = p.key.value[BUDGET.len()..]
                    .rsplit_once("__")
                    .unwrap_or((&p.key.value[BUDGET.len()..], "microseconds"));
                self.diags.push(
                    Diagnostic::error(
                        "L0314",
                        p.value.span,
                        format!("`{}` is a time, and `{n}` doesn't say its unit", p.key.value),
                    )
                    .with_help(format!(
                        "a function's budget is a named number of a unit the recipes declare, as a task's is (LN-1260, LN-1315): `budget_{function}: {}__{unit}_i,`",
                        crate::lexer::show_int(&n.to_string())
                    )),
                );
                continue;
            }
            let want = match k.want {
                Want::Budget => Want::Duration(1),
                w => w,
            };
            let ok = match (want, &p.value.value) {
                (Want::Text, Value::Text(_)) => true,
                (Want::Name | Want::Start, Value::Name(_)) => true,
                (Want::Flag, Value::Flag(_)) => true,
                (
                    Want::Initial,
                    Value::Number(_) | Value::Quantity(..) | Value::Flag(_) | Value::Name(_),
                ) => true,
                // LN-1260: a time is a whole number of its unit, named.
                (Want::Duration(_), Value::Number(n)) if k.name != RATE => {
                    self.diags.push(
                        Diagnostic::error(
                            "L0314",
                            p.value.span,
                            format!("`{}` is a time, and `{n}` doesn't say its unit", p.key.value),
                        )
                        .with_help(format!(
                            "a time is a named number of a unit the recipes declare (LN-1260): `{}: {}__milliseconds_i,`",
                            p.key.value,
                            crate::lexer::show_int(&n.to_string())
                        )),
                    );
                    continue;
                }
                (Want::Duration(lo), Value::Quantity(n, unit)) if k.name != RATE => {
                    if crate::names::letter(unit) != Some('i') {
                        self.diags.push(
                            Diagnostic::error(
                                "L0314",
                                p.value.span,
                                format!("`{}` is a time, a whole number: `__{unit}` isn't one", p.key.value),
                            )
                            .with_help("a time is a whole number of its unit: `every: 10__milliseconds_i,` (LN-1260)"),
                        );
                        continue;
                    }
                    if *n < lo {
                        self.value(
                            p.value.span,
                            format!("`{}` is {n}, and a time here is at least {lo}", p.key.value),
                            "a period, separation, deadline, or budget is never 0",
                        );
                        continue;
                    }
                    true
                }
                (Want::Duration(lo), Value::Number(n)) => {
                    if *n < lo {
                        self.value(
                            p.value.span,
                            format!("`{}` is {n}, and a time here is at least {lo}", p.key.value),
                            "a period, separation, deadline, or budget is never 0",
                        );
                        continue;
                    }
                    true
                }
                (Want::Cost(hi), Value::Number(n)) => {
                    if *n > hi {
                        self.value(
                            p.value.span,
                            format!("`{}` is {n}, more than {hi} cycles", p.key.value),
                            "an instruction's cost is its cycles on the target's core, 0 to 1,000,000",
                        );
                        continue;
                    }
                    true
                }
                (Want::Number(lo, hi), Value::Number(n)) => {
                    if *n < lo || *n > hi {
                        self.value(
                            p.value.span,
                            format!("`{}` is {n}, outside {lo} to {hi}", p.key.value),
                            range_help(kind.name, k.name),
                        );
                        continue;
                    }
                    true
                }
                _ => false,
            };
            if !ok {
                let want = match k.want {
                    Want::Text => "text, in quotes",
                    Want::Name => "a name, with no quotes",
                    Want::Start => "a procedure's name, with no quotes",
                    Want::Flag => "`true` or `false`",
                    Want::Number(..) | Want::Cost(_) => "a whole number",
                    Want::Duration(_) | Want::Budget => "a whole number of the unit it names",
                    Want::Initial => "a whole number, `true` or `false`, or a constant's name",
                };
                self.form(
                    p.value.span,
                    format!(
                        "`{}` takes {want}, not {}",
                        p.key.value,
                        p.value.value.kind()
                    ),
                    example(kind.name, k.name),
                );
                continue;
            }
            kept.push(p.clone());
        }
        for k in kind.keys.iter().filter(|k| k.required) {
            if !b.pairs.iter().any(|p| is_key(k, &p.key.value)) {
                self.form(
                    b.kind.span,
                    format!("this `{}` block needs `{}`", kind.name, k.name),
                    example(kind.name, k.name),
                );
            }
        }
        Values { pairs: kept }
    }

    fn fill(&mut self, kind: &Kind, b: Block, v: Values) {
        let name = b.name.clone().map(|n| Written {
            value: n.value.join("::"),
            span: n.span,
        });
        match kind.name {
            "project" => {
                let version = v.text("version");
                let lane = v.text("lane");
                for w in [&version, &lane].into_iter().flatten() {
                    if !is_version(&w.value) {
                        self.value(
                            w.span,
                            format!("`{}` is not a full version", w.value),
                            "a version is three whole numbers, `1.4.0`: exact, with no ranges and no `latest` (R119)",
                        );
                    }
                }
                self.bakery.project = Some(Project {
                    name: name.expect("named"),
                    version,
                    lane,
                });
            }
            "dependency" => {
                let version = v.text("version");
                if let Some(w) = &version {
                    if !is_version(&w.value) {
                        self.value(
                            w.span,
                            format!("`{}` is not a full, exact version", w.value),
                            "a dependency is pinned at one exact version, three whole numbers such as `2.1.0`: no ranges, no `^` or `~`, and no `latest` (R119)",
                        );
                    }
                }
                let sha256 = v.text("sha256");
                if let Some(w) = &sha256 {
                    if !is_sha256(&w.value) {
                        self.value(
                            w.span,
                            "this is not a SHA-256 hash: 64 lowercase hex digits".to_string(),
                            "`lane fetch` writes the hash; no one types it (LN-522)",
                        );
                    }
                }
                let directory = v.text("directory");
                if let Some(w) = &directory {
                    if !is_inside_path(&w.value) {
                        self.value(
                            w.span,
                            format!("`{}` is not a folder inside the project", w.value),
                            "write a relative path with `/` between its parts and no `.` or `..` part, such as `vendor/geodesy_1_9`: a dependency is copied into the project (LN-521)",
                        );
                    }
                }
                let copy_of = v.text("copy_of");
                let name = name.expect("named");
                if let Some(c) = &copy_of {
                    if c.value == name.value {
                        self.value(
                            c.span,
                            format!("`{}` can't be a copy of itself", name.value),
                            "`copy_of` names the package this is a second copy of, under another name (LN-470)",
                        );
                    }
                }
                self.bakery.dependencies.push(Dependency {
                    name,
                    version,
                    sha256,
                    copy_of,
                    directory,
                    url: v.text("url"),
                    close: b.close,
                });
            }
            "format" => self.format(name.expect("named"), &v),
            "target" => {
                let speed = v.duration("cycles_per");
                let costs: Vec<(Written<String>, u64)> = v
                    .pairs
                    .iter()
                    .filter_map(|p| {
                        let op = p.key.value.strip_prefix("cost_")?;
                        let Value::Number(n) = p.value.value else {
                            return None;
                        };
                        Some((
                            Written {
                                value: op.to_string(),
                                span: p.key.span,
                            },
                            n,
                        ))
                    })
                    .collect();
                let budgets: Vec<(Written<String>, Duration)> = v
                    .pairs
                    .iter()
                    .filter_map(|p| {
                        let function = p.key.value.strip_prefix(BUDGET)?;
                        let Value::Quantity(count, unit) = &p.value.value else {
                            return None;
                        };
                        Some((
                            Written {
                                value: function.to_string(),
                                span: p.key.span,
                            },
                            Duration {
                                count: *count,
                                unit: crate::names::number_unit(unit).unwrap_or(unit).to_string(),
                                span: p.key.span.to(p.value.span),
                            },
                        ))
                    })
                    .collect();
                if v.get("system").is_none()
                    && speed.is_none()
                    && v.get("chip").is_none()
                    && budgets.is_empty()
                {
                    self.form(
                        b.kind.span,
                        "this `target` block needs `system`".to_string(),
                        example(kind.name, "system"),
                    );
                    return;
                }
                let wasm = v
                    .text("system")
                    .is_some_and(|s| s.value == crate::wasm::TARGET);
                let system = v.text("system").filter(|_| !wasm).and_then(|s| {
                    let found = Target::parse(&s.value);
                    if found.is_none() {
                        let names: Vec<String> = crate::native::target::ALL
                            .iter()
                            .map(|t| format!("`{}`", t.name()))
                            .chain(std::iter::once(format!("`{}`", crate::wasm::TARGET)))
                            .collect();
                        self.value(
                            s.span,
                            format!("`{}` is not a system Lane builds for", s.value),
                            format!("the systems are {}", names.join(", ")),
                        );
                    }
                    found
                });
                if system.is_none() && v.get("system").is_some() && !wasm {
                    return;
                }
                let stack_default = if wasm {
                    crate::wasm::DEFAULT_STACK_KIBIBYTES
                } else {
                    limits::DEFAULT_STACK_KIBIBYTES
                };
                self.bakery.targets.push(TargetBlock {
                    name: name.expect("named"),
                    system,
                    speed,
                    costs,
                    budgets,
                    memory_mebibytes: v
                        .number("memory__mebibytes")
                        .unwrap_or(limits::DEFAULT_MEMORY_MEBIBYTES),
                    stack_kibibytes: v.number("stack__kibibytes").unwrap_or(stack_default),
                    chip: v.text("chip"),
                    wasm,
                });
            }
            "program" => {
                let main = v.text("main");
                let clock = v.text("clock");
                let starts = self.starts(&v);
                match (&main, &clock, starts.first()) {
                    (None, None, None) => self.form(
                        b.kind.span,
                        "this `program` block needs `main`".to_string(),
                        "write `main: head__head_status,`, or name its starts, `test_check: check__verdict,` (LN-1107); a program with tasks names its `clock` instead (LN-509)",
                    ),
                    (Some(_), Some(c), _) => self.form(
                        c.span,
                        "a program with tasks has no main procedure".to_string(),
                        "its entry points are the steps its tasks name (R45, LN-500): remove `main`, or remove `clock` and the tasks",
                    ),
                    (None, Some(c), Some(_)) => self.form(
                        c.span,
                        "a program with tasks has no starts".to_string(),
                        "its entry points are the steps its tasks name (R45, LN-500); a test program, `tests: idle_speed,`, names its scenarios (LN-1107): remove `clock`, or the starts",
                    ),
                    _ => {}
                }
                let tests = v.text("tests");
                if let (Some(_), Some(c)) = (&tests, &clock) {
                    self.form(
                        c.span,
                        "a test program has no clock of its own".to_string(),
                        "it runs in the clock of the program it tests, and its `main` is the scenario that drives it (LN-1265): remove `clock`",
                    );
                }
                self.bakery.programs.push(Program {
                    path: b.name.expect("named"),
                    main,
                    clock,
                    tests,
                    target: v.text("target"),
                    with: v.text("with"),
                    starts,
                });
            }
            "task" | "interrupt" => self.task(kind.name == "interrupt", b, &v),
            "health" => self.health(b, &v),
            "shared" | "channel" | "device" => self.connection(kind.name, b, &v),
            "schedule" => {
                let (Some(program), Some(major_frame)) =
                    (v.text("program"), v.duration("major_frame"))
                else {
                    return;
                };
                self.bakery.schedules.push(Schedule {
                    name: name.expect("named"),
                    program,
                    major_frame,
                });
            }
            "window" => {
                let (Some(program), Some(partition), Some(offset), Some(duration)) = (
                    v.text("program"),
                    v.text("partition"),
                    v.duration("offset"),
                    v.duration("duration"),
                ) else {
                    return;
                };
                self.bakery.windows.push(Window {
                    name: name.expect("named"),
                    program,
                    partition,
                    offset,
                    duration,
                });
            }
            "link" => {
                let (Some(from), Some(to), Some(latency)) =
                    (v.text("from"), v.text("to"), v.duration("latency"))
                else {
                    return;
                };
                self.bakery.links.push(Link {
                    name: name.expect("named"),
                    from,
                    to,
                    latency,
                });
            }
            "limits" => {
                let d = Limits::default();
                self.bakery.limits = Limits {
                    nesting: v.number("nesting").map_or(d.nesting, |n| n as usize),
                    operators: v.number("operators").map_or(d.operators, |n| n as usize),
                    dimensions: v.number("dimensions").map_or(d.dimensions, |n| n as usize),
                };
            }
            "lints" => {
                let d = Lints::default();
                self.bakery.lints = Lints {
                    cyclomatic: v.number("cyclomatic").unwrap_or(d.cyclomatic),
                    statements: v.number("statements").unwrap_or(d.statements),
                    parameters: v.number("parameters").unwrap_or(d.parameters),
                    context_depth: v.number("context_depth").unwrap_or(d.context_depth),
                };
            }
            _ => unreachable!("every kind is filled"),
        }
    }

    /// A program's starts with short names (LN-1107), `main_example:
    /// example,` and `test_check: check__verdict,`: each name one word
    /// (what `--main` takes), and no two alike.
    fn starts(&mut self, v: &Values) -> Vec<Start> {
        let mut starts: Vec<Start> = Vec::new();
        for p in &v.pairs {
            let (name, test) = match (
                p.key.value.strip_prefix(START),
                p.key.value.strip_prefix(TEST),
            ) {
                (Some(n), _) => (n, false),
                (_, Some(n)) => (n, true),
                _ => continue,
            };
            let Value::Name(procedure) = &p.value.value else {
                continue;
            };
            if name.contains("__") || name.starts_with('_') || name.ends_with('_') {
                self.value(
                    p.key.span,
                    format!("`{name}` is not a start's name"),
                    "a start's name is what `--main` takes, a word or words joined by single `_`, with no unit: `test_check: check__verdict,` is run with `--main check` (LN-1107)",
                );
                continue;
            }
            if let Some(first) = starts.iter().find(|s| s.name.value == name) {
                let line = first.name.span.line;
                self.value(
                    p.key.span,
                    format!("two starts are named `{name}`"),
                    format!("the first is on line {line}: `--main {name}` names one start, so give each a name of its own"),
                );
                continue;
            }
            starts.push(Start {
                name: Written {
                    value: name.to_string(),
                    span: p.key.span,
                },
                procedure: Written {
                    value: procedure.clone(),
                    span: p.value.span,
                },
                test,
            });
        }
        starts
    }

    /// A task or interrupt block: its keys suit its release (one of
    /// `every`, `on`, or for an interrupt `vector`; `offset` only with
    /// `every`; `separation` with `on` and `vector`, not with `every`).
    fn task(&mut self, interrupt: bool, b: Block, v: &Values) {
        let name = Written {
            value: b
                .name
                .as_ref()
                .map(|n| n.value.join("::"))
                .unwrap_or_default(),
            span: b.name.as_ref().map_or(b.kind.span, |n| n.span),
        };
        let at = |key: &str| {
            let timed = format!("{key}__");
            b.pairs
                .iter()
                .find(|p| p.key.value == key || p.key.value.starts_with(&timed))
                .map(|p| p.key.span)
        };
        let every = v.duration("every");
        let offset = v.duration("offset");
        let on = v.text("on");
        let separation = v.duration("separation");
        let release = if interrupt {
            match (v.text("vector"), separation) {
                (Some(vector), Some(separation)) => Some(Release::Vector { vector, separation }),
                _ => None,
            }
        } else {
            match (every, on) {
                (Some(_), Some(o)) => {
                    self.value(
                        o.span,
                        format!(
                            "task `{}` is released both `every` period and `on` a channel",
                            name.value
                        ),
                        "a task is periodic (`every: 5__milliseconds_i,`) or released by each item of a channel (`on: faults__fault_event_channel,`), not both",
                    );
                    None
                }
                // A release written wrong (`every: 5`, `every: 0__ticks_i`) is
                // reported once, where it is written.
                (None, None) if at("every").is_some() || at("on").is_some() => None,
                (None, None) => {
                    self.value(
                        name.span,
                        format!("task `{}` has no release", name.value),
                        "write `every: 5__milliseconds_i,` for a periodic task, or `on: faults__fault_event_channel,` with `separation: 2__milliseconds_i,` for one released by each item of a channel (LN-507)",
                    );
                    None
                }
                (Some(period), None) => {
                    if let Some(s) = at("separation") {
                        self.value(
                            s,
                            format!("periodic task `{}` takes no `separation`", name.value),
                            "its period is the time between its releases; `separation` is for a task released `on` a channel, and for an interrupt",
                        );
                    }
                    Some(Release::Every {
                        period,
                        offset: offset.clone(),
                    })
                }
                (None, Some(channel)) => match separation {
                    Some(separation) => Some(Release::On {
                        channel,
                        separation,
                    }),
                    None => {
                        self.value(
                            channel.span,
                            format!(
                                "task `{}` is released `on` a channel, and needs a `separation`",
                                name.value
                            ),
                            "write `separation: 2__milliseconds_i,`: the shortest time between two releases, which keeps an event task's load bounded (section 3.6 of the proposal)",
                        );
                        None
                    }
                },
            }
        };
        if let Some(o) = at("offset") {
            if release.is_some() && !matches!(release, Some(Release::Every { .. })) {
                self.value(
                    o,
                    "only a periodic task has an `offset`".to_string(),
                    "an `offset` delays a periodic task's first release; an event task and an interrupt are released by what arrives",
                );
            }
        }
        let (Some(release), Some(program), Some(step), Some(deadline), Some(budget)) = (
            release,
            v.text("program"),
            v.text("step"),
            v.duration("deadline"),
            v.duration("budget"),
        ) else {
            return;
        };
        self.bakery.tasks.push(Task {
            name,
            program,
            interrupt,
            step,
            initial: v.initial("initial"),
            release,
            deadline,
            budget,
            above: v.text("above"),
            partition: v.text("partition"),
        });
    }

    /// The health block (LN-508): a step released by each fault, with the
    /// keys of an event task but `on`, and its fault channel's capacity.
    fn health(&mut self, b: Block, v: &Values) {
        let name = Written {
            value: b
                .name
                .as_ref()
                .map(|n| n.value.join("::"))
                .unwrap_or_default(),
            span: b.name.as_ref().map_or(b.kind.span, |n| n.span),
        };
        let (
            Some(program),
            Some(step),
            Some(separation),
            Some(deadline),
            Some(budget),
            Some(capacity),
        ) = (
            v.text("program"),
            v.text("step"),
            v.duration("separation"),
            v.duration("deadline"),
            v.duration("budget"),
            v.number("capacity"),
        )
        else {
            return;
        };
        self.bakery.tasks.push(Task {
            name,
            program,
            interrupt: false,
            step,
            initial: v.initial("initial"),
            release: Release::Faults {
                separation,
                capacity,
            },
            deadline,
            budget,
            above: v.text("above"),
            partition: None,
        });
    }

    /// A shared value or a channel: named as a step's parameter names it,
    /// with `_shared` or `_channel` last (LN-512, R89).
    fn connection(&mut self, block: &str, b: Block, v: &Values) {
        let Some(n) = b.name else { return };
        let name = Written {
            value: n.value.join("::"),
            span: n.span,
        };
        let (kind, word) = match block {
            "channel" => (crate::names::ConnKind::Channel, "channel"),
            "device" => (crate::names::ConnKind::Device, "device"),
            _ => (crate::names::ConnKind::Shared, "shared"),
        };
        let fits = crate::names::connection_of(&name.value).is_some_and(|(k, _)| k == kind);
        if !fits {
            self.value(
                name.span,
                format!("`{}` is not named as a {word}", name.value),
                format!("a step's parameter names the connection, with what it carries before `_{word}`, last: `faults__fault_event_{word}`, `speed__metres_per_second_i_{word}` (LN-512)"),
            );
            return;
        }
        let Some(program) = v.text("program") else {
            return;
        };
        self.bakery.connections.push(Connection {
            name,
            program,
            kind,
            initial: v.initial("initial"),
            capacity: v.number("capacity").unwrap_or(1),
            outside: v.flag("outside"),
            register: v.text("register"),
        });
    }

    /// What one block alone can't show: each task, interrupt, health step,
    /// shared value, and channel belongs to a program with a clock
    /// (LN-1261), and within one program each name is used once and there
    /// is at most one health step.
    fn finish(&mut self) {
        let mut owners: Vec<(Span, String, String)> = Vec::new();
        let tasks = self.bakery.tasks.iter().map(|t| {
            (
                &t.program,
                t.name.span,
                format!("{} `{}`", t.kind(), t.name.value),
            )
        });
        let conns = self.bakery.connections.iter().map(|c| {
            let what = c.kind.noun();
            (
                &c.program,
                c.name.span,
                format!("{what} `{}`", c.name.value),
            )
        });
        for (program, _, what) in tasks.chain(conns) {
            match self.bakery.program(&program.value) {
                None => owners.push((
                    program.span,
                    format!("the {what} belongs to `{}`, and no `program` block is named so", program.value),
                    "a task, interrupt, health step, shared value, or channel names the program with tasks it belongs to, a `program` block with a `clock`: `program: brake_unit,` (LN-1261)".to_string(),
                )),
                Some(p) if p.clock.is_none() => owners.push((
                    program.span,
                    format!("the {what} belongs to `{}`, which names no `clock`", program.value),
                    format!("a program with tasks names the unit of time they run in, a reading from the recipes, instead of a main procedure: `program {} {{`, then `    clock: release_microseconds,` (LN-509)", program.value),
                )),
                Some(_) => {}
            }
        }
        // LN-1265: a test program tests a program with tasks.
        for p in &self.bakery.programs {
            let Some(t) = &p.tests else { continue };
            let problem = match self.bakery.program(&t.value) {
                None => Some(format!(
                    "`{}` tests `{}`, and no `program` block is named so",
                    p.shown(),
                    t.value
                )),
                Some(q) if q.shown() == p.shown() => Some(format!("`{}` tests itself", p.shown())),
                Some(q) if q.clock.is_none() => Some(format!(
                    "`{}` tests `{}`, which has no tasks: it names no `clock`",
                    p.shown(),
                    t.value
                )),
                Some(_) => None,
            };
            if let Some(message) = problem {
                owners.push((
                    t.span,
                    message,
                    "a test program names the program with tasks it drives, `tests: idle_speed,`; a program with no tasks is tested with an ordinary `main` (LN-1265)".to_string(),
                ));
            }
        }
        for (span, message, help) in owners {
            self.value(span, message, help);
        }
        let mut twice: Vec<(Span, String, u32, String)> = Vec::new();
        let mut seen: Vec<(String, String, Span)> = Vec::new();
        let mut health: Vec<(String, Span)> = Vec::new();
        let mut later: Vec<(Span, String, String)> = Vec::new();
        for t in &self.bakery.tasks {
            let program = &t.program.value;
            match seen
                .iter()
                .find(|(p, n, _)| p == program && *n == t.name.value)
            {
                Some((_, _, first)) => twice.push((
                    t.name.span,
                    t.name.value.clone(),
                    first.line,
                    program.clone(),
                )),
                None => seen.push((program.clone(), t.name.value.clone(), t.name.span)),
            }
            if t.kind() == "health" {
                match health.iter().find(|(p, _)| p == program) {
                    Some((_, first)) => {
                        let line = first.line;
                        let span = t.name.span;
                        later.push((
                            span,
                            format!("program `{program}` has one `health` block"),
                            format!("the first is on line {line}: one health step is told of every fault of its program (LN-1300)"),
                        ));
                    }
                    None => health.push((program.clone(), t.name.span)),
                }
            }
        }
        seen.clear();
        for c in &self.bakery.connections {
            let program = &c.program.value;
            match seen
                .iter()
                .find(|(p, n, _)| p == program && *n == c.name.value)
            {
                Some((_, _, first)) => twice.push((
                    c.name.span,
                    c.name.value.clone(),
                    first.line,
                    program.clone(),
                )),
                None => seen.push((program.clone(), c.name.value.clone(), c.name.span)),
            }
        }
        // LN-1301: each task, interrupt, health step, and channel of a
        // program is a member of its `task_part`, so no two may give one.
        let mut members: Vec<(String, String, String, Span)> = Vec::new();
        let named = self
            .bakery
            .tasks
            .iter()
            .map(|t| (&t.program.value, &t.name))
            .chain(
                self.bakery
                    .connections
                    .iter()
                    .filter(|c| c.kind == crate::names::ConnKind::Channel)
                    .map(|c| (&c.program.value, &c.name)),
            );
        let mut parts: Vec<(Span, String, String)> = Vec::new();
        for (program, name) in named {
            if crate::names::connection_of(&name.value).is_none() && name.value.contains("__") {
                parts.push((
                    name.span,
                    format!("`{}` has `__` in it, so it names no member of `task_part`", name.value),
                    "a task's, interrupt's, or health step's name is a description, `speed_input`, which `task_part` makes `SPEED_INPUT__TASK_PART` (LN-1301): write it without `__`".to_string(),
                ));
                continue;
            }
            let member = crate::tasks::part_member(&name.value);
            match members.iter().find(|(p, m, _, _)| p == program && *m == member) {
                Some((_, _, first, at)) if *first != name.value => parts.push((
                    name.span,
                    format!("`{}` and `{first}` (line {}) are both `{member}`", name.value, at.line),
                    "a program's `task_part` names each task, interrupt, health step, and channel, a channel by the description before its `__` (`faults` for `faults__fault_event_channel`), so a health step's `on` can name each (LN-1301): rename one".to_string(),
                )),
                Some(_) => {}
                None => members.push((program.clone(), member, name.value.clone(), name.span)),
            }
        }
        for (span, message, help) in parts {
            self.diags
                .push(Diagnostic::error("L0290", span, message).with_help(help));
        }
        for (span, name, line, program) in twice {
            self.form(
                span,
                format!("`{name}` is declared twice in program `{program}`"),
                format!("it is first declared on line {line}: a task and an interrupt, or a shared value and a channel, of one program each have a name of their own"),
            );
        }
        for (span, message, help) in later {
            self.form(span, message, help);
        }
        // LN-1360: the links, and the program a test runs beside the one
        // it tests (LN-2164).
        let found = crate::tasks::link::check_bakery(&self.bakery);
        self.diags.extend(found);
        let mut with: Vec<(Span, String, String, &'static str)> = Vec::new();
        for p in &self.bakery.programs {
            let Some(w) = &p.with else { continue };
            let Some(t) = &p.tests else {
                with.push((
                    w.span,
                    format!("`{}` runs `{}` with nothing: it tests no program", p.shown(), w.value),
                    "only a test program runs a program beside the one it tests: `tests: ecus::engine,` and `with: ecus::brake,` (LN-2164)".to_string(),
                    "L0883",
                ));
                continue;
            };
            let problem = match self.bakery.program(&w.value) {
                None => Some(format!(
                    "`{}` runs with `{}`, and no `program` block is named so",
                    p.shown(),
                    w.value
                )),
                Some(q) if q.clock.is_none() => Some(format!(
                    "`{}` runs with `{}`, which has no tasks",
                    p.shown(),
                    w.value
                )),
                Some(_) if w.value == t.value => Some(format!(
                    "`{}` tests `{}` and runs with it too",
                    p.shown(),
                    w.value
                )),
                Some(_) if !crate::tasks::link::joins(&self.bakery, &t.value, &w.value) => {
                    Some(format!(
                        "`{}` runs `{}` with `{}`, and no link joins them",
                        p.shown(),
                        w.value,
                        t.value
                    ))
                }
                Some(_) => None,
            };
            if let Some(message) = problem {
                with.push((
                    w.span,
                    message,
                    "a test program runs beside the program it tests another program with tasks that a `link` joins to it, so the values between them cross the link (LN-2164)".to_string(),
                    "L1363",
                ));
            }
        }
        for (span, message, help, code) in with {
            self.diags
                .push(Diagnostic::error(code, span, message).with_help(help));
        }
    }

    /// A format's options, and whether they suit each other (LN-236).
    /// Whether they suit a value is checked at each hole (`formats.rs`).
    fn format(&mut self, name: Written<String>, v: &Values) {
        let mut word = |key: &str, options: &[&str]| -> Option<String> {
            let w = v.text(key)?;
            if options.contains(&w.value.as_str()) {
                return Some(w.value);
            }
            let all: Vec<String> = options.iter().map(|o| format!("`{o}`")).collect();
            self.value(
                w.span,
                format!("`{}` is not a `{key}` a format can take", w.value),
                format!("the options are {}", all.join(", ")),
            );
            None
        };
        let roundings: Vec<&str> = ROUNDINGS.iter().map(|(n, _)| *n).collect();
        let aligns: Vec<&str> = ALIGNS.iter().map(|(n, _)| *n).collect();
        let signs: Vec<&str> = SIGNS.iter().map(|(n, _)| *n).collect();
        let rounding = word("rounding", &roundings)
            .and_then(|w| ROUNDINGS.iter().find(|(n, _)| *n == w).map(|(_, r)| *r));
        let align = word("align", &aligns)
            .and_then(|w| ALIGNS.iter().find(|(n, _)| *n == w).map(|(_, a)| *a));
        let sign = word("sign", &signs)
            .and_then(|w| SIGNS.iter().find(|(n, _)| *n == w).map(|(_, s)| *s))
            .unwrap_or(Sign::Negative);
        let base = v.number("base").map(|b| b as u32);
        if let (Some(b), Some(at)) = (base, v.get("base")) {
            if ![2, 8, 10, 16].contains(&b) {
                self.value(
                    at.span,
                    format!("a format's base is 2, 8, 10, or 16, not {b}"),
                    "binary, octal, decimal, or hex (LN-236)",
                );
            }
        }
        let places = v.number("places").map(|p| p as u32);
        let shown_base = base.unwrap_or(10);
        if places.is_some() && shown_base != 10 {
            let span = v.get("places").map_or(name.span, |p| p.span);
            self.value(
                span,
                format!(
                    "`places` needs base 10, and `{}` is base {shown_base}",
                    name.value
                ),
                "decimal places are written in decimal; a hex or binary format shows whole numbers",
            );
        }
        if shown_base != 10 && v.get("unit").is_some() {
            let span = v.get("unit").map_or(name.span, |u| u.span);
            self.value(
                span,
                format!(
                    "`unit` converts to a decimal value, and `{}` is base {shown_base}",
                    name.value
                ),
                "a converted number can have digits after the point, which only decimal shows: remove `base` or `unit`",
            );
        }
        if rounding.is_some() && places.is_none() && v.get("unit").is_none() {
            let span = v.get("rounding").map_or(name.span, |r| r.span);
            self.value(
                span,
                format!(
                    "`{}` has nothing to round: it has no `places` and no `unit`",
                    name.value
                ),
                "a format rounds only where `places` cuts digits or `unit` converts: add `places: 2`, for example, or remove `rounding`",
            );
        }
        let separator = self.separator(&name, &v, shown_base);
        if align.is_some() && v.number("width").is_none() {
            let span = v.get("align").map_or(name.span, |a| a.span);
            self.value(
                span,
                "`align` places a value in its `width`, and this format has none".to_string(),
                "add `width: N`, or remove `align`",
            );
        }
        self.bakery.formats.push(Format {
            name,
            unit: v.text("unit"),
            base,
            places,
            rounding,
            grouped: v.flag("grouped"),
            separator,
            sign,
            width: v.number("width").map(|n| n as u32),
            align,
            digits: v.number("digits").map_or(1, |n| n as u32),
        });
    }

    /// A format's `separator` (LN-961), checked: one of `SEPARATORS`,
    /// never the decimal point, with `grouped: true`, and other than `_`
    /// only in base 10 (hex and binary group by fours with `_`, as
    /// Python allows only `_` with `x` and `b`). L0884 otherwise, and
    /// the default `_`.
    fn separator(&mut self, name: &Written<String>, v: &Values, base: u32) -> u8 {
        let Some(w) = v.text("separator") else {
            return b'_';
        };
        let options =
            "`\"_\"` (the default, as Lane writes numbers), `\",\"`, `\"'\"`, or `\" \"` (a space)";
        let c = match w.value.as_bytes() {
            [b'.'] => {
                self.value(
                    w.span,
                    format!("`{}` can't separate groups with `.`: it is the decimal point", name.value),
                    format!("`1.234` would read as either a thousand and more or one and a fraction; write {options}"),
                );
                return b'_';
            }
            [c] if SEPARATORS.contains(c) => *c,
            _ => {
                self.value(
                    w.span,
                    format!("`\"{}\"` is not a separator a format can take", w.value),
                    format!("a separator is one character that can't be read as part of a number: {options}"),
                );
                return b'_';
            }
        };
        if !v.flag("grouped") {
            self.value(
                w.span,
                format!(
                    "`{}` has a `separator` but isn't grouped, so there is nothing to separate",
                    name.value
                ),
                "add `grouped: true,`, or remove `separator`",
            );
        } else if c != b'_' && base != 10 {
            self.value(
                w.span,
                format!("`{}` is base {base}, and only a decimal number takes a separator other than `_`", name.value),
                "hex, octal, and binary group with `_`, as Lane writes them: remove `separator`, or show the number in base 10",
            );
        }
        c
    }
}

/// An example of a key, for a message.
fn example(kind: &str, key: &str) -> String {
    let e = match (kind, key) {
        (_, "version") => "version: \"2.1.0\",",
        (_, "lane") => "lane: \"0.0.1\",",
        (_, "sha256") => "sha256: \"...\", (written by `lane fetch`)",
        (_, "copy_of") => "copy_of: geodesy,",
        (_, "directory") => "directory: \"vendor/geodesy_1_9\",",
        (_, "url") => "url: \"file:../geodesy\",",
        (_, "system") => "system: \"linux-x86-64\",",
        (_, "main") => "main: head__head_status,",
        (_, START) => "main_example: example,",
        (_, TEST) => "test_check: check__verdict,",
        (_, "unit") => "unit: feet,",
        (_, "rounding") => "rounding: nearest_even,",
        (_, "align") => "align: left,",
        (_, "sign") => "sign: always,",
        (_, "digits") => "digits: 4,",
        (_, "width") => "width: 8,",
        (_, "base") => "base: 16,",
        (_, "grouped") => "grouped: true,",
        (_, "separator") => "separator: \",\",",
        ("health", "step") => "step: handled__health_log,",
        (_, "step") => "step: controlled__brake_state,",
        (_, "initial") => "initial: BRAKE_START__BRAKE_STATE,",
        (_, "vector") => "vector: adc1,",
        (_, "separation") => "separation: 2__milliseconds_i,",
        (_, "deadline") => "deadline: 5__milliseconds_i,",
        (_, "budget") => "budget: 400__microseconds_i,",
        (_, "every") => "every: 5__milliseconds_i,",
        (_, "offset") => "offset: 1__milliseconds_i,",
        (_, "on") => "on: faults__fault_event_channel,",
        (_, "capacity") => "capacity: 8,",
        (_, "outside") => "outside: true,",
        ("link", "from") => "from: ecus::brake::demand__percent_i_shared, (the writing program's path and its connection)",
        ("link", "to") => "to: ecus::engine::demand__percent_i_shared, (the reading program's, or `outside`)",
        (_, "latency") => "latency: 2__milliseconds_i,",
        (_, "with") => "with: ecus::brake, (a program linked to the one it tests, LN-2164)",
        (_, "above") => {
            "above: throttle_actuator, (the task of the same deadline this one is above, LN-1512)"
        }
        (_, "cycles_per") => "cycles_per__microseconds: 100,",
        (_, "cost") => "cost_div: 40,",
        (_, BUDGET) => "budget_filtered__rpm_i: 50__microseconds_i,",
        (_, "clock") => "clock: release_microseconds,",
        (_, "program") => "program: brake_unit, (the program with tasks it belongs to, LN-1261)",
        _ => "places: 2,",
    };
    format!("write `{e}`")
}

fn range_help(kind: &str, key: &str) -> String {
    match (kind, key) {
        ("limits", "dimensions") => "an array has at most 8 dimensions: the VM indexes through a buffer of that size (LN-352)".into(),
        ("limits", "nesting") => format!(
            "the default is {}; more is for generated code, up to what the compiler's own stack holds (LN-474)",
            limits::MAX_NESTING
        ),
        ("limits", "operators") => format!(
            "the default is {}; more is for generated code, up to what the compiler's own stack holds (LN-582)",
            limits::MAX_CHAIN
        ),
        ("target", "memory__mebibytes") => format!(
            "an x86-64 target's data is at most {} MiB, the native back end's largest object",
            limits::MAX_MEMORY_MEBIBYTES
        ),
        ("format", "base") => "a format's base is 2, 8, 10, or 16".into(),
        _ => "write a number in the range".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(src: &str) -> Vec<&'static str> {
        parse(src).1.iter().map(|d| d.code).collect()
    }

    const FULL: &str = r#"// lane.bakery: the root of flight_log.

project flight_log {
    version: "1.4.0",
    lane: "0.0.1",
}

// Great-circle distances.
dependency geodesy {
    version: "2.1.0",
    sha256: "5c1f0e7a9b3d2e485c1f0e7a9b3d2e485c1f0e7a9b3d2e485c1f0e7a9b3d2e48",
    url: "file:../geodesy",
}

dependency geodesy_1_9 {
    copy_of: geodesy,
    version: "1.9.3",
    directory: "vendor/geodesy_1_9",
}

format money {
    base: 10,
    places: 2,
    grouped: true,
}

format distance {
    unit: nautical_miles,
    places: 1,
    rounding: nearest_even,
    width: 8,
    align: left,
    sign: always,
    digits: 3,
}

target pc {
    system: "windows-x86-64",
    memory__mebibytes: 1_536,
    stack__kibibytes: 1_024,
}

target server {
    system: "linux-x86-64",
}

program flight_log {
    main: flight_log__flight_status,
}

program tools::compare_routes {
    main: compare_routes__compare_status,
}

program true {
    main: true__true_status,
}

lints {
    cyclomatic: 12,
}

limits {
    nesting: 64,
    operators: 20_000,
    dimensions: 3,
}
"#;

    #[test]
    fn a_full_bakery_reads() {
        let (b, d) = parse(FULL);
        assert!(d.is_empty(), "{d:#?}");
        let p = b.project.unwrap();
        assert_eq!(p.name.value, "flight_log");
        assert_eq!(p.version.unwrap().value, "1.4.0");
        assert_eq!(b.dependencies.len(), 2);
        assert_eq!(b.dependencies[0].directory(), "dependencies/geodesy");
        assert_eq!(b.dependencies[1].directory(), "vendor/geodesy_1_9");
        assert_eq!(b.dependencies[1].package(), "geodesy");
        assert_eq!(b.formats[0].places, Some(2));
        assert_eq!(b.formats[0].base, Some(10));
        assert!(b.formats[0].grouped);
        assert_eq!(b.formats[0].sign, Sign::Negative);
        assert_eq!(b.formats[0].digits, 1);
        assert_eq!(b.formats[1].rounding, Some(Rounding::NearestEven));
        assert_eq!(b.formats[1].align, Some(Align::Left));
        assert_eq!(b.formats[1].sign, Sign::Always);
        assert_eq!(b.formats[1].digits, 3);
        assert_eq!(b.formats[1].base, None);
        assert_eq!(b.targets[0].system, Some(Target::WindowsX64));
        assert_eq!(b.targets[0].memory_mebibytes, 1536);
        assert_eq!(
            b.targets[1].memory_mebibytes,
            limits::DEFAULT_MEMORY_MEBIBYTES
        );
        assert_eq!(b.programs[1].file(), "tools/compare_routes.lane");
        assert_eq!(b.programs[1].shown(), "tools::compare_routes");
        assert_eq!(b.programs[2].file(), "true.lane");
        assert_eq!(b.lints.cyclomatic, 12);
        assert_eq!(b.lints.statements, 50);
        assert_eq!(
            b.limits,
            Limits {
                nesting: 64,
                operators: 20_000,
                dimensions: 3
            }
        );
    }

    #[test]
    fn an_empty_bakery_means_the_defaults() {
        let (b, d) = parse("// The project root.\n");
        assert!(d.is_empty());
        assert!(b.project.is_none());
        assert_eq!(b.limits, Limits::default());
        assert_eq!(b.lints, Lints::default());
    }

    #[test]
    fn form_errors_name_the_fix() {
        let one = |src: &str| {
            let d = parse(src).1;
            assert_eq!(d.len(), 1, "{src}\n{d:#?}");
            (
                d[0].code,
                d[0].message.clone(),
                d[0].help.clone().unwrap_or_default(),
            )
        };
        let (c, m, h) = one("dependecy geodesy {\n    version: \"1.0.0\",\n}\n");
        assert_eq!(c, "L0883");
        assert!(m.contains("`dependecy` is not a kind"), "{m}");
        assert_eq!(h, "did you mean `dependency`?");
        let (_, m, h) = one("format money {\n    plcaes: 2,\n}\n");
        assert!(m.contains("no key `plcaes`"), "{m}");
        assert_eq!(h, "did you mean `places`?");
        let (_, m, h) = one("profile proven {\n    lints: error,\n}\n");
        assert!(m.contains("`profile` is not a kind"), "{m}");
        assert!(h.contains("LN-524"), "{h}");
        let (_, _, h) = one("partition control {\n    major: 10,\n}\n");
        assert!(h.contains("LN-505"), "{h}");
        let d = parse("window w {\n    program: p,\n    partition: c,\n    ofset: 0__milliseconds_i,\n    duration: 1__milliseconds_i,\n}\n").1;
        let e = d.iter().find(|d| d.message.contains("no key `ofset`"));
        assert_eq!(
            e.and_then(|e| e.help.as_deref()),
            Some("did you mean `offset`?"),
            "{d:#?}"
        );
        let (_, m, h) = one("format money {\n    places := 2,\n}\n");
        assert!(m.contains("expected `:`"), "{m}");
        assert!(h.contains("not `:=`"), "{h}");
        let (_, m, _) = one("format money {\n    places: 2\n}\n");
        assert!(m.contains("expected `,`"), "{m}");
        let (_, m, _) = one("format money {\n    places: \"2\",\n}\n");
        assert_eq!(m, "`places` takes a whole number, not text");
        let (_, m, _) = one("program tools.report {\n    main: s,\n}\n");
        assert!(m.contains("expected `{`"), "{m}");
        let (_, m, _) = one("program tools: :report {\n    main: s,\n}\n");
        assert!(m.contains("written with no space"), "{m}");
        let (_, m, _) = one("target pc {\n    memory__mebibytes: 1,\n}\n");
        assert_eq!(m, "this `target` block needs `system`");
        let (_, m, _) = one("limits x {\n    nesting: 9,\n}\n");
        assert_eq!(m, "a `limits` block has no name");
        let (_, m, _) = one("format {\n    places: 2,\n}\n");
        assert_eq!(m, "a `format` block needs a name");
        let (_, m, _) = one("format a {\n    places: 2,\n}\nformat a {\n    places: 1,\n}\n");
        assert_eq!(m, "`format a` is written twice");
        let (_, m, _) = one("limits {\n    nesting: 9,\n}\nlimits {\n    nesting: 8,\n}\n");
        assert_eq!(m, "the `limits` block is written twice");
        let (_, m, _) = one("format a {\n    places: 2,\n    places: 3,\n}\n");
        assert_eq!(m, "`places` is written twice");
        let (_, m, _) = one("format a {\n    places: 1.5,\n}\n");
        assert!(m.contains("whole numbers"), "{m}");
        let (_, m, _) = one("format a {\n    places: PLACES__COUNT_I + 1,\n}\n");
        assert!(m.contains("expected `,`"), "{m}");
    }

    #[test]
    fn one_pair_per_line() {
        assert_eq!(codes("format a { places: 2, }\n"), vec!["L0603", "L0603"]);
        assert_eq!(
            codes("format a {\n    places: 2, base: 10,\n}\n"),
            vec!["L0603"]
        );
        assert!(codes("lints {}\n").is_empty());
    }

    #[test]
    fn values_are_checked() {
        let one = |src: &str| {
            let d = parse(src).1;
            assert_eq!(d.len(), 1, "{src}\n{d:#?}");
            assert_eq!(d[0].code, "L0884", "{d:#?}");
            d[0].message.clone()
        };
        assert_eq!(
            one("dependency a {\n    version: \"^2.1\",\n}\n"),
            "`^2.1` is not a full, exact version"
        );
        assert!(
            one("dependency a {\n    version: \"2.1.0\",\n    sha256: \"abc\",\n}\n")
                .contains("SHA-256")
        );
        assert!(
            one("dependency a {\n    version: \"2.1.0\",\n    directory: \"../x\",\n}\n")
                .contains("not a folder inside the project")
        );
        assert!(
            one("dependency a {\n    version: \"2.1.0\",\n    copy_of: a,\n}\n")
                .contains("a copy of itself")
        );
        assert_eq!(
            one("limits {\n    dimensions: 9,\n}\n"),
            "`dimensions` is 9, outside 1 to 8"
        );
        assert!(one("target pc {\n    system: \"windows\",\n}\n")
            .contains("not a system Lane builds for"));
        assert!(one(
            "target pc {\n    system: \"linux-x86-64\",\n    memory__mebibytes: 4_096,\n}\n"
        )
        .contains("outside 1 to 1536"));
        assert!(one("format a {\n    base: 3,\n}\n").contains("2, 8, 10, or 16"));
        assert!(one("format a {\n    base: 16,\n    places: 2,\n}\n").contains("needs base 10"));
        assert!(one("format a {\n    rounding: up,\n}\n").contains("not a `rounding`"));
        assert!(one("format a {\n    align: left,\n}\n").contains("has none"));
        assert!(one("format a {\n    rounding: toward_zero,\n}\n").contains("nothing to round"));
        assert!(one("format a {\n    base: 16,\n    unit: feet,\n}\n").contains("decimal value"));
        assert!(one("format a {\n    align: zeros,\n    width: 4,\n}\n").contains("not a `align`"));
        assert!(one("format a {\n    sign: plus,\n}\n").contains("not a `sign`"));
        assert!(one("format a {\n    digits: 65,\n}\n").contains("outside 1 to 64"));
        // LN-961: a separator is one of four, never the decimal point,
        // with `grouped`, and other than `_` in base 10 only.
        let point = one("format a {\n    grouped: true,\n    separator: \".\",\n}\n");
        assert!(point.contains("it is the decimal point"), "{point}");
        for bad in ["\"\"", "\",,\"", "\"0\"", "\"x\"", "\"-\"", "\";\""] {
            let m = one(&format!(
                "format a {{\n    grouped: true,\n    separator: {bad},\n}}\n"
            ));
            assert!(
                m.contains("not a separator a format can take"),
                "{bad}: {m}"
            );
        }
        assert!(one("format a {\n    separator: \",\",\n}\n").contains("nothing to separate"));
        assert!(
            one("format a {\n    base: 16,\n    grouped: true,\n    separator: \",\",\n}\n")
                .contains("only a decimal number takes a separator other than `_`")
        );
        let named = parse("format a {\n    grouped: true,\n    separator: comma,\n}\n").1;
        assert_eq!(named[0].code, "L0883");
        assert!(named[0].message.contains("takes text"), "{named:#?}");
        for good in ["_", ",", "'", " "] {
            let (b, d) = parse(&format!(
                "format a {{\n    grouped: true,\n    separator: \"{good}\",\n}}\n"
            ));
            assert!(d.is_empty(), "{good}: {d:#?}");
            assert_eq!(b.formats[0].separator, good.as_bytes()[0]);
        }
        let (b, _) =
            parse("format a {\n    base: 16,\n    grouped: true,\n    separator: \"_\",\n}\n");
        assert_eq!(b.formats[0].separator, b'_');
        assert!(one("project p {\n    lane: \"latest\",\n}\n").contains("not a full version"));
    }

    const TASKS: &str = r#"program brake_unit {
    clock: release_microseconds,
}

shared raw_travel__millimetres_i_shared {
    program: brake_unit,
    initial: 0,
    outside: true,
}

shared pedal__pedal_reading_shared {
    program: brake_unit,
    initial: PEDAL_UNKNOWN__PEDAL_READING,
}

channel faults__fault_event_channel {
    program: brake_unit,
    capacity: 8,
}

interrupt adc_done {
    program: brake_unit,
    step: converted,
    vector: adc1,
    separation: 250__microseconds_i,
    deadline: 250__microseconds_i,
    budget: 3__microseconds_i,
}

task pedal_input {
    program: brake_unit,
    step: filtered__pedal_filter,
    initial: PEDAL_START__PEDAL_FILTER,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 50__microseconds_i,
}

task brake_control {
    program: brake_unit,
    step: controlled__brake_state,
    initial: BRAKE_START__BRAKE_STATE,
    every: 5__milliseconds_i,
    offset: 1__milliseconds_i,
    deadline: 5__milliseconds_i,
    budget: 400__microseconds_i,
}

task fault_logger {
    program: brake_unit,
    step: logged__fault_log,
    on: faults__fault_event_channel,
    separation: 2__milliseconds_i,
    deadline: 2__milliseconds_i,
    budget: 100__microseconds_i,
}
"#;

    #[test]
    fn tasks_and_connections_read() {
        let (b, d) = parse(TASKS);
        assert!(d.is_empty(), "{d:#?}");
        assert_eq!(
            b.program("brake_unit")
                .unwrap()
                .clock
                .as_ref()
                .unwrap()
                .value,
            "release_microseconds"
        );
        assert!(b.programs[0].main.is_none());
        assert_eq!(b.connections.len(), 3);
        assert!(b.connections[0].outside);
        assert_eq!(
            b.connections[1].initial.as_ref().unwrap().value,
            Initial::Name("pedal_unknown__pedal_reading".into())
        );
        assert_eq!(b.connections[2].capacity, 8);
        assert_eq!(b.tasks.len(), 4);
        assert!(b.tasks[0].interrupt);
        assert!(matches!(b.tasks[0].release, Release::Vector { .. }));
        let Release::Every { period, offset } = &b.tasks[2].release else {
            panic!("periodic");
        };
        assert_eq!((period.count, period.unit.as_str()), (5, "milliseconds"));
        assert_eq!(offset.as_ref().unwrap().count, 1);
        assert_eq!(b.tasks[2].budget.unit, "microseconds");
        assert!(
            matches!(&b.tasks[3].release, Release::On { channel, .. } if channel.value == "faults__fault_event_channel")
        );
        assert!(b.tasks[3].initial.is_none());
    }

    #[test]
    fn several_programs_have_tasks() {
        // LN-1261: two ECUs' programs in one project, each block naming
        // its program; names are each program's own.
        let block = |program: &str| {
            format!(
                "shared speed__count_i_shared {{
    program: {program},
    initial: 0,
    outside: true,
}}

task sensor {{
    program: {program},
    step: sensed,
    every: 5__ticks_i,
    deadline: 5__ticks_i,
    budget: 1__ticks_i,
}}
"
            )
        };
        let src = format!(
            "program ecus::front {{
    clock: ticks,
}}

program ecus::rear {{
    clock: ticks,
}}

{}{}",
            block("ecus::front"),
            block("ecus::rear")
        );
        let (b, d) = parse(&src);
        assert!(d.is_empty(), "{d:#?}");
        assert_eq!(b.tasks[1].program.value, "ecus::rear");
        assert_eq!(b.connections_of("ecus::front").count(), 1);
        assert!(b.program("ecus::rear").unwrap().clock.is_some());
    }

    #[test]
    fn a_test_program_names_the_program_it_tests() {
        // LN-1265: a test program's `tests` names a program with tasks,
        // and its `main` is its scenario.
        let head = "program sys {\n    clock: ticks,\n}\n\nprogram plain {\n    main: m,\n}\n\n";
        let (b, d) = parse(&format!(
            "{head}program sys_test {{\n    tests: sys,\n    main: fed,\n}}\n"
        ));
        assert!(d.is_empty(), "{d:#?}");
        let t = b.program("sys_test").unwrap();
        assert_eq!(t.tests.as_ref().unwrap().value, "sys");
        assert_eq!(t.main.as_ref().unwrap().value, "fed");
        let one = |block: &str| {
            let d = parse(&format!("{head}{block}")).1;
            assert_eq!(d.len(), 1, "{block}\n{d:#?}");
            (d[0].code, d[0].message.clone())
        };
        let (c, m) = one("program t {\n    tests: plain,\n    main: fed,\n}\n");
        assert_eq!(c, "L0884");
        assert!(m.contains("has no tasks"), "{m}");
        let (_, m) = one("program t {\n    tests: nobody,\n    main: fed,\n}\n");
        assert!(m.contains("no `program` block is named so"), "{m}");
        let (_, m) = one("program t {\n    tests: t,\n    main: fed,\n}\n");
        assert!(m.contains("tests itself"), "{m}");
        let (c, m) = one("program t {\n    tests: sys,\n    clock: ticks,\n}\n");
        assert_eq!(c, "L0883");
        assert_eq!(m, "a test program has no clock of its own");
    }

    #[test]
    fn a_program_names_its_starts() {
        // LN-1107: a start beside `main` has a short name, and a `test_`
        // start is a test; LN-666: a folder may be named by digits.
        let (b, d) = parse(
            "program 2026::day07 {\n    main: solve,\n    main_example: example,\n    test_check: check__verdict,\n}\n\nprogram common::tests::grid_check {\n    test_check: check__verdict,\n}\n",
        );
        assert!(d.is_empty(), "{d:#?}");
        let p = b.program("2026::day07").unwrap();
        assert_eq!(p.file(), "2026/day07.lane");
        assert_eq!(p.main.as_ref().unwrap().value, "solve");
        assert_eq!(p.start("check").unwrap().procedure.value, "check__verdict");
        assert!(!p.start("example").unwrap().test);
        assert_eq!(
            p.tests(),
            vec![("check".to_string(), "check__verdict".to_string())]
        );
        // A block of tests alone needs no `main`.
        assert!(b
            .program("common::tests::grid_check")
            .unwrap()
            .main
            .is_none());
        let one = |block: &str| {
            let d = parse(block).1;
            assert_eq!(d.len(), 1, "{block}\n{d:#?}");
            (d[0].code, d[0].message.clone())
        };
        let (c, m) = one("program p {\n    main: s,\n    main_a__b: s,\n}\n");
        assert_eq!((c, m.as_str()), ("L0884", "`a__b` is not a start's name"));
        let (c, m) = one("program p {\n    main_a: s,\n    test_a: t,\n}\n");
        assert_eq!((c, m.as_str()), ("L0884", "two starts are named `a`"));
        let (c, m) = one("program p {\n    main_a: s,\n    main_a: t,\n}\n");
        assert_eq!((c, m.as_str()), ("L0883", "`main_a` is written twice"));
        let (c, m) = one("program p {\n    main: s,\n    test_a: \"s\",\n}\n");
        assert_eq!(c, "L0883");
        assert!(m.contains("a procedure's name"), "{m}");
        let (c, m) = one("program p {\n    clock: ticks,\n    test_a: s,\n}\n");
        assert_eq!(
            (c, m.as_str()),
            ("L0883", "a program with tasks has no starts")
        );
        // Only plain digits name a folder: `2_015` is a number as code
        // writes it, not a folder's name.
        let d = parse("program 2_015::day07 {\n    main: s,\n}\n").1;
        assert!(d.iter().any(|d| d.code == "L0883"), "{d:#?}");
        let d = parse("program 0x7DF::day07 {\n    main: s,\n}\n").1;
        assert!(d.iter().any(|d| d.code == "L0883"), "{d:#?}");
    }

    #[test]
    fn task_blocks_are_checked() {
        let one = |src: &str| {
            let d = parse(&format!("program p {{\n    clock: ticks,\n}}\n{src}")).1;
            assert_eq!(d.len(), 1, "{src}\n{d:#?}");
            (
                d[0].code,
                d[0].message.clone(),
                d[0].help.clone().unwrap_or_default(),
            )
        };
        let timed = "    deadline: 5__ticks_i,\n    budget: 1__ticks_i,\n";
        let (c, m, _) = one(&format!(
            "task a {{\n    program: p,\n    step: s,\n{timed}}}\n"
        ));
        assert_eq!((c, m.as_str()), ("L0884", "task `a` has no release"));
        let (_, m, _) = one(&format!(
            "task a {{\n    program: p,\n    step: s,\n    every: 5__ticks_i,\n    on: q__count_i_channel,\n{timed}}}\n"
        ));
        assert!(m.contains("both"), "{m}");
        let (_, m, _) = one(&format!(
            "task a {{\n    program: p,\n    step: s,\n    on: q__count_i_channel,\n{timed}}}\n"
        ));
        assert!(m.contains("needs a `separation`"), "{m}");
        let (_, m, _) = one(&format!(
            "task a {{\n    program: p,\n    step: s,\n    every: 5__ticks_i,\n    separation: 5__ticks_i,\n{timed}}}\n"
        ));
        assert!(m.contains("takes no `separation`"), "{m}");
        let (c, _, h) = one(&format!(
            "task a {{\n    program: p,\n    step: s,\n    every: 5,\n{timed}}}\n"
        ));
        assert_eq!(c, "L0314");
        assert!(h.contains("`every: 5__milliseconds_i,`"), "{h}");
        // LN-1260: the form with the unit in the key says what to write.
        let (c, _, h) = one(&format!(
            "task a {{\n    program: p,\n    step: s,\n    every__milliseconds: 5,\n{timed}}}\n"
        ));
        assert_eq!(c, "L0314");
        assert!(h.contains("`every: 5__milliseconds_i,`"), "{h}");
        let (_, _, h) = one(&format!(
            "task a {{\n    program: p,\n    step: s,\n    every: 5__ticks_i,\n    priority: 3,\n{timed}}}\n"
        ));
        assert!(h.contains("LN-506"), "{h}");
        let (_, m, _) =
            one("task a {\n    program: p,\n    step: s,\n    every: 5__ticks_i,\n    budget: 1__ticks_i,\n}\n");
        assert_eq!(m, "this `task` block needs `deadline`");
        let (_, m, _) = one(&format!(
            "task a {{\n    program: p,\n    step: s,\n    every: 0__ticks_i,\n{timed}}}\n"
        ));
        assert!(m.contains("at least 1"), "{m}");
        let (_, m, _) = one("shared speed__count_i {\n    program: p,\n    initial: 0,\n}\n");
        assert!(m.contains("not named as a shared"), "{m}");
        let (_, m, _) = one("channel q__count_i_channel {\n    program: p,\n}\n");
        assert_eq!(m, "this `channel` block needs `capacity`");
        let (_, m, _) = one("shared q__count_i_shared {\n    program: p,\n    initial: 0,\n}\nchannel q__count_i_shared {\n    program: p,\n    capacity: 1,\n}\n");
        assert!(m.contains("not named as a channel"), "{m}");
        let (c, m, _) = one("format deadline {\n    places: 2,\n}\n");
        assert_eq!(c, "L0883");
        assert!(m.contains("a word of the bakery"), "{m}");
        let (_, m, _) = one(&format!(
            "task a {{\n    program: p,\n    step: s,\n    every: 5__ticks_i,\n{timed}}}\ninterrupt a {{\n    program: p,\n    step: t,\n    vector: v,\n    separation: 5__ticks_i,\n{timed}}}\n"
        ));
        assert_eq!(m, "`a` is declared twice in program `p`");
        // Tasks belong to a program with a clock, which has no main
        // (LN-1261).
        let (_, m, _) = one(&format!(
            "task a {{\n    program: q,\n    step: s,\n    every: 5__ticks_i,\n{timed}}}\n"
        ));
        assert_eq!(
            m,
            "the task `a` belongs to `q`, and no `program` block is named so"
        );
        let (_, m, _) = one(&format!(
            "task a {{\n    step: s,\n    every: 5__ticks_i,\n{timed}}}\n"
        ));
        assert_eq!(m, "this `task` block needs `program`");
        let d = parse(&format!(
            "program p {{\n    main: m,\n}}\ntask a {{\n    program: p,\n    step: s,\n    every: 5__ticks_i,\n{timed}}}\n"
        ))
        .1;
        assert_eq!(d.len(), 1, "{d:#?}");
        assert!(d[0].message.contains("which names no `clock`"), "{d:#?}");
        // A connection between two programs is a decision (LN-1360).
        let (_, _, h) = one("channel q__count_i_channel {\n    program: p,\n    capacity: 1,\n    from: other,\n}\n");
        assert!(h.contains("LN-1360"), "{h}");
        let d = parse("program p {\n    main: m,\n    clock: ticks,\n}\n").1;
        assert_eq!(d[0].message, "a program with tasks has no main procedure");
    }

    #[test]
    fn a_target_gives_a_timing_model() {
        // A core's speed and its opcodes' cycles (LN-510); with a speed,
        // `system` may be left out: Lane analyses it, and builds for it
        // once it has a back end (LN-511).
        let (b, d) = parse("target ecu {\n    cycles_per__microseconds: 168,\n    cost_div: 40,\n    cost_call: 6,\n}\n");
        assert!(d.is_empty(), "{d:#?}");
        let t = &b.targets[0];
        assert!(t.system.is_none());
        let speed = t.speed.as_ref().unwrap();
        assert_eq!((speed.count, speed.unit.as_str()), (168, "microseconds"));
        let costs: Vec<(&str, u64)> = t
            .costs
            .iter()
            .map(|(o, n)| (o.value.as_str(), *n))
            .collect();
        assert_eq!(costs, vec![("div", 40), ("call", 6)]);
        let one = |src: &str| {
            let d = parse(src).1;
            assert_eq!(d.len(), 1, "{src}\n{d:#?}");
            (d[0].message.clone(), d[0].help.clone().unwrap_or_default())
        };
        let (m, h) = one("target ecu {\n    cycles_per__microseconds: 1,\n    cost_dvi: 40,\n}\n");
        assert_eq!(m, "a `target` block has no key `cost_dvi`");
        assert!(h.contains("`cost_div`"), "{h}");
        let (m, _) = one("target ecu {\n    cycles_per__microseconds: 1,\n    cost_div: 40,\n    cost_div: 41,\n}\n");
        assert_eq!(m, "`cost_div` is written twice");
        let (m, _) = one("target ecu {\n    cost_div: 40,\n}\n");
        assert_eq!(m, "this `target` block needs `system`");
        // A function's budget on this chip (LN-1315): a time, as a
        // task's is; with the unit in its key, the form LN-1260 replaced,
        // L0314 says how to write it.
        let (b, d) = parse("target ecu {\n    budget_filtered__rpm_i: 50__microseconds_i,\n}\n");
        assert!(d.is_empty(), "{d:#?}");
        let (name, time) = &b.targets[0].budgets[0];
        assert_eq!(
            (name.value.as_str(), time.count, time.unit.as_str()),
            ("filtered__rpm_i", 50, "microseconds")
        );
        let d = parse("target ecu {\n    cycles_per__microseconds: 1,\n    budget_filtered__rpm_i__microseconds: 50,\n}\n").1;
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].code, "L0314");
        assert!(
            d[0].help
                .as_deref()
                .unwrap_or("")
                .contains("`budget_filtered__rpm_i: 50__microseconds_i,`"),
            "{d:#?}"
        );
        let (m, _) = one("target ecu {\n    cycles_per__microseconds: 1,\n    budget_idle: 5__microseconds_i,\n    budget_idle: 6__microseconds_i,\n}\n");
        assert_eq!(m, "`budget_idle` is written twice");
    }

    #[test]
    fn the_health_block_reads() {
        // The health step (LN-508): an event task on the built-in fault
        // channel, so it has no `on`; one per program.
        let health = "health monitor {\n    program: p,\n    step: handled__health_log,\n    initial: HEALTHY__HEALTH_LOG,\n    capacity: 4,\n    separation: 10__ticks_i,\n    deadline: 10__ticks_i,\n    budget: 2__ticks_i,\n}\n";
        let (b, d) = parse(&format!("program p {{\n    clock: ticks,\n}}\n{health}"));
        assert!(d.is_empty(), "{d:#?}");
        assert_eq!(b.tasks[0].kind(), "health");
        assert!(matches!(
            b.tasks[0].release,
            Release::Faults { capacity: 4, .. }
        ));
        assert_eq!(b.tasks[0].spacing().count, 10);
        let other = health.replace("health monitor", "health watcher");
        let d = parse(&format!(
            "program p {{\n    clock: ticks,\n}}\n{health}{other}"
        ))
        .1;
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].message, "program `p` has one `health` block");
        let d = parse("program p {\n    clock: ticks,\n}\nhealth monitor {\n    program: p,\n    step: s,\n    separation: 10__ticks_i,\n    deadline: 10__ticks_i,\n    budget: 2__ticks_i,\n}\n").1;
        assert_eq!(d[0].message, "this `health` block needs `capacity`");
        let d = parse("program p {\n    clock: ticks,\n}\nhealth monitor {\n    program: p,\n    step: s,\n    on: q__count_i_channel,\n    capacity: 1,\n    separation: 10__ticks_i,\n    deadline: 10__ticks_i,\n    budget: 2__ticks_i,\n}\n").1;
        assert_eq!(d[0].message, "a `health` block has no key `on`");
    }

    #[test]
    fn nearest_words() {
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(
            nearest("tagret", ["target", "project"].into_iter()),
            Some("target")
        );
        assert_eq!(nearest("zzzz", ["target", "project"].into_iter()), None);
    }
}
