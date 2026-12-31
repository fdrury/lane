//! Reading the Lane IR text back (LN-1129): `lane run --ir file.ir` runs
//! it on the VM and `lane build --ir file.ir` compiles it, so a compiler
//! that writes the IR (stage 1's first target, self-hosting.md section 6)
//! needs no back end of its own. Pascal-P's P-code and LLVM's textual IR
//! (read back by `llc`) work the same way.
//!
//! The reader takes the text `print.rs` writes and nothing else, in three
//! steps, each with its own error:
//!
//! 1. **Read** (L0270): every line has the form `print.rs` gives it, and
//!    names only opcodes, built-ins, methods, codes and types that exist.
//!    The notes after an instruction's span, the `%n` it takes, its
//!    template and the statements' comments are not read: they follow
//!    from the rest.
//! 2. **Refer** (L0271): every table entry, slot, function, record and
//!    jump target named is there, the instructions of the initialization
//!    and of the functions follow one another, the code is well-formed
//!    stack code (`Program::validate`), and the main procedure is a
//!    procedure with no parameters.
//! 3. **Canonical** (L0272): printing the program read gives the text
//!    read, byte for byte (only `\r\n` line ends are read as `\n`). So
//!    what was not read (the notes, `%n`, templates) is checked too, and
//!    printing a program read back is a fixed point.
//!
//! Not checked: that each instruction's static type is the one its
//! operation gives (LN-1332). The IR a compiler writes is compared with
//! `lane ir`'s, line by line, before it is trusted.

use std::collections::HashMap;
use std::rc::Rc;

use super::print::{print_with, VERSION};
use super::{
    Builtin, CutKind, Cycle, Decision, DeclInfo, Failure, FuncInfo, Header, LoopMark, Omission, Op,
    PStep, Program, RecordType, Site, Slot, SlotInfo, StmtMark,
};
use crate::ast::{BinOp, Name, NodeId, OnLabel, OrderKey, OrderSpec, Rounding};
use crate::builtins::Method;
use crate::collections::{Fit, SortKey, Spec};
use crate::diag::Diagnostic;
use crate::names::{CollKind, ConnKind};
use crate::span::Span;
use crate::taster::CheckKind;
use crate::types::{Coll, Dim, Type};
use crate::value::{RecordInfo, Value};

/// A program read from IR text, with its header.
pub struct Read {
    pub program: Program,
    pub header: Header,
}

/// The kinds of statement the lowering marks (`StmtMark::what`).
const STATEMENTS: &[&str] = &[
    "declaration",
    "assignment",
    "call",
    "return",
    "leave",
    "restart",
    "start",
    "proof line",
];

/// What the lowering leaves out because it can never run
/// (`Omission::what`).
const OMISSIONS: &[&str] = &["L0504 end of function", "restart counter", "L1005 `on`"];

/// Read IR text. An error is at a line of the text (file 0: the IR file
/// itself).
pub fn read(text: &str) -> Result<Read, Diagnostic> {
    let text = text.replace("\r\n", "\n");
    let mut r = Reader::new(&text);
    r.read_all()
        .map_err(|(line, msg)| at_line("L0270", line, msg))?;
    let read = r
        .finish()
        .map_err(|(line, msg)| at_line("L0271", line, msg))?;
    let printed = print_with(&read.program, &read.header);
    if printed != text {
        let (line, expected, found) = first_difference(&printed, &text);
        let msg = match (expected, found) {
            (Some(e), Some(f)) => format!(
                "line {line} is not as stage 0 writes it for the program the text describes: it writes `{e}`, and the text has `{f}`"
            ),
            (Some(e), None) => {
                format!("the text ends before line {line}, which stage 0 writes as `{e}`")
            }
            (None, _) => format!("line {line} is past what stage 0 writes for this program"),
        };
        return Err(at_line("L0272", line, msg).with_help(
            "the IR text is read only as `lane ir` writes it (LN-1129): write it again with `lane ir`, or with the compiler that writes it the same way",
        ));
    }
    Ok(read)
}

/// The first line where two texts differ: its number (from 1), and its
/// text in each.
fn first_difference<'a>(a: &'a str, b: &'a str) -> (usize, Option<&'a str>, Option<&'a str>) {
    let (mut la, mut lb) = (a.split('\n'), b.split('\n'));
    let mut n = 1;
    loop {
        match (la.next(), lb.next()) {
            (Some(x), Some(y)) if x == y => n += 1,
            (x, y) => return (n, x, y),
        }
    }
}

fn at_line(code: &'static str, line: usize, msg: String) -> Diagnostic {
    let line = line.max(1) as u32;
    Diagnostic::error(
        code,
        Span {
            line,
            col: 1,
            end_line: line,
            end_col: 1,
            file: 0,
        },
        msg,
    )
}

/// An error at a line (from 1).
type Fail = (usize, String);

/// A line being read, character by character.
struct Cur<'a> {
    s: &'a str,
    at: usize,
}

type R<T> = Result<T, String>;

impl<'a> Cur<'a> {
    fn new(s: &'a str) -> Cur<'a> {
        Cur { s, at: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }

    fn spaces(&mut self) {
        while self.rest().starts_with(' ') {
            self.at += 1;
        }
    }

    fn done(&self) -> bool {
        self.rest().trim_start_matches(' ').is_empty()
    }

    fn end(&mut self) -> R<()> {
        self.spaces();
        if self.rest().is_empty() {
            Ok(())
        } else {
            Err(format!(
                "unexpected `{}` at the end of the line",
                self.rest()
            ))
        }
    }

    /// Skip spaces, then take `lit` if it is next.
    fn eat(&mut self, lit: &str) -> bool {
        self.spaces();
        if self.rest().starts_with(lit) {
            self.at += lit.len();
            true
        } else {
            false
        }
    }

    /// Take `lit` exactly where the cursor is (no spaces first).
    fn eat_here(&mut self, lit: &str) -> bool {
        if self.rest().starts_with(lit) {
            self.at += lit.len();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, lit: &str) -> R<()> {
        if self.eat(lit) {
            Ok(())
        } else {
            Err(format!("expected `{lit}`, found `{}`", self.peek_word()))
        }
    }

    /// The next word, not taken.
    fn peek_word(&self) -> &'a str {
        let r = self.rest().trim_start_matches(' ');
        r.split(' ').next().unwrap_or("")
    }

    /// The next word (up to a space).
    fn word(&mut self) -> R<&'a str> {
        self.spaces();
        let r = self.rest();
        let n = r.find(' ').unwrap_or(r.len());
        if n == 0 {
            return Err("expected a word, found the end of the line".into());
        }
        self.at += n;
        Ok(&r[..n])
    }

    /// The characters while `ok` holds, here.
    fn take_while(&mut self, ok: impl Fn(char) -> bool) -> &'a str {
        let r = self.rest();
        let n = r.find(|c: char| !ok(c)).unwrap_or(r.len());
        self.at += n;
        &r[..n]
    }

    /// A number, here.
    fn number_here<T: std::str::FromStr>(&mut self) -> R<T> {
        let start = self.at;
        self.eat_here("-");
        self.take_while(|c| c.is_ascii_digit());
        let digits = &self.s[start..self.at];
        digits
            .parse()
            .map_err(|_| format!("expected a number, found `{digits}{}`", self.peek_word()))
    }

    /// A number (after spaces).
    fn number<T: std::str::FromStr>(&mut self) -> R<T> {
        self.spaces();
        self.number_here()
    }

    /// `word#n`, here or after spaces.
    fn entry(&mut self, word: &str) -> R<u32> {
        self.spaces();
        if !self.eat_here(word) || !self.eat_here("#") {
            return Err(format!(
                "expected `{word}#` and a number, found `{}`",
                self.peek_word()
            ));
        }
        self.number_here()
    }

    /// A quoted text, here or after spaces.
    fn quoted(&mut self) -> R<String> {
        self.spaces();
        if !self.eat_here("\"") {
            return Err(format!(
                "expected a text in quotes, found `{}`",
                self.peek_word()
            ));
        }
        self.escaped('"')
    }

    /// The characters up to an unescaped `close`, which is taken.
    fn escaped(&mut self, close: char) -> R<String> {
        let mut out = String::new();
        let mut chars = self.rest().char_indices();
        while let Some((i, c)) = chars.next() {
            if c == close {
                self.at += i + 1;
                return Ok(out);
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next().map(|(_, c)| c) {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('\'') => out.push('\''),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('u') => {
                    if chars.next().map(|(_, c)| c) != Some('{') {
                        return Err("expected `{` after `\\u`".into());
                    }
                    let mut hex = String::new();
                    loop {
                        match chars.next().map(|(_, c)| c) {
                            Some('}') => break,
                            Some(h) if h.is_ascii_hexdigit() && hex.len() < 6 => hex.push(h),
                            _ => return Err("a `\\u{...}` escape needs hex digits and `}`".into()),
                        }
                    }
                    let c = u32::from_str_radix(&hex, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .ok_or_else(|| format!("`\\u{{{hex}}}` is no character"))?;
                    out.push(c);
                }
                Some(c) => return Err(format!("unknown escape `\\{c}`")),
                None => break,
            }
        }
        Err(format!("a text in quotes with no closing `{close}`"))
    }

    /// A name: a word, or a text in quotes.
    fn name(&mut self) -> R<String> {
        self.spaces();
        if self.rest().starts_with('"') {
            self.quoted()
        } else {
            Ok(self.word()?.to_string())
        }
    }

    /// A name, then `=` and its lowercased form if that isn't the
    /// text's own (`print::name_full`): (text, lowercased).
    fn full_name(&mut self) -> R<(String, String)> {
        self.spaces();
        let text = if self.rest().starts_with('"') {
            self.quoted()?
        } else {
            let w = self.take_while(|c| c != ' ' && c != '=');
            if w.is_empty() {
                return Err(format!("expected a name, found `{}`", self.peek_word()));
            }
            w.to_string()
        };
        let norm = if self.eat_here("=") {
            self.name()?
        } else {
            text.to_ascii_lowercase()
        };
        Ok((text, norm))
    }

    /// A name here, up to the first character that isn't part of one
    /// (`[`, `.`, `?`, `)`, a space), or in quotes.
    fn ident_here(&mut self) -> R<String> {
        if self.rest().starts_with('"') {
            self.at += 1;
            return self.escaped('"');
        }
        let id =
            self.take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '#' | '-'));
        if id.is_empty() {
            return Err(format!("expected a name, found `{}`", self.peek_word()));
        }
        Ok(id.to_string())
    }

    /// `line:col-end_line:end_col`, then `@file` past the first.
    fn span(&mut self) -> R<Span> {
        self.spaces();
        let line = self.number_here()?;
        self.colon()?;
        let col = self.number_here()?;
        if !self.eat_here("-") {
            return Err("a span is `line:col-end_line:end_col`".into());
        }
        let end_line = self.number_here()?;
        self.colon()?;
        let end_col = self.number_here()?;
        let file = if self.eat_here("@") {
            self.number_here()?
        } else {
            0
        };
        Ok(Span {
            line,
            col,
            end_line,
            end_col,
            file,
        })
    }

    fn colon(&mut self) -> R<()> {
        if self.eat_here(":") {
            Ok(())
        } else {
            Err("a span is `line:col-end_line:end_col`".into())
        }
    }

