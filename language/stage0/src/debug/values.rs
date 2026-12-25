//! How the debugger shows a value (LN-1584): under its name as written,
//! so its unit comes with it; a whole number as a hole writes it; a
//! fixed-point value as its exact decimal (`fixed::show`, as a hole shows
//! it); a float as Lane writes one (`floats::show`); text quoted; a choice
//! by its member; a record, an array and a collection opened field by
//! field, element by element, item by item.

use std::collections::HashMap;

use crate::ast::{Block, Item, Program, StmtKind};
use crate::span::Span;
use crate::types::Type;
use crate::value::Value;

/// The delta 1/N of every fixed-point name (LN-108): a declaration's or a
/// parameter's by where its name is written, a record field's by its
/// record and its name. The IR keeps a slot's name but not its delta, so
/// the debugger reads them from the checked program.
#[derive(Debug, Default)]
pub struct Dens {
    by_span: HashMap<Span, u64>,
    fields: HashMap<(String, String), u64>,
}

impl Dens {
    pub fn of(program: &Program) -> Dens {
        let mut dens = Dens::default();
        let den =
            |d: &Option<crate::ast::Delta>| d.as_ref().and_then(|d| crate::fixed::den(d).ok());
        for item in &program.items {
            match item {
                Item::Decl(d) => {
                    if let Some(n) = den(&d.delta) {
                        dens.by_span.insert(d.name.span, n);
                    }
                }
                Item::Function(f) => {
                    for p in &f.params {
                        if let Some(n) = den(&p.delta) {
                            dens.by_span.insert(p.name.span, n);
                        }
                    }
                    dens.block(&f.body);
                }
                Item::Record(r) => {
                    for f in &r.fields {
                        if let Some(n) = den(&f.delta) {
                            dens.fields
                                .insert((r.name.norm.clone(), f.name.norm.clone()), n);
                        }
                    }
                }
                _ => {}
            }
        }
        dens
    }

    fn block(&mut self, b: &Block) {
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Decl(d) => {
                    if let Some(n) = d.delta.as_ref().and_then(|d| crate::fixed::den(d).ok()) {
                        self.by_span.insert(d.name.span, n);
                    }
                }
                StmtKind::Context { arms, default, .. } => {
                    for a in arms {
                        self.block(&a.body);
                    }
                    if let Some(d) = default {
                        self.block(d);
                    }
                }
                StmtKind::On { branches, .. } => {
                    for br in branches {
                        self.block(&br.body);
                    }
                }
                _ => {}
            }
        }
    }

    /// The N of the delta of the name declared at `span`; 0 if it isn't
    /// fixed point.
    pub fn at(&self, span: Span) -> u64 {
        self.by_span.get(&span).copied().unwrap_or(0)
    }

    /// The N of field `field` of record `record` (both lowercased).
    pub fn field(&self, record: &str, field: &str) -> u64 {
        self.fields
            .get(&(record.to_string(), field.to_string()))
            .copied()
            .unwrap_or(0)
    }
}

/// The most elements an array's or a collection's one-line summary shows.
const SUMMARY_ITEMS: usize = 8;

