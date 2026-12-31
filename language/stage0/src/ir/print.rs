//! `lane ir <file> --main <procedure>`: the Lane IR as text, to read and
//! to read back (`read.rs`, `lane run --ir`, `lane build --ir`, LN-1129).
//!
//! The text is complete: it carries everything the VM and native code
//! need, so a program read back from it runs and builds exactly as the
//! program it was printed from. It is also canonical: `read.rs` accepts
//! only the text this module writes for the program it describes, so
//! printing a program read back gives the same text, byte for byte.
//!
//! In order: a header (the format's version, the main procedure, its
//! status's exit codes, the target, the source files, the binary32 float
//! units); the declared types; the module-level values and their
//! initialization; every function, its slots, then its instructions; the
//! side tables the instructions name (`path#3`, `failure#0`, ...); and
//! the statements, blocks, omissions, loops and view proofs.
//!
//! One line per instruction: its number, `%n =` when it gives a value
//! (`%n` is then how later instructions name that value: the stack code
//! read as triples), the operation with its operands, the static type of
//! its value, its template (opcode/machine type, LN-154), what became of
//! each run-time check it carries, its span, and a note saying in words
//! what its table entries hold. Each statement starts with a comment
//! naming it. This is the text a listing checker compares native code
//! against (LN-323).

use std::fmt::Write;

use super::{Builtin, CutKind, Decision, DeclInfo, Header, Op, PStep, Program, Slot, SlotInfo};
use crate::ast::{BinOp, OnLabel, OrderSpec, Rounding};
use crate::collections::Fit;
use crate::span::Span;
use crate::types::{Dim, Type};
use crate::value::Value;

/// The version of the text's form, on its `ir` line.
pub const VERSION: u32 = 1;

/// The whole program for one file and its main procedure, with no status
/// and no target (tests).
#[cfg(test)]
pub fn print(ir: &Program, file: &str, start: &str) -> String {
    print_with(ir, &Header::simple(file, start))
}

/// The whole program, with its header.
pub fn print_with(ir: &Program, header: &Header) -> String {
    let mut out = String::new();
    let file = header.files.first().map_or("", String::as_str);
    let _ = writeln!(out, "; Lane IR of {file}, starting at `{}`", header.start);
    let _ = writeln!(
        out,
        "; %n: the value instruction n gives; [opcode/machine type]: its template"
    );
    let _ = writeln!(out, "ir {VERSION}");
    let _ = writeln!(out, "start {}", name_text(&header.start));
    if let Some(codes) = &header.exit_codes {
        let mut line = String::from("exit_codes");
        for c in codes {
            let _ = write!(line, " {c}");
        }
        let _ = writeln!(out, "{line}");
    }
    if let Some((name, system, stack)) = &header.target {
        let _ = writeln!(
            out,
            "target {} {} stack {stack}",
            name_text(name),
            system.name()
        );
    }
    for (k, f) in header.files.iter().enumerate() {
        let _ = writeln!(out, "file {k} {}", quote(f));
    }
    for u in ir.widths.single_units() {
        let _ = writeln!(out, "float32_unit {}", name_text(u));
    }
    for r in &ir.record_types {
        let _ = writeln!(out, "\nrecord {} {}", name_full(&r.name), span(r.name.span));
        for (k, (f, dims)) in r.fields.iter().enumerate() {
            let dims: String = dims
                .iter()
                .map(|d| d.map_or("[?]".to_string(), |n| format!("[{n}]")))
                .collect();
            let _ = writeln!(
                out,
                "  field {} {}{}{}",
                name_full(f),
                span(f.span),
                if dims.is_empty() {
                    String::new()
                } else {
                    format!(" {dims}")
                },
                // Its whole numbers are 128 bits (LN-1403), or 256
                // (LN-1940).
                match r.wide.get(k).copied().flatten() {
                    Some(w) if w > crate::types::Width::W128 => format!(" wide{w}"),
                    Some(_) => " wide".to_string(),
                    None => String::new(),
                }
            );
        }
    }
    for (c, members) in &ir.choices {
        let _ = writeln!(out, "\nchoice {} {}", name_full(c), span(c.span));
        for m in members {
            let _ = writeln!(out, "  member {} {}", name_full(m), span(m.span));
        }
    }
    if !ir.text_types.is_empty() {
        out.push('\n');
        for (t, n) in &ir.text_types {
            let _ = writeln!(out, "text_type {} {} {n}", name_full(t), span(t.span));
        }
    }
    if !ir.global_names.is_empty() {
        let _ = writeln!(out, "\nmodule-level values");
        for (k, s) in ir.global_names.iter().enumerate() {
            let _ = writeln!(out, "  {}", slot_line(&format!("G{k}"), s, None));
        }
    }
    let _ = writeln!(
        out,
        "\ninitialization of module-level values  [{}..{})",
        ir.init_entry, ir.init_end
    );
    body(ir, &mut out, ir.init_entry, ir.init_end);
    for f in &ir.funcs {
        let kind = if f.is_procedure {
            "procedure"
        } else {
            "function"
        };
        let marker = if f.name.eq_ignore_ascii_case(&header.start) {
            "  (start)"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "\n{kind} {}{marker}  {}  [{}..{})  {} parameter(s), {} slot(s)",
            name_full(&f.fname),
            span(f.span),
            f.entry,
            f.end,
            f.params,
            f.slots
        );
        let mut gives = format!("  gives {}  body {}", type_text(&f.ty), f.body);
        if let Some(r) = &f.result {
            let _ = write!(gives, "  result {} {}", name_full(r), span(r.span));
        }
        if let Some((lo, hi)) = f.result_range {
            let _ = write!(gives, "  range {lo}..{hi}");
        }
        if f.has_contracts {
            gives.push_str("  contracts");
        }
        if f.has_ensures {
            gives.push_str("  ensures");
        }
        if !f.strided.is_empty() {
            let s: Vec<&str> = f
                .strided
                .iter()
                .map(|&b| if b { "1" } else { "0" })
                .collect();
            let _ = write!(gives, "  strided {}", s.join(" "));
        }
        let _ = writeln!(out, "{gives}");
        for (k, s) in f.locals.iter().enumerate() {
            let role = if k < f.params as usize {
                "parameter"
            } else {
                "local"
            };
            let _ = writeln!(out, "  {}", slot_line(&format!("L{k}"), s, Some(role)));
        }
        body(ir, &mut out, f.entry, f.end);
    }
    tables(ir, &mut out);
    out
}

