//! Language-provided collections (R88, R92, R95), views (R84), and text
//! helpers, as the VM runs them.
//!
//! - A **queue** is a ring buffer of `capacity` slots: the oldest item is
//!   at `head`. Adding and removing at either end are O(1).
//! - A **set** or **map** keeps its items (a map: its keys, with a value
//!   beside each) in a sorted ring (`VecDeque`) and finds them by binary
//!   search, so a lookup is O(log n). Reading or removing the first or last
//!   is O(1), so a set drains as a priority queue in O(n) overall.
//!   Inserting shifts the items on the nearer side of the position, so it
//!   is O(n) (at most n/2 moves). Sorted order is by value (R88): numbers
//!   numerically, characters and text by ASCII, records field by field in
//!   declaration order (never memory layout), and choices by member order;
//!   or in a set's own order (R103, `Collection::compare`).

//! - No method changes its receiver (R92): `add`, `without_first`, and
//!   `without_last` give a changed copy. `q := q.add(x);` with the same
//!   variable on both sides changes `q` in place instead (`in_place`),
//!   which gives the same result without the copy.
//!
//! Nothing here hashes, so every run is deterministic. Capacities are
//! fixed when the collection is declared; adding to a full collection
//! stops with L1018, standing in for the proof that it never happens.

use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use crate::ast::OrderSpec;
use crate::builtins::Method;
use crate::diag::Diagnostic;
use crate::value::{self, rt, Arr, RecordInfo, Value, R};

use crate::names::{self, CollKind};
use crate::span::Span;

/// How a value is fitted when it is stored as a collection item, a map
/// key or value, or in a named text type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Any,
    /// A named text type of this many characters (R95): shorter text is
    /// padded with spaces, and a single character is a text of one.
    Text(usize),
    /// A bit pattern of this width.
    Bits(u8),
}

/// What a collection holds, from its name's unit, and a set's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    pub kind: CollKind,
    /// The item of a queue or set, or the key of a map.
    pub item: Fit,
    /// The value of a map.
    pub value: Fit,
    /// A set's own order (R103), or `None` for the default (R88).
    pub order: Option<Rc<[SortKey]>>,
}

/// One part of a set's order (R103): a record field (by its position in
/// the record), or the item itself, and its direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortKey {
    pub field: Option<usize>,
    pub descending: bool,
}

/// The sort keys of an `order (...)` clause on a set whose items are
/// records with these fields (lowercased, in declaration order), or
/// single values (`fields` is `None`). The checker has accepted the
/// clause (L0833).
pub fn sort_keys(order: &Option<OrderSpec>, fields: Option<&[String]>) -> Option<Rc<[SortKey]>> {
    let order = order.as_ref()?;
    let keys: Vec<SortKey> = order
        .keys
        .iter()
        .map(|k| SortKey {
            field: k
                .field
                .as_ref()
                .and_then(|f| fields.and_then(|fs| fs.iter().position(|x| *x == f.norm))),
            descending: k.descending == Some(true),
        })
        .collect();
    Some(Rc::from(keys))
}

/// The collection a declaration (or a parameter) named `norm` holds,
/// with its `order` (R103). `records` gives the fields of record items.
pub fn spec_with_order(
    norm: &str,
    order: &Option<OrderSpec>,
    texts: &HashMap<String, usize>,
    records: &HashMap<String, Rc<RecordInfo>>,
) -> Option<Spec> {
    let unit = names::unit(norm)?;
    let mut spec = spec_for(unit, texts)?;
    let fields = names::collection(unit)
        .and_then(|(_, inner)| records.get(inner))
        .map(|r| r.fields.as_slice());
    spec.order = sort_keys(order, fields);
    Some(spec)
}

/// The fit for values whose unit is `unit`.
pub fn fit_for(unit: &str, texts: &HashMap<String, usize>) -> Fit {
    if let Some(&n) = texts.get(unit) {
        return Fit::Text(n);
    }
    match unit {
        "bits8" | "byte" => Fit::Bits(8),
        "bits16" => Fit::Bits(16),
        "bits32" => Fit::Bits(32),
        "bits64" => Fit::Bits(64),
        _ => Fit::Any,
    }
}

/// The collection a unit names (`point_queue`, `wire_name_to_count_i_map`).
pub fn spec_for(unit: &str, texts: &HashMap<String, usize>) -> Option<Spec> {
    let (kind, inner) = names::collection(unit)?;
    if kind == CollKind::Map {
        let (key, value) = names::map_parts(inner)?;
        return Some(Spec {
            kind,
            item: fit_for(key, texts),
            value: fit_for(value, texts),
            order: None,
        });
    }
    Some(Spec {
        kind,
        item: fit_for(inner, texts),
        value: Fit::Any,
        order: None,
    })
}

