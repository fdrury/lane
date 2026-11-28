//! `lane build ... --listing <file>`: the object code traced to its source
//! (certification.md section 4).
//!
//! While compiling, `codegen.rs` gives every instruction a tag (through
//! `Asm::set_tag`): the source line it was generated for, or a piece of
//! compiler-inserted code from the catalogue below (a prologue, a range
//! check, a conversion, a generated or runtime routine), with the source
//! position that caused it. The listing reads the finished executable,
//! cuts its code section at the instruction starts the encoder recorded,
//! decodes each instruction with `disasm.rs` (which shares no code with
//! the encoder), and prints, function by function, each source line
//! followed by its instructions: address, bytes, instruction, class, and
//! catalogue entry. The bytes are the executable's own, so the listing
//! matches it byte for byte; an instruction that can't be decoded or has
//! no tag is reported, never guessed. A summary counts instructions per
//! class and entry, and lists every inserted check kept or omitted, with
//! the reason.
//!
//! The listing is a report: building with or without it writes the same
//! executable (R34). Its own bytes depend only on the program, so the
//! same input gives the same listing.

use super::disasm;
use super::target::Target;
use super::x86::{Assembled, Mark};
use crate::ranges::Report;
use crate::span::Span;

/// What an instruction is attributed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    /// The template of a source operation, on the tag's line.
    Source,
    /// Compiler-inserted code, from the catalogue.
    Inserted(Item),
}

/// A catalogue entry: a named, described piece of inserted code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Item {
    FrameEnter,
    FrameExit,
    /// Before a recursive routine's epilogue: its cycle's state put back.
    RecursionExit,
    CallLineSave,
    CallLineSet,
    ContextCounter,
    SkipNested,
    /// A run-time check, by its diagnostic code (its compare, its jump,
    /// and its failure path).
    Check(&'static str),
    /// A stop decided when compiling: a length or size that can't fit, by
    /// its diagnostic code.
    Stop(&'static str),
    Convert,
    RemMod,
    ShiftAmount,
    MinMax,
    Snapshot,
    CompareRoutine,
    SearchRoutine,
    Runtime,
    IoRuntime,
    Entry,
}

/// One tag: the section (function or group of routines) an instruction
/// belongs to, what it is, and the source position it traces to (line 0:
/// none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    pub section: u32,
    pub what: What,
    pub span: Span,
}

/// A check the back end left out, and why (R100).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Omitted {
    pub what: &'static str,
    pub span: Span,
    pub reason: String,
}