/// A slot's line: its number, name, static type, what its declaration
/// says, its role, and where its name is.
fn slot_line(number: &str, s: &SlotInfo, role: Option<&str>) -> String {
    let mut line = format!("{number:<5} {} : {}", name_full(&s.name), type_text(&s.ty));
    if let Some((lo, hi)) = s.range {
        let _ = write!(line, " range {lo}..{hi}");
    }
    if !s.dims.is_empty() {
        let d: Vec<String> = s
            .dims
            .iter()
            .map(|d| d.map_or("?".to_string(), |n| n.to_string()))
            .collect();
        let _ = write!(line, " dims {}", d.join(" "));
    }
    if !s.dim_spans.is_empty() {
        let d: Vec<String> = s.dim_spans.iter().map(|&s| span(s)).collect();
        let _ = write!(line, " dim_spans {}", d.join(" "));
    }
    if s.no_value {
        line.push_str(" no_value");
    }
    if let Some(k) = s.konst {
        let _ = write!(line, " const {k}");
    }
    if let Some(o) = &s.order {
        let _ = write!(line, " sorted {}", order_spec(o));
    }
    if let Some(role) = role {
        let _ = write!(line, "  ({role})");
    }
    let _ = write!(line, "  @ {}", span(s.name.span));
    line
}

/// A set's own order (R103), every key with its span: `3:5-3:30 [a
/// 3:6-3:7 descending 3:6-3:18]`.
fn order_spec(o: &OrderSpec) -> String {
    let keys: Vec<String> = o
        .keys
        .iter()
        .map(|k| {
            let field = match &k.field {
                Some(f) => format!("{} {}", name_full(f), span(f.span)),
                None => "-".to_string(),
            };
            let dir = match k.descending {
                Some(true) => "descending",
                Some(false) => "ascending",
                None => "?",
            };
            format!("[{field} {dir} {}]", span(k.span))
        })
        .collect();
    format!("{} {}{}", span(o.span), o.keys.len(), {
        let mut s = String::new();
        for k in keys {
            s.push(' ');
            s.push_str(&k);
        }
        s
    })
}

fn body(ir: &Program, out: &mut String, start: u32, end: u32) {
    let operands = ir.operands(start, end);
    let mut stmt = ir.stmts.partition_point(|s| s.start < start);
    let mut site = ir.sites.partition_point(|s| s.at < start);
    for at in start..end {
        while stmt < ir.stmts.len() && ir.stmts[stmt].start == at && ir.stmts[stmt].start < end {
            let s = &ir.stmts[stmt];
            let _ = writeln!(out, "  ; {}:{} {}", s.span.line, s.span.col, s.what);
            stmt += 1;
        }
        let args = &operands[(at - start) as usize];
        let op = &ir.code[at as usize];
        let (_, pushes) = ir.effect(at);
        let def = if pushes {
            format!("%{at} =")
        } else {
            String::new()
        };
        let text = with_refs(op_text(ir, op), args);
        let t = ir.ty(at);
        let ty = if pushes || *t != Type::Void {
            format!(": {}", type_text(t))
        } else {
            String::new()
        };
        let (opcode, mt) = ir.template(at, args);
        let mut checks = String::new();
        while site < ir.sites.len() && ir.sites[site].at == at {
            let s = &ir.sites[site];
            let what = match &s.decision {
                Decision::Kept => "kept".to_string(),
                Decision::Omitted(p) => format!("omitted {}", quote(p)),
                Decision::Audited(p) => format!("audited {}", quote(p)),
            };
            let _ = write!(checks, "  {{{} {} {what}}}", s.code, s.kind.name());
            site += 1;
        }
        let line = format!("{at:>7}  {def:<8} {text:<34} {ty:<22} [{opcode}/{mt}]{checks}",);
        let note = note(ir, op);
        let _ = write!(
            out,
            "{}  ; {}",
            line.trim_end(),
            span(ir.spans[at as usize])
        );
        if !note.is_empty() {
            let _ = write!(out, "  {note}");
        }
        out.push('\n');
    }
}