/// The number of characters of the named text type that a value name
/// holds (`name__wire_name`, or nullable `name__wire_name_n`).
pub fn text_size(norm: &str, texts: &HashMap<String, usize>) -> Option<usize> {
    let unit = names::unit(norm)?;
    let base = unit.strip_suffix("_n").unwrap_or(unit);
    texts.get(base).copied()
}

/// Does a parameter named `norm` with `dims` dimensions take text
/// (`name__text[]`, `name__character[]`), so that a single character passed
/// to it is a text of one (R21)?
/// A text literal with holes, formatted (LN-253): `texts` are its parts in
/// order, `None` for each hole, filled from `values` in order. A whole
/// number shows in decimal (`-` only if negative), a character as it is,
/// and text without its padding (R21). With `cap` (used as a value) the
/// result is text of that many characters, padded with spaces; without
/// (written by `write_output`) it is exactly as long as it is. `dens` has
/// each hole's fixed-point delta 1/N (0: not fixed point): a fixed-point
/// value shows its exact decimal (`fixed::show`, LN-108).
pub fn holes_text(
    texts: &[Option<&str>],
    values: Vec<Value>,
    cap: Option<usize>,
    plans: &[Option<crate::formats::Plan>],
    dens: &[u64],
) -> Value {
    let mut out: Vec<u8> = Vec::new();
    let mut values = values.into_iter();
    let mut plans = plans.iter();
    let mut dens = dens.iter().copied();
    for t in texts {
        let plan = match t {
            Some(_) => None,
            None => plans.next().and_then(|p| p.as_ref()),
        };
        match t {
            Some(t) => out.extend_from_slice(t.as_bytes()),
            // A bakery format (LN-484).
            None if plan.is_some() => {
                dens.next();
                if let (Some(v), Some(p)) = (values.next(), plan) {
                    out.extend_from_slice(&crate::formats::show(&v, p));
                }
            }
            None => match (values.next(), dens.next().unwrap_or(0)) {
                (Some(Value::Int(n)), den) if den > 0 => {
                    out.extend_from_slice(crate::fixed::show(n, den).as_bytes())
                }
                (value, _) => holes_value(&mut out, value),
            },
        }
    }
    if let Some(n) = cap {
        if out.len() < n {
            out.resize(n, b' ');
        }
    }
    Value::array(out.into_iter().map(Value::Char).collect())
}

/// One hole's value that isn't fixed point, appended to `out`.
fn holes_value(out: &mut Vec<u8>, value: Option<Value>) {
    match value {
        Some(Value::Int(n)) => out.extend_from_slice(n.to_string().as_bytes()),
        // Its exact value (`floats::show`).
        Some(Value::Float(x)) => out.extend_from_slice(crate::floats::show(x).as_bytes()),
        Some(Value::Float32(x)) => {
            out.extend_from_slice(crate::floats::show(f64::from(x)).as_bytes())
        }
        Some(Value::Char(c)) => out.push(c),
        Some(Value::Array(items)) => {
            let start = out.len();
            out.extend(items.iter().map(|v| match v {
                Value::Char(c) => *c,
                _ => b' ',
            }));
            while out.len() > start && out.last() == Some(&b' ') {
                out.pop();
            }
        }
        Some(other) => out.extend_from_slice(other.display().as_bytes()),
        None => {}
    }
}

pub fn is_text_param(norm: &str, dims: usize) -> bool {
    dims == 1 && matches!(names::unit(norm), Some("text" | "character"))
}

/// A single character passed where text is expected becomes a text of one.
pub fn char_as_text(v: Value) -> Value {
    match v {
        Value::Char(c) => Value::array(vec![Value::Char(c)]),
        other => other,
    }
}

pub fn fit(f: Fit, v: Value, span: Span) -> R<Value> {
    match f {
        Fit::Any => Ok(v.kept()),
        Fit::Text(n) => fit_text(v, n, span),
        Fit::Bits(w) => value::size_bits(v, w, span),
    }
}

/// Fit a value into a text of exactly `n` characters: pad shorter text
/// with spaces (R21). Longer text is an error, never truncated.
pub fn fit_text(v: Value, n: usize, span: Span) -> R<Value> {
    match v {
        Value::Null => Ok(Value::Null),
        Value::Char(c) => fit_text(Value::array(vec![Value::Char(c)]), n, span),
        Value::Array(mut items) if items.iter().all(|x| matches!(x, Value::Char(_))) => {
            if items.len() == n {
                // Already fitted: keep sharing it (a view's window is
                // copied, so a kept text never holds its array alive).
                return Ok(Value::Array(items).kept());
            }

            if items.len() > n {
                return Err(rt(
                    "L1011",
                    span,
                    format!(
                        "text of {} characters doesn't fit in a text of {n}",
                        items.len()
                    ),
                )
                .with_help("text longer than its type is never truncated silently"));
            }
            items.resize(n, Value::Char(b' '));
            Ok(Value::Array(items))
        }
        other => Err(rt(
            "L1010",
            span,
            format!("expected text, found a {}", other.kind()),
        )),
    }
}