/// What `codegen.rs` records for the listing, alongside the code.
#[derive(Clone, Debug, Default)]
pub struct Trace {
    /// Tag 0 means "no tag" (an error in the listing).
    pub tags: Vec<Tag>,
    pub sections: Vec<String>,
    /// Failure paths: (offset in the code, diagnostic code, position).
    pub stubs: Vec<(usize, &'static str, Span)>,
    pub omitted: Vec<Omitted>,
    /// Statements that stop every time they run, decided when compiling
    /// (`STOP-...`): diagnostic code and position.
    pub stops: Vec<(&'static str, Span)>,
}

/// Hands out tag numbers while compiling: equal tags share a number.
#[derive(Default)]
pub struct Tracer {
    pub trace: Trace,
    ids: std::collections::HashMap<(u32, What, u16, u32, u32), u32>,
}

impl Tracer {
    pub fn new() -> Tracer {
        let mut t = Tracer::default();
        // Tag 0: no tag.
        t.trace.tags.push(Tag {
            section: 0,
            what: What::Source,
            span: Span::default(),
        });
        t
    }

    /// A new section of the listing (a function, a group of routines).
    pub fn section(&mut self, name: String) -> u32 {
        self.trace.sections.push(name);
        (self.trace.sections.len() - 1) as u32
    }

    pub fn id(&mut self, tag: Tag) -> u32 {
        let key = (
            tag.section,
            tag.what,
            tag.span.file,
            tag.span.line,
            tag.span.col,
        );
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let id = self.trace.tags.len() as u32;
        self.trace.tags.push(tag);
        self.ids.insert(key, id);
        id
    }
}

/// Everything needed to write the listing of one build.
pub struct Input {
    pub trace: Trace,
    pub marks: Vec<Mark>,
    pub names: Vec<(usize, String)>,
    pub code_len: usize,
    pub files: Vec<(String, String)>,
    pub target: Target,
}

impl Input {
    pub fn new(
        trace: Trace,
        code: &Assembled,
        files: Vec<(String, String)>,
        target: Target,
    ) -> Input {
        Input {
            trace,
            marks: code.marks.clone(),
            names: code.names.clone(),
            code_len: code.code.len(),
            files,
            target,
        }
    }
}

impl Item {
    /// The class letter (certification.md 4.2).
    pub fn class(self) -> char {
        match self {
            Item::FrameEnter
            | Item::FrameExit
            | Item::RecursionExit
            | Item::CallLineSave
            | Item::CallLineSet
            | Item::ContextCounter
            | Item::SkipNested => 'F',
            Item::Check(_) | Item::Stop(_) => 'C',
            Item::Convert | Item::RemMod | Item::ShiftAmount | Item::MinMax => 'H',
            Item::Snapshot => 'M',
            Item::CompareRoutine | Item::SearchRoutine => 'G',
            Item::Runtime | Item::IoRuntime | Item::Entry => 'R',
        }
    }

    pub fn id(self) -> String {
        match self {
            Item::FrameEnter => "FRAME-ENTER".into(),
            Item::FrameExit => "FRAME-EXIT".into(),
            Item::RecursionExit => "RECURSION-EXIT".into(),
            Item::CallLineSave => "CALL-LINE-SAVE".into(),
            Item::CallLineSet => "CALL-LINE-SET".into(),
            Item::ContextCounter => "CONTEXT-COUNTER".into(),
            Item::SkipNested => "SKIP-NESTED".into(),
            Item::Check(code) => format!("CHK-{}", check_name(code)),
            Item::Stop(code) => format!("STOP-{}", check_name(code)),
            Item::Convert => "CONVERT".into(),
            Item::RemMod => "REM-MOD".into(),
            Item::ShiftAmount => "SHIFT-AMOUNT".into(),
            Item::MinMax => "MIN-MAX-ABS".into(),
            Item::Snapshot => "SNAPSHOT".into(),
            Item::CompareRoutine => "ROUTINE-COMPARE".into(),
            Item::SearchRoutine => "ROUTINE-SEARCH".into(),
            Item::Runtime => "RUNTIME".into(),
            Item::IoRuntime => "RUNTIME-IO".into(),
            Item::Entry => "ENTRY".into(),
        }
    }

    /// What the inserted code does, for the catalogue.
    pub fn description(self) -> String {
        match self {
            Item::FrameEnter => "Function prologue: push rbp; mov rbp, rsp; sub rsp, N. N is the \
                frame (locals and temporaries, rounded to 16) plus the outgoing argument words \
                (at least 32 bytes, the shadow space of runtime calls). Then each of r12 to r15 \
                that holds a local (design notes 13.1a, rule 1) is saved in the frame, and a \
                parameter held in one is loaded into it."
                .into(),
            Item::FrameExit => "Function epilogue at each `return`: the saved r12 to r15 \
                loaded back; mov rsp, rbp; pop rbp; ret. A scalar result is in rax; others are \
                already in the caller's result slot."
                .into(),
            Item::RecursionExit => "Before the epilogue of a recursive routine in a development \
                build (R5, LN-065): one call of its cycle fewer is running, and the measure its \
                entry replaced (kept in its frame) is the cycle's again, for the next recursive \
                call's check (CHK-RECURSION-MEASURE)."
                .into(),
            Item::CallLineSave => "On entry to a function with `requires` or `ensures`: copy \
                the calling line from static memory into the frame, for \"called from line N\" \
                in a contract failure."
                .into(),
            Item::CallLineSet => "Before calling a function with contracts: store the call's \
                line in static memory (read by CALL-LINE-SAVE)."
                .into(),
            Item::ContextCounter => "A context's restart counter (in the frame, or in a \
                register, design notes 13.1a): zeroed on entry, incremented by `restart`. Emitted only for a for-each (it is the item's position) and for a \
                context whose `.restarts()` is read (R77, D7 (b))."
                .into(),
            Item::SkipNested => "A jump over a function compiled in the middle of another (a \
                function is compiled when first called)."
                .into(),
            Item::Check(code) => format!(
                "Run-time check {code} ({}): the compare and the conditional jump that fail it, \
                 and its failure path at the end of the function (load the values the message \
                 needs; lea rcx, failure record; call fail or fail_bounds; int3). The failure \
                 record is the message rendered when compiling, as `lane run` renders it.",
                check_title(code)
            ),
            Item::Stop(code) => format!(
                "A statement that stops the program every time it runs, with {code} ({}): a \
                 length or size known when compiling that can't fit, which `lane run` reports \
                 when it gets there. lea rcx, failure record; call fail; int3. Nothing after \
                 it in its block is compiled.",
                check_title(code)
            ),
            Item::Convert => "Unit conversion (R25, R101): 128-bit multiply by the factor's \
                numerator, the reading's offset added with carry, the high half checked \
                against the denominator (L1009), unsigned divide, then rounding by remainder and \
                sign (down, up, or nearest with ties to even) and the sign put back."
                .into(),
            Item::RemMod => "`rem` and `mod` (R64): a divisor of -1 gives 0 without dividing \
                (the hardware faults on MIN rem -1); `mod` adds the divisor when the remainder's \
                sign differs from it."
                .into(),
            Item::ShiftAmount => "Shift and rotate amounts (R63): a shift by the width or more \
                gives 0; a rotation takes the amount modulo the width. A shift by a literal is \
                one shift by that amount, or 0 (design notes 13.1a, rule 6)."
                .into(),
            Item::MinMax => "`minimum`, `maximum` (a compare and a jump) and `absolute_value` \
                (a negation when negative, checked for overflow)."
                .into(),
            Item::Snapshot => "A copy the source doesn't write: a for-each's copy of an array or \
                collection its body may change, or a copy of a module-level argument passed to \
                a procedure."
                .into(),
            Item::CompareRoutine => "Generated comparison routine for one set item or map key \
                type (R88, R103): rax = -1, 0 or 1; numbers signed, characters, flags, bit \
                patterns and choices unsigned, named text by bytes, records field by field in \
                declaration order, a null field first; a descending key negates."
                .into(),
            Item::SearchRoutine => "Generated binary search for one key type: finds a key's \
                position in a sorted set or map (the slots from head on), or where it would go. \
                Saves and restores r12 to r15, which hold the caller's locals."
                .into(),
            Item::Runtime => "Runtime routine (`runtime.rs`, with the system's part from \
                `windows.rs` or `linux.rs`): buffered output, number formatting, text helpers, \
                `read_file`, `fail` and `fail_bounds`. The name is the routine's."
                .into(),
            Item::IoRuntime => "Runtime routine of the process built-ins (`io_runtime.rs`, \
                design notes 13.10), emitted only when a program uses them."
                .into(),
            Item::Entry => "The process entry point: standard handles (and, on Linux, the \
                program's own stack), module initialization, the entry procedure, flush, exit."
                .into(),
        }
    }
}

fn check_name(code: &str) -> &'static str {
    match code {
        "L0620" => "TEXT-FITS",
        "L1001" => "BOUNDS",
        "L1002" => "DIVIDE",
        "L1008" => "FILE",
        "L1009" => "OVERFLOW",
        "L1011" => "LENGTH",
        "L1013" => "REQUIRES",
        "L1014" => "ENSURES",
        "L1015" => "SHIFT",
        "L1017" => "BITS",
        "L1018" => "FULL",
        "L1019" => "CHARACTER",
        "L1020" => "RANGE",
        "L1040" => "RECURSION-MEASURE",
        "L1041" => "RECURSION-DEPTH",
        "L1110" => "SQUARE-ROOT",
        _ => "OTHER",
    }
}

fn check_title(code: &str) -> &'static str {
    match code {
        "L0620" => "text longer than the array it is declared into",
        "L1001" => "index or view outside the array",
        "L1002" => "division by zero",
        "L1008" => "a file that can't be read",
        "L1009" => "arithmetic overflow",
        "L1011" => "lengths that differ",
        "L1013" => "a precondition",
        "L1014" => "a postcondition",
        "L1015" => "a negative shift",
        "L1017" => "a bit pattern too wide",
        "L1018" => "a full collection",
        "L1019" => "a character code outside 0..127",
        "L1020" => "a whole number outside its declared range",
        "L1040" => "a recursion's measure below 0, or not smaller than its caller's",
        "L1041" => "a recursion deeper than its stated depth",
        "L1110" => "the square root of a float below zero",
        _ => "other",
    }
}

