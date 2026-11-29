//! `lane ir <file> --main <procedure>`: the Lane IR, written out to read.
//!
//! One line per instruction: its number, `%n =` when it gives a value
//! (`%n` is then how later instructions name that value: the stack code
//! read as triples), the operation with its operands, the static type of
//! its value, its template (opcode/machine type, LN-154), what became of
//! each run-time check it carries, and the source line and column. Each
//! statement starts with a comment naming it. This is the text a listing
//! checker compares native code against (LN-323).

use std::fmt::Write;

use super::{CutKind, Decision, Op, PStep, Program, Slot};
use crate::ast::OnLabel;
use crate::types::Type;
use crate::value::Value;

/// The whole program: module-level values, their initialization, and
/// every function in source order. `start` is the procedure it starts at.
pub fn print(ir: &Program, file: &str, start: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "; Lane IR of {file}, starting at `{start}`");
    let _ = writeln!(
        out,
        "; %n: the value instruction n gives; [opcode/machine type]: its template"
    );
    if !ir.global_names.is_empty() {
        let _ = writeln!(out, "\nmodule-level values");
        for (k, s) in ir.global_names.iter().enumerate() {
            let (name, ty) = (&s.name.text, &s.ty);
            let _ = writeln!(
                out,
                "  G{k:<4} {name} : {}{}",
                show_type(ty),
                show_range(s.range)
            );
        }
    }
    let _ = writeln!(
        out,
        "\ninitialization of module-level values  [{}..{})",
        ir.init_entry, ir.init_end
    );
    body(ir, &mut out, ir.init_entry, ir.init_end, &[]);
    for f in &ir.funcs {
        let kind = if f.is_procedure {
            "procedure"
        } else {
            "function"
        };
        let marker = if f.name.eq_ignore_ascii_case(start) {
            "  (start)"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "\n{kind} {}{marker}  line {}  [{}..{})  {} parameter(s), {} slot(s)",
            f.name, f.span.line, f.entry, f.end, f.params, f.slots
        );
        for (k, s) in f.locals.iter().enumerate() {
            let (name, ty) = (&s.name.text, &s.ty);
            let role = if k < f.params as usize {
                "parameter"
            } else {
                "local"
            };
            let _ = writeln!(
                out,
                "  L{k:<4} {name} : {}{}  ({role})",
                show_type(ty),
                show_range(s.range)
            );
        }
        let names: Vec<&str> = f.locals.iter().map(|s| s.name.text.as_str()).collect();
        body(ir, &mut out, f.entry, f.end, &names);
    }
    out
}

/// ` range lo..hi`, or nothing.
fn show_range(r: Option<(i64, i64)>) -> String {
    r.map_or(String::new(), |(lo, hi)| format!(" range {lo}..{hi}"))
}

fn body(ir: &Program, out: &mut String, start: u32, end: u32, _locals: &[&str]) {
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
        let text = instruction(ir, op, args);
        let ty = if pushes {
            format!(": {}", show_type(ir.ty(at)))
        } else {
            String::new()
        };
        let (opcode, mt) = ir.template(at, args);
        let mut checks = String::new();
        while site < ir.sites.len() && ir.sites[site].at == at {
            let s = &ir.sites[site];
            let what = match &s.decision {
                Decision::Kept => "kept".to_string(),
                Decision::Omitted(p) => format!("omitted: {p}"),
                Decision::Audited(p) => format!("audited: {p}"),
            };
            let _ = write!(checks, "  {{{} {} {what}}}", s.code, s.kind.name());
            site += 1;
        }
        let span = ir.spans[at as usize];
        let line = format!("{at:>7}  {def:<8} {text:<34} {ty:<22} [{opcode}/{mt}]{checks}",);
        let _ = writeln!(out, "{}  ; {}:{}", line.trim_end(), span.line, span.col);
    }
}

fn slot(s: Slot) -> String {
    match s {
        Slot::Local(k) => format!("L{k}"),
        Slot::Global(k) => format!("G{k}"),
    }
}