/// The side tables the instructions name, then what the IR records about
/// statements, blocks, omissions, loops and views.
fn tables(ir: &Program, out: &mut String) {
    let section = |out: &mut String, title: &str, empty: bool| {
        if !empty {
            let _ = writeln!(out, "\n{title}");
        }
    };
    section(out, "failures", ir.failures.is_empty());
    for (k, f) in ir.failures.iter().enumerate() {
        let _ = writeln!(
            out,
            "  failure#{k} {} {}{}",
            f.code,
            quote(&f.message),
            if f.with_call_site { " call_site" } else { "" }
        );
    }
    section(out, "paths", ir.paths.is_empty());
    for (k, p) in ir.paths.iter().enumerate() {
        let spans = ir.path_spans.get(k).map_or(&[][..], Vec::as_slice);
        let _ = write!(out, "  path#{k} {}", p.len());
        for (j, s) in p.iter().enumerate() {
            let step = match s {
                PStep::Index(n) => format!("[{n}]"),
                PStep::Field(f, None) => format!(".{}", name_text(f)),
                PStep::Field(f, Some(at)) => format!(".{}@{at}", name_text(f)),
            };
            let _ = write!(out, " {step}");
            if let Some(&sp) = spans.get(j) {
                let _ = write!(out, " {}", span(sp));
            }
        }
        out.push('\n');
    }
    section(out, "views", ir.views.is_empty());
    for (k, (p, s)) in ir.views.iter().enumerate() {
        let _ = writeln!(out, "  view#{k} path#{p} {}", span(*s));
    }
    section(out, "shapes", ir.shapes.is_empty());
    for (k, s) in ir.shapes.iter().enumerate() {
        let _ = writeln!(out, "  shape#{k} {}", shape_words(s));
    }
    section(out, "orders", ir.orders.is_empty());
    for (k, o) in ir.orders.iter().enumerate() {
        let mut line = format!("  order#{k}");
        for d in o {
            let _ = write!(line, " {d}");
        }
        let _ = writeln!(out, "{line}");
    }
    section(out, "label sets", ir.label_sets.is_empty());
    for (k, set) in ir.label_sets.iter().enumerate() {
        let _ = write!(out, "  labels#{k} {}", set.len());
        for l in set {
            let _ = match l {
                OnLabel::Member(m) => write!(out, " {} {}", name_full(m), span(m.span)),
                OnLabel::Null(s) => write!(out, " null {}", span(*s)),
                OnLabel::NotNull(s) => write!(out, " not_null {}", span(*s)),
            };
        }
        out.push('\n');
    }
    section(out, "collection kinds", ir.specs.is_empty());
    for (k, s) in ir.specs.iter().enumerate() {
        let _ = write!(
            out,
            "  kind#{k} {} {} {}",
            s.kind.word(),
            fit_word(s.item),
            fit_word(s.value)
        );
        if let Some(keys) = &s.order {
            let _ = write!(out, " order {}", keys.len());
            for key in keys.iter() {
                let field = key.field.map_or("item".to_string(), |f| f.to_string());
                let dir = if key.descending {
                    "descending"
                } else {
                    "ascending"
                };
                let _ = write!(out, " {field} {dir}");
            }
        }
        out.push('\n');
    }
    section(out, "conversions", ir.conversions.is_empty());
    for (k, (num, add, den, rounding, from, to, width)) in ir.conversions.iter().enumerate() {
        let _ = write!(
            out,
            "  conversion#{k} {num} {add} {den} {} {} {}",
            rounding_name(*rounding),
            quote(from),
            quote(to)
        );
        if let Some(w) = width {
            let _ = write!(out, " {}", w.text());
        }
        out.push('\n');
    }
    section(out, "range checks", ir.ranges.is_empty());
    for (k, (low, high, dest, audit, den)) in ir.ranges.iter().enumerate() {
        let _ = write!(out, "  range#{k} {low} {high} {den} {}", quote(dest));
        if let Some(p) = audit {
            let _ = write!(out, " audited {}", quote(p));
        }
        out.push('\n');
    }
    section(out, "texts with holes", ir.holes.is_empty());
    for (k, (parts, cap, dens)) in ir.holes.iter().enumerate() {
        let plans = ir.hole_plans.get(k).map_or(&[][..], Vec::as_slice);
        let cap = cap.map_or("exact".to_string(), |n| format!("capacity {n}"));
        let _ = writeln!(
            out,
            "  holes#{k} {cap} parts {} dens {} plans {}",
            parts.len(),
            dens.len(),
            plans.len()
        );
        for p in parts {
            let _ = match p {
                Some(t) => writeln!(out, "    text {}", quote(t)),
                None => writeln!(out, "    hole"),
            };
        }
        for d in dens {
            let _ = writeln!(out, "    den {d}");
        }
        for p in plans {
            match p {
                None => {
                    let _ = writeln!(out, "    plan -");
                }
                Some(p) => {
                    let _ = write!(
                        out,
                        "    plan {} base {} places {} rounding {} {} separator {} {} width {} align {} digits {} convert ",
                        quote(&p.name),
                        p.base,
                        p.places.map_or("-".to_string(), |n| n.to_string()),
                        p.rounding.map_or("-", format_rounding_name),
                        if p.grouped { "grouped" } else { "ungrouped" },
                        p.separator,
                        if p.sign_always { "sign_always" } else { "sign_negative" },
                        p.width,
                        match p.align {
                            None => "-",
                            Some(crate::bakery::Align::Left) => "left",
                            Some(crate::bakery::Align::Right) => "right",
                        },
                        p.digits
                    );
                    let _ = match p.convert {
                        None => writeln!(out, "-"),
                        Some((n, a, d)) => writeln!(out, "{n} {a} {d}"),
                    };
                }
            }
        }
    }
    section(out, "layouts", ir.layouts.is_empty());
    for (k, l) in ir.layouts.iter().enumerate() {
        let mut line = format!("  layout#{k}");
        for d in l {
            let _ = write!(line, " {d}");
        }
        let _ = writeln!(out, "{line}");
    }
    section(out, "cycles", ir.cycles.is_empty());
    for (k, c) in ir.cycles.iter().enumerate() {
        let names: Vec<String> = c
            .members
            .iter()
            .map(|&m| {
                ir.funcs
                    .get(m as usize)
                    .map_or("?".to_string(), |f| name_text(&f.name))
            })
            .collect();
        let _ = writeln!(
            out,
            "  cycle#{k} depth {} measures {} members {}",
            c.depth,
            c.measures,
            names.join(" ")
        );
    }
    section(out, "statements", ir.stmts.is_empty());
    for s in &ir.stmts {
        let _ = writeln!(
            out,
            "  statement [{}..{}) {} {}",
            s.start,
            s.end,
            span(s.span),
            s.what
        );
    }
    section(out, "blocks", ir.blocks.is_empty());
    for (start, end, mark) in &ir.blocks {
        let of = if *mark == u32::MAX {
            "body".to_string()
        } else {
            format!("statement {mark}")
        };
        let _ = writeln!(out, "  block [{start}..{end}) {of}");
    }
    section(out, "omitted", ir.omitted.is_empty());
    for o in &ir.omitted {
        let _ = writeln!(
            out,
            "  omitted {} {} {} {}",
            o.at,
            span(o.span),
            quote(o.what),
            quote(&o.reason)
        );
    }
    section(out, "loops", ir.loops.is_empty());
    for l in &ir.loops {
        let _ = write!(
            out,
            "  loop {} {} restart {} top {} end {}",
            name_full(&l.name),
            span(l.name.span),
            l.restart,
            l.top,
            l.end
        );
        if let Some(items) = l.items {
            let _ = write!(out, " items L{items}");
        }
        out.push('\n');
    }
    let mut proofs: Vec<_> = ir.view_proofs.iter().collect();
    proofs.sort_by_key(|((s, k), _)| (s.file, s.line, s.col, s.end_line, s.end_col, *k));
    section(out, "view proofs", proofs.is_empty());
    for ((s, k), (start, length)) in proofs {
        let show = |p: &Option<String>| p.as_deref().map_or("-".to_string(), quote);
        let _ = writeln!(
            out,
            "  view_proof {} {k} {} {}",
            span(*s),
            show(start),
            show(length)
        );
    }
}