/// Where the code section is in the executable: (file offset, address).
fn code_place(exe: &[u8], target: Target) -> Option<(usize, u64)> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(exe.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(exe.get(at..at + 4)?.try_into().ok()?));
    let u64_at = |at: usize| Some(u64::from_le_bytes(exe.get(at..at + 8)?.try_into().ok()?));
    match target {
        Target::WindowsX64 => {
            let pe = u32_at(0x3C)? as usize;
            let sections = u16_at(pe + 6)? as usize;
            let optional = u16_at(pe + 20)? as usize;
            let image_base = u64_at(pe + 24 + 24)?;
            let table = pe + 24 + optional;
            (0..sections).find_map(|k| {
                let s = table + 40 * k;
                (exe.get(s..s + 8)? == b".text\0\0\0").then_some(())?;
                let rva = u32_at(s + 12)? as u64;
                let raw = u32_at(s + 20)? as usize;
                Some((raw, image_base + rva))
            })
        }
        Target::LinuxX64 => {
            let phoff = u64_at(32)? as usize;
            let phentsize = u16_at(54)? as usize;
            let phnum = u16_at(56)? as usize;
            (0..phnum).find_map(|k| {
                let p = phoff + phentsize * k;
                (u32_at(p)? == 1 && u32_at(p + 4)? & 1 != 0).then_some(())?;
                Some((u64_at(p + 8)? as usize, u64_at(p + 16)?))
            })
        }
    }
}

