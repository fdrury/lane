//! The pattern methods as the VM runs them (LN-476): the pattern, checked
//! when compiling, is compiled once and kept; the match becomes a
//! `pattern_match` of the language's recipe, or null, and a backtracking
//! search's result a `backtracked_match` (lowered to its record, as every
//! outcome is, `outcomes.rs`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::{compile, Captures, Flavour, Program, GROUPS, INSTRUCTIONS_MAX};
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

/// `t.find_basic(p)` and the others, on the VM.
pub fn run(
    m: Method,
    receiver: &Value,
    args: &[Value],
    records: &dyn Fn(&str) -> Option<Rc<RecordInfo>>,
    span: Span,
) -> R<Value> {
    let Some((flavour, backtracking)) = m.pattern() else {
        return Err(rt(
            "L1010",
            span,
            format!("`{}` takes no pattern", m.name()),
        ));
    };
    let text = chars(receiver, span)?;
    let pattern = chars(args.first().unwrap_or(&Value::Null), span)?;
    let p = program(flavour, backtracking, &pattern, span)?;
    if !backtracking {
        return match p.search(&text) {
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
    Ok(match p.search_backtracking(&text, budget) {
        Ok(Some(caps)) => member(
            0,
            "FOUND__BACKTRACKED_MATCH",
            matched(&caps, records, span)?,
        ),
        Ok(None) => member(1, "NOT_FOUND__BACKTRACKED_MATCH", Value::Null),
        Err(_) => member(2, "BUDGET_SPENT__BACKTRACKED_MATCH", Value::Null),
    })
}