/// A span: `line:col-end_line:end_col`, then `@file` past the first file.
pub(super) fn span(s: Span) -> String {
    let mut t = format!("{}:{}-{}:{}", s.line, s.col, s.end_line, s.end_col);
    if s.file != 0 {
        let _ = write!(t, "@{}", s.file);
    }
    t
}

/// Does `s` print as it is (a name, a unit, a word)? Anything else is
/// quoted.
pub(super) fn is_word(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with(['%', '#', '-', '@', ';', '['])
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'#' | b'.' | b'-'))
}

/// A name as written, quoted if it isn't a plain word (the lowering's own
/// names have spaces: `context_x value`).
pub(super) fn name_text(s: &str) -> String {
    if is_word(s) {
        s.to_string()
    } else {
        quote(s)
    }
}

/// A name as written, then `=` and its lowercased form when that isn't
/// the text's own (a shorthand member, `above` for
/// `above__compare_outcome`).
pub(super) fn name_full(n: &crate::ast::Name) -> String {
    if n.norm == n.text.to_ascii_lowercase() {
        name_text(&n.text)
    } else {
        format!("{}={}", name_text(&n.text), name_text(&n.norm))
    }
}

/// `s` in double quotes, with `\\`, `\"`, `\'`, `\n`, `\t`, `\r`, and
/// `\u{..}` for anything else outside printable ASCII.
pub(super) fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        escape_into(&mut out, c);
    }
    out.push('"');
    out
}

