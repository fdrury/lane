//! How the debugger shows a value (LN-1584): under its name as written,
//! so its unit comes with it; a whole number as a hole writes it; a
//! fixed-point value as its exact decimal (`fixed::show`, as a hole shows
//! it); a float as Lane writes one (`floats::show`); text quoted; a choice
//! by its member; an outcome by its member, opened into that member's
//! payloads (LN-1600); a record, an array and a collection opened field
//! by field, element by element, item by item.

use std::collections::HashMap;

use crate::ast::{Block, Item, Program, StmtKind};
use crate::span::Span;
use crate::types::Type;
use crate::value::Value;

/// The delta 1/N of every fixed-point name (LN-108): a declaration's or a
/// parameter's by where its name is written, a record field's by its
/// record and its name. The IR keeps a slot's name but not its delta, so
/// the debugger reads them from the checked program. And each outcome's
/// members' payloads, which the record it is lowered to doesn't keep
/// apart (LN-1600).
#[derive(Debug, Default)]
pub struct Dens {
    by_span: HashMap<Span, u64>,
    fields: HashMap<(String, String), u64>,
    /// By the outcome's name, lowercased: by each member's, lowercased,
    /// the record fields that are its payloads.
    outcomes: HashMap<String, HashMap<String, Vec<usize>>>,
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
                    // A fixed-point result's delta, by the routine's name.
                    if let Some(n) = den(&f.result_delta) {
                        dens.by_span.insert(f.name.span, n);
                    }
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
        dens.outcomes_of(program);
        dens
    }

    /// Each outcome's members' payloads. An outcome is lowered to a choice
    /// of its members, `read_result member`, and a record whose first
    /// field, `member__read_result member`, holds the member, then every
    /// member's payloads in turn (`outcomes.rs`). Each payload is written
    /// after its member in the outcome's declaration (`DATA__READ_RESULT
    /// gives (data__byte[...], size__count_i ...)`), so it belongs to the
    /// last member written before it.
    fn outcomes_of(&mut self, program: &Program) {
        let mut members: HashMap<&str, &[crate::ast::Name]> = HashMap::new();
        for item in &program.items {
            if let Item::Choice(c) = item {
                if let Some(outcome) = c.name.norm.strip_suffix(" member") {
                    members.insert(outcome, &c.members);
                }
            }
        }
        for item in &program.items {
            let Item::Record(r) = item else {
                continue;
            };
            let tag = format!("member__{} member", r.name.norm);
            if r.fields.first().is_none_or(|f| f.name.norm != tag) {
                continue;
            }
            let Some(declared) = members.get(r.name.norm.as_str()) else {
                continue;
            };
            let mut payloads: HashMap<String, Vec<usize>> = declared
                .iter()
                .map(|m| (m.norm.clone(), Vec::new()))
                .collect();
            for (k, f) in r.fields.iter().enumerate().skip(1) {
                let at = f.name.span;
                let owner = declared
                    .iter()
                    .filter(|m| {
                        m.span.file == at.file && (m.span.line, m.span.col) < (at.line, at.col)
                    })
                    .max_by_key(|m| (m.span.line, m.span.col));
                if let Some(m) = owner {
                    payloads.entry(m.norm.clone()).or_default().push(k);
                }
            }
            self.outcomes.insert(r.name.norm.clone(), payloads);
        }
    }

    /// Is `record` (lowercased) an outcome?
    fn is_outcome(&self, record: &str) -> bool {
        self.outcomes.contains_key(record)
    }

    /// The outcome `record` (lowercased): by each member (lowercased), the
    /// fields of the record it is lowered to that are that member's
    /// payloads, numbered as declared (the member's own field is 0).
    /// `None` if `record` isn't an outcome, for the debug information an
    /// executable carries (LN-1703).
    pub fn outcome_payloads(&self, record: &str) -> Option<&HashMap<String, Vec<usize>>> {
        self.outcomes.get(record)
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

/// An outcome as an `on` arm sees it (LN-1600): its member, and the
/// record fields that are that member's payloads, in order. `None` if
/// `r` isn't an outcome. An outcome the program's declarations don't
/// describe (a program read from IR) shows the payloads that hold a value.
fn outcome<'r>(r: &'r crate::value::RecordValue, dens: &Dens) -> Option<(&'r str, Vec<usize>)> {
    let tag = r.info.fields.first()?;
    if !(tag.starts_with("member__") && tag.ends_with(" member")) {
        return None;
    }
    let Some(Value::Choice { member, .. }) = r.fields.first() else {
        return None;
    };
    let record = r.info.name.to_ascii_lowercase();
    let payloads = match dens
        .outcomes
        .get(&record)
        .and_then(|m| m.get(&member.to_ascii_lowercase()))
    {
        Some(p) => p.clone(),
        None => (1..r.fields.len())
            .filter(|&k| !matches!(r.fields[k], Value::Null))
            .collect(),
    };
    Some((&**member, payloads))
}