fn refs(args: &[u32]) -> String {
    args.iter()
        .map(|a| format!("%{a}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn path(ir: &Program, p: u32) -> String {
    ir.paths[p as usize]
        .iter()
        .map(|s| match s {
            PStep::Index(n) => format!("[{n}]"),
            PStep::Field(f, _) => format!(".{f}"),
        })
        .collect()
}

fn shape(ir: &Program, s: u32) -> String {
    let parts: Vec<&str> = ir.shapes[s as usize]
        .iter()
        .map(|k| match k {
            CutKind::Index => "i",
            CutKind::All => "i..",
            CutKind::Count => "i:n",
        })
        .collect();
    format!("[{}]", parts.join(", "))
}

fn constant(v: &Value) -> String {
    match v {
        Value::Char(c) => format!("{:?}", *c as char),
        Value::Array(_) => format!("{:?}", v.display()),
        v => v.display(),
    }
}

/// The operation and its operands, as text.
fn instruction(ir: &Program, op: &Op, args: &[u32]) -> String {
    let a = refs(args);
    let name = super::opcode(op);
    let with = |imm: String| {
        if a.is_empty() {
            format!("{name} {imm}")
        } else {
            format!("{name} {imm} {a}")
        }
    };
    match op {
        Op::Const(k) => format!("{name} {}", constant(&ir.consts[*k as usize])),
        Op::Load(s) | Op::Store(s) | Op::Set(s) | Op::MapLoad(s) | Op::MapStore(s) => {
            with(slot(*s))
        }
        Op::Declare(s, info) => {
            let mut d = slot(*s);
            if info.pad_text {
                d.push_str(" padded");
            }
            if let Some(w) = info.bits {
                let _ = write!(d, " bits{w}");
            }
            if let Some((depth, n)) = info.text {
                let _ = write!(d, " text{n}@{depth}");
            }
            with(d)
        }
        Op::LoadIndex(s, n) | Op::StoreIndex(s, n) => with(format!("{}[{n}]", slot(*s))),
        Op::LengthOf(s, n, _) => with(format!("{}[{n}]", slot(*s))),
        Op::LoadPath(s, p) | Op::StorePath(s, p) => with(format!("{}{}", slot(*s), path(ir, *p))),
        Op::PathTop(p) => with(path(ir, *p)),
        Op::CovOn(_, set, _) => {
            let labels: Vec<String> = ir.label_sets[*set as usize]
                .iter()
                .map(|l| match l {
                    OnLabel::Member(m) => m.text.clone(),
                    OnLabel::Null(_) => "null".into(),
                    OnLabel::NotNull(_) => "not null".into(),
                })
                .collect();
            with(labels.join("|"))
        }
        Op::LogicStart(_, t) | Op::Jump(t) | Op::JumpIfFalse(t) | Op::JumpIfTrue(t) => {
            with(format!("-> {t}"))
        }
        Op::Call(f, _, _) => with(ir.funcs[*f as usize].name.clone()),
        Op::CallBuiltin(b, _) => with(builtin_name(*b)),
        Op::Check(id) | Op::Fail(id) | Op::FallOff(id) => {
            let f = &ir.failures[*id as usize];
            with(format!("{} {:?}", f.code, f.message))
        }
        Op::RecursionEnter(cycle, _) => {
            let c = &ir.cycles[*cycle as usize];
            let names: Vec<&str> = c
                .members
                .iter()
                .map(|&m| ir.funcs[m as usize].name.as_str())
                .collect();
            with(format!("cycle {} depth <= {}", names.join(" "), c.depth))
        }
        Op::CounterReset(c, t) => with(format!("L{c} -> {t}")),
        Op::CounterStep(c) | Op::OnValue(c) => with(format!("L{c}")),
        Op::EachStart(items, copy) => {
            with(format!("L{items}{}", if *copy { " copied" } else { "" }))
        }
        Op::EachTest(items, c) => with(format!("L{items}[L{c}]")),
        Op::EachItem(items, c, item) => with(format!("L{item} := L{items}[L{c}]")),
        Op::OnTest(slot, set, t) => {
            let label = match &ir.label_sets[*set as usize][0] {
                OnLabel::Member(m) => m.text.clone(),
                OnLabel::Null(_) => "null".into(),
                OnLabel::NotNull(_) => "not null".into(),
            };
            with(format!("L{slot} {label} -> {t}"))
        }
        Op::CheckParamLen(k, depth) => with(format!("L{k} depth {depth}")),
        Op::FitText(k, depth, n) => with(format!("L{k} text{n}@{depth}")),
        Op::CharAsText(k) => with(format!("L{k}")),
        Op::MakeRecord(r, _) => with(ir.records[*r as usize].name.clone()),
        Op::MakeCollection(spec, _) | Op::CopyCollection(spec) => {
            with(ir.specs[*spec as usize].kind.word().to_string())
        }
        Op::MethodAt(s, m, _) | Op::MethodInPlace(s, m, _) => {
            with(format!("{}.{}", slot(*s), m.name()))
        }
        Op::MethodTop(m, _) => with(format!(".{}", m.name())),
        Op::ViewAt(s, sh) => with(format!("{}{}", slot(*s), shape(ir, *sh))),
        Op::ViewTop(sh) => with(shape(ir, *sh)),
        Op::ViewPath(s, v, sh) => with(format!(
            "{}{}{}",
            slot(*s),
            path(ir, ir.views[*v as usize].0),
            shape(ir, *sh)
        )),
        Op::ViewPathTop(v, sh) => with(format!(
            "{}{}",
            path(ir, ir.views[*v as usize].0),
            shape(ir, *sh)
        )),
        Op::ViewStore(s, p, sh) => with(format!("{}{}{}", slot(*s), path(ir, *p), shape(ir, *sh))),
        Op::Holes(id) => {
            let mut plans = ir.hole_plans[*id as usize].iter();
            let parts: String = ir.holes[*id as usize]
                .0
                .iter()
                .map(|p| match p {
                    Some(t) => t.clone(),
                    None => match plans.next() {
                        Some(Some(plan)) => format!("{{:{}}}", plan.name),
                        _ => "{}".into(),
                    },
                })
                .collect();
            with(format!("{parts:?}"))
        }
        Op::Convert(id) => {
            let (num, add, den, rounding, from, to, width) = &ir.conversions[*id as usize];
            let width = width.map_or(String::new(), |w| format!(" to {}", w.text()));
            with(format!(
                "{from}->{to} *{num}+{add}/{den} {}{width}",
                rounding_name(*rounding)
            ))
        }
        Op::RangeCheck(id) => {
            let (low, high, dest, _, _) = &ir.ranges[*id as usize];
            with(format!("{low}..{high} {dest}"))
        }
        Op::CovStmt(n)
        | Op::CovEntry(n)
        | Op::CovCond(n)
        | Op::CovDecide(n)
        | Op::CovForEach(n)
        | Op::CovSite(n) => with(n.to_string()),
        _ => {
            if a.is_empty() {
                name.to_string()
            } else {
                format!("{name} {a}")
            }
        }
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
        B::SquareRoot => "square_root".into(),
        B::Compare => "compare".into(),
        B::ToWhole(r) => r.method().into(),
        B::Process(k) => crate::process::NAMES[k as usize].into(),
        B::Task(k) => crate::builtins::TASK_BUILTINS[k as usize].into(),
    }
}

fn rounding_name(r: crate::ast::Rounding) -> &'static str {
    use crate::ast::Rounding as R;
    match r {
        R::Exact => "exact",
        R::NearestEven => "nearest_even",
        R::TowardZero => "toward_zero",
        R::AwayFromZero => "away_from_zero",
        R::TowardNegative => "toward_negative",
        R::TowardPositive => "toward_positive",
    }
}

/// A static type, as the design notes write it (4.8).
pub fn show_type(t: &Type) -> String {
    match t {
        Type::Whole => "whole".into(),
        Type::Float => "float".into(),
        Type::Float32 => "binary32 float".into(),
        Type::Character => "character".into(),
        Type::Flag => "flag".into(),
        Type::Bits(0) => "bits literal".into(),
        Type::Bits(w) => format!("bits{w}"),
        Type::Byte => "byte".into(),
        Type::Choice(c) => format!("choice {c}"),
        Type::Record(r) => format!("record {r}"),
        Type::Nullable(t) => format!("{}?", show_type(t)),
        Type::Array(e, dims) => {
            let d: Vec<String> = dims
                .iter()
                .map(|d| match d {
                    crate::types::Dim::Fixed(n) => n.to_string(),
                    crate::types::Dim::Dynamic => String::new(),
                })
                .collect();
            if **e == Type::Character && dims.len() == 1 {
                format!("text[{}]", d[0])
            } else {
                format!("{}[{}]", show_type(e), d.join("]["))
            }
        }
        Type::Collection(c) => {
            let cap = c.capacity.map_or(String::new(), |n| n.to_string());
            match &c.value {
                Some(v) => format!("map[{cap}] of {} to {}", show_type(&c.item), show_type(v)),
                None => format!("{}[{cap}] of {}", c.kind.word(), show_type(&c.item)),
            }
        }
        Type::Connection(k, item) => format!("{} of {}", k.word(), show_type(item)),
        Type::Null => "null".into(),
        Type::Void => "nothing".into(),
        Type::Unknown => "?".into(),
    }
}