fn escape_into(out: &mut String, c: char) {
    match c {
        '\\' => out.push_str("\\\\"),
        '"' => out.push_str("\\\""),
        '\'' => out.push_str("\\'"),
        '\n' => out.push_str("\\n"),
        '\t' => out.push_str("\\t"),
        '\r' => out.push_str("\\r"),
        ' '..='~' => out.push(c),
        c => {
            let _ = write!(out, "\\u{{{:x}}}", c as u32);
        }
    }
}

fn slot(s: Slot) -> String {
    match s {
        Slot::Local(k) => format!("L{k}"),
        Slot::Global(k) => format!("G{k}"),
    }
}

/// The operation and its references, then the values it takes.
fn with_refs(text: String, args: &[u32]) -> String {
    if args.is_empty() {
        return text;
    }
    let refs: Vec<String> = args.iter().map(|a| format!("%{a}")).collect();
    format!("{text} {}", refs.join(" "))
}

/// A declaration's fit: `sized`, `as_text`, `bits8`, `text5@1`.
fn decl_info(info: &DeclInfo) -> String {
    let mut d = Vec::new();
    match info.sizes {
        0 => {}
        1 => d.push("sized".to_string()),
        n => d.push(format!("sizes{n}")),
    }
    if info.as_text {
        d.push("as_text".into());
    }
    if let Some(w) = info.bits {
        d.push(format!("bits{w}"));
    }
    if let Some((depth, n)) = info.text {
        d.push(format!("text{n}@{depth}"));
    }
    d.join(" ")
}

/// A constant, as the IR text reads it back (`read.rs`).
pub(super) fn constant(v: &Value) -> String {
    match v {
        Value::Int(i) => i.to_string(),
        // A 128-bit whole number (LN-1403).
        Value::Wide(i) => format!("{i}w"),
        // One beyond 128 bits (LN-1940).
        Value::Huge(h) => format!("{h}h"),
        // The shortest decimal that reads back as the same float.
        Value::Float(x) => format!("{x:?}"),
        Value::Float32(x) => format!("{x:?}f32"),
        Value::Char(c) => {
            let mut s = String::from("'");
            escape_into(&mut s, *c as char);
            s.push('\'');
            s
        }
        Value::Bool(b) => b.to_string(),
        Value::Bits { value, width: 0 } => format!("0x{value:x}_literal"),
        Value::Bits { value, width } => {
            let digits = (*width as usize) / 4;
            format!("0x{value:0digits$x}")
        }
        // Text in quotes, with its capacity when that is more than its
        // characters: `"ab"`, `"ab"[8]`, `""[4]` (LN-195). A character
        // array is a list, `['a','b']`.
        Value::Array(items) if items.is_text() => {
            let text: String = items
                .iter()
                .map(|v| match v {
                    Value::Char(c) => *c as char,
                    _ => ' ',
                })
                .collect();
            let mut s = quote(&text);
            if items.capacity() != items.len() {
                let _ = write!(s, "[{}]", items.capacity());
            }
            s
        }
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(constant).collect();
            format!("[{}]", items.join(","))
        }
        Value::Null => "null".into(),
        Value::Choice { index, member } => format!("{member}#{index}"),
        // The lowering makes neither (`read.rs` refuses them).
        Value::Record(_) => "<record>".into(),
        Value::Collection(_) => "<collection>".into(),
    }
}