/// `fit_text` on every element `depth` arrays down (an array of a named
/// text type).
pub fn fit_text_at(v: Value, depth: usize, n: usize, span: Span) -> R<Value> {
    if depth == 0 {
        return fit_text(v, n, span);
    }
    match v {
        // Already fitted (a parameter passed on, say): keep sharing it.
        Value::Array(items) if items.iter().all(|i| fitted(i, depth - 1, n)) => {
            Ok(Value::Array(items))
        }
        Value::Array(items) => Ok(Value::array(
            items
                .into_vec()
                .into_iter()
                .map(|i| fit_text_at(i, depth - 1, n, span))
                .collect::<R<Vec<_>>>()?,
        )),
        other => Ok(other),
    }
}

/// Is `v` already texts of exactly `n` characters, `depth` arrays down?
fn fitted(v: &Value, depth: usize, n: usize) -> bool {
    match v {
        Value::Array(items) if depth == 0 => {
            items.len() == n && items.iter().all(|x| matches!(x, Value::Char(_)))
        }
        Value::Array(items) => items.iter().all(|i| fitted(i, depth - 1, n)),
        _ => false,
    }
}

/// The order of sets and map keys (R88). `null` (a nullable field of a
/// record) comes before any value.
pub fn order(a: &Value, b: &Value, span: Span) -> R<Ordering> {
    Ok(match (a, b) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Less,
        (_, Value::Null) => Ordering::Greater,
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Char(x), Value::Char(y)) => x.cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Bits { value: x, .. }, Value::Bits { value: y, .. }) => x.cmp(y),
        (Value::Choice { index: x, .. }, Value::Choice { index: y, .. }) => x.cmp(y),
        (Value::Array(x), Value::Array(y)) => {
            for (p, q) in x.iter().zip(y.iter()) {
                let o = order(p, q, span)?;
                if o != Ordering::Equal {
                    return Ok(o);
                }
            }
            x.len().cmp(&y.len())
        }
        // Field by field, in declaration order.
        (Value::Record(x), Value::Record(y)) if x.info.name == y.info.name => {
            for (p, q) in x.fields.iter().zip(&y.fields) {
                let o = order(p, q, span)?;
                if o != Ordering::Equal {
                    return Ok(o);
                }
            }
            Ordering::Equal
        }
        _ => {
            return Err(rt(
                "L1010",
                span,
                format!("cannot order a {} and a {}", a.kind(), b.kind()),
            ))
        }
    })
}

/// A queue, set, or map with a fixed capacity.
#[derive(Debug, Clone, PartialEq)]
pub struct Collection {
    pub spec: Spec,
    pub capacity: usize,
    /// A queue: a ring buffer of `capacity` slots, the oldest item at
    /// `head`. A set or map: the items (keys) in sorted order, in a ring
    /// of its own, so removing the smallest or largest moves nothing.
    items: VecDeque<Value>,
    head: usize,
    count: usize,
    /// A map: the value of each key, in the same order as `items`.
    values: VecDeque<Value>,
}