/// The most elements an array's or a collection's one-line summary shows.
const SUMMARY_ITEMS: usize = 8;

/// The most elements Copy Value copies (`evaluate`'s `clipboard` context,
/// LN-1726), counted across every array and collection in the value: a
/// grid of a puzzle's input (a few hundred rows of a few hundred) is
/// whole, and a value of millions stays a copy an editor can paste. Past
/// it, each array says how many items it has, as the summary does.
pub const CLIPBOARD_ITEMS: usize = 100_000;

/// How many items each array shows, and how many are left to show in all.
struct Budget {
    each: usize,
    left: usize,
}

/// The value on one line: `den` is the N of its whole numbers' delta 1/N
/// (0 if not fixed point). An array or a collection shows its first 8
/// items.
pub fn show(v: &Value, den: u64, dens: &Dens) -> String {
    let mut budget = Budget {
        each: SUMMARY_ITEMS,
        left: usize::MAX,
    };
    shown(v, den, dens, &mut budget)
}

/// The value on one line with every item, up to [`CLIPBOARD_ITEMS`] in
/// all: what Copy Value copies (LN-1726).
pub fn show_all(v: &Value, den: u64, dens: &Dens) -> String {
    let mut budget = Budget {
        each: usize::MAX,
        left: CLIPBOARD_ITEMS,
    };
    shown(v, den, dens, &mut budget)
}