/// The operation with what it names, as `read.rs` reads it: slots, table
/// entries (`path#3`), counts, jump targets.
fn op_text(ir: &Program, op: &Op) -> String {
    let name = super::opcode(op);
    let imm = match op {
        Op::Pop
        | Op::IsNull(_)
        | Op::First
        | Op::Last
        | Op::LengthTop(_)
        | Op::Negate
        | Op::WideNegate
        | Op::Not
        | Op::LogicEnd(_)
        | Op::FillLike
        | Op::FitLike
        | Op::Return
        | Op::ReturnValue => String::new(),
        Op::MakeRecord(r, l) => {
            let rec = ir
                .record_types
                .get(*r as usize)
                .map_or("?".to_string(), |t| name_text(&t.name.text));
            format!("{rec} layout#{l}")
        }
        Op::Fit(info) => decl_info(info),
        Op::LoadPath(s, p) | Op::StorePath(s, p) => format!("{} path#{p}", slot(*s)),
        Op::PathTop(p) => format!("path#{p}"),
        Op::Const(k) => ir.consts.get(*k as usize).map_or("?".into(), constant),
        Op::Load(s) | Op::Store(s) | Op::Set(s) | Op::MapLoad(s) | Op::MapStore(s) => slot(*s),
        Op::Declare(s, info) => {
            let d = decl_info(info);
            if d.is_empty() {
                slot(*s)
            } else {
                format!("{} {d}", slot(*s))
            }
        }
        // A constant holding a view (LN-1103): read in place, or copied
        // into storage of the viewed array's capacity.
        Op::DeclareView(s, copy) => match copy {
            Some(n) => format!("{} copied ({n} elements)", slot(*s)),
            None => format!("{} in place", slot(*s)),
        },
        Op::LoadIndex(s, n) | Op::StoreIndex(s, n) | Op::LengthOf(s, n, _) => {
            format!("{}[{n}]", slot(*s))
        }
        Op::LengthDim(k) => format!("dim{k}"),
        Op::Transpose(o) => format!("order#{o}"),
        Op::Binary(BinOp::Div(r)) | Op::WideBinary(BinOp::Div(r)) => rounding_name(*r).to_string(),
        Op::Binary(_) | Op::WideBinary(_) => String::new(),
        Op::LogicStart(_, t) | Op::Jump(t) | Op::JumpIfFalse(t) | Op::JumpIfTrue(t) => {
            format!("-> {t}")
        }
        Op::MakeList(n) => n.to_string(),
        Op::MakeFill(n) => n.to_string(),
        Op::Call(f, argc, method) => {
            let callee = ir
                .funcs
                .get(*f as usize)
                .map_or("?".to_string(), |f| name_text(&f.name));
            format!("{callee} {argc}{}", if *method { " method" } else { "" })
        }
        Op::CallBuiltin(b, argc) | Op::WideBuiltin(b, argc) => {
            format!("{} {argc}", builtin_token(*b))
        }
        Op::Check(id) | Op::Fail(id) | Op::FallOff(id) => format!("failure#{id}"),
        Op::RecursionEnter(c, n) => format!("cycle#{c} failure#{n}"),
        Op::CheckParamLen(k, depth) => format!("L{k} depth {depth}"),
        Op::FitText(k, depth, n) => format!("L{k} text{n}@{depth}"),
        Op::CharAsText(k, text) => {
            format!("L{k} {}", if *text { "text" } else { "characters" })
        }
        Op::MakeCollection(spec, n) => format!("kind#{spec} {n}"),
        Op::CopyCollection(spec) => format!("kind#{spec}"),
        Op::MethodAt(s, m, argc) | Op::MethodInPlace(s, m, argc) => {
            format!("{}.{} {argc}", slot(*s), m.name())
        }
        Op::MethodTop(m, argc) => format!(".{} {argc}", m.name()),
        Op::ViewAt(s, sh) => format!("{} shape#{sh}", slot(*s)),
        Op::ViewTop(sh) => format!("shape#{sh}"),
        Op::ViewPath(s, v, sh) => format!("{} view#{v} shape#{sh}", slot(*s)),
        Op::ViewPathTop(v, sh) => format!("view#{v} shape#{sh}"),
        Op::ViewStore(s, p, sh) => format!("{} path#{p} shape#{sh}", slot(*s)),
        Op::Holes(id) => format!("holes#{id}"),
        Op::Convert(id)
        | Op::WideConvert(id)
        | Op::ProductConvert(id)
        | Op::WideProductConvert(id) => {
            format!("conversion#{id}")
        }
        Op::RangeCheck(id) => format!("range#{id}"),
        Op::CounterReset(c, t) => format!("L{c} -> {t}"),
        Op::CounterStep(c) | Op::OnValue(c) => format!("L{c}"),
        Op::EachStart(items, copy) => format!("L{items}{}", if *copy { " copied" } else { "" }),
        Op::EachTest(items, c) => format!("L{items}[L{c}]"),
        Op::EachItem(items, c, item) => format!("L{item} := L{items}[L{c}]"),
        Op::OnTest(s, set, t) => format!("L{s} labels#{set} -> {t}"),
        Op::CovStmt(n)
        | Op::CovEntry(n)
        | Op::CovCond(n)
        | Op::CovDecide(n)
        | Op::CovForEach(n)
        | Op::CovSite(n) => n.to_string(),
        Op::CovOn(n, set, s) => format!("{n} labels#{set} L{s}"),
    };
    if imm.is_empty() {
        name.to_string()
    } else {
        format!("{name} {imm}")
    }
}