    /// A slot: `L3` or `G0`.
    fn slot(&mut self) -> R<Slot> {
        self.spaces();
        if self.eat_here("L") {
            Ok(Slot::Local(self.number_here()?))
        } else if self.eat_here("G") {
            Ok(Slot::Global(self.number_here()?))
        } else {
            Err(format!(
                "expected a slot (`L3`, `G0`), found `{}`",
                self.peek_word()
            ))
        }
    }

    /// A local slot: `L3`.
    fn local(&mut self) -> R<u32> {
        match self.slot()? {
            Slot::Local(k) => Ok(k),
            Slot::Global(_) => Err("expected a local slot (`L3`)".into()),
        }
    }

    /// `-> n`.
    fn target(&mut self) -> R<u32> {
        self.expect("->")?;
        self.number()
    }

    /// A static type (`print::type_text`).
    fn ty(&mut self) -> R<Type> {
        self.spaces();
        let mut t = self.primary()?;
        loop {
            if self.rest().starts_with('[') {
                let mut dims = Vec::new();
                while self.eat_here("[") {
                    dims.push(if self.eat_here("]") {
                        Dim::Dynamic
                    } else {
                        let n = self.number_here()?;
                        if !self.eat_here("]") {
                            return Err("expected `]`".into());
                        }
                        Dim::Fixed(n)
                    });
                }
                t = Type::Array(Box::new(t), dims);
            } else if self.eat_here("?") {
                t = Type::Nullable(Box::new(t));
            } else {
                return Ok(t);
            }
        }
    }

    fn primary(&mut self) -> R<Type> {
        if self.eat_here("(") {
            let t = self.ty()?;
            if !self.eat_here(")") {
                return Err("expected `)` after a type".into());
            }
            return Ok(t);
        }
        if self.eat_here("?") {
            return Ok(Type::Unknown);
        }
        let word = self.take_while(|c| c.is_ascii_alphanumeric() || c == '_');
        Ok(match word {
            "whole" => Type::Whole,
            "whole128" => Type::Wide(crate::types::Width::W128),
            "whole256" => Type::Wide(crate::types::Width::MAX),
            "float" => Type::Float,
            "binary32" => {
                if !self.eat_here(" float") {
                    return Err("expected `binary32 float`".into());
                }
                Type::Float32
            }
            "character" => Type::Character,
            "flag" => Type::Flag,
            "bits" => {
                if !self.eat_here(" literal") {
                    return Err("expected `bits literal` or `bits8`".into());
                }
                Type::Bits(0)
            }
            "byte" => Type::Byte,
            "null" => Type::Null,
            "nothing" => Type::Void,
            "choice" | "record" => {
                if !self.eat_here(" ") {
                    return Err(format!("expected a name after `{word}`"));
                }
                let name: Rc<str> = Rc::from(self.ident_here()?.as_str());
                if word == "choice" {
                    Type::Choice(name)
                } else {
                    Type::Record(name)
                }
            }
            "text" => {
                if !self.eat_here("[") {
                    return Err("expected `[` after `text`".into());
                }
                let dim = if self.eat_here("]") {
                    Dim::Dynamic
                } else {
                    let n = self.number_here()?;
                    if !self.eat_here("]") {
                        return Err("expected `]`".into());
                    }
                    Dim::Fixed(n)
                };
                Type::Text(dim)
            }
            "queue" | "set" | "map" => {
                let kind = match word {
                    "queue" => CollKind::Queue,
                    "set" => CollKind::Set,
                    _ => CollKind::Map,
                };
                if !self.eat_here("[") {
                    return Err(format!("expected `[` after `{word}`"));
                }
                let capacity = if self.eat_here("]") {
                    None
                } else {
                    let n = self.number_here()?;
                    if !self.eat_here("]") {
                        return Err("expected `]`".into());
                    }
                    Some(n)
                };
                if !self.eat_here(" of ") {
                    return Err(format!("expected ` of ` after `{word}[...]`"));
                }
                let item = self.ty()?;
                let value = if kind == CollKind::Map {
                    if !self.eat_here(" to ") {
                        return Err("expected ` to ` in a map's type".into());
                    }
                    Some(self.ty()?)
                } else {
                    None
                };
                let order = if self.eat_here(" ordered ") {
                    Some(self.quoted()?)
                } else {
                    None
                };
                Type::Collection(Rc::new(Coll {
                    kind,
                    item,
                    value,
                    order,
                    capacity,
                }))
            }
            "shared" | "channel" | "device" => {
                let kind = match word {
                    "shared" => ConnKind::Shared,
                    "device" => ConnKind::Device,
                    _ => ConnKind::Channel,
                };
                if !self.eat_here(" of ") {
                    return Err(format!("expected ` of ` after `{word}`"));
                }
                Type::Connection(kind, Box::new(self.ty()?))
            }
            w if w.starts_with("bits") => match w[4..].parse::<u8>() {
                Ok(n @ (8 | 16 | 32 | 64)) => Type::Bits(n),
                _ => return Err(format!("`{w}` is no type")),
            },
            w => return Err(format!("`{w}{}` is no type", self.peek_word())),
        })
    }
}

/// A function as its header gives it, before its instructions are read.
struct FuncDraft {
    info: FuncInfo,
    line: usize,
}

/// Where the lines being read belong.
#[derive(Clone, Copy, PartialEq, Eq)]
enum In {
    Top,
    Record,
    Choice,
    Globals,
    /// Instructions of the initialization or of the last function.
    Code,
    /// A function's slots, before its instructions.
    Slots,
    Table(&'static str),
}

struct Reader<'t> {
    lines: Vec<&'t str>,
    /// The line being read (from 0).
    n: usize,
    ir: Program,
    header: Header,
    version_seen: bool,
    start_seen: bool,
    within: In,
    funcs: Vec<FuncDraft>,
    /// Each call's callee, by name, resolved at the end: (instruction,
    /// name, line).
    calls: Vec<(usize, String, usize)>,
    /// Each record literal's record type, by name: (instruction, name,
    /// line).
    record_refs: Vec<(usize, String, usize)>,
    /// Each cycle's members, by name.
    cycle_members: Vec<(Vec<String>, usize)>,
    /// Where the initialization's instructions are said to be.
    init_range: Option<(u32, u32, usize)>,
    type_ids: HashMap<Type, u32>,
    /// The text of the hole lines of the last `holes#k` entry still to
    /// come: parts, dens, plans.
    holes_left: (usize, usize, usize),
    float32: Vec<String>,
    /// The line of each instruction.
    op_lines: Vec<usize>,
}