/// Each of `items` shown by `show_one`, as many as the budget lets, and
/// how many there are if not all.
fn listed<'a, T: 'a>(
    items: impl IntoIterator<Item = &'a T>,
    len: usize,
    budget: &mut Budget,
    mut show_one: impl FnMut(&'a T, &mut Budget) -> String,
) -> (Vec<String>, bool) {
    let mut parts = Vec::new();
    for item in items {
        if parts.len() == budget.each || budget.left == 0 {
            break;
        }
        budget.left -= 1;
        parts.push(show_one(item, budget));
    }
    let cut = parts.len() < len;
    (parts, cut)
}

fn shown(v: &Value, den: u64, dens: &Dens, budget: &mut Budget) -> String {
    match v {
        Value::Int(n) if den > 0 => crate::fixed::show(i128::from(*n), den),
        Value::Wide(n) if den > 0 => crate::fixed::show(*n, den),
        Value::Array(a) if a.is_text() => quoted(a),
        Value::Char(c) => format!("'{}'", escaped(*c, '\'')),
        Value::Array(a) => {
            let (mut parts, cut) = listed(a.iter(), a.len(), budget, |item, budget| {
                shown(item, den, dens, budget)
            });
            if cut {
                parts.push(format!("... ({} items)", a.len()));
            }
            format!("{{{}}}", parts.join(", "))
        }
        // An outcome as Lane writes one: its member, with its payloads
        // as a call gives them (`DATA__READ_RESULT({...}, 5)`).
        Value::Record(r) if outcome(r, dens).is_some() => {
            let (member, payloads) = outcome(r, dens).expect("an outcome");
            if payloads.is_empty() {
                return member.to_string();
            }
            let record = r.info.name.to_ascii_lowercase();
            let parts: Vec<String> = payloads
                .iter()
                .map(|&k| {
                    shown(
                        &r.fields[k],
                        dens.field(&record, &r.info.fields[k]),
                        dens,
                        budget,
                    )
                })
                .collect();
            format!("{member}({})", parts.join(", "))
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
                    format!(
                        "{text} := {}",
                        shown(field, dens.field(&record, norm), dens, budget)
                    )
                })
                .collect();
            format!("{} {{ {} }}", r.info.name, parts.join(", "))
        }
        Value::Collection(c) => {
            let items = c.items();
            let (mut parts, cut) =
                listed(items.iter(), items.len(), budget, |item, budget| {
                    match c.get(item.clone(), Span::default()) {
                        Ok(value) if c.spec.kind == crate::names::CollKind::Map => {
                            format!(
                                "{} := {}",
                                shown(item, 0, dens, budget),
                                shown(&value, 0, dens, budget)
                            )
                        }
                        _ => shown(item, 0, dens, budget),
                    }
                });
            if cut {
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
/// kind; a fixed-point one with its delta, a whole number with its range;
/// an outcome as `outcome read_result`, not the record it is lowered to.
pub fn type_name(
    ty: Option<&Type>,
    v: &Value,
    den: u64,
    range: Option<(i128, i128)>,
    dens: &Dens,
) -> String {
    let known = ty.filter(|t| t.is_known());
    let base = match known {
        Some(t) => crate::ir::type_text(t),
        None => kind_type(v),
    };
    let base = outcome_words(&base, dens);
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

/// A type's text with each record that is an outcome named as one:
/// `record read_result?` is `outcome read_result?`.
fn outcome_words(text: &str, dens: &Dens) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("record ") {
        let name_at = at + "record ".len();
        let name_end = rest[name_at..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(rest.len(), |e| name_at + e);
        let word = if dens.is_outcome(&rest[name_at..name_end].to_ascii_lowercase()) {
            "outcome "
        } else {
            "record "
        };
        out.push_str(&rest[..at]);
        out.push_str(word);
        rest = &rest[name_at..];
    }
    out.push_str(rest);
    out
}

/// A value's kind, when its static type isn't known (a record's field).
fn kind_type(v: &Value) -> String {
    match v {
        Value::Int(_) => "whole".into(),
        Value::Wide(_) => "whole128".into(),
        Value::Huge(_) => "whole256".into(),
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

/// How many parts the value opens into: 0 for a value that doesn't open;
/// an outcome its member's payloads.
pub fn parts(v: &Value, dens: &Dens) -> usize {
    match v {
        Value::Array(a) if a.is_text() => 0,
        Value::Array(a) => a.len(),
        Value::Record(r) if outcome(r, dens).is_some() => {
            outcome(r, dens).map_or(0, |(_, p)| p.len())
        }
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
        // An outcome opens into its member's payloads alone, as an `on`
        // arm reads them: not the member's field, nor the other members'
        // payloads, which hold nothing (LN-1600).
        Value::Record(r) if outcome(r, dens).is_some() => {
            let record = r.info.name.to_ascii_lowercase();
            let (_, payloads) = outcome(r, dens).expect("an outcome");
            payloads
                .into_iter()
                .skip(start)
                .take(end.saturating_sub(start))
                .map(|k| Part {
                    name: r.info.texts[k].clone(),
                    path: format!(".{}", r.info.texts[k]),
                    value: r.fields[k].clone(),
                    den: dens.field(&record, &r.info.fields[k]),
                    ty: None,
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

/// Follow `steps` into `v`: the part and its delta and static type; or
/// why it isn't there, if it is another member's payload of an outcome
/// (`Some`), or isn't in the value at all (`None`).
pub fn follow(
    mut v: Value,
    mut ty: Option<Type>,
    mut den: u64,
    steps: &[Step],
    dens: &Dens,
) -> Result<(Value, Option<Type>, u64), Option<String>> {
    for step in steps {
        let next = match (step, &v) {
            (Step::Field(f), Value::Record(r)) => {
                let k = r.info.fields.iter().position(|n| n == f).ok_or(None)?;
                // An outcome's payload is read only in its own member's arm.
                if let Some((member, payloads)) = outcome(r, dens) {
                    if !payloads.contains(&k) {
                        return Err(Some(format!(
                            "`{}` isn't a payload of {member}, the outcome's member here",
                            r.info.texts[k]
                        )));
                    }
                }
                let record = r.info.name.to_ascii_lowercase();
                (r.fields[k].clone(), None, dens.field(&record, f))
            }
            (Step::Index(k), Value::Array(a)) => {
                let element = ty
                    .as_ref()
                    .map(|t| t.present().indexed(1))
                    .filter(Type::is_known);
                (a.get(*k).ok_or(None)?.clone(), element, den)
            }
            (Step::Index(k), Value::Collection(c)) => {
                (c.items().get(*k).ok_or(None)?.clone(), None, 0)
            }
            _ => return Err(None),
        };
        (v, ty, den) = next;
    }
    Ok((v, ty, den))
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
        // Copy Value takes every item (LN-1726), up to its cap in all.
        assert_eq!(
            show_all(&Value::array((0..10).map(Value::Int).collect()), 0, &dens),
            "{0, 1, 2, 3, 4, 5, 6, 7, 8, 9}"
        );
        let row = || Value::array((0..1_000).map(Value::Int).collect());
        let grid = Value::array((0..200).map(|_| row()).collect());
        let copied = show_all(&grid, 0, &dens);
        assert!(copied.starts_with("{{0, 1, 2,"));
        assert!(
            copied.ends_with(", 899, ... (1000 items)}, ... (200 items)}"),
            "{}",
            &copied[copied.len() - 80..]
        );
        assert_eq!(
            type_name(Some(&Type::Whole), &Value::Int(5), 0, Some((0, 9)), &dens),
            "whole range 0 .. 9"
        );
        assert_eq!(
            type_name(Some(&Type::Whole), &Value::Int(5), 100, None, &dens),
            "fixed point, delta 0.01"
        );
    }
}