/// What an instruction's table entries hold, in words (after its span;
/// `read.rs` reads none of it).
fn note(ir: &Program, op: &Op) -> String {
    let path = |p: u32| -> String {
        ir.paths.get(p as usize).map_or(String::new(), |steps| {
            steps
                .iter()
                .map(|s| match s {
                    PStep::Index(n) => format!("[{n}]"),
                    PStep::Field(f, _) => format!(".{f}"),
                })
                .collect()
        })
    };
    let shape = |s: u32| -> String {
        ir.shapes.get(s as usize).map_or(String::new(), |parts| {
            let parts: Vec<&str> = parts
                .iter()
                .map(|k| match k {
                    CutKind::Index => "i",
                    CutKind::All => "i..",
                    CutKind::Count => "i:n",
                })
                .collect();
            format!("[{}]", parts.join(", "))
        })
    };
    let label = |l: &OnLabel| match l {
        OnLabel::Member(m) => m.text.clone(),
        OnLabel::Null(_) => "null".into(),
        OnLabel::NotNull(_) => "not null".into(),
    };
    let labels = |set: u32| -> String {
        ir.label_sets.get(set as usize).map_or(String::new(), |ls| {
            ls.iter().map(label).collect::<Vec<_>>().join("|")
        })
    };
    match op {
        Op::MakeRecord(r, l) => {
            let (Some(rec), Some(layout)) = (
                ir.record_types.get(*r as usize),
                ir.layouts.get(*l as usize),
            ) else {
                return String::new();
            };
            let fields: Vec<&str> = layout
                .iter()
                .map(|&k| rec.fields.get(k).map_or("?", |f| f.0.text.as_str()))
                .collect();
            format!("{{{}}}", fields.join(", "))
        }
        Op::LoadPath(s, p) | Op::StorePath(s, p) => format!("{}{}", slot(*s), path(*p)),
        Op::PathTop(p) => path(*p),
        Op::Transpose(o) => ir.orders.get(*o as usize).map_or(String::new(), |o| {
            let d: Vec<String> = o.iter().map(u8::to_string).collect();
            format!("dimensions {}", d.join(" "))
        }),
        Op::Check(id) | Op::Fail(id) | Op::FallOff(id) => {
            ir.failures.get(*id as usize).map_or(String::new(), |f| {
                format!("{} {}", f.code, quote(&f.message))
            })
        }
        Op::RecursionEnter(cycle, _) => ir.cycles.get(*cycle as usize).map_or(String::new(), |c| {
            let names: Vec<&str> = c
                .members
                .iter()
                .map(|&m| ir.funcs.get(m as usize).map_or("?", |f| f.name.as_str()))
                .collect();
            format!("cycle {} depth <= {}", names.join(" "), c.depth)
        }),
        Op::MakeCollection(spec, _) | Op::CopyCollection(spec) => ir
            .specs
            .get(*spec as usize)
            .map_or(String::new(), |s| s.kind.word().to_string()),
        Op::ViewAt(s, sh) => format!("{}{}", slot(*s), shape(*sh)),
        Op::ViewTop(sh) => shape(*sh),
        Op::ViewPath(s, v, sh) => {
            let p = ir
                .views
                .get(*v as usize)
                .map_or(String::new(), |v| path(v.0));
            format!("{}{p}{}", slot(*s), shape(*sh))
        }
        Op::ViewPathTop(v, sh) => {
            let p = ir
                .views
                .get(*v as usize)
                .map_or(String::new(), |v| path(v.0));
            format!("{p}{}", shape(*sh))
        }
        Op::ViewStore(s, p, sh) => format!("{}{}{}", slot(*s), path(*p), shape(*sh)),
        Op::Holes(id) => {
            let Some((parts, _, _)) = ir.holes.get(*id as usize) else {
                return String::new();
            };
            let mut plans = ir.hole_plans.get(*id as usize).into_iter().flatten();
            let text: String = parts
                .iter()
                .map(|p| match p {
                    Some(t) => t.clone(),
                    None => match plans.next() {
                        Some(Some(plan)) => format!("{{:{}}}", plan.name),
                        _ => "{}".into(),
                    },
                })
                .collect();
            quote(&text)
        }
        Op::Convert(id) | Op::ProductConvert(id) => ir.conversions.get(*id as usize).map_or(
            String::new(),
            |(num, add, den, rounding, from, to, width)| {
                let width = width.map_or(String::new(), |w| format!(" to {}", w.text()));
                format!(
                    "{from}->{to} *{num}+{add}/{den} {}{width}",
                    rounding_name(*rounding)
                )
            },
        ),
        Op::RangeCheck(id) => ir
            .ranges
            .get(*id as usize)
            .map_or(String::new(), |(low, high, dest, _, _)| {
                format!("{low}..{high} {dest}")
            }),
        Op::OnTest(_, set, _) | Op::CovOn(_, set, _) => labels(*set),
        _ => String::new(),
    }
}

/// A built-in as the IR text names it: its name as written, except where
/// it is never written (`to_float32`, the rounding methods of a float).
pub(super) fn builtin_token(b: Builtin) -> String {
    match b {
        Builtin::ToFloat32 => "to_float32".into(),
        Builtin::ToWhole(Rounding::Exact) => "to_whole_exact".into(),
        Builtin::ToWhole(r) => r.method().into(),
        // LN-923: one word each.
        Builtin::FixedToFloat => "fixed_to_float".into(),
        Builtin::FixedToFloat32 => "fixed_to_float32".into(),
        Builtin::FloatToFixed(r) => crate::floats::to_fixed_name(r)
            .trim_start_matches('#')
            .into(),
        Builtin::ReadFile
        | Builtin::FileLength
        | Builtin::CharacterCode
        | Builtin::CharacterFromCode
        | Builtin::Minimum
        | Builtin::Maximum
        | Builtin::ToBits(_)
        | Builtin::ToCount
        | Builtin::ToByte
        | Builtin::AbsoluteValue
        | Builtin::ToFloat
        | Builtin::SquareRoot
        | Builtin::Compare
        | Builtin::Process(_)
        | Builtin::Task(_) => builtin_name(b),
    }
}

