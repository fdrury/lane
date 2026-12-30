//! The pattern methods as the VM runs them (LN-476): the pattern, checked
//! when compiling, is compiled once and kept; the match becomes a
//! `pattern_match` of the language's recipe, or null, and a backtracking
//! search's result a `backtracked_match` (lowered to its record, as every
//! outcome is, `outcomes.rs`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::{compile, Captures, Flavour, Program, GROUPS, INSTRUCTIONS_MAX};

/// L1061's message: a compiled pattern with a back-reference, searched
/// without backtracking.
pub fn back_reference_message(m: Method) -> String {
    format!(
        "this compiled pattern holds a back-reference, which `{}` can't match: it never backtracks; search it with `find_backtracking_compiled(p, BUDGET__COUNT_I)`, or compile it with `compile_basic` or `compile_extended`, which refuse one",
        m.name()
    )
}

/// L1063's message: a search's end past the text's end, or before its
/// start (LN-2084).
pub fn end_message(m: Method) -> String {
    format!(
        "`{}` ends outside what it may search: its end is a position from its start to one past `last`",
        m.name()
    )
}

/// L1062's message: a search's start past the end of what it searches
/// (LN-1838).
pub fn start_message(m: Method) -> String {
    format!(
        "`{}` starts past the end of what it searches: its start is a position from `first` to one past `last`, where it can still find an empty match",
        m.name()
    )
}

use crate::builtins::Method;
use crate::span::Span;
use crate::value::{rt, RecordInfo, RecordValue, Value, R};

type Key = (Flavour, bool, Vec<u8>);

thread_local! {
    static COMPILED: RefCell<HashMap<Key, Rc<Program>>> = RefCell::new(HashMap::new());
}

/// The compiled program of `pattern`, compiled once.
fn program(flavour: Flavour, backtracking: bool, pattern: &[u8], span: Span) -> R<Rc<Program>> {
    let key = (flavour, backtracking, pattern.to_vec());
    if let Some(p) = COMPILED.with(|c| c.borrow().get(&key).cloned()) {
        return Ok(p);
    }
    let p = Rc::new(
        compile(pattern, flavour, backtracking, INSTRUCTIONS_MAX)
            .map_err(|e| rt("L1010", span, e.message()))?,
    );
    COMPILED.with(|c| c.borrow_mut().insert(key, p.clone()));
    Ok(p)
}

/// The characters of a text value: every character in use, or one.
fn chars(v: &Value, span: Span) -> R<Vec<u8>> {
    match v {
        Value::Char(c) => Ok(vec![*c]),
        Value::Array(items) => items
            .iter()
            .map(|i| match i {
                Value::Char(c) => Ok(*c),
                other => Err(rt(
                    "L1010",
                    span,
                    format!("expected text, found an array of {}s", other.kind()),
                )),
            })
            .collect(),
        other => Err(rt(
            "L1010",
            span,
            format!("expected text, found a {}", other.kind()),
        )),
    }
}

fn record(info: &Rc<RecordInfo>, fields: Vec<Value>) -> Value {
    Value::Record(Rc::new(RecordValue {
        info: info.clone(),
        fields,
    }))
}

fn recipe(
    records: &dyn Fn(&str) -> Option<Rc<RecordInfo>>,
    name: &str,
    span: Span,
) -> R<Rc<RecordInfo>> {
    records(name).ok_or_else(|| {
        rt(
            "L1010",
            span,
            format!("the language's recipe has no `{name}`"),
        )
    })
}

/// A `pattern_match` of the captures.
fn matched(
    caps: &Captures,
    records: &dyn Fn(&str) -> Option<Rc<RecordInfo>>,
    span: Span,
) -> R<Value> {
    let m = recipe(records, "pattern_match", span)?;
    let s = recipe(records, "pattern_span", span)?;
    let span_of = |start: usize, end: usize| {
        record(
            &s,
            vec![Value::Int(start as i64), Value::Int((end - start) as i64)],
        )
    };
    let groups: Vec<Value> = (1..=GROUPS)
        .map(|g| match (caps[2 * g], caps[2 * g + 1]) {
            (Some(a), Some(b)) => span_of(a, b),
            _ => Value::Null,
        })
        .collect();
    let (start, end) = (caps[0].unwrap_or(0), caps[1].unwrap_or(0));
    Ok(record(
        &m,
        vec![
            Value::Int(start as i64),
            Value::Int((end - start) as i64),
            Value::array(groups),
        ],
    ))
}