impl<'t> Reader<'t> {
    fn new(text: &'t str) -> Reader<'t> {
        let mut lines: Vec<&str> = text.split('\n').collect();
        if lines.last() == Some(&"") {
            lines.pop();
        }
        let ir = Program {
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
            path_spans: Vec::new(),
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
            record_types: Vec::new(),
            choices: Vec::new(),
            text_types: Vec::new(),
            cycles: Vec::new(),
            init_entry: 0,
            init_end: 0,
            sites: Vec::new(),
            stmts: Vec::new(),
            blocks: Vec::new(),
            view_proofs: HashMap::new(),
            omitted: Vec::new(),
            loops: Vec::new(),
            widths: crate::floats::Widths::default(),
        };
        let mut r = Reader {
            lines,
            n: 0,
            ir,
            header: Header {
                start: String::new(),
                exit_codes: None,
                files: Vec::new(),
                target: None,
            },
            version_seen: false,
            start_seen: false,
            within: In::Top,
            funcs: Vec::new(),
            calls: Vec::new(),
            record_refs: Vec::new(),
            cycle_members: Vec::new(),
            init_range: None,
            type_ids: HashMap::new(),
            holes_left: (0, 0, 0),
            float32: Vec::new(),
            op_lines: Vec::new(),
        };
        // The lowering's first type is "nothing".
        r.type_id(Type::Void);
        r
    }

    fn type_id(&mut self, t: Type) -> u32 {
        if let Some(&k) = self.type_ids.get(&t) {
            return k;
        }
        let k = self.ir.type_table.len() as u32;
        self.ir.type_table.push(t.clone());
        self.type_ids.insert(t, k);
        k
    }

    fn read_all(&mut self) -> Result<(), Fail> {
        while self.n < self.lines.len() {
            let line = self.lines[self.n];
            let at = self.n + 1;
            self.line(line).map_err(|m| (at, m))?;
            self.n += 1;
        }
        if !self.version_seen {
            return Err((1, "no `ir` line: this is not Lane IR text".into()));
        }
        if !self.start_seen {
            return Err((1, "no `start` line naming the main procedure".into()));
        }
        if self.holes_left != (0, 0, 0) {
            return Err((
                self.lines.len(),
                "the last `holes#` entry is cut short".into(),
            ));
        }
        Ok(())
    }

    fn line(&mut self, line: &str) -> R<()> {
        // The hole lines under a `holes#k` entry.
        if self.holes_left != (0, 0, 0) {
            return self.hole_line(line);
        }
        if line.is_empty() {
            self.within = In::Top;
            return Ok(());
        }
        let mut c = Cur::new(line);
        // A comment: the header's, or a statement's.
        if line.trim_start().starts_with(';') {
            return Ok(());
        }
        if line.starts_with("  ") {
            return self.indented(&mut c);
        }
        let word = c.word()?;
        match word {
            "ir" => {
                let v: u32 = c.number()?;
                c.end()?;
                if v != VERSION {
                    return Err(format!(
                        "this is Lane IR text of version {v}, and this compiler reads version {VERSION}"
                    ));
                }
                self.version_seen = true;
            }
            _ if !self.version_seen => {
                return Err("Lane IR text starts with its `ir` line (`ir 1`)".into())
            }
            "start" => {
                self.header.start = c.name()?;
                c.end()?;
                self.start_seen = true;
            }
            "exit_codes" => {
                let mut codes = Vec::new();
                while !c.done() {
                    codes.push(c.number()?);
                }
                self.header.exit_codes = Some(codes);
            }
            "target" => {
                let name = c.name()?;
                let system = c.word()?;
                let system = crate::native::target::Target::parse(system)
                    .ok_or_else(|| format!("`{system}` is no system Lane builds for"))?;
                c.expect("stack")?;
                let stack = c.number()?;
                c.end()?;
                self.header.target = Some((name, system, stack));
            }
            "file" => {
                let k: usize = c.number()?;
                if k != self.header.files.len() {
                    return Err(format!(
                        "file {k} is out of order: the next is file {}",
                        self.header.files.len()
                    ));
                }
                let path = c.quoted()?;
                c.end()?;
                self.header.files.push(path);
            }
            "float32_unit" => {
                let u = c.name()?;
                c.end()?;
                self.float32.push(u);
            }
            "record" => {
                let name = c.full_name()?;
                let span = c.span()?;
                c.end()?;
                self.ir.record_types.push(RecordType {
                    name: name_of(name, span),
                    fields: Vec::new(),
                    wide: Vec::new(),
                });
                self.within = In::Record;
            }
            "choice" => {
                let name = c.full_name()?;
                let span = c.span()?;
                c.end()?;
                self.ir.choices.push((name_of(name, span), Vec::new()));
                self.within = In::Choice;
            }
            "text_type" => {
                let name = c.full_name()?;
                let span = c.span()?;
                let n = c.number()?;
                c.end()?;
                self.ir.text_types.push((name_of(name, span), n));
            }
            "module-level" => {
                c.expect("values")?;
                c.end()?;
                self.within = In::Globals;
            }
            "initialization" => {
                c.expect("of module-level values")?;
                let (a, b) = range(&mut c)?;
                c.end()?;
                if self.init_range.is_some() || !self.funcs.is_empty() {
                    return Err("the initialization comes once, before the functions".into());
                }
                self.init_range = Some((a, b, self.n + 1));
                if self.ir.code.len() as u32 != a {
                    return Err(format!(
                        "the initialization starts at instruction {a}, and the next instruction is {}",
                        self.ir.code.len()
                    ));
                }
                self.within = In::Code;
            }
            "procedure" | "function" => self.function(&mut c, word == "procedure")?,
            "failures" | "paths" | "views" | "shapes" | "orders" | "layouts" | "cycles"
            | "conversions" | "statements" | "blocks" | "omitted" | "loops" => {
                c.end()?;
                self.within = In::Table(table_name(word));
            }
            "label" | "collection" | "range" | "texts" | "view" => {
                let rest = c.rest().trim();
                let title = match (word, rest) {
                    ("label", "sets") => "label sets",
                    ("collection", "kinds") => "collection kinds",
                    ("range", "checks") => "range checks",
                    ("texts", "with holes") => "texts with holes",
                    ("view", "proofs") => "view proofs",
                    _ => return Err(format!("`{line}` is no section of Lane IR text")),
                };
                self.within = In::Table(title);
            }
            w => return Err(format!("`{w}` starts no line of Lane IR text")),
        }
        Ok(())
    }

    /// A line indented under the section it belongs to.
    fn indented(&mut self, c: &mut Cur) -> R<()> {
        match self.within {
            In::Code => self.instruction(c),
            In::Slots => {
                c.spaces();
                if c.rest().starts_with('L') {
                    let k: usize = {
                        c.eat_here("L");
                        c.number_here()?
                    };
                    let slot = self.slot_line(c, true)?;
                    let f = &mut self.funcs.last_mut().expect("a function").info;
                    if k != f.locals.len() {
                        return Err(format!(
                            "slot L{k} is out of order: the next is L{}",
                            f.locals.len()
                        ));
                    }
                    f.locals.push(slot);
                    Ok(())
                } else {
                    self.within = In::Code;
                    self.instruction(c)
                }
            }
            In::Globals => {
                c.spaces();
                if !c.eat_here("G") {
                    return Err("expected a module-level value (`G0`)".into());
                }
                let k: usize = c.number_here()?;
                if k != self.ir.global_names.len() {
                    return Err(format!(
                        "value G{k} is out of order: the next is G{}",
                        self.ir.global_names.len()
                    ));
                }
                let slot = self.slot_line(c, false)?;
                self.ir.global_names.push(slot);
                Ok(())
            }
            In::Record => {
                c.expect("field")?;
                let name = c.full_name()?;
                let span = c.span()?;
                let mut dims = Vec::new();
                c.spaces();
                while c.eat_here("[") {
                    dims.push(if c.eat_here("?") {
                        None
                    } else {
                        Some(c.number_here()?)
                    });
                    if !c.eat_here("]") {
                        return Err("expected `]`".into());
                    }
                }
                let wide = if c.eat("wide256") {
                    Some(crate::types::Width::MAX)
                } else if c.eat("wide") {
                    Some(crate::types::Width::W128)
                } else {
                    None
                };
                c.end()?;
                let r = self.ir.record_types.last_mut().expect("a record");
                r.fields.push((name_of(name, span), dims));
                r.wide.push(wide);
                Ok(())
            }
            In::Choice => {
                c.expect("member")?;
                let name = c.full_name()?;
                let span = c.span()?;
                c.end()?;
                let ch = self.ir.choices.last_mut().expect("a choice");
                ch.1.push(name_of(name, span));
                Ok(())
            }
            In::Table(t) => self.table_line(t, c),
            In::Top => Err("an indented line belongs to a section, and none is open".into()),
        }
    }

    /// `procedure name  (start)  span  [a..b)  n parameter(s), m slot(s)`,
    /// and its `gives` line.
    fn function(&mut self, c: &mut Cur, is_procedure: bool) -> R<()> {
        if self.init_range.is_none() {
            return Err("the functions come after the initialization".into());
        }
        let full = c.full_name()?;
        let name = full.0.clone();
        c.eat("(start)");
        let span = c.span()?;
        let (entry, end) = range(c)?;
        let params: u8 = c.number()?;
        c.expect("parameter(s),")?;
        let slots: u32 = c.number()?;
        c.expect("slot(s)")?;
        c.end()?;
        if self.ir.code.len() as u32 != entry {
            return Err(format!(
                "`{name}` starts at instruction {entry}, and the next instruction is {}",
                self.ir.code.len()
            ));
        }
        // Its `gives` line.
        self.n += 1;
        let line = self
            .lines
            .get(self.n)
            .ok_or("a function's header is followed by its `gives` line")?;
        let mut g = Cur::new(line);
        g.expect("gives")?;
        let ty = g.ty()?;
        g.expect("body")?;
        let body = g.number()?;
        let mut result = None;
        let mut result_range = None;
        let (mut has_contracts, mut has_ensures) = (false, false);
        let mut strided = Vec::new();
        loop {
            if g.eat("result") {
                let n = g.full_name()?;
                let s = g.span()?;
                result = Some(name_of(n, s));
            } else if g.eat("range") {
                result_range = Some(range_values(&mut g)?);
            } else if g.eat("contracts") {
                has_contracts = true;
            } else if g.eat("ensures") {
                has_ensures = true;
            } else if g.eat("strided") {
                while !g.done() {
                    strided.push(match g.word()? {
                        "0" => false,
                        "1" => true,
                        w => return Err(format!("`strided` lists 0 and 1, not `{w}`")),
                    });
                }
            } else {
                g.end()?;
                break;
            }
        }
        let fname = name_of(full, span);
        self.funcs.push(FuncDraft {
            info: FuncInfo {
                name,
                entry,
                end,
                slots,
                params,
                is_procedure,
                gives: result.is_some(),
                span,
                locals: Vec::new(),
                fname,
                result,
                has_contracts,
                has_ensures,
                body,
                strided,
                ty,
                result_range,
                cycle: None,
            },
            line: self.n,
        });
        self.within = In::Slots;
        Ok(())
    }

    /// A slot's line, after its number (`print::slot_line`).
    fn slot_line(&mut self, c: &mut Cur, role: bool) -> R<SlotInfo> {
        let name = c.full_name()?;
        c.expect(":")?;
        let ty = c.ty()?;
        let mut s = SlotInfo {
            name: name_of(name, Span::default()),
            ty,
            dims: Vec::new(),
            dim_spans: Vec::new(),
            no_value: false,
            konst: None,
            order: None,
            range: None,
        };
        loop {
            if c.eat("range ") {
                s.range = Some(range_values(c)?);
            } else if c.eat("dims ") {
                loop {
                    let w = c.peek_word();
                    if w != "?"
                        && (w.is_empty() || !w.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
                    {
                        break;
                    }
                    let w = c.word()?;
                    s.dims.push(if w == "?" {
                        None
                    } else {
                        Some(w.parse().map_err(|_| format!("`{w}` is no size"))?)
                    });
                }
            } else if c.eat("dim_spans ") {
                while c.peek_word().starts_with(|ch: char| ch.is_ascii_digit()) {
                    s.dim_spans.push(c.span()?);
                }
            } else if c.eat("no_value") {
                s.no_value = true;
            } else if c.eat("const ") {
                s.konst = Some(c.number()?);
            } else if c.eat("sorted ") {
                s.order = Some(order_spec(c)?);
            } else {
                break;
            }
        }
        if role {
            if !(c.eat("(parameter)") || c.eat("(local)")) {
                return Err("expected `(parameter)` or `(local)`".into());
            }
        }
        c.expect("@")?;
        s.name.span = c.span()?;
        c.end()?;
        Ok(s)
    }

    /// An instruction's line (`print::body`).
    fn instruction(&mut self, c: &mut Cur) -> R<()> {
        let at: usize = c.number()?;
        if at != self.ir.code.len() {
            return Err(format!(
                "instruction {at} is out of order: the next is {}",
                self.ir.code.len()
            ));
        }
        let def = format!("%{at}");
        if c.peek_word() == def {
            c.word()?;
            c.expect("=")?;
        }
        let opcode = c.word()?;
        let op = self.op(opcode, c, at)?;
        // The values it takes (`%n`): they follow from the stack code.
        while c.peek_word().starts_with('%') {
            c.word()?;
        }
        let ty = if c.eat(":") { c.ty()? } else { Type::Void };
        // Its template follows from its opcode and types.
        if !c.peek_word().starts_with('[') {
            return Err(format!(
                "expected the template (`[add/i64]`), found `{}`",
                c.peek_word()
            ));
        }
        c.word()?;
        let mut sites = Vec::new();
        while c.eat("{") {
            let code = static_code(c.word()?)?;
            let kind_word = c.word()?;
            let kind = CheckKind::ALL
                .iter()
                .copied()
                .find(|k| k.name() == kind_word)
                .ok_or_else(|| format!("`{kind_word}` is no kind of run-time check"))?;
            let decision = if c.eat("kept}") {
                Decision::Kept
            } else if c.eat("omitted ") {
                let p = c.quoted()?;
                Decision::Omitted(p)
            } else if c.eat("audited ") {
                let p = c.quoted()?;
                Decision::Audited(p)
            } else {
                return Err("a check is `kept`, `omitted \"...\"` or `audited \"...\"`".into());
            };
            if decision != Decision::Kept && !c.eat_here("}") {
                return Err("expected `}` after a check's proof".into());
            }
            sites.push(Site {
                at: at as u32,
                kind,
                code,
                decision,
            });
        }
        c.expect(";")?;
        let span = c.span()?;
        // The note after the span says in words what the tables hold.
        self.ir.code.push(op);
        self.ir.spans.push(span);
        let t = self.type_id(ty);
        self.ir.types.push(t);
        self.ir.sites.extend(sites);
        self.op_lines.push(self.n + 1);
        Ok(())
    }

    /// The operation named `opcode` and what it names.
    fn op(&mut self, opcode: &str, c: &mut Cur, at: usize) -> R<Op> {
        let line = self.n + 1;
        Ok(match opcode {
            "pop" => Op::Pop,
            "is_null" => Op::IsNull(false),
            "is_not_null" => Op::IsNull(true),
            "first" => Op::First,
            "last" => Op::Last,
            "record" => {
                let name = c.name()?;
                self.record_refs.push((at, name, line));
                Op::MakeRecord(0, c.entry("layout")?)
            }
            "fit" => Op::Fit(decl_info(c)?),
            "load_path" => {
                let s = c.slot()?;
                Op::LoadPath(s, c.entry("path")?)
            }
            "path" => Op::PathTop(c.entry("path")?),
            "store_path" => {
                let s = c.slot()?;
                Op::StorePath(s, c.entry("path")?)
            }
            "const" => {
                let v = constant(c)?;
                let k = self.ir.consts.len() as u32;
                self.ir.consts.push(v);
                Op::Const(k)
            }
            "load" => Op::Load(c.slot()?),
            "store" => Op::Store(c.slot()?),
            "set" => Op::Set(c.slot()?),
            "map_load" => Op::MapLoad(c.slot()?),
            "map_store" => Op::MapStore(c.slot()?),
            "declare" => {
                let s = c.slot()?;
                Op::Declare(s, decl_info(c)?)
            }
            "declare_view" => {
                let s = c.slot()?;
                if c.eat("in") {
                    c.expect("place")?;
                    Op::DeclareView(s, None)
                } else {
                    c.expect("copied")?;
                    c.expect("(")?;
                    let n = c.number_here()?;
                    c.expect("elements)")?;
                    Op::DeclareView(s, Some(n))
                }
            }
            "load_index" | "store_index" => {
                let (s, n) = indexed(c)?;
                if opcode == "load_index" {
                    Op::LoadIndex(s, n)
                } else {
                    Op::StoreIndex(s, n)
                }
            }
            "length" | "size" => {
                let size = opcode == "size";
                c.spaces();
                if c.rest().starts_with('L') || c.rest().starts_with('G') {
                    let (s, n) = indexed(c)?;
                    Op::LengthOf(s, n, size)
                } else if !size && c.eat_here("dim") {
                    Op::LengthDim(c.number_here()?)
                } else {
                    Op::LengthTop(size)
                }
            }
            "transpose" => Op::Transpose(c.entry("order")?),
            "div" => {
                let w = c.word()?;
                Op::Binary(BinOp::Div(rounding(w)?))
            }
            "neg" => Op::Negate,
            "not" => Op::Not,
            "and_then" => Op::LogicStart(BinOp::And, c.target()?),
            "or_else" => Op::LogicStart(BinOp::Or, c.target()?),
            "and" => Op::LogicEnd(BinOp::And),
            "or" => Op::LogicEnd(BinOp::Or),
            "jump" => Op::Jump(c.target()?),
            "jump_if_false" => Op::JumpIfFalse(c.target()?),
            "jump_if_true" => Op::JumpIfTrue(c.target()?),
            "list" => Op::MakeList(c.number()?),
            "fill" => Op::MakeFill(c.number()?),
            "fill_like" => Op::FillLike,
            "fit_like" => Op::FitLike,
            "call" => {
                let name = c.name()?;
                let argc = c.number()?;
                let method = c.peek_word() == "method";
                if method {
                    c.word()?;
                }
                self.calls.push((at, name, line));
                Op::Call(0, argc, method)
            }
            "builtin" => {
                let w = c.word()?;
                let b = builtin(w).ok_or_else(|| format!("`{w}` is no built-in"))?;
                Op::CallBuiltin(b, c.number()?)
            }
            "return" => Op::Return,
            "return_value" => Op::ReturnValue,
            "check" => Op::Check(c.entry("failure")?),
            "recursion_enter" => {
                let cycle = c.entry("cycle")?;
                Op::RecursionEnter(cycle, c.entry("failure")?)
            }
            "check_param_length" => {
                let k = c.local()?;
                c.expect("depth")?;
                Op::CheckParamLen(k, c.number()?)
            }
            "fail" => Op::Fail(c.entry("failure")?),
            "fit_text_param" => {
                let k = c.local()?;
                let (n, depth) = text_fit(c)?;
                Op::FitText(k, depth, n)
            }
            "char_as_text" => {
                let k = c.local()?;
                let text = match c.word()? {
                    "text" => true,
                    "characters" => false,
                    w => return Err(format!("expected `text` or `characters`, found `{w}`")),
                };
                Op::CharAsText(k, text)
            }
            "fall_off" => Op::FallOff(c.entry("failure")?),
            "collection" => {
                let spec = c.entry("kind")?;
                Op::MakeCollection(spec, c.number()?)
            }
            "copy_collection" => Op::CopyCollection(c.entry("kind")?),
            "method" | "method_in_place" => {
                c.spaces();
                if opcode == "method" && c.eat_here(".") {
                    let m = method(c)?;
                    Op::MethodTop(m, c.number()?)
                } else {
                    let s = c.slot()?;
                    if !c.eat_here(".") {
                        return Err("expected `.` and a method after the slot".into());
                    }
                    let m = method(c)?;
                    let argc = c.number()?;
                    if opcode == "method" {
                        Op::MethodAt(s, m, argc)
                    } else {
                        Op::MethodInPlace(s, m, argc)
                    }
                }
            }
            "view" => {
                c.spaces();
                let slot = if c.rest().starts_with('L') || c.rest().starts_with('G') {
                    Some(c.slot()?)
                } else {
                    None
                };
                let view = if c.peek_word().starts_with("view#") {
                    Some(c.entry("view")?)
                } else {
                    None
                };
                let shape = c.entry("shape")?;
                match (slot, view) {
                    (Some(s), None) => Op::ViewAt(s, shape),
                    (None, None) => Op::ViewTop(shape),
                    (Some(s), Some(v)) => Op::ViewPath(s, v, shape),
                    (None, Some(v)) => Op::ViewPathTop(v, shape),
                }
            }
            "store_view" => {
                let s = c.slot()?;
                let p = c.entry("path")?;
                Op::ViewStore(s, p, c.entry("shape")?)
            }
            "holes" => Op::Holes(c.entry("holes")?),
            "convert" => Op::Convert(c.entry("conversion")?),
            "product_convert" => Op::ProductConvert(c.entry("conversion")?),
            "range_check" => Op::RangeCheck(c.entry("range")?),
            "counter_reset" => {
                let k = c.local()?;
                Op::CounterReset(k, c.target()?)
            }
            "counter_step" => Op::CounterStep(c.local()?),
            "each_start" => {
                let k = c.local()?;
                let copied = c.peek_word() == "copied";
                if copied {
                    c.word()?;
                }
                Op::EachStart(k, copied)
            }
            "each_test" => {
                let items = c.local()?;
                let counter = bracketed_local(c)?;
                Op::EachTest(items, counter)
            }
            "each_item" => {
                let item = c.local()?;
                c.expect(":=")?;
                let items = c.local()?;
                let counter = bracketed_local(c)?;
                Op::EachItem(items, counter, item)
            }
            "on_value" => Op::OnValue(c.local()?),
            "on_test" => {
                let k = c.local()?;
                let set = c.entry("labels")?;
                Op::OnTest(k, set, c.target()?)
            }
            "probe_statement" => Op::CovStmt(c.number()?),
            "probe_entry" => Op::CovEntry(c.number()?),
            "probe_condition" => Op::CovCond(c.number()?),
            "probe_decision" => Op::CovDecide(c.number()?),
            "probe_for_each" => Op::CovForEach(c.number()?),
            "probe_check" => Op::CovSite(c.number()?),
            "probe_on" => {
                let n = c.number()?;
                let set = c.entry("labels")?;
                Op::CovOn(n, set, c.local()?)
            }
            w => match binary(w) {
                Some(op) => Op::Binary(op),
                None => return Err(format!("`{w}` is no IR opcode")),
            },
        })
    }

    /// A line of a table section.
    fn table_line(&mut self, table: &'static str, c: &mut Cur) -> R<()> {
        match table {
            "failures" => {
                let k = c.entry("failure")?;
                expect_next(k, self.ir.failures.len(), "failure")?;
                let code = static_code(c.word()?)?;
                let message = c.quoted()?;
                let with_call_site = c.eat("call_site");
                c.end()?;
                self.ir.failures.push(Failure {
                    code,
                    message,
                    with_call_site,
                });
            }
            "paths" => {
                let k = c.entry("path")?;
                expect_next(k, self.ir.paths.len(), "path")?;
                let n: usize = c.number()?;
                let (mut steps, mut spans) = (Vec::new(), Vec::new());
                for _ in 0..n {
                    c.spaces();
                    let step = if c.eat_here("[") {
                        let n = c.number_here()?;
                        if !c.eat_here("]") {
                            return Err("expected `]`".into());
                        }
                        PStep::Index(n)
                    } else if c.eat_here(".") {
                        let f = c.ident_here()?;
                        let at = if c.eat_here("@") {
                            Some(c.number_here()?)
                        } else {
                            None
                        };
                        PStep::Field(f, at)
                    } else {
                        return Err("a path's step is `[n]` or `.field`".into());
                    };
                    steps.push(step);
                    spans.push(c.span()?);
                }
                c.end()?;
                self.ir.paths.push(steps);
                self.ir.path_spans.push(spans);
            }
            "views" => {
                let k = c.entry("view")?;
                expect_next(k, self.ir.views.len(), "view")?;
                let p = c.entry("path")?;
                let s = c.span()?;
                c.end()?;
                self.ir.views.push((p, s));
            }
            "shapes" => {
                let k = c.entry("shape")?;
                expect_next(k, self.ir.shapes.len(), "shape")?;
                let n: usize = c.number()?;
                let mut shape = Vec::new();
                for _ in 0..n {
                    shape.push(match c.word()? {
                        "i" => CutKind::Index,
                        "i.." => CutKind::All,
                        "i:n" => CutKind::Count,
                        w => {
                            return Err(format!(
                                "`{w}` is no bracket of a view (`i`, `i..`, `i:n`)"
                            ))
                        }
                    });
                }
                c.end()?;
                self.ir.shapes.push(shape);
            }
            "orders" => {
                let k = c.entry("order")?;
                expect_next(k, self.ir.orders.len(), "order")?;
                let mut o = Vec::new();
                while !c.done() {
                    o.push(c.number()?);
                }
                self.ir.orders.push(o);
            }
            "label sets" => {
                let k = c.entry("labels")?;
                expect_next(k, self.ir.label_sets.len(), "labels")?;
                let n: usize = c.number()?;
                let mut set = Vec::new();
                for _ in 0..n {
                    let w = c.full_name()?;
                    set.push(match w.0.as_str() {
                        "null" => OnLabel::Null(c.span()?),
                        "not_null" => OnLabel::NotNull(c.span()?),
                        _ => {
                            let s = c.span()?;
                            OnLabel::Member(name_of(w, s))
                        }
                    });
                }
                c.end()?;
                self.ir.label_sets.push(set);
            }
            "collection kinds" => {
                let k = c.entry("kind")?;
                expect_next(k, self.ir.specs.len(), "kind")?;
                let kind = match c.word()? {
                    "queue" => CollKind::Queue,
                    "set" => CollKind::Set,
                    "map" => CollKind::Map,
                    w => return Err(format!("`{w}` is no collection (`queue`, `set`, `map`)")),
                };
                let item = fit(c.word()?)?;
                let value = fit(c.word()?)?;
                let order = if c.eat("order") {
                    let n: usize = c.number()?;
                    let mut keys = Vec::new();
                    for _ in 0..n {
                        let field = match c.word()? {
                            "item" => None,
                            w => Some(
                                w.parse()
                                    .map_err(|_| format!("`{w}` is no field position"))?,
                            ),
                        };
                        let descending = match c.word()? {
                            "descending" => true,
                            "ascending" => false,
                            w => return Err(format!("`{w}` is no direction")),
                        };
                        keys.push(SortKey { field, descending });
                    }
                    Some(Rc::from(keys))
                } else {
                    None
                };
                c.end()?;
                self.ir.specs.push(Spec {
                    kind,
                    item,
                    value,
                    order,
                });
            }
            "conversions" => {
                let k = c.entry("conversion")?;
                expect_next(k, self.ir.conversions.len(), "conversion")?;
                let num = c.number()?;
                let add = c.number()?;
                let den = c.number()?;
                let r = rounding(c.word()?)?;
                let from = c.quoted()?;
                let to = c.quoted()?;
                let width = if c.eat("binary32") {
                    Some(crate::floats::Width::B32)
                } else if c.eat("binary64") {
                    Some(crate::floats::Width::B64)
                } else {
                    None
                };
                c.end()?;
                self.ir
                    .conversions
                    .push((num, add, den, r, from, to, width));
            }
            "range checks" => {
                let k = c.entry("range")?;
                expect_next(k, self.ir.ranges.len(), "range")?;
                let low = c.number()?;
                let high = c.number()?;
                let den = c.number()?;
                let dest = c.quoted()?;
                let audit = if c.eat("audited") {
                    Some(c.quoted()?)
                } else {
                    None
                };
                c.end()?;
                self.ir.ranges.push((low, high, dest, audit, den));
            }
            "texts with holes" => {
                let k = c.entry("holes")?;
                expect_next(k, self.ir.holes.len(), "holes")?;
                let cap = if c.eat("exact") {
                    None
                } else {
                    c.expect("capacity")?;
                    Some(c.number()?)
                };
                c.expect("parts")?;
                let parts: usize = c.number()?;
                c.expect("dens")?;
                let dens: usize = c.number()?;
                c.expect("plans")?;
                let plans: usize = c.number()?;
                c.end()?;
                self.ir.holes.push((Vec::new(), cap, Vec::new()));
                self.ir.hole_plans.push(Vec::new());
                self.holes_left = (parts, dens, plans);
            }
            "layouts" => {
                let k = c.entry("layout")?;
                expect_next(k, self.ir.layouts.len(), "layout")?;
                let mut l = Vec::new();
                while !c.done() {
                    l.push(c.number()?);
                }
                self.ir.layouts.push(l);
            }
            "cycles" => {
                let k = c.entry("cycle")?;
                expect_next(k, self.ir.cycles.len(), "cycle")?;
                c.expect("depth")?;
                let depth = c.number()?;
                c.expect("measures")?;
                let measures = c.number()?;
                c.expect("members")?;
                let mut names = Vec::new();
                while !c.done() {
                    names.push(c.name()?);
                }
                self.cycle_members.push((names, self.n + 1));
                self.ir.cycles.push(Cycle {
                    members: Vec::new(),
                    depth,
                    measures,
                });
            }
            "statements" => {
                c.expect("statement")?;
                let (start, end) = range(c)?;
                let span = c.span()?;
                c.spaces();
                let what = c.rest();
                let what = STATEMENTS
                    .iter()
                    .copied()
                    .find(|w| *w == what)
                    .ok_or_else(|| format!("`{what}` is no kind of statement"))?;
                self.ir.stmts.push(StmtMark {
                    start,
                    end,
                    span,
                    what,
                });
            }
            "blocks" => {
                c.expect("block")?;
                let (start, end) = range(c)?;
                let mark = if c.eat("body") {
                    u32::MAX
                } else {
                    c.expect("statement")?;
                    c.number()?
                };
                c.end()?;
                self.ir.blocks.push((start, end, mark));
            }
            "omitted" => {
                c.expect("omitted")?;
                let at = c.number()?;
                let span = c.span()?;
                let what = c.quoted()?;
                let what = OMISSIONS
                    .iter()
                    .copied()
                    .find(|w| *w == what)
                    .ok_or_else(|| format!("`{what}` is nothing the lowering leaves out"))?;
                let reason = c.quoted()?;
                c.end()?;
                self.ir.omitted.push(Omission {
                    at,
                    what,
                    span,
                    reason,
                });
            }
            "loops" => {
                c.expect("loop")?;
                let name = c.full_name()?;
                let span = c.span()?;
                c.expect("restart")?;
                let restart = c.number()?;
                c.expect("top")?;
                let top = c.number()?;
                c.expect("end")?;
                let end = c.number()?;
                let items = if c.eat("items") {
                    Some(c.local()?)
                } else {
                    None
                };
                c.end()?;
                self.ir.loops.push(LoopMark {
                    name: name_of(name, span),
                    restart,
                    top,
                    end,
                    items,
                });
            }
            "view proofs" => {
                c.expect("view_proof")?;
                let span = c.span()?;
                let k: usize = c.number()?;
                let proof = |c: &mut Cur| -> R<Option<String>> {
                    if c.eat("-") {
                        Ok(None)
                    } else {
                        c.quoted().map(Some)
                    }
                };
                let start = proof(c)?;
                let length = proof(c)?;
                c.end()?;
                if self
                    .ir
                    .view_proofs
                    .insert((span, k), (start, length))
                    .is_some()
                {
                    return Err("a view's bracket has its proofs twice".into());
                }
            }
            _ => return Err(format!("no lines belong to `{table}`")),
        }
        Ok(())
    }

    /// A line under a `holes#k` entry: a part, a den, or a plan, in that
    /// order.
    fn hole_line(&mut self, line: &str) -> R<()> {
        let mut c = Cur::new(line);
        let (parts, dens, plans) = &mut self.holes_left;
        let k = self.ir.holes.len() - 1;
        if *parts > 0 {
            *parts -= 1;
            let part = if c.eat("text") {
                Some(c.quoted()?)
            } else {
                c.expect("hole")?;
                None
            };
            c.end()?;
            self.ir.holes[k].0.push(part);
        } else if *dens > 0 {
            *dens -= 1;
            c.expect("den")?;
            let d = c.number()?;
            c.end()?;
            self.ir.holes[k].2.push(d);
        } else {
            *plans -= 1;
            c.expect("plan")?;
            if c.eat("-") {
                c.end()?;
                self.ir.hole_plans[k].push(None);
                return Ok(());
            }
            let name = c.quoted()?;
            c.expect("base")?;
            let base = c.number()?;
            c.expect("places")?;
            let places = if c.eat("-") { None } else { Some(c.number()?) };
            c.expect("rounding")?;
            let rounding = if c.eat("-") {
                None
            } else {
                Some(format_rounding(c.word()?)?)
            };
            let grouped = match c.word()? {
                "grouped" => true,
                "ungrouped" => false,
                w => return Err(format!("expected `grouped` or `ungrouped`, found `{w}`")),
            };
            c.expect("separator")?;
            let separator = c.number()?;
            let sign_always = match c.word()? {
                "sign_always" => true,
                "sign_negative" => false,
                w => {
                    return Err(format!(
                        "expected `sign_always` or `sign_negative`, found `{w}`"
                    ))
                }
            };
            c.expect("width")?;
            let width = c.number()?;
            c.expect("align")?;
            let align = match c.word()? {
                "-" => None,
                "left" => Some(crate::bakery::Align::Left),
                "right" => Some(crate::bakery::Align::Right),
                w => return Err(format!("`{w}` is no alignment")),
            };
            c.expect("digits")?;
            let digits = c.number()?;
            c.expect("convert")?;
            let convert = if c.eat("-") {
                None
            } else {
                Some((c.number()?, c.number()?, c.number()?))
            };
            c.end()?;
            self.ir.hole_plans[k].push(Some(crate::formats::Plan {
                name,
                base,
                places,
                rounding,
                grouped,
                separator,
                sign_always,
                width,
                align,
                digits,
                convert,
            }));
        }
        Ok(())
    }

    /// Resolve what was named, check every reference, and give the
    /// program.
    fn finish(mut self) -> Result<Read, Fail> {
        let last = self.lines.len();
        let Some((init_entry, init_end, init_line)) = self.init_range else {
            return Err((
                last,
                "no `initialization of module-level values` section".into(),
            ));
        };
        self.ir.init_entry = init_entry;
        self.ir.init_end = init_end;
        self.ir.widths = crate::floats::Widths::of_single_units(std::mem::take(&mut self.float32));
        // The functions, and where each one's code ends.
        let mut expected = init_end;
        if init_entry != 0 {
            return Err((
                init_line,
                "the initialization's code starts at instruction 0".into(),
            ));
        }
        for d in &self.funcs {
            if d.info.entry != expected {
                return Err((
                    d.line,
                    format!(
                        "`{}` starts at instruction {}, where the code before it ends at {expected}",
                        d.info.name, d.info.entry
                    ),
                ));
            }
            expected = d.info.end;
        }
        if expected as usize != self.ir.code.len() {
            return Err((
                last,
                format!(
                    "the last function ends at instruction {expected}, and there are {} instructions",
                    self.ir.code.len()
                ),
            ));
        }
        self.ir.funcs = self.funcs.into_iter().map(|d| d.info).collect();
        for (k, f) in self.ir.funcs.iter().enumerate() {
            self.ir.func_index.insert(f.fname.norm.clone(), k as u32);
        }
        let find_func = |name: &str| self.ir.funcs.iter().position(|f| f.name == name);
        for (at, name, line) in std::mem::take(&mut self.calls) {
            let f = find_func(&name).ok_or((line, format!("no function `{name}` to call")))?;
            if let Op::Call(callee, ..) = &mut self.ir.code[at] {
                *callee = f as u32;
            }
        }
        let members = std::mem::take(&mut self.cycle_members);
        for (k, (names, line)) in members.into_iter().enumerate() {
            let mut found = Vec::new();
            for n in &names {
                let f = find_func(n).ok_or((line, format!("no function `{n}` in the cycle")))?;
                found.push(f as u32);
            }
            if found.is_empty() {
                return Err((line, "a cycle has members".into()));
            }
            self.ir.cycles[k].members = found;
        }
        for (k, c) in self.ir.cycles.iter().enumerate() {
            for &m in &c.members {
                self.ir.funcs[m as usize].cycle = Some(k as u32);
            }
        }
        let find_record = |name: &str| {
            self.ir
                .record_types
                .iter()
                .position(|r| r.name.text == name)
        };
        for (at, name, line) in std::mem::take(&mut self.record_refs) {
            let r = find_record(&name).ok_or((line, format!("no record type `{name}`")))?;
            if let Op::MakeRecord(rec, _) = &mut self.ir.code[at] {
                *rec = r as u32;
            }
        }
        self.ir.records = self
            .ir
            .record_types
            .iter()
            .map(|r| {
                Rc::new(RecordInfo {
                    name: r.name.text.clone(),
                    fields: r.fields.iter().map(|(f, _)| f.norm.clone()).collect(),
                    texts: r.fields.iter().map(|(f, _)| f.text.clone()).collect(),
                })
            })
            .collect();
        self.ir.globals = self.ir.global_names.len() as u32;
        let lines = self.op_lines;
        check_refs(&self.ir, &self.header, &lines)?;
        self.ir.validate().map_err(|e| {
            let at: usize = e
                .split(':')
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            (
                lines.get(at).copied().unwrap_or(last),
                format!("the code is not well-formed stack code: {e}"),
            )
        })?;
        Ok(Read {
            program: self.ir,
            header: self.header,
        })
    }
}

/// Every table entry, slot, function and position the program names is
/// there (before `Program::effect` or `validate` index them).
fn check_refs(ir: &Program, header: &Header, lines: &[usize]) -> Result<(), Fail> {
    let last = lines.last().copied().unwrap_or(1);
    let line_of = |at: usize| lines.get(at).copied().unwrap_or(last);
    let within = |what: &str, k: u32, len: usize| -> R<()> {
        if (k as usize) < len {
            Ok(())
        } else {
            Err(format!("`{what}#{k}` isn't there: the IR has {len}"))
        }
    };
    // The function each instruction is in (None: the initialization).
    let mut owner: Vec<Option<usize>> = vec![None; ir.code.len()];
    for (k, f) in ir.funcs.iter().enumerate() {
        for o in &mut owner[f.entry as usize..f.end as usize] {
            *o = Some(k);
        }
        if f.body < f.entry || f.body >= f.end.max(f.entry + 1) {
            return Err((last, format!("`{}`'s body isn't inside it", f.name)));
        }
        if f.locals.len() != f.slots as usize || (f.params as usize) > f.locals.len() {
            return Err((
                last,
                format!(
                    "`{}` has {} slot(s) listed, and says it has {} with {} parameter(s)",
                    f.name,
                    f.locals.len(),
                    f.slots,
                    f.params
                ),
            ));
        }
    }
    for (at, op) in ir.code.iter().enumerate() {
        let f = owner[at].map(|k| &ir.funcs[k]);
        let local = |k: u32| -> R<()> {
            match f {
                Some(f) if k < f.slots => Ok(()),
                Some(f) => Err(format!(
                    "`L{k}` isn't a slot of `{}`, which has {}",
                    f.name, f.slots
                )),
                None => Err(format!("`L{k}`: the initialization has no local slots")),
            }
        };
        let slot = |s: Slot| -> R<()> {
            match s {
                Slot::Local(k) => local(k),
                Slot::Global(k) if (k as usize) < ir.global_names.len() => Ok(()),
                Slot::Global(k) => Err(format!("`G{k}` isn't a module-level value")),
            }
        };
        let indices = |n: u8| -> R<()> {
            if (n as usize) <= super::MAX_INDICES {
                Ok(())
            } else {
                Err(format!("{n} indices are more than {}", super::MAX_INDICES))
            }
        };
        let path = |p: u32| -> R<()> {
            within("path", p, ir.paths.len())?;
            for s in &ir.paths[p as usize] {
                if let PStep::Index(n) = s {
                    indices(*n as u8)?;
                    if *n > super::MAX_INDICES {
                        return Err(format!("a path's step takes {n} indices"));
                    }
                }
            }
            Ok(())
        };
        let r: R<()> = (|| match op {
            Op::Pop
            | Op::IsNull(_)
            | Op::First
            | Op::Last
            | Op::Fit(_)
            | Op::Const(_)
            | Op::LengthTop(_)
            | Op::LengthDim(_)
            | Op::Binary(_)
            | Op::WideBinary(_)
            | Op::Negate
            | Op::WideNegate
            | Op::Not
            | Op::LogicEnd(_)
            | Op::LogicStart(..)
            | Op::Jump(_)
            | Op::JumpIfFalse(_)
            | Op::JumpIfTrue(_)
            | Op::MakeList(_)
            | Op::MakeFill(_)
            | Op::FillLike
            | Op::FitLike
            | Op::CallBuiltin(..)
            | Op::WideBuiltin(..)
            | Op::Return
            | Op::ReturnValue
            | Op::CovStmt(_)
            | Op::CovEntry(_)
            | Op::CovCond(_)
            | Op::CovDecide(_)
            | Op::CovForEach(_)
            | Op::CovSite(_) => Ok(()),
            Op::MakeRecord(r, l) => {
                within("record", *r, ir.record_types.len())?;
                within("layout", *l, ir.layouts.len())?;
                let fields = ir.record_types[*r as usize].fields.len();
                if ir.layouts[*l as usize].iter().any(|&k| k >= fields) {
                    return Err(format!(
                        "`layout#{l}` names a field past the record's {fields}"
                    ));
                }
                Ok(())
            }
            Op::LoadPath(s, p) | Op::StorePath(s, p) => {
                slot(*s)?;
                path(*p)
            }
            Op::PathTop(p) => path(*p),
            Op::Load(s) | Op::Store(s) | Op::Set(s) | Op::MapLoad(s) | Op::MapStore(s) => slot(*s),
            Op::Declare(s, _) | Op::DeclareView(s, _) => slot(*s),
            Op::LoadIndex(s, n) | Op::StoreIndex(s, n) | Op::LengthOf(s, n, _) => {
                slot(*s)?;
                indices(*n)
            }
            Op::Transpose(o) => within("order", *o, ir.orders.len()),
            Op::Call(callee, argc, _) => {
                let c = &ir.funcs[*callee as usize];
                if *argc != c.params {
                    return Err(format!(
                        "`{}` takes {} argument(s), and the call passes {argc}",
                        c.name, c.params
                    ));
                }
                Ok(())
            }
            Op::Check(id) | Op::Fail(id) | Op::FallOff(id) => {
                within("failure", *id, ir.failures.len())
            }
            Op::RecursionEnter(c, n) => {
                within("cycle", *c, ir.cycles.len())?;
                within("failure", n + 2, ir.failures.len())
            }
            Op::CheckParamLen(k, _) | Op::FitText(k, _, _) | Op::CharAsText(k, _) => local(*k),
            Op::MakeCollection(s, _) | Op::CopyCollection(s) => within("kind", *s, ir.specs.len()),
            Op::MethodAt(s, ..) | Op::MethodInPlace(s, ..) => slot(*s),
            Op::MethodTop(..) => Ok(()),
            Op::ViewAt(s, sh) => {
                slot(*s)?;
                within("shape", *sh, ir.shapes.len())
            }
            Op::ViewTop(sh) => within("shape", *sh, ir.shapes.len()),
            Op::ViewPath(s, v, sh) => {
                slot(*s)?;
                within("view", *v, ir.views.len())?;
                path(ir.views[*v as usize].0)?;
                within("shape", *sh, ir.shapes.len())
            }
            Op::ViewPathTop(v, sh) => {
                within("view", *v, ir.views.len())?;
                path(ir.views[*v as usize].0)?;
                within("shape", *sh, ir.shapes.len())
            }
            Op::ViewStore(s, p, sh) => {
                slot(*s)?;
                path(*p)?;
                within("shape", *sh, ir.shapes.len())
            }
            Op::Holes(id) => within("holes", *id, ir.holes.len()),
            Op::Convert(id)
            | Op::WideConvert(id)
            | Op::ProductConvert(id)
            | Op::WideProductConvert(id) => within("conversion", *id, ir.conversions.len()),
            Op::RangeCheck(id) => within("range", *id, ir.ranges.len()),
            Op::CounterReset(k, _) | Op::CounterStep(k) | Op::OnValue(k) => local(*k),
            Op::EachStart(k, _) => local(*k),
            Op::EachTest(a, b) => {
                local(*a)?;
                local(*b)
            }
            Op::EachItem(a, b, c) => {
                local(*a)?;
                local(*b)?;
                local(*c)
            }
            Op::OnTest(k, set, _) | Op::CovOn(_, set, k) => {
                local(*k)?;
                within("labels", *set, ir.label_sets.len())?;
                if ir.label_sets[*set as usize].is_empty() {
                    return Err(format!("`labels#{set}` is empty"));
                }
                Ok(())
            }
        })();
        r.map_err(|m| (line_of(at), m))?;
    }
    for (k, v) in ir.views.iter().enumerate() {
        if v.0 as usize >= ir.paths.len() {
            return Err((
                last,
                format!("`view#{k}` names `path#{}`, which isn't there", v.0),
            ));
        }
    }
    for (k, (parts, _, dens)) in ir.holes.iter().enumerate() {
        let holes = parts.iter().filter(|p| p.is_none()).count();
        if dens.len() != holes || ir.hole_plans[k].len() != holes {
            return Err((
                last,
                format!("`holes#{k}` has {holes} hole(s), and a den and a plan for each"),
            ));
        }
    }
    for c in &ir.cycles {
        if c.measures == 0 {
            return Err((last, "a cycle states at least one measure".into()));
        }
    }
    let len = ir.code.len() as u32;
    let mut last_site = 0;
    for s in &ir.sites {
        if s.at < last_site {
            return Err((last, "the checks are in instruction order".into()));
        }
        last_site = s.at;
    }
    for s in &ir.stmts {
        if s.start > s.end || s.end > len {
            return Err((
                last,
                format!("a statement's [{}..{}) isn't in the code", s.start, s.end),
            ));
        }
    }
    for (start, end, mark) in &ir.blocks {
        if start > end || *end > len || (*mark != u32::MAX && *mark as usize >= ir.stmts.len()) {
            return Err((last, format!("block [{start}..{end}) isn't in the code")));
        }
    }
    for o in &ir.omitted {
        if o.at > len {
            return Err((last, format!("omitted code at {} isn't in the code", o.at)));
        }
    }
    for l in &ir.loops {
        if l.restart > len || l.top > len || l.end > len {
            return Err((last, format!("loop `{}` isn't in the code", l.name.text)));
        }
    }
    // The main procedure, as every engine starts it (R37).
    let start = header.start.to_ascii_lowercase();
    let Some(f) = ir.funcs.iter().find(|f| f.fname.norm == start) else {
        return Err((1, format!("no procedure `{}` to start at", header.start)));
    };
    if !f.is_procedure || f.params != 0 {
        return Err((
            1,
            format!(
                "the main procedure must be `procedure {}(void)`",
                header.start
            ),
        ));
    }
    if f.gives != header.exit_codes.is_some() {
        return Err((
            1,
            format!(
                "`{}` {} a status, and the header {} its exit codes",
                header.start,
                if f.gives { "gives" } else { "gives no" },
                if header.exit_codes.is_some() {
                    "gives"
                } else {
                    "doesn't give"
                }
            ),
        ));
    }
    Ok(())
}

fn expect_next(k: u32, next: usize, what: &str) -> R<()> {
    if k as usize == next {
        Ok(())
    } else {
        Err(format!(
            "`{what}#{k}` is out of order: the next is `{what}#{next}`"
        ))
    }
}

fn table_name(word: &str) -> &'static str {
    match word {
        "failures" => "failures",
        "paths" => "paths",
        "views" => "views",
        "shapes" => "shapes",
        "orders" => "orders",
        "layouts" => "layouts",
        "cycles" => "cycles",
        "conversions" => "conversions",
        "statements" => "statements",
        "blocks" => "blocks",
        "omitted" => "omitted",
        _ => "loops",
    }
}

fn name_of((text, norm): (String, String), span: Span) -> Name {
    Name {
        norm,
        text,
        span,
        id: NodeId::NONE,
    }
}

/// `[a..b)`.
fn range(c: &mut Cur) -> R<(u32, u32)> {
    c.expect("[")?;
    let a = c.number_here()?;
    if !c.eat_here("..") {
        return Err("expected `..` in `[start..end)`".into());
    }
    let b = c.number_here()?;
    if !c.eat_here(")") {
        return Err("expected `)` after `[start..end`".into());
    }
    Ok((a, b))
}

/// `lo..hi`.
fn range_values(c: &mut Cur) -> R<(i128, i128)> {
    c.spaces();
    let lo = c.number_here()?;
    if !c.eat_here("..") {
        return Err("expected `..` in a range".into());
    }
    Ok((lo, c.number_here()?))
}

/// `L3[2]`.
fn indexed(c: &mut Cur) -> R<(Slot, u8)> {
    let s = c.slot()?;
    if !c.eat_here("[") {
        return Err("expected `[n]` after the slot".into());
    }
    let n = c.number_here()?;
    if !c.eat_here("]") {
        return Err("expected `]`".into());
    }
    Ok((s, n))
}

/// `[L4]`, right after a slot.
fn bracketed_local(c: &mut Cur) -> R<u32> {
    if !c.eat_here("[") {
        return Err("expected `[L..]`".into());
    }
    if !c.eat_here("L") {
        return Err("expected a local slot (`L3`)".into());
    }
    let k = c.number_here()?;
    if !c.eat_here("]") {
        return Err("expected `]`".into());
    }
    Ok(k)
}

/// `text5@1`: (characters, array depth).
fn text_fit(c: &mut Cur) -> R<(u32, u8)> {
    c.spaces();
    if !c.eat_here("text") {
        return Err("expected `text<n>@<depth>`".into());
    }
    let n = c.number_here()?;
    if !c.eat_here("@") {
        return Err("expected `@` in `text<n>@<depth>`".into());
    }
    Ok((n, c.number_here()?))
}

/// A declaration's fit (`print::decl_info`).
fn decl_info(c: &mut Cur) -> R<DeclInfo> {
    let mut info = DeclInfo {
        sizes: 0,
        as_text: false,
        bits: None,
        text: None,
    };
    loop {
        let w = c.peek_word();
        if w == "sized" {
            info.sizes = 1;
        } else if let Some(n) = w.strip_prefix("sizes") {
            info.sizes = n
                .parse()
                .map_err(|_| format!("`{w}` is no number of sizes"))?;
        } else if w == "as_text" {
            info.as_text = true;
        } else if let Some(n) = w.strip_prefix("bits") {
            info.bits = Some(n.parse().map_err(|_| format!("`{w}` is no width"))?);
        } else if w.starts_with("text") {
            let (n, depth) = text_fit(c)?;
            info.text = Some((depth, n));
            continue;
        } else {
            return Ok(info);
        }
        c.word()?;
    }
}

/// A constant (`print::constant`).
fn constant(c: &mut Cur) -> R<Value> {
    c.spaces();
    let v = value(c)?;
    if !c.rest().is_empty() && !c.rest().starts_with(' ') {
        return Err(format!("unexpected `{}` after a constant", c.peek_word()));
    }
    Ok(v)
}

fn value(c: &mut Cur) -> R<Value> {
    if c.eat_here("\"") {
        // Text, and its capacity when that is more (`"ab"[8]`, LN-195).
        let text = c.escaped('"')?;
        let bytes = text.chars().map(char_byte).collect::<R<Vec<_>>>()?;
        if c.eat_here("[") {
            let cap: usize = c.number_here()?;
            if !c.eat_here("]") {
                return Err("expected `]` after a text's capacity".into());
            }
            if cap <= bytes.len() {
                return Err(format!(
                    "a capacity of {cap} is no more than the text's characters"
                ));
            }
            return Ok(Value::text(&bytes, cap));
        }
        return Ok(Value::text_of(&bytes));
    }
    if c.eat_here("'") {
        let text = c.escaped('\'')?;
        let mut chars = text.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            return Err("a character in quotes is one character".into());
        };
        return Ok(Value::Char(char_byte(ch)?));
    }
    if c.eat_here("[") {
        let mut items = Vec::new();
        if !c.eat_here("]") {
            loop {
                items.push(value(c)?);
                if c.eat_here("]") {
                    break;
                }
                if !c.eat_here(",") {
                    return Err("expected `,` or `]` in a list".into());
                }
            }
        }
        return Ok(Value::array(items));
    }
    let w = c.take_while(|ch| !matches!(ch, ' ' | ',' | ']'));
    Ok(match w {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "null" => Value::Null,
        w if w.starts_with("0x") => {
            let (digits, width) = match w[2..].strip_suffix("_literal") {
                Some(d) => (d, 0),
                None => {
                    let d = &w[2..];
                    let width = match d.len() {
                        2 => 8,
                        4 => 16,
                        8 => 32,
                        16 => 64,
                        _ => {
                            return Err(format!(
                                "`{w}` is no bit pattern: 2, 4, 8 or 16 hex digits"
                            ))
                        }
                    };
                    (d, width)
                }
            };
            let value =
                u64::from_str_radix(digits, 16).map_err(|_| format!("`{w}` is no bit pattern"))?;
            Value::Bits { value, width }
        }
        w if w.ends_with("f32") => {
            let x: f32 = w[..w.len() - 3]
                .parse()
                .map_err(|_| format!("`{w}` is no binary32 float"))?;
            Value::Float32(x)
        }
        w if w.contains('#') => {
            let (member, index) = w.rsplit_once('#').expect("a #");
            let index = index
                .parse()
                .map_err(|_| format!("`{w}` is no choice member"))?;
            Value::Choice {
                index,
                member: Rc::from(member),
            }
        }
        w if w.contains(['.', 'e']) => {
            let x: f64 = w.parse().map_err(|_| format!("`{w}` is no float"))?;
            if !x.is_finite() {
                return Err(format!("`{w}` is no finite float"));
            }
            Value::Float(x)
        }
        w if w.starts_with('<') => {
            return Err(format!("a constant `{w}` can't be read back"));
        }
        // A whole number beyond 128 bits (LN-1940).
        w if w.ends_with('h') => Value::Huge(std::rc::Rc::new(
            w[..w.len() - 1]
                .parse()
                .map_err(|_| format!("`{w}` is no constant"))?,
        )),
        // A 128-bit whole number (LN-1403).
        w if w.ends_with('w') => Value::Wide(
            w[..w.len() - 1]
                .parse()
                .map_err(|_| format!("`{w}` is no constant"))?,
        ),
        w => Value::Int(w.parse().map_err(|_| format!("`{w}` is no constant"))?),
    })
}