/// The value on one line: `den` is the N of its whole numbers' delta 1/N
/// (0 if not fixed point).
pub fn show(v: &Value, den: u64, dens: &Dens) -> String {
    match v {
        Value::Int(n) if den > 0 => crate::fixed::show(*n, den),
        Value::Array(a) if a.is_text() => quoted(a),
        Value::Char(c) => format!("'{}'", escaped(*c, '\'')),
        Value::Array(a) => {
            let mut parts: Vec<String> = a
                .iter()
                .take(SUMMARY_ITEMS)
                .map(|item| show(item, den, dens))
                .collect();
            if a.len() > SUMMARY_ITEMS {
                parts.push(format!("... ({} items)", a.len()));
            }
            format!("{{{}}}", parts.join(", "))
        }
        Value::Record(r) => {
            let record = r.info.name.to_ascii_lowercase();
            let parts: Vec<String> = r
                .info
                .texts
                .iter()
                .zip(&r.info.fields)
                .zip(&r.fields)
                .map(|((text, norm), field)| {
                    format!("{text} := {}", show(field, dens.field(&record, norm), dens))
                })
                .collect();
            format!("{} {{ {} }}", r.info.name, parts.join(", "))
        }
        Value::Collection(c) => {
            let items = c.items();
            let mut parts: Vec<String> = items
                .iter()
                .take(SUMMARY_ITEMS)
                .map(|item| match c.get(item.clone(), Span::default()) {
                    Ok(value) if c.spec.kind == crate::names::CollKind::Map => {
                        format!("{} := {}", show(item, 0, dens), show(&value, 0, dens))
                    }
                    _ => show(item, 0, dens),
                })
                .collect();
            if items.len() > SUMMARY_ITEMS {
                parts.push("...".to_string());
            }
            format!(
                "{} ({} of {}) {{{}}}",
                c.kind_word(),
                items.len(),
                c.capacity,
                parts.join(", ")
            )
        }
        // A whole number, a float, a condition, a bit pattern, a choice's
        // member and null, as a hole writes them.
        v => v.display(),
    }
}

fn quoted(a: &crate::value::Arr) -> String {
    let mut out = String::from("\"");
    for item in a.iter() {
        if let Value::Char(c) = item {
            out.push_str(&escaped(*c, '"'));
        }
    }
    out.push('"');
    out
}

/// A character as Lane writes it between quotes.
fn escaped(c: u8, quote: char) -> String {
    match c {
        b'\n' => "\\n".into(),
        b'\t' => "\\t".into(),
        b'\r' => "\\r".into(),
        b'\\' => "\\\\".into(),
        c if char::from(c) == quote => format!("\\{quote}"),
        c if (0x20..0x7f).contains(&c) => char::from(c).to_string(),
        c => format!("\\x{c:02x}"),
    }
}

/// The type a value shows: its static type when it is known
/// (`ir::type_text`: `whole`, `text[80]`, `record probe`), else its
/// kind; a fixed-point one with its delta, a whole number with its range.
pub fn type_name(ty: Option<&Type>, v: &Value, den: u64, range: Option<(i128, i128)>) -> String {
    let known = ty.filter(|t| t.is_known());
    let base = match known {
        Some(t) => crate::ir::type_text(t),
        None => kind_type(v),
    };
    let scalar = match known {
        Some(t) => !matches!(
            t.present(),
            Type::Array(..) | Type::Text(_) | Type::Collection(_)
        ),
        None => !matches!(v, Value::Array(_) | Value::Collection(_)),
    };
    if den > 0 {
        let delta = crate::fixed::delta_text(den);
        if scalar {
            let null = if base.ends_with('?') { "?" } else { "" };
            return format!("fixed point, delta {delta}{null}");
        }
        return format!("{base}, fixed point, delta {delta}");
    }
    match range {
        Some((low, high))
            if scalar && matches!(v, Value::Int(_) | Value::Wide(_) | Value::Null) =>
        {
            format!("{base} range {low} .. {high}")
        }
        _ => base,
    }
}

/// A value's kind, when its static type isn't known (a record's field).
fn kind_type(v: &Value) -> String {
    match v {
        Value::Int(_) => "whole".into(),
        Value::Wide(_) => "whole128".into(),
        Value::Float(_) => "float".into(),
        Value::Float32(_) => "binary32 float".into(),
        Value::Char(_) => "character".into(),
        Value::Bool(_) => "flag".into(),
        Value::Bits { width, .. } => format!("bits{width}"),
        Value::Array(a) if a.is_text() => format!("text[{}]", a.capacity()),
        Value::Array(a) => match a.first() {
            Some(item) => format!("{}[{}]", kind_type(item), a.len()),
            None => "array[0]".into(),
        },
        Value::Null => "null".into(),
        Value::Choice { member, .. } => match member.split_once("__") {
            Some((_, choice)) => format!("choice {}", choice.to_ascii_lowercase()),
            None => "choice".into(),
        },
        Value::Record(r) => format!("record {}", r.info.name),
        Value::Collection(c) => c.kind_word().into(),
    }
}