impl Collection {
    pub fn new(spec: Spec, capacity: usize) -> Collection {
        let items = match spec.kind {
            CollKind::Queue => VecDeque::from(vec![Value::Null; capacity]),
            CollKind::Set | CollKind::Map => VecDeque::with_capacity(capacity),
        };
        let values = match spec.kind {
            CollKind::Map => VecDeque::with_capacity(capacity),
            _ => VecDeque::new(),
        };
        Collection {
            spec,
            capacity,
            items,
            head: 0,
            count: 0,
            values,
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn kind_word(&self) -> &'static str {
        self.spec.kind.word()
    }

    fn full(&self, span: Span) -> Diagnostic {
        rt(
            "L1018",
            span,
            format!(
                "the {} is full: it holds at most {} items",
                self.kind_word(),
                self.capacity
            ),
        )
        .with_help(
            "the prover will rule this out at compile time; until then, declare a larger capacity",
        )
    }

    /// How two items (keys) compare in this collection: by the set's own
    /// order (R103), or by `order` (R88). A key compares a record field,
    /// or the whole item, and a descending key reverses it.
    fn compare(&self, a: &Value, b: &Value, span: Span) -> R<Ordering> {
        let Some(keys) = &self.spec.order else {
            return order(a, b, span);
        };
        for k in keys.iter() {
            let o = match (k.field, a, b) {
                (Some(f), Value::Record(x), Value::Record(y)) => {
                    match (x.fields.get(f), y.fields.get(f)) {
                        (Some(p), Some(q)) => order(p, q, span)?,
                        _ => return Err(rt("L1010", span, "a set's order names a missing field")),
                    }
                }
                (Some(_), _, _) => {
                    return Err(rt(
                        "L1010",
                        span,
                        format!("cannot order a {} and a {} by a field", a.kind(), b.kind()),
                    ))
                }
                (None, _, _) => order(a, b, span)?,
            };
            let o = if k.descending { o.reverse() } else { o };
            if o != Ordering::Equal {
                return Ok(o);
            }
        }
        Ok(Ordering::Equal)
    }

    /// Binary search: `Ok(position)` of `key`, or `Err(position)` where it
    /// would go.
    fn search(&self, key: &Value, span: Span) -> R<Result<usize, usize>> {
        let (mut low, mut high) = (0, self.count);
        while low < high {
            let middle = low + (high - low) / 2;
            match self.compare(&self.items[middle], key, span)? {
                Ordering::Less => low = middle + 1,
                Ordering::Greater => high = middle,
                Ordering::Equal => return Ok(Ok(middle)),
            }
        }
        Ok(Err(low))
    }

    /// `add(item)`: at the end of a queue, or in its place in a set (an
    /// item already in a set is not added again).
    pub fn add(&mut self, item: Value, span: Span) -> R<()> {
        let item = fit(self.spec.item, item, span)?;
        match self.spec.kind {
            CollKind::Queue => {
                if self.count == self.capacity {
                    return Err(self.full(span));
                }
                let at = (self.head + self.count) % self.capacity;
                self.items[at] = item;
                self.count += 1;
                Ok(())
            }
            CollKind::Set => match self.search(&item, span)? {
                Ok(_) => Ok(()),
                Err(at) => {
                    if self.count == self.capacity {
                        return Err(self.full(span));
                    }
                    // O(n): the items on the nearer side of `at` move one place.
                    self.items.insert(at, item);
                    self.count += 1;
                    Ok(())
                }
            },
            CollKind::Map => Err(rt("L1010", span, "a map adds with `m[key] := value;`")),
        }
    }

    /// The position of the first or last item, if there is one.
    fn end(&self, last: bool) -> Option<usize> {
        if self.count == 0 {
            return None;
        }
        Some(match (self.spec.kind, last) {
            (CollKind::Queue, false) => self.head,
            (CollKind::Queue, true) => (self.head + self.count - 1) % self.capacity,
            (_, false) => 0,
            (_, true) => self.count - 1,
        })
    }

    /// `first()` / `last()`: the item (a map: the value), or null if
    /// empty.
    pub fn peek(&self, last: bool) -> Value {
        match self.end(last) {
            None => Value::Null,
            Some(at) if self.spec.kind == CollKind::Map => self.values[at].clone(),
            Some(at) => self.items[at].clone(),
        }
    }

    /// Remove the first or last item and return it (a map: its value), or
    /// null if empty: `without_first()` / `without_last()` in place.
    pub fn take(&mut self, last: bool) -> Value {
        let Some(at) = self.end(last) else {
            return Value::Null;
        };
        self.count -= 1;
        match self.spec.kind {
            CollKind::Queue => {
                if !last {
                    self.head = (self.head + 1) % self.capacity;
                }
                std::mem::replace(&mut self.items[at], Value::Null)
            }
            // O(1) at either end: the ring's start moves instead.
            CollKind::Set => self.items.remove(at).unwrap_or(Value::Null),
            CollKind::Map => {
                self.items.remove(at);
                self.values.remove(at).unwrap_or(Value::Null)
            }
        }
    }

    /// `s.index_of(item)`: the item's position in sorted order, or null.
    pub fn index_of(&self, item: Value, span: Span) -> R<Value> {
        let item = fit(self.spec.item, item, span)?;
        Ok(match self.search(&item, span)? {
            Ok(at) => Value::Int(at as i64),
            Err(_) => Value::Null,
        })
    }

    /// `s.contains(item)`, or `m.contains(key)`: whether it is there.
    pub fn contains(&self, item: Value, span: Span) -> R<Value> {
        let item = fit(self.spec.item, item, span)?;
        Ok(Value::Bool(self.search(&item, span)?.is_ok()))
    }

    /// `m[key]`: the value, or null if the key is missing.
    pub fn get(&self, key: Value, span: Span) -> R<Value> {
        let key = fit(self.spec.item, key, span)?;
        Ok(match self.search(&key, span)? {
            Ok(at) => self.values[at].clone(),
            Err(_) => Value::Null,
        })
    }

    /// `m[key] := value;`: update the key's value, or insert the key.
    pub fn set(&mut self, key: Value, value: Value, span: Span) -> R<()> {
        let key = fit(self.spec.item, key, span)?;
        let value = fit(self.spec.value, value, span)?;
        match self.search(&key, span)? {
            Ok(at) => {
                let slot = &mut self.values[at];
                value::store_into(slot, value, span)
            }
            Err(at) => {
                if self.count == self.capacity {
                    return Err(self.full(span));
                }
                // O(n): the keys on the nearer side of `at` move one place.
                self.items.insert(at, key);
                self.values.insert(at, value);
                self.count += 1;
                Ok(())
            }
        }
    }

    /// The items in iteration order: a queue oldest first, a set in
    /// sorted order, a map's keys in sorted order.
    pub fn items(&self) -> Vec<Value> {
        match self.spec.kind {
            CollKind::Queue => (0..self.count)
                .map(|k| self.items[(self.head + k) % self.capacity].clone())
                .collect(),
            CollKind::Set | CollKind::Map => self.items.iter().cloned().collect(),
        }
    }

    /// `a := b;` between collections: copy the items; `a` keeps its own
    /// capacity.
    pub fn assign(&mut self, other: &Collection, span: Span) -> R<()> {
        if other.spec.kind != self.spec.kind {
            return Err(rt(
                "L1010",
                span,
                format!(
                    "cannot store a {} where a {} is held",
                    other.kind_word(),
                    self.kind_word()
                ),
            ));
        }
        if other.count > self.capacity {
            return Err(self.full(span));
        }
        let mut fresh = Collection::new(self.spec.clone(), self.capacity);
        match self.spec.kind {
            CollKind::Queue => {
                for (k, item) in other.items().into_iter().enumerate() {
                    fresh.items[k] = item;
                }
            }
            CollKind::Set | CollKind::Map => {
                fresh.items = other.items.clone();
                fresh.values = other.values.clone();
            }
        }
        fresh.count = other.count;
        *self = fresh;
        Ok(())
    }

    pub fn display(&self) -> String {
        let keys = self.items();
        let parts: Vec<String> = match self.spec.kind {
            CollKind::Map => keys
                .iter()
                .zip(&self.values)
                .map(|(k, v)| format!("{} := {}", k.display(), v.display()))
                .collect(),
            _ => keys.iter().map(Value::display).collect(),
        };
        format!("{{{}}}", parts.join(", "))
    }
}

/// The items a for-each visits (R76): an array's elements, or a
/// collection's items in order (a map: its keys).
pub fn items_of(v: Value, span: Span) -> R<Arr> {
    match v {
        Value::Array(items) => Ok(items),
        Value::Collection(c) => Ok(Arr::new(c.items())),
        v => Err(rt(
            "L1010",
            span,
            format!(
                "`for ... in` needs an array or a collection, found a {}",
                v.kind()
            ),
        )),
    }
}

/// One bracket of a view, evaluated (R84): an index, which drops its
/// dimension, or a range's start and length (`None`: to the end).
#[derive(Debug, Clone, Copy)]
pub enum Cut {
    Index(i64),
    Range(i64, Option<i64>),
}

/// A view's bracket, checked against its dimension.
#[derive(Debug, Clone, Copy)]
pub enum Sel {
    Index(usize),
    Range(usize, usize),
}

/// Check a view's brackets against the dimensions of `base`, in order
/// (L1001): each range inside its dimension, each index a position of
/// it. Every row of a dimension has the same length, so a dimension's
/// length is any row's, or the row an empty view keeps (LN-433).
pub fn view_cuts(base: &Value, cuts: &[Cut], span: Span) -> R<Vec<Sel>> {
    let mut sels = Vec::with_capacity(cuts.len());
    // `None` when no row of the dimension before is known (an array that
    // never had one): those after it have no positions.
    let mut at = Some(base);
    for &cut in cuts {
        let n = match at {
            Some(Value::Array(items)) => items.len() as i64,
            None => 0,
            Some(v) => {
                return Err(rt(
                    "L1010",
                    span,
                    format!("a view needs an array, found a {}", v.kind()),
                ))
            }
        };
        sels.push(match cut {
            Cut::Index(i) => {
                if i < 0 || i >= n {
                    return Err(rt("L1001", span, crate::value::outside(i, n as usize)));
                }
                Sel::Index(i as usize)
            }
            Cut::Range(start, length) => {
                if start < 0 || start > n {
                    return Err(rt(
                        "L1001",
                        span,
                        format!("a view starts at {start}, outside 0..{n}"),
                    ));
                }
                let length = length.unwrap_or(n - start);
                if length < 0 || length > n - start {
                    return Err(rt(
                        "L1001",
                        span,
                        format!(
                            "the view from position {start}, {length} long, goes past the end of an array of {n}"
                        ),
                    ));
                }
                Sel::Range(start as usize, length as usize)
            }
        });
        // The next dimension's length is any row's, even when this one
        // is empty (LN-433).
        at = match at {
            Some(Value::Array(items)) => items.shape_row(),
            _ => None,
        };
    }
    Ok(sels)
}

/// The view `sels` selects in `base` (R84). A window of one dimension
/// shares its array's items (a pointer and a length); a view of more
/// dimensions holds a window of each row it takes, so no element is
/// copied; a column holds its elements, one from each row.
pub fn view_read(base: &Value, sels: &[Sel]) -> Value {
    let Some((sel, rest)) = sels.split_first() else {
        return base.clone();
    };
    let Value::Array(items) = base else {
        return Value::array(Vec::new());
    };
    match *sel {
        Sel::Index(i) => view_read(&items[i], rest),
        Sel::Range(s, l) if rest.is_empty() => Value::Array(items.window(s, l)),
        // No rows: the view keeps the shape of one, so its later
        // dimensions keep their lengths (LN-433).
        Sel::Range(_, 0) => match items.shape_row() {
            Some(row) => Value::Array(Arr::empty_like(view_read(row, rest))),
            None => Value::array(Vec::new()),
        },
        Sel::Range(s, l) => Value::array((s..s + l).map(|k| view_read(&items[k], rest)).collect()),
    }
}

/// Write `value` into the view `sels` selects in `place` (R84, R113): a
/// view assigned to changes its array's elements. `value` has the view's
/// shape; text is padded as any text is (R21), and another length is
/// L1011.
pub fn view_write(place: &mut Value, sels: &[Sel], value: Value, span: Span) -> R<()> {
    let Some((sel, rest)) = sels.split_first() else {
        return value::store_into(place, value, span);
    };
    let Value::Array(items) = place else {
        return Err(rt("L1010", span, "a view needs an array"));
    };
    match *sel {
        Sel::Index(i) => view_write(&mut items.make_mut()[i], rest, value, span),
        Sel::Range(s, l) if rest.is_empty() => {
            // The window as an array, stored into as an array is (text
            // padded, lengths checked), then written back.
            let mut window = Value::array(items[s..s + l].to_vec());
            value::store_into(&mut window, value, span)?;
            let Value::Array(new) = window else {
                unreachable!("an array stays an array")
            };
            let items = items.make_mut();
            for (k, v) in new.iter().enumerate() {
                items[s + k] = v.clone();
            }
            Ok(())
        }
        Sel::Range(s, l) => {
            let rows = match value {
                Value::Array(rows) => rows,
                v => {
                    return Err(rt(
                        "L1010",
                        span,
                        format!("cannot store a {} where an array is held", v.kind()),
                    ))
                }
            };
            if rows.len() != l {
                return Err(rt(
                    "L1011",
                    span,
                    format!("cannot store {} items into an array of {l}", rows.len()),
                )
                .with_help("text longer than its array is never truncated silently"));
            }
            let items = items.make_mut();
            for (k, row) in rows.iter().enumerate() {
                view_write(&mut items[s + k], rest, row.clone(), span)?;
            }
            Ok(())
        }
    }
}

/// The characters of a text that are data. Trailing spaces are padding
/// (R21), so they never match; a single character is itself, even a space.
fn text_bytes(v: &Value, span: Span) -> R<Vec<u8>> {
    match v {
        Value::Char(c) => Ok(vec![*c]),
        Value::Array(items) => {
            let mut bytes = Vec::with_capacity(items.len());
            for item in items.iter() {
                match item {
                    Value::Char(c) => bytes.push(*c),
                    other => {
                        return Err(rt(
                            "L1010",
                            span,
                            format!("expected text, found an array of {}s", other.kind()),
                        ))
                    }
                }
            }
            while bytes.last() == Some(&b' ') {
                bytes.pop();
            }
            Ok(bytes)
        }
        other => Err(rt(
            "L1010",
            span,
            format!("expected text, found a {}", other.kind()),
        )),
    }
}

/// A text read in place (a view of a large array is not copied, R84): a
/// single character, or an array of characters.
struct TextRef<'v> {
    one: [Value; 1],
    items: Option<&'v [Value]>,
}