/// One line of the listing.
struct Entry<'a> {
    offset: usize,
    address: u64,
    bytes: &'a [u8],
    text: String,
    tag: Tag,
    /// The class and catalogue entry, after a jump to a failure path is
    /// counted as its check.
    class: char,
    item: Option<Item>,
    /// Bytes that are not an instruction (data placed in the code), or an
    /// instruction that can't be decoded or has no tag.
    data: bool,
    error: Option<&'static str>,
    /// The runtime or generated routine it is part of.
    routine: Option<&'a str>,
}

/// The listing of a build: `json` picks the format.
pub fn render(
    input: &Input,
    exe: &[u8],
    exe_name: &str,
    ranges: &Report,
    json: bool,
) -> Result<String, String> {
    let (file_offset, base) =
        code_place(exe, input.target).ok_or("the executable has no code section")?;
    let code = exe
        .get(file_offset..file_offset + input.code_len)
        .ok_or("the code section is shorter than the code")?;
    let tr = &input.trace;
    let stub_at = |off: usize| tr.stubs.iter().find(|s| s.0 == off);
    let name_at = |off: usize| {
        input
            .names
            .iter()
            .find(|(o, _)| *o == off)
            .map(|(_, n)| n.as_str())
    };
    let mut entries: Vec<Entry> = Vec::new();
    let mut routine: Option<&str> = None;
    for (k, m) in input.marks.iter().enumerate() {
        let end = input.marks.get(k + 1).map_or(code.len(), |n| n.at);
        let bytes = &code[m.at..end];
        let address = base + m.at as u64;
        let tag = tr.tags.get(m.tag as usize).copied().unwrap_or(Tag {
            section: 0,
            what: What::Source,
            span: Span::default(),
        });
        let decoded = disasm::decode(code, m.at, address).filter(|i| i.len == bytes.len());
        let (mut text, data, mut error) = match &decoded {
            Some(i) => (i.text.clone(), false, None),
            None if m.raw => (
                format!(
                    "db {}",
                    bytes
                        .iter()
                        .map(|b| format!("0x{b:02x}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                true,
                None,
            ),
            None => ("(cannot decode)".to_string(), true, Some("cannot decode")),
        };
        if m.tag == 0 {
            error = Some("no tag");
        }
        let (mut class, mut item) = match tag.what {
            What::Source => ('S', None),
            What::Inserted(i) => (i.class(), Some(i)),
        };
        if let Some(i) = &decoded {
            if let Some(t) = i.branch {
                let off = t.wrapping_sub(base) as usize;
                if let Some(&(_, c, _)) = stub_at(off) {
                    if !i.text.starts_with("call") {
                        // A jump to a failure path is its check.
                        class = 'C';
                        item = Some(Item::Check(c));
                    }
                    text.push_str(&format!(" <fail {c}>"));
                } else if let Some(n) = name_at(off) {
                    text.push_str(&format!(" <{n}>"));
                }
            }
        }
        if let Some(n) = name_at(m.at) {
            routine = Some(n);
        }
        let routine = match tag.what {
            What::Inserted(i) if matches!(i.class(), 'R' | 'G') => routine,
            _ => None,
        };
        entries.push(Entry {
            offset: m.at,
            address,
            bytes,
            text,
            tag,
            class,
            item,
            data,
            error,
            routine,
        });
    }
    let covered = input.marks.first().map_or(0, |m| m.at);
    if covered != 0 {
        return Err("the code doesn't start with an instruction".into());
    }
    let ctx = Ctx {
        input,
        exe,
        exe_name,
        base,
        file_offset,
        code,
        ranges,
    };
    Ok(if json {
        ctx.json(&entries)
    } else {
        ctx.text(&entries)
    })
}

struct Ctx<'a> {
    input: &'a Input,
    exe: &'a [u8],
    exe_name: &'a str,
    base: u64,
    file_offset: usize,
    code: &'a [u8],
    ranges: &'a Report,
}

/// Instructions and bytes, per class and per catalogue entry, in a fixed
/// order.
struct Totals {
    classes: Vec<(char, usize, usize)>,
    items: Vec<(char, String, usize, usize)>,
    errors: usize,
}

const CLASSES: [(char, &str); 7] = [
    ('S', "source templates"),
    ('H', "hidden-branch arithmetic"),
    ('C', "inserted checks"),
    ('M', "data movement"),
    ('F', "frame and glue"),
    ('G', "generated routines"),
    ('R', "runtime routines"),
];

impl Ctx<'_> {
    fn file(&self, span: Span) -> &str {
        self.input
            .files
            .get(span.file as usize)
            .map_or("?", |(f, _)| f.as_str())
    }

    fn line_text(&self, span: Span) -> &str {
        self.input
            .files
            .get(span.file as usize)
            .and_then(|(_, s)| s.lines().nth(span.line.saturating_sub(1) as usize))
            .map_or("", |l| l.trim_end())
    }

    fn section(&self, k: u32) -> &str {
        self.input
            .trace
            .sections
            .get(k as usize)
            .map_or("?", |s| s.as_str())
    }

    fn totals(&self, entries: &[Entry]) -> Totals {
        let mut classes: Vec<(char, usize, usize)> =
            CLASSES.iter().map(|&(c, _)| (c, 0, 0)).collect();
        let mut items: Vec<(char, String, usize, usize)> = Vec::new();
        let mut errors = 0;
        for e in entries {
            if e.error.is_some() {
                errors += 1;
            }
            if let Some(c) = classes.iter_mut().find(|c| c.0 == e.class) {
                c.1 += 1;
                c.2 += e.bytes.len();
            }
            let id = e.item.map_or("SOURCE".to_string(), |i| i.id());
            match items.iter_mut().find(|t| t.1 == id) {
                Some(t) => {
                    t.2 += 1;
                    t.3 += e.bytes.len();
                }
                None => items.push((e.class, id, 1, e.bytes.len())),
            }
        }
        let order = |c: char| CLASSES.iter().position(|&(k, _)| k == c).unwrap_or(9);
        items.sort_by(|a, b| (order(a.0), &a.1).cmp(&(order(b.0), &b.1)));
        Totals {
            classes,
            items,
            errors,
        }
    }

    /// Every catalogue entry used, in class order.
    fn catalogue(&self, entries: &[Entry]) -> Vec<Item> {
        let mut used: Vec<Item> = Vec::new();
        for e in entries {
            if let Some(i) = e.item {
                if !used.contains(&i) {
                    used.push(i);
                }
            }
        }
        let order = |c: char| CLASSES.iter().position(|&(k, _)| k == c).unwrap_or(9);
        used.sort_by_key(|i| (order(i.class()), i.id()));
        used
    }

    /// Kept checks: each failure path and the jumps to it.
    /// Why a kept check couldn't be proven, in plain words (as
    /// `--proven` says it).
    fn kept_why(&self, code: &'static str, span: Span) -> String {
        let u = super::certify::Unproven {
            code,
            span,
            stop: false,
        };
        super::certify::why(&u, self.ranges)
    }

    fn kept(&self, entries: &[Entry]) -> Vec<(&'static str, Span, usize)> {
        let mut kept = Vec::new();
        for &(off, code, span) in &self.input.trace.stubs {
            let target = self.base + off as u64;
            let jumps = entries
                .iter()
                .filter(|e| {
                    e.class == 'C'
                        && !e.data
                        && disasm::decode(self.code, e.offset, e.address).is_some_and(|i| {
                            !i.text.starts_with("call") && i.branch == Some(target)
                        })
                })
                .count();
            kept.push((code, span, jumps));
        }
        kept
    }

    fn text(&self, entries: &[Entry]) -> String {
        let mut out = String::new();
        let t = self.input.target;
        out.push_str(&format!(
            "; lane listing: stage 0 {} native back end, target {}\n",
            env!("CARGO_PKG_VERSION"),
            t.name()
        ));
        out.push_str(&format!(
            "; executable {}: {} bytes; code {} bytes at 0x{:x} (file offset 0x{:x})\n",
            self.exe_name,
            self.exe.len(),
            self.code.len(),
            self.base,
            self.file_offset
        ));
        let files: Vec<&str> = self.input.files.iter().map(|(f, _)| f.as_str()).collect();
        out.push_str(&format!("; sources: {}\n", files.join(", ")));
        out.push_str(
            "; Each instruction: address, bytes, instruction, class, catalogue entry.\n\
             ; Classes: S source template, H hidden-branch arithmetic, C inserted check,\n\
             ; M data movement, F frame and glue, G generated routine, R runtime routine.\n",
        );
        let mut section = u32::MAX;
        let mut line: Option<(u16, u32)> = None;
        let mut routine: Option<&str> = None;
        for e in entries {
            if e.tag.section != section {
                section = e.tag.section;
                line = None;
                routine = None;
                out.push_str(&format!("\n; ==== {} ====\n", self.section(section)));
            }
            if let Some(n) = e.routine {
                if routine != Some(n) {
                    routine = Some(n);
                    out.push_str(&format!(";   -- {n} --\n"));
                }
            }
            let at = (e.tag.span.file, e.tag.span.line);
            if e.tag.span.line != 0 && line != Some(at) {
                line = Some(at);
                out.push_str(&format!(
                    ";   {}:{}  {}\n",
                    self.file(e.tag.span),
                    e.tag.span.line,
                    self.line_text(e.tag.span).trim()
                ));
            }
            let bytes: Vec<String> = e.bytes.iter().map(|b| format!("{b:02x}")).collect();
            let what = match (e.item, e.routine) {
                (Some(i), Some(r)) => format!("{} {r}", i.id()),
                (Some(i), None) => i.id(),
                (None, _) => String::new(),
            };
            let mut row = format!(
                "{:016x}  {:<33} {:<44} {} {}",
                e.address,
                bytes.join(" "),
                e.text,
                e.class,
                what
            );
            if let Some(err) = e.error {
                row.push_str(&format!("  ERROR: {err}"));
            }
            out.push_str(row.trim_end());
            out.push('\n');
        }
        let totals = self.totals(entries);
        out.push_str("\n; ==== catalogue of inserted code used ====\n");
        for i in self.catalogue(entries) {
            out.push_str(&format!("; {} {}\n", i.class(), i.id()));
            for l in wrap(&i.description(), 72) {
                out.push_str(&format!(";     {l}\n"));
            }
        }
        out.push_str("\n; ==== summary ====\n");
        out.push_str(&format!(
            "; {} instructions, {} bytes of code\n",
            entries.len(),
            self.code.len()
        ));
        for (c, n, b) in &totals.classes {
            let name = CLASSES.iter().find(|k| k.0 == *c).map_or("", |k| k.1);
            out.push_str(&format!(
                "; {c} {name:<26} {n:>7} instructions {b:>8} bytes\n"
            ));
        }
        out.push_str(";\n; by catalogue entry:\n");
        for (c, id, n, b) in &totals.items {
            out.push_str(&format!(
                "; {c} {id:<26} {n:>7} instructions {b:>8} bytes\n"
            ));
        }
        let kept = self.kept(entries);
        out.push_str(&format!(
            ";\n; inserted checks kept: {} failure paths\n",
            kept.len()
        ));
        for (code, span, jumps) in &kept {
            out.push_str(&format!(
                ";   kept     {code} {:<15} {}:{}:{}  {jumps} jump(s); why: {}\n",
                Item::Check(code).id(),
                self.file(*span),
                span.line,
                span.col,
                self.kept_why(code, *span)
            ));
        }
        let omitted = &self.input.trace.omitted;
        let range_omitted: Vec<_> = self.ranges.checks.iter().filter(|c| !c.kept).collect();
        out.push_str(&format!(
            "; inserted checks omitted: {} by the back end, {} range checks by `lane ranges`\n",
            omitted.len(),
            range_omitted.len()
        ));
        for o in omitted {
            out.push_str(&format!(
                ";   omitted  {:<22} {}:{}:{}  {}\n",
                o.what,
                self.file(o.span),
                o.span.line,
                o.span.col,
                o.reason
            ));
        }
        for c in &range_omitted {
            out.push_str(&format!(
                ";   omitted  {:<22} {}:{}:{}  `{}` into {} ({}): proved in range, {}\n",
                "L1020 range",
                self.file(c.span),
                c.span.line,
                c.span.col,
                c.value,
                c.dest,
                c.range.show(),
                c.interval.map_or("null".into(), |j| j.show())
            ));
        }
        out.push_str(&format!(
            "; listing errors (undecodable or untagged instructions): {}\n",
            totals.errors
        ));
        out
    }

    fn json(&self, entries: &[Entry]) -> String {
        let mut out = String::from("{\n");
        out.push_str(&format!(
            "  \"toolchain\": {},\n  \"target\": {},\n",
            q(&format!("lane stage 0 {}", env!("CARGO_PKG_VERSION"))),
            q(self.input.target.name())
        ));
        out.push_str(&format!(
            "  \"executable\": {{\"name\": {}, \"bytes\": {}}},\n",
            q(self.exe_name),
            self.exe.len()
        ));
        out.push_str(&format!(
            "  \"code\": {{\"address\": {}, \"file_offset\": {}, \"bytes\": {}}},\n",
            self.base,
            self.file_offset,
            self.code.len()
        ));
        let files: Vec<String> = self.input.files.iter().map(|(f, _)| q(f)).collect();
        out.push_str(&format!("  \"sources\": [{}],\n", files.join(", ")));
        let sections: Vec<String> = self.input.trace.sections.iter().map(|s| q(s)).collect();
        out.push_str(&format!("  \"sections\": [{}],\n", sections.join(", ")));
        out.push_str("  \"instructions\": [\n");
        for (k, e) in entries.iter().enumerate() {
            let bytes: Vec<String> = e.bytes.iter().map(|b| format!("{b:02x}")).collect();
            let span = e.tag.span;
            out.push_str(&format!(
                "    {{\"address\": {}, \"offset\": {}, \"bytes\": {}, \"text\": {}, \"class\": {}, \"item\": {}, \"routine\": {}, \"section\": {}, \"file\": {}, \"line\": {}, \"column\": {}, \"data\": {}, \"error\": {}}}{}\n",
                e.address,
                e.offset,
                q(&bytes.join(" ")),
                q(&e.text),
                q(&e.class.to_string()),
                e.item.map_or("null".into(), |i| q(&i.id())),
                e.routine.map_or("null".into(), q),
                e.tag.section,
                if span.line == 0 { "null".into() } else { q(self.file(span)) },
                span.line,
                span.col,
                e.data,
                e.error.map_or("null".into(), q),
                if k + 1 < entries.len() { "," } else { "" }
            ));
        }
        out.push_str("  ],\n  \"catalogue\": [\n");
        let cat = self.catalogue(entries);
        for (k, i) in cat.iter().enumerate() {
            out.push_str(&format!(
                "    {{\"id\": {}, \"class\": {}, \"description\": {}}}{}\n",
                q(&i.id()),
                q(&i.class().to_string()),
                q(&i.description()),
                if k + 1 < cat.len() { "," } else { "" }
            ));
        }
        let totals = self.totals(entries);
        out.push_str("  ],\n  \"summary\": {\n    \"classes\": [");
        let classes: Vec<String> = totals
            .classes
            .iter()
            .map(|(c, n, b)| {
                format!(
                    "{{\"class\": {}, \"instructions\": {n}, \"bytes\": {b}}}",
                    q(&c.to_string())
                )
            })
            .collect();
        out.push_str(&classes.join(", "));
        out.push_str("],\n    \"items\": [");
        let items: Vec<String> = totals
            .items
            .iter()
            .map(|(c, id, n, b)| {
                format!(
                    "{{\"class\": {}, \"id\": {}, \"instructions\": {n}, \"bytes\": {b}}}",
                    q(&c.to_string()),
                    q(id)
                )
            })
            .collect();
        out.push_str(&items.join(", "));
        out.push_str("],\n    \"checks_kept\": [");
        let kept: Vec<String> = self
            .kept(entries)
            .iter()
            .map(|(code, span, jumps)| {
                format!(
                    "{{\"code\": {}, \"id\": {}, \"file\": {}, \"line\": {}, \"column\": {}, \"jumps\": {jumps}, \"why\": {}}}",
                    q(code),
                    q(&Item::Check(code).id()),
                    q(self.file(*span)),
                    span.line,
                    span.col,
                    q(&self.kept_why(code, *span))
                )
            })
            .collect();
        out.push_str(&kept.join(", "));
        out.push_str("],\n    \"checks_omitted\": [");
        let mut omitted: Vec<String> = self
            .input
            .trace
            .omitted
            .iter()
            .map(|o| {
                format!(
                    "{{\"what\": {}, \"file\": {}, \"line\": {}, \"column\": {}, \"reason\": {}}}",
                    q(o.what),
                    q(self.file(o.span)),
                    o.span.line,
                    o.span.col,
                    q(&o.reason)
                )
            })
            .collect();
        for c in self.ranges.checks.iter().filter(|c| !c.kept) {
            omitted.push(format!(
                "{{\"what\": \"L1020 range\", \"file\": {}, \"line\": {}, \"column\": {}, \"reason\": {}}}",
                q(self.file(c.span)),
                c.span.line,
                c.span.col,
                q(&format!(
                    "`{}` into {} ({}): proved in range, {}",
                    c.value,
                    c.dest,
                    c.range.show(),
                    c.interval.map_or("null".into(), |j| j.show())
                ))
            ));
        }
        out.push_str(&omitted.join(", "));
        out.push_str(&format!(
            "],\n    \"errors\": {}\n  }}\n}}\n",
            totals.errors
        ));
        out
    }
}

/// A JSON string.
fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for w in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + w.len() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(w);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The bytes of every listed instruction, in order, joined: for a correct
/// listing, exactly the code section (tests).
#[cfg(test)]
pub fn listed_bytes(listing_json: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for line in listing_json.lines() {
        let Some(at) = line.find("\"bytes\": \"") else {
            continue;
        };
        let rest = &line[at + 10..];
        let end = rest.find('"').unwrap_or(0);
        for b in rest[..end].split_whitespace() {
            out.push(u8::from_str_radix(b, 16).unwrap());
        }
    }
    out
}