/// A character of Lane text: a byte.
fn char_byte(ch: char) -> R<u8> {
    u8::try_from(u32::from(ch)).map_err(|_| format!("`{ch}` is no character of Lane text"))
}

/// An error code the compiler has (`lane explain`).
fn static_code(w: &str) -> R<&'static str> {
    crate::diag::EXPLANATIONS
        .iter()
        .find(|(c, _, _)| *c == w)
        .map(|(c, _, _)| *c)
        .ok_or_else(|| format!("`{w}` is no error code"))
}

fn rounding(w: &str) -> R<Rounding> {
    Ok(match w {
        "exact" => Rounding::Exact,
        "nearest_even" => Rounding::NearestEven,
        "toward_zero" => Rounding::TowardZero,
        "away_from_zero" => Rounding::AwayFromZero,
        "toward_negative" => Rounding::TowardNegative,
        "toward_positive" => Rounding::TowardPositive,
        w => return Err(format!("`{w}` is no rounding")),
    })
}

fn format_rounding(w: &str) -> R<crate::bakery::Rounding> {
    use crate::bakery::Rounding as F;
    Ok(match w {
        "nearest_even" => F::NearestEven,
        "toward_zero" => F::TowardZero,
        "away_from_zero" => F::AwayFromZero,
        "toward_negative" => F::TowardNegative,
        "toward_positive" => F::TowardPositive,
        w => return Err(format!("`{w}` is no rounding")),
    })
}