/// A built-in's name, as written.
pub fn builtin_name(b: super::Builtin) -> String {
    use super::Builtin as B;
    match b {
        B::ReadFile => "read_file".into(),
        B::FileLength => "file_length".into(),
        B::CharacterCode => "character_code".into(),
        B::CharacterFromCode => "character_from_code".into(),
        B::Minimum => "minimum".into(),
        B::Maximum => "maximum".into(),
        B::ToBits(w) => format!("to_bits{w}"),
        B::ToCount => "to_count".into(),
        B::ToByte => "to_byte".into(),
        B::AbsoluteValue => "absolute_value".into(),
        B::ToFloat => "to_float".into(),
        B::ToFloat32 => "to_float (binary32)".into(),
        B::FixedToFloat => "fixed_to_float".into(),
        B::FixedToFloat32 => "fixed_to_float (binary32)".into(),
        B::FloatToFixed(r) => format!("to_fixed {}", r.method()),
        B::SquareRoot => "square_root".into(),
        B::Compare => "compare".into(),
        B::ToWhole(r) => r.method().into(),
        B::Process(k) => crate::process::NAMES[k as usize].into(),
        B::Task(k) => crate::builtins::TASK_BUILTINS[k as usize].into(),
    }
}

/// A rounding (R25, R104), as the IR text names it.
pub(super) fn rounding_name(r: Rounding) -> &'static str {
    match r {
        Rounding::Exact => "exact",
        Rounding::NearestEven => "nearest_even",
        Rounding::TowardZero => "toward_zero",
        Rounding::AwayFromZero => "away_from_zero",
        Rounding::TowardNegative => "toward_negative",
        Rounding::TowardPositive => "toward_positive",
    }
}

/// A format's rounding (LN-484).
pub(super) fn format_rounding_name(r: crate::bakery::Rounding) -> &'static str {
    use crate::bakery::Rounding as R;
    match r {
        R::NearestEven => "nearest_even",
        R::TowardZero => "toward_zero",
        R::AwayFromZero => "away_from_zero",
        R::TowardNegative => "toward_negative",
        R::TowardPositive => "toward_positive",
    }
}

/// How a collection fits what it stores.
pub(super) fn fit_word(f: Fit) -> String {
    match f {
        Fit::Any => "any".into(),
        Fit::Text(n) => format!("text{n}"),
        Fit::Bits(w) => format!("bits{w}"),
    }
}

/// A view's brackets: `i` an index, `i..` to the end, `i:n` a length.
fn shape_words(s: &[CutKind]) -> String {
    let parts: Vec<&str> = s
        .iter()
        .map(|k| match k {
            CutKind::Index => "i",
            CutKind::All => "i..",
            CutKind::Count => "i:n",
        })
        .collect();
    format!("{} {}", s.len(), parts.join(" "))
        .trim_end()
        .to_string()
}

/// A static type, as the design notes write it (4.8): `whole`, `text[80]`,
/// `record wheel_state?`, `map[16] of whole to flag`. A collection or a
/// connection inside an array or a nullable is in parentheses, and so is
/// an array of arrays (other than text), so every type reads back as
/// itself (`read.rs`).
pub fn type_text(t: &Type) -> String {
    match t {
        Type::Whole => "whole".into(),
        Type::Wide(w) => format!("whole{w}"),
        Type::Float => "float".into(),
        Type::Float32 => "binary32 float".into(),
        Type::Character => "character".into(),
        Type::Flag => "flag".into(),
        Type::Bits(0) => "bits literal".into(),
        Type::Bits(w) => format!("bits{w}"),
        Type::Byte => "byte".into(),
        Type::Choice(c) => format!("choice {}", name_text(c)),
        Type::Record(r) => format!("record {}", name_text(r)),
        Type::Nullable(t) => format!("{}?", inner(t)),
        Type::Array(e, dims) => {
            let d: String = dims
                .iter()
                .map(|d| match d {
                    Dim::Fixed(n) => format!("[{n}]"),
                    Dim::Dynamic => "[]".to_string(),
                })
                .collect();
            // An array of text keeps text's look: `text[8][3]`.
            let e = match &**e {
                Type::Array(..) => format!("({})", type_text(e)),
                e => inner(e),
            };
            format!("{e}{d}")
        }
        // Text and its capacity (LN-195).
        Type::Text(Dim::Fixed(n)) => format!("text[{n}]"),
        Type::Text(Dim::Dynamic) => "text[]".into(),
        Type::Collection(c) => {
            let cap = c.capacity.map_or(String::new(), |n| n.to_string());
            let mut s = match &c.value {
                Some(v) => format!("map[{cap}] of {} to {}", type_text(&c.item), type_text(v)),
                None => format!("{}[{cap}] of {}", c.kind.word(), type_text(&c.item)),
            };
            if let Some(o) = &c.order {
                let _ = write!(s, " ordered {}", quote(o));
            }
            s
        }
        Type::Connection(k, item) => format!("{} of {}", k.word(), type_text(item)),
        Type::Null => "null".into(),
        Type::Void => "nothing".into(),
        Type::Unknown => "?".into(),
    }
}

/// A type before a suffix (`[n]` or `?`): a collection or a connection in
/// parentheses, as its own words would take the suffix.
fn inner(t: &Type) -> String {
    match t {
        Type::Collection(_) | Type::Connection(..) | Type::Unknown => format!("({})", type_text(t)),
        t => type_text(t),
    }
}