impl<'v> TextRef<'v> {
    fn of(v: &'v Value, span: Span) -> R<TextRef<'v>> {
        match v {
            Value::Char(c) => Ok(TextRef {
                one: [Value::Char(*c)],
                items: None,
            }),
            Value::Array(items) => Ok(TextRef {
                one: [Value::Null],
                items: Some(&items[..]),
            }),
            other => Err(rt(
                "L1010",
                span,
                format!("expected text, found a {}", other.kind()),
            )),
        }
    }

    fn items(&self) -> &[Value] {
        self.items.unwrap_or(&self.one)
    }

    fn len(&self) -> usize {
        self.items().len()
    }

    /// The character at `i` (below `len()`).
    fn at(&self, i: usize, span: Span) -> R<u8> {
        match &self.items()[i] {
            Value::Char(c) => Ok(*c),
            other => Err(rt(
                "L1010",
                span,
                format!("expected text, found an array of {}s", other.kind()),
            )),
        }
    }

    /// Does `p` match at `i`?
    fn matches(&self, i: usize, p: &[u8], span: Span) -> R<bool> {
        for (k, &b) in p.iter().enumerate() {
            if self.at(i + k, span)? != b {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Is position `i` data, before the trailing spaces (R21)? Only the
    /// characters from `i` on are read, so a check near the start of a
    /// long text is quick.
    fn is_data(&self, i: usize, span: Span) -> R<bool> {
        if self.items.is_none() {
            return Ok(i == 0);
        }
        for k in i..self.len() {
            if self.at(k, span)? != b' ' {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The used length: up to the last character that isn't a space.
    fn used(&self, span: Span) -> R<usize> {
        if self.items.is_none() {
            return Ok(1);
        }
        let mut n = self.len();
        while n > 0 && self.at(n - 1, span)? == b' ' {
            n -= 1;
        }
        Ok(n)
    }
}

/// `t.find(other)`: the first position of `other` in `t`. The text is
/// read in place from its start, so finding a line break near the start
/// of a long text costs only the characters up to it: a match counts if
/// its last character is data (trailing spaces are padding, R21), which
/// is only in doubt for a pattern ending in a space.
pub fn find(t: &Value, other: &Value, span: Span) -> R<Option<usize>> {
    let p = text_bytes(other, span)?;
    let t = TextRef::of(t, span)?;
    if p.is_empty() {
        return Ok(Some(0));
    }
    if p.len() > t.len() {
        return Ok(None);
    }
    for i in 0..=t.len() - p.len() {
        if t.matches(i, &p, span)? {
            // A later match ends later, so if this one runs into the
            // padding, so does every later one.
            return Ok(t.is_data(i + p.len() - 1, span)?.then_some(i));
        }
    }
    Ok(None)
}

/// `t.find_last(other)`: the last position of `other` in `t`.
pub fn find_last(t: &Value, other: &Value, span: Span) -> R<Option<usize>> {
    let p = text_bytes(other, span)?;
    let t = TextRef::of(t, span)?;
    let used = t.used(span)?;
    if p.len() > used {
        return Ok(None);
    }
    for i in (0..=used - p.len()).rev() {
        if t.matches(i, &p, span)? {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// `t.starts_with(other)`, read in place like `find`.
pub fn starts_with(t: &Value, other: &Value, span: Span) -> R<bool> {
    let p = text_bytes(other, span)?;
    let t = TextRef::of(t, span)?;
    if p.is_empty() {
        return Ok(true);
    }
    Ok(p.len() <= t.len() && t.matches(0, &p, span)? && t.is_data(p.len() - 1, span)?)
}

/// `t.parse_integer()`: an optional sign (`-` or `+`) and digits at the
/// start of `t`, stopping at the first character that isn't a digit.
/// `None` if there are no digits, or if they don't fit 64 bits
/// (-9_223_372_036_854_775_808 to 9_223_372_036_854_775_807). Only those
/// characters are read.
pub fn parse_integer(t: &Value, span: Span) -> R<Option<i64>> {
    let t = TextRef::of(t, span)?;
    let mut bytes = Vec::new();
    for i in 0..t.len() {
        let b = t.at(i, span)?;
        let sign = i == 0 && (b == b'-' || b == b'+');
        if !sign && !b.is_ascii_digit() {
            break;
        }
        bytes.push(b);
    }
    let negative = bytes.first() == Some(&b'-');
    let signed = negative || bytes.first() == Some(&b'+');
    let digits = &bytes[usize::from(signed)..];
    let count = digits.len();
    if count == 0 {
        return Ok(None);
    }
    // Digits that don't fit 64 bits are not a number: null, so the program
    // validates input where it reads it (R100). Counted exactly (in 128
    // bits) up to just past the 64-bit range.
    let mut value: i128 = 0;
    for d in &digits[..count] {
        value = value * 10 + i128::from(d - b'0');
        if value > 1 << 63 {
            return Ok(None);
        }
    }
    let value = if negative { -value } else { value };
    Ok(i64::try_from(value).ok())
}

/// `character_from_code(n)`: the ASCII character with code `n`.
pub fn character_from_code(n: i64, span: Span) -> R<Value> {
    if (0..=127).contains(&n) {
        Ok(Value::Char(n as u8))
    } else {
        Err(rt(
            "L1019",
            span,
            format!("{n} is not an ASCII code (0..127)"),
        ))
    }
}

fn collection(v: &Value, m: Method, span: Span) -> R<&Collection> {
    match v {
        Value::Collection(c) => Ok(c),
        other => Err(rt(
            "L1010",
            span,
            format!(
                "`{}` needs a collection, found a {}",
                m.name(),
                other.kind()
            ),
        )),
    }
}

/// A language-provided method (R85 call style). None changes its
/// receiver: `add` and the `without_*` methods give a changed copy.
pub fn read(m: Method, receiver: &Value, args: &[Value], span: Span) -> R<Value> {
    let arg = |k: usize| args.get(k).cloned().unwrap_or(Value::Null);
    match m {
        Method::First | Method::Last => Ok(collection(receiver, m, span)?.peek(m == Method::Last)),
        Method::IndexOf => collection(receiver, m, span)?.index_of(arg(0), span),
        Method::Contains => collection(receiver, m, span)?.contains(arg(0), span),
        Method::StartsWith => Ok(Value::Bool(starts_with(receiver, &arg(0), span)?)),

        Method::Find => Ok(match find(receiver, &arg(0), span)? {
            Some(at) => Value::Int(at as i64),
            None => Value::Null,
        }),
        Method::FindLast => Ok(match find_last(receiver, &arg(0), span)? {
            Some(at) => Value::Int(at as i64),
            None => Value::Null,
        }),
        Method::ParseInteger => Ok(match parse_integer(receiver, span)? {
            Some(n) => Value::Int(n),
            None => Value::Null,
        }),
        Method::Add | Method::WithoutFirst | Method::WithoutLast => {
            let mut copy = receiver.clone();
            in_place(m, &mut copy, args.to_vec(), span)?;
            Ok(copy)
        }
        // A channel's count lives with the running tasks (`tasks.rs`),
        // which the VM asks before it gets here.
        Method::Dropped => Err(rt(
            "L1010",
            span,
            "`dropped` needs a channel of a running task",
        )),
    }
}

/// `x := x.add(item);`, `x := x.without_first();`, `x := x.without_last();`
/// with the same variable on both sides: change `x` in place, without
/// copying it (R92). The result is the same as storing the changed copy.
pub fn in_place(m: Method, receiver: &mut Value, args: Vec<Value>, span: Span) -> R<()> {
    let Value::Collection(c) = receiver else {
        return Err(rt(
            "L1010",
            span,
            format!(
                "`{}` needs a collection, found a {}",
                m.name(),
                receiver.kind()
            ),
        ));
    };
    let c = Rc::make_mut(c);
    match m {
        Method::Add => c.add(args.into_iter().next().unwrap_or(Value::Null), span),
        Method::WithoutFirst | Method::WithoutLast => {
            c.take(m == Method::WithoutLast);
            Ok(())
        }
        _ => Err(rt(
            "L1010",
            span,
            format!("`{}` doesn't give a collection", m.name()),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Value {
        Value::array(s.bytes().map(Value::Char).collect())
    }

    #[test]
    fn text_helpers_ignore_trailing_padding() {
        let s = Span::default();
        let t = text("ab cd   ");
        assert_eq!(find(&t, &text("cd"), s).unwrap(), Some(3));
        assert_eq!(find(&t, &Value::Char(b' '), s).unwrap(), Some(2));
        assert_eq!(find(&text("ab  "), &Value::Char(b' '), s).unwrap(), None);
        assert_eq!(
            find_last(&text("a-b-c  "), &Value::Char(b'-'), s).unwrap(),
            Some(3)
        );
        assert_eq!(find_last(&text("abab"), &text("ab  "), s).unwrap(), Some(2));
        assert_eq!(
            find_last(&text("ab  "), &Value::Char(b' '), s).unwrap(),
            None
        );
        assert_eq!(find_last(&text("a"), &text("ab"), s).unwrap(), None);
        assert_eq!(parse_integer(&text("-42,7"), s).unwrap(), Some(-42));
        assert_eq!(parse_integer(&text("x1"), s).unwrap(), None);
        assert_eq!(parse_integer(&text("-"), s).unwrap(), None);
        assert_eq!(parse_integer(&text("+42,7"), s).unwrap(), Some(42));
        assert_eq!(parse_integer(&text("+"), s).unwrap(), None);
        assert_eq!(parse_integer(&text("+-1"), s).unwrap(), None);
    }

    #[test]
    fn queue_is_a_ring_buffer() {
        let s = Span::default();
        let spec = Spec {
            kind: CollKind::Queue,
            item: Fit::Any,
            value: Fit::Any,
            order: None,
        };
        let mut q = Collection::new(spec, 2);
        q.add(Value::Int(1), s).unwrap();
        q.add(Value::Int(2), s).unwrap();
        assert_eq!(q.add(Value::Int(3), s).unwrap_err().code, "L1018");
        assert_eq!(q.take(false), Value::Int(1));
        q.add(Value::Int(3), s).unwrap();
        assert_eq!(q.items(), vec![Value::Int(2), Value::Int(3)]);
        assert_eq!(q.take(true), Value::Int(3));
        assert_eq!(q.take(true), Value::Int(2));
        assert_eq!(q.take(true), Value::Null);
    }
}