/// How many parts the value opens into: 0 for a value that doesn't open.
pub fn parts(v: &Value) -> usize {
    match v {
        Value::Array(a) if a.is_text() => 0,
        Value::Array(a) => a.len(),
        Value::Record(r) => r.fields.len(),
        Value::Collection(c) => c.items().len(),
        _ => 0,
    }
}

/// Is the value an array, whose parts are elements (DAP's indexed
/// variables), rather than named fields?
pub fn indexed(v: &Value) -> bool {
    matches!(v, Value::Array(a) if !a.is_text()) || matches!(v, Value::Collection(_))
}

/// One part of a value the debugger opens.
pub struct Part {
    /// As the variables view names it: a field's name, `[first + 2]`.
    pub name: String,
    /// How the part is reached from its value, written after it:
    /// `.level__metres_q`, `[first + 2]`.
    pub path: String,
    pub value: Value,
    pub den: u64,
    pub ty: Option<Type>,
}

/// A position as Lane writes an index: `first`, `first + 2`.
fn position(k: usize) -> String {
    if k == 0 {
        "first".into()
    } else {
        format!("first + {k}")
    }
}

/// The parts `start..start + count` of `v`, whose static type is `ty`
/// and whose whole numbers are at delta 1/`den`.
pub fn parts_of(
    v: &Value,
    ty: Option<&Type>,
    den: u64,
    dens: &Dens,
    start: usize,
    count: usize,
) -> Vec<Part> {
    let end = start.saturating_add(count);
    match v {
        Value::Array(a) if !a.is_text() => {
            let element = ty.map(|t| t.present().indexed(1)).filter(Type::is_known);
            a.iter()
                .enumerate()
                .skip(start)
                .take(end.saturating_sub(start))
                .map(|(k, item)| Part {
                    name: format!("[{}]", position(k)),
                    path: format!("[{}]", position(k)),
                    value: item.clone(),
                    den,
                    ty: element.clone(),
                })
                .collect()
        }
        Value::Record(r) => {
            let record = r.info.name.to_ascii_lowercase();
            r.info
                .texts
                .iter()
                .zip(&r.info.fields)
                .zip(&r.fields)
                .skip(start)
                .take(end.saturating_sub(start))
                .map(|((text, norm), field)| Part {
                    name: text.clone(),
                    path: format!(".{text}"),
                    value: field.clone(),
                    den: dens.field(&record, norm),
                    ty: None,
                })
                .collect()
        }
        Value::Collection(c) => {
            let (item_ty, value_ty) = match ty.map(Type::present) {
                Some(Type::Collection(spec)) => (Some(spec.item.clone()), spec.value.clone()),
                _ => (None, None),
            };
            let map = c.spec.kind == crate::names::CollKind::Map;
            c.items()
                .into_iter()
                .enumerate()
                .skip(start)
                .take(end.saturating_sub(start))
                .map(|(k, item)| {
                    if map {
                        let value = c.get(item.clone(), Span::default()).unwrap_or(Value::Null);
                        Part {
                            name: format!("[{}]", show(&item, 0, dens)),
                            path: format!("[{}]", show(&item, 0, dens)),
                            value,
                            den: 0,
                            ty: value_ty.clone(),
                        }
                    } else {
                        Part {
                            name: format!("[{}]", position(k)),
                            path: format!("[{}]", position(k)),
                            value: item,
                            den: 0,
                            ty: item_ty.clone(),
                        }
                    }
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// One step of a path the debugger is asked to show (`evaluate`).
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Field(String),
    Index(usize),
}

/// Read a path: a name, then `.field` and `[index]` steps, an index
/// written as Lane writes one (`first`, `first + 2`, `first + 2__count_i`)
/// or as a bare position (`2`). `None` if it isn't one.
pub fn parse_path(text: &str) -> Option<(String, Vec<Step>)> {
    let text = text.trim();
    let name_end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    let name = &text[..name_end];
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut steps = Vec::new();
    let mut rest = text[name_end..].trim_start();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('.') {
            let after = after.trim_start();
            let end = after
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(after.len());
            if end == 0 {
                return None;
            }
            steps.push(Step::Field(after[..end].to_ascii_lowercase()));
            rest = after[end..].trim_start();
        } else {
            let after = rest.strip_prefix('[')?;
            let close = after.find(']')?;
            steps.push(Step::Index(index(&after[..close])?));
            rest = after[close + 1..].trim_start();
        }
    }
    Some((name.to_ascii_lowercase(), steps))
}

/// An index as written: `first`, `first + 2`, `2`, a number with its
/// unit (`2__count_i`).
fn index(text: &str) -> Option<usize> {
    let number = |t: &str| -> Option<usize> {
        let t = t.trim();
        // A unit is a name: `2__count_i .. last` is not a position.
        let (digits, unit) = t.split_once("__").unwrap_or((t, "unit"));
        if !unit.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        digits.replace('_', "").parse().ok()
    };
    let t = text.trim();
    match t.strip_prefix("first") {
        Some("") => Some(0),
        Some(rest) => number(rest.trim_start().strip_prefix('+')?),
        None => number(t),
    }
}

/// Follow `steps` into `v`: the part and its delta and static type.
pub fn follow(
    mut v: Value,
    mut ty: Option<Type>,
    mut den: u64,
    steps: &[Step],
    dens: &Dens,
) -> Option<(Value, Option<Type>, u64)> {
    for step in steps {
        let next = match (step, &v) {
            (Step::Field(f), Value::Record(r)) => {
                let k = r.info.fields.iter().position(|n| n == f)?;
                let record = r.info.name.to_ascii_lowercase();
                (r.fields[k].clone(), None, dens.field(&record, f))
            }
            (Step::Index(k), Value::Array(a)) => {
                let element = ty
                    .as_ref()
                    .map(|t| t.present().indexed(1))
                    .filter(Type::is_known);
                (a.get(*k)?.clone(), element, den)
            }
            (Step::Index(k), Value::Collection(c)) => (c.items().get(*k)?.clone(), None, 0),
            _ => return None,
        };
        (v, ty, den) = next;
    }
    Some((v, ty, den))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_read_as_lane_writes_them() {
        assert_eq!(
            parse_path("probe__probe.level__metres_q"),
            Some((
                "probe__probe".into(),
                vec![Step::Field("level__metres_q".into())]
            ))
        );
        assert_eq!(
            parse_path("grid__count_i[first + 2__count_i][first]"),
            Some(("grid__count_i".into(), vec![Step::Index(2), Step::Index(0)]))
        );
        assert_eq!(
            parse_path("Total__Count_I [3]"),
            Some(("total__count_i".into(), vec![Step::Index(3)]))
        );
        assert_eq!(parse_path("2 + 3"), None);
        assert_eq!(parse_path("a."), None);
        assert_eq!(parse_path("a[last]"), None);
        assert_eq!(parse_path("a[first + 1__count_i .. last]"), None);
    }

    #[test]
    fn values_show_as_lane_writes_them() {
        let dens = Dens::default();
        assert_eq!(show(&Value::Int(1250), 100, &dens), "12.50");
        assert_eq!(show(&Value::Int(-1_500), 0, &dens), "-1500");
        assert_eq!(show(&Value::text_of(b"a\"b\n"), 0, &dens), "\"a\\\"b\\n\"");
        assert_eq!(show(&Value::Char(b'x'), 0, &dens), "'x'");
        assert_eq!(
            show(&Value::array((0..10).map(Value::Int).collect()), 0, &dens),
            "{0, 1, 2, 3, 4, 5, 6, 7, ... (10 items)}"
        );
        assert_eq!(
            type_name(Some(&Type::Whole), &Value::Int(5), 0, Some((0, 9))),
            "whole range 0 .. 9"
        );
        assert_eq!(
            type_name(Some(&Type::Whole), &Value::Int(5), 100, None),
            "fixed point, delta 0.01"
        );
    }
}