/// The characters or bytes a compiled pattern searches (LN-1836): text, a
/// single character, or bytes.
fn subject(v: &Value, span: Span) -> R<Vec<u8>> {
    match v {
        Value::Array(items) => items
            .iter()
            .map(|i| match i {
                Value::Char(c) => Ok(*c),
                Value::Bits { value, .. } => Ok(*value as u8),
                other => Err(rt(
                    "L1010",
                    span,
                    format!(
                        "expected text or bytes, found an array of {}s",
                        other.kind()
                    ),
                )),
            })
            .collect(),
        other => chars(other, span),
    }
}

/// The program a `compiled_pattern` holds (LN-1836), checked as it is
/// read. Only the compiler makes one (L1226), so a refusal here is the
/// compiler's mistake.
fn compiled(v: &Value, span: Span) -> R<Program> {
    let Value::Record(r) = v else {
        return Err(rt("L1010", span, "expected a `compiled_pattern`"));
    };
    let Some(Value::Array(items)) = r.fields.get(2) else {
        return Err(rt("L1010", span, "expected a `compiled_pattern`"));
    };
    let byte = |k: usize| match items.get(k) {
        Some(Value::Bits { value, .. }) => *value as u8,
        _ => 0,
    };
    let count = usize::from(byte(0)) | (usize::from(byte(1)) << 8);
    let bytes: Vec<u8> = (0..super::INSTRUCTION_BYTES * (count.min(INSTRUCTIONS_MAX) + 1))
        .map(byte)
        .collect();
    Program::decode(&bytes).map_err(|e| {
        rt(
            "L1060",
            span,
            format!("this `compiled_pattern` holds no program the searches can run: {e}"),
        )
    })
}

/// `t.find_basic(p)` and the others, on the VM.
pub fn run(
    m: Method,
    receiver: &Value,
    args: &[Value],
    records: &dyn Fn(&str) -> Option<Rc<RecordInfo>>,
    span: Span,
) -> R<Value> {
    let (p, backtracking, text) = if let Some(backtracking) = m.compiled() {
        let text = subject(receiver, span)?;
        let p = compiled(args.first().unwrap_or(&Value::Null), span)?;
        if p.backrefs && !backtracking {
            return Err(rt("L1061", span, back_reference_message(m)));
        }
        (Rc::new(p), backtracking, text)
    } else if let Some((flavour, backtracking)) = m.pattern() {
        let text = chars(receiver, span)?;
        let pattern = chars(args.first().unwrap_or(&Value::Null), span)?;
        (
            program(flavour, backtracking, &pattern, span)?,
            backtracking,
            text,
        )
    } else {
        return Err(rt(
            "L1010",
            span,
            format!("`{}` takes no pattern", m.name()),
        ));
    };
    if m.only_whether() {
        return Ok(Value::Bool(p.matches(&text)));
    }
    // LN-1838: a start, from `first` to one past `last`; LN-2084: then an
    // end, from the start to one past `last`.
    let ends = m.ends_at();
    let from = if m.starts_at() {
        let at = args.len().saturating_sub(if ends { 2 } else { 1 });
        match args.get(at) {
            Some(Value::Int(n)) if (0..=text.len() as i128).contains(&i128::from(*n)) => {
                *n as usize
            }
            Some(Value::Int(_)) => return Err(rt("L1062", span, start_message(m))),
            _ => return Err(rt("L1010", span, "a start is a whole number")),
        }
    } else {
        0
    };
    let end = if ends {
        match args.last() {
            Some(Value::Int(n))
                if (from as i128..=text.len() as i128).contains(&i128::from(*n)) =>
            {
                *n as usize
            }
            Some(Value::Int(_)) => return Err(rt("L1063", span, end_message(m))),
            _ => return Err(rt("L1010", span, "an end is a whole number")),
        }
    } else {
        text.len()
    };
    if !backtracking {
        return match p.search_within(&text, from, end) {
            Some(caps) => matched(&caps, records, span),
            None => Ok(Value::Null),
        };
    }
    let budget = match args.get(1) {
        Some(Value::Int(n)) if *n > 0 => *n as u64,
        _ => return Err(rt("L1010", span, "a budget is a positive whole number")),
    };
    let o = recipe(records, "backtracked_match", span)?;
    let member = |k: u32, name: &str, payload: Value| {
        record(
            &o,
            vec![
                Value::Choice {
                    index: k,
                    member: Rc::from(name),
                },
                payload,
            ],
        )
    };
    Ok(
        match p.search_backtracking_within(&text, from, end, budget) {
            Ok(Some(caps)) => member(
                0,
                "FOUND__BACKTRACKED_MATCH",
                matched(&caps, records, span)?,
            ),
            Ok(None) => member(1, "NOT_FOUND__BACKTRACKED_MATCH", Value::Null),
            Err(_) => member(2, "BUDGET_SPENT__BACKTRACKED_MATCH", Value::Null),
        },
    )
}