fn fit(w: &str) -> R<Fit> {
    if w == "any" {
        return Ok(Fit::Any);
    }
    if let Some(n) = w.strip_prefix("text") {
        return Ok(Fit::Text(
            n.parse().map_err(|_| format!("`{w}` is no fit"))?,
        ));
    }
    if let Some(n) = w.strip_prefix("bits") {
        return Ok(Fit::Bits(
            n.parse().map_err(|_| format!("`{w}` is no fit"))?,
        ));
    }
    Err(format!("`{w}` is no fit (`any`, `text8`, `bits16`)"))
}

fn method(c: &mut Cur) -> R<Method> {
    let w = c.take_while(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    Method::find(w).ok_or_else(|| format!("`{w}` is no method"))
}

/// The binary operator an opcode names (`ir::opcode`), but `div`.
fn binary(w: &str) -> Option<BinOp> {
    Some(match w {
        "add" => BinOp::Add,
        "sub" => BinOp::Sub,
        "mul" => BinOp::Mul,
        "rem" => BinOp::Rem,
        "mod" => BinOp::Mod,
        "eq" => BinOp::Eq,
        "ne" => BinOp::Ne,
        "lt" => BinOp::Lt,
        "le" => BinOp::Le,
        "gt" => BinOp::Gt,
        "ge" => BinOp::Ge,
        "bit_and" => BinOp::And,
        "bit_or" => BinOp::Or,
        "xor" => BinOp::Xor,
        "wrap_add" => BinOp::WrapAdd,
        "wrap_sub" => BinOp::WrapSub,
        "wrap_mul" => BinOp::WrapMul,
        "shl" => BinOp::ShiftLeft,
        "shr" => BinOp::ShiftRight,
        "rotl" => BinOp::RotateLeft,
        "rotr" => BinOp::RotateRight,
        _ => return None,
    })
}

/// The built-in `print::builtin_token` names.
fn builtin(w: &str) -> Option<Builtin> {
    Some(match w {
        "to_float32" => Builtin::ToFloat32,
        "to_whole_exact" => Builtin::ToWhole(Rounding::Exact),
        "round_toward_negative" => Builtin::ToWhole(Rounding::TowardNegative),
        "round_toward_positive" => Builtin::ToWhole(Rounding::TowardPositive),
        "round_toward_zero" => Builtin::ToWhole(Rounding::TowardZero),
        "round_away_from_zero" => Builtin::ToWhole(Rounding::AwayFromZero),
        "round_nearest_even" => Builtin::ToWhole(Rounding::NearestEven),
        "fixed_to_float" => Builtin::FixedToFloat,
        "fixed_to_float32" => Builtin::FixedToFloat32,
        w if w.starts_with("to_fixed_") => {
            Builtin::FloatToFixed(crate::floats::to_fixed_rounding(&format!("#{w}"))?)
        }
        crate::floats::TO_FLOAT32 => return None,
        w => Builtin::from_name(w)?,
    })
}

/// A set's own order (`print::order_spec`).
fn order_spec(c: &mut Cur) -> R<OrderSpec> {
    let span = c.span()?;
    let n: usize = c.number()?;
    let mut keys = Vec::new();
    for _ in 0..n {
        c.expect("[")?;
        let field = if c.eat("-") {
            None
        } else {
            let f = c.full_name()?;
            let s = c.span()?;
            Some(name_of(f, s))
        };
        let descending = match c.word()? {
            "descending" => Some(true),
            "ascending" => Some(false),
            "?" => None,
            w => return Err(format!("`{w}` is no direction")),
        };
        let key_span = c.span()?;
        if !c.eat_here("]") {
            return Err("expected `]` after an order's key".into());
        }
        keys.push(OrderKey {
            field,
            descending,
            span: key_span,
        });
    }
    Ok(OrderSpec { keys, span })
}

/// Everything a program holds, one item a line, with the names' node
/// numbers left out (a program read back has none): two programs with
/// the same fingerprint run and build alike (tests).
#[cfg(test)]
pub(crate) fn fingerprint(ir: &Program) -> Vec<String> {
    fn strip(s: String) -> String {
        let mut out = String::with_capacity(s.len());
        let mut rest = s.as_str();
        while let Some(i) = rest.find("id: NodeId(") {
            out.push_str(&rest[..i]);
            rest = &rest[i + "id: NodeId(".len()..];
            rest = &rest[rest.find(')').map_or(rest.len(), |j| j + 1)..];
        }
        out.push_str(rest);
        out
    }
    let mut lines = Vec::new();
    let mut push = |what: &str, v: String| lines.push(format!("{what} {}", strip(v)));
    for at in 0..ir.code.len() {
        push(
            "op",
            format!(
                "{at} {:?} {:?} {:?}",
                ir.code[at],
                ir.spans[at],
                ir.ty(at as u32)
            ),
        );
    }
    for (k, v) in ir.consts.iter().enumerate() {
        push("const", format!("{k} {v:?}"));
    }
    for (k, v) in ir.failures.iter().enumerate() {
        push("failure", format!("{k} {v:?}"));
    }
    for (k, v) in ir.funcs.iter().enumerate() {
        push("func", format!("{k} {v:?}"));
    }
    let mut index: Vec<_> = ir.func_index.iter().collect();
    index.sort();
    push("func_index", format!("{index:?}"));
    push("records", format!("{:?}", ir.records));
    push("layouts", format!("{:?}", ir.layouts));
    push("paths", format!("{:?} {:?}", ir.paths, ir.path_spans));
    push("views", format!("{:?}", ir.views));
    push("shapes", format!("{:?}", ir.shapes));
    push("orders", format!("{:?}", ir.orders));
    push("labels", format!("{:?}", ir.label_sets));
    push("specs", format!("{:?}", ir.specs));
    push("conversions", format!("{:?}", ir.conversions));
    push("ranges", format!("{:?}", ir.ranges));
    push("holes", format!("{:?} {:?}", ir.holes, ir.hole_plans));
    push("globals", format!("{} {:?}", ir.globals, ir.global_names));
    push("record_types", format!("{:?}", ir.record_types));
    push("choices", format!("{:?}", ir.choices));
    push("text_types", format!("{:?}", ir.text_types));
    push("cycles", format!("{:?}", ir.cycles));
    push("init", format!("{} {}", ir.init_entry, ir.init_end));
    for s in &ir.sites {
        push("site", format!("{s:?}"));
    }
    for s in &ir.stmts {
        push("stmt", format!("{s:?}"));
    }
    push("blocks", format!("{:?}", ir.blocks));
    let mut proofs: Vec<_> = ir
        .view_proofs
        .iter()
        .map(|(k, v)| format!("{k:?} {v:?}"))
        .collect();
    proofs.sort();
    push("view_proofs", format!("{proofs:?}"));
    push("omitted", format!("{:?}", ir.omitted));
    push("loops", format!("{:?}", ir.loops));
    push("widths", format!("{:?}", ir.widths.single_units()));
    lines
}

/// Print `ir`, read it back, and check the program read is `ir`, item
/// for item (tests).
#[cfg(test)]
pub(crate) fn round_trip(ir: &Program, header: &Header) -> Read {
    let text = print_with(ir, header);
    let back = match read(&text) {
        Ok(r) => r,
        Err(d) => {
            let line = text.lines().nth(d.span.line as usize - 1).unwrap_or("");
            panic!(
                "the IR text doesn't read back: {} {}\n  line {}: {line}",
                d.code, d.message, d.span.line
            )
        }
    };
    assert_eq!(back.header, *header);
    let (a, b) = (fingerprint(ir), fingerprint(&back.program));
    if let Some(k) = (0..a.len().max(b.len())).find(|&k| a.get(k) != b.get(k)) {
        panic!(
            "the program read back differs:\n  printed: {:?}\n  read:    {:?}",
            a.get(k),
            b.get(k)
        );
    }
    back
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small program, checked and lowered.
    fn program(src: &str) -> Program {
        let (program, diags) = crate::front_end(src);
        assert!(
            diags
                .iter()
                .all(|d| d.severity != crate::diag::Severity::Error),
            "{diags:?}"
        );
        super::super::lower(&program)
    }

    const SMALL: &str = "procedure main(void) {\n    variable total__count_i range ? := 1__count_i;\n    total__count_i := total__count_i + 1__count_i;\n    write_output(\"{total__count_i}\\n\");\n    return;\n} end main;\n";

    /// Its IR text reads back as itself, and printing it again gives the
    /// same text.
    #[test]
    fn printing_what_was_read_gives_the_same_text() {
        let ir = program(SMALL);
        let header = Header::simple("main.lane", "main");
        let text = print_with(&ir, &header);
        let back = round_trip(&ir, &header);
        assert_eq!(print_with(&back.program, &back.header), text);
        // Line ends written by Windows read as the same text.
        let crlf = text.replace('\n', "\r\n");
        assert!(read(&crlf).is_ok());
    }

    /// Each kind of damage to the text is refused with its own code.
    #[test]
    fn a_damaged_text_is_refused_with_a_code() {
        let ir = program(SMALL);
        let text = print_with(&ir, &Header::simple("main.lane", "main"));
        let code_of = |t: &str| read(t).err().map(|d| d.code);
        // Not IR at all, and a version this compiler doesn't read.
        assert_eq!(code_of("hello\n"), Some("L0270"));
        assert_eq!(
            code_of(&text.replace("\nir 1\n", "\nir 2\n")),
            Some("L0270")
        );
        // An opcode that doesn't exist.
        assert_eq!(
            code_of(&text.replacen(" add ", " frobnicate ", 1)),
            Some("L0270")
        );
        // A failure that isn't in the table.
        let l = text
            .lines()
            .find(|l| l.contains(" builtin "))
            .expect("a built-in call")
            .to_string();
        let bad = l.replacen(" builtin write_output ", " builtin write_outputs ", 1);
        assert_eq!(code_of(&text.replacen(&l, &bad, 1)), Some("L0270"));
        let l = text
            .lines()
            .find(|l| l.contains("holes#0"))
            .expect("a text with holes")
            .to_string();
        let bad = l.replacen("holes#0", "holes#7", 1);
        assert_eq!(code_of(&text.replacen(&l, &bad, 1)), Some("L0271"));
        // A main procedure that isn't there.
        assert_eq!(
            code_of(&text.replacen("start main", "start elsewhere", 1)),
            Some("L0271")
        );
        // Well formed, but not as stage 0 writes it: spaces lost, and a
        // template that isn't the instruction's.
        assert_eq!(
            code_of(&text.replacen("  [add/i64]", " [add/i64]", 1)),
            Some("L0272")
        );
        assert_eq!(
            code_of(&text.replacen("[add/i64]", "[add/f64]", 1)),
            Some("L0272")
        );
    }

    /// Every value a constant can hold reads back as itself.
    #[test]
    fn constants_read_back_exactly() {
        let values = [
            Value::Int(i64::MIN),
            Value::Float(0.1),
            Value::Float(-0.0),
            Value::Float(1e300),
            Value::Float(5e-324),
            Value::Float32(0.1),
            Value::Float32(3.4e38),
            Value::Char(b'\''),
            Value::Char(b'\\'),
            Value::Char(b'\n'),
            Value::Char(0),
            Value::Char(b' '),
            Value::Bool(true),
            Value::Bits {
                value: 0xf,
                width: 0,
            },
            Value::Bits {
                value: 0xf,
                width: 8,
            },
            Value::Bits {
                value: u64::MAX,
                width: 64,
            },
            Value::Null,
            Value::Choice {
                index: 2,
                member: Rc::from("NOT__GATE"),
            },
            Value::array(Vec::new()),
            Value::array(b"a \"b\"\t\\".iter().map(|&b| Value::Char(b)).collect()),
            Value::array(vec![Value::Bits { value: 1, width: 8 }]),
            Value::array(vec![Value::Int(1), Value::Int(-2)]),
            // Text, its capacity, and text in an array (LN-195).
            Value::text_of(b"a \"b\"[8]"),
            Value::text_of(b""),
            Value::text(b"ab", 8),
            Value::text(b"", 4),
            Value::array(vec![Value::text(b"ab", 3), Value::text_of(b"c")]),
        ];
        for v in values {
            let text = super::super::print::constant(&v);
            let mut c = Cur::new(&text);
            let back = constant(&mut c).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(format!("{back:?}"), format!("{v:?}"), "{text}");
            assert!(c.done(), "{text}");
        }
    }

    /// Every static type reads back as itself, arrays of arrays and
    /// collections in arrays too.
    #[test]
    fn types_read_back_exactly() {
        let whole = || Box::new(Type::Whole);
        let set = Type::Collection(Rc::new(Coll {
            kind: CollKind::Set,
            item: Type::Record(Rc::from("wheel_state")),
            value: None,
            order: Some("speed__count_i descending".into()),
            capacity: Some(8),
        }));
        let map = Type::Collection(Rc::new(Coll {
            kind: CollKind::Map,
            item: Type::Array(Box::new(Type::Character), vec![Dim::Fixed(4)]),
            value: Some(Type::Array(whole(), vec![Dim::Fixed(2)])),
            order: None,
            capacity: None,
        }));
        let types = [
            Type::Whole,
            Type::Float32,
            Type::Bits(0),
            Type::Bits(16),
            Type::Unknown,
            Type::Nullable(Box::new(Type::Choice(Rc::from("gate")))),
            Type::Array(Box::new(Type::Character), vec![Dim::Dynamic]),
            Type::Array(
                Box::new(Type::Character),
                vec![Dim::Fixed(3), Dim::Fixed(4)],
            ),
            Type::Array(
                Box::new(Type::Array(Box::new(Type::Character), vec![Dim::Fixed(8)])),
                vec![Dim::Fixed(3)],
            ),
            Type::Array(
                Box::new(Type::Array(whole(), vec![Dim::Fixed(3)])),
                vec![Dim::Fixed(4)],
            ),
            Type::Array(whole(), vec![Dim::Fixed(3), Dim::Dynamic]),
            Type::Nullable(Box::new(Type::Array(whole(), vec![Dim::Fixed(3)]))),
            Type::Array(Box::new(Type::Nullable(whole())), vec![Dim::Fixed(3)]),
            Type::Array(Box::new(set.clone()), vec![Dim::Fixed(2)]),
            Type::Nullable(Box::new(map.clone())),
            set,
            map,
            Type::Connection(
                ConnKind::Channel,
                Box::new(Type::Record(Rc::from("reading"))),
            ),
            Type::Array(Box::new(Type::Unknown), vec![Dim::Fixed(1)]),
            // Text and its capacity, apart from a character array (LN-195).
            Type::Text(Dim::Fixed(8)),
            Type::Text(Dim::Dynamic),
            Type::Nullable(Box::new(Type::Text(Dim::Fixed(16)))),
            Type::Array(Box::new(Type::Text(Dim::Fixed(8))), vec![Dim::Fixed(3)]),
            Type::Array(Box::new(Type::Text(Dim::Dynamic)), vec![Dim::Fixed(2)]),
            Type::Array(
                Box::new(Type::Nullable(Box::new(Type::Text(Dim::Fixed(4))))),
                vec![Dim::Fixed(3)],
            ),
        ];
        for t in types {
            let text = super::super::print::type_text(&t);
            let mut c = Cur::new(&text);
            let back = c.ty().unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(back, t, "{text}");
            assert!(c.done(), "{text}");
        }
    }
}
