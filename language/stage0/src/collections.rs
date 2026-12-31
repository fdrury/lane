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

/// A text literal with holes, formatted (LN-253): `texts` are its parts in
/// order, `None` for each hole, filled from `values` in order. A whole
/// number shows in decimal (`-` only if negative), a character as it is,
/// text as its characters in use, and a character array as all of its
/// characters (LN-234). With `cap` (used as a value) the result is text
/// of that capacity; without (written by `write_output`) its capacity is
/// its length. `dens` has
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
                    out.extend_from_slice(crate::fixed::show(i128::from(n), den).as_bytes())
                }
                (Some(Value::Wide(n)), den) if den > 0 => {
                    out.extend_from_slice(crate::fixed::show(n, den).as_bytes())
                }
                (value, _) => holes_value(&mut out, value),
            },
        }
    }
    let cap = cap.unwrap_or(out.len());
    Value::text(&out, cap)
}

/// One hole's value that isn't fixed point, appended to `out`.
fn holes_value(out: &mut Vec<u8>, value: Option<Value>) {
    match value {
        Some(Value::Int(n)) => out.extend_from_slice(n.to_string().as_bytes()),
        Some(Value::Wide(n)) => out.extend_from_slice(n.to_string().as_bytes()),
        // Its exact value (`floats::show`).
        Some(Value::Float(x)) => out.extend_from_slice(crate::floats::show(x).as_bytes()),
        Some(Value::Float32(x)) => {
            out.extend_from_slice(crate::floats::show(f64::from(x)).as_bytes())
        }
        Some(Value::Char(c)) => out.push(c),
        Some(Value::Array(items)) => {
            out.extend(items.iter().map(|v| match v {
                Value::Char(c) => *c,
                _ => b' ',
            }));
        }
        Some(other) => out.extend_from_slice(other.display().as_bytes()),
        None => {}
    }
}

/// Does a parameter named `norm` with `dims` dimensions take text or
/// characters (`name__text[]`, `name__character[]`), so that a single
/// character passed to it is a text, or an array, of one (R21)?
pub fn is_text_param(norm: &str, dims: usize) -> bool {
    dims == 1 && matches!(names::unit(norm), Some("text" | "character"))
}

/// A single character passed where text is expected becomes a text of
/// one; where characters are expected, an array of one.
pub fn char_as_text(v: Value, text: bool) -> Value {
    match v {
        Value::Char(c) if text => Value::text_of(&[c]),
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

/// Fit a value into a text of capacity `n` (a named text type, R95): a
/// single character is a text of one, and text with more than `n`
/// characters stops (L1011), never cut (LN-232).
pub fn fit_text(v: Value, n: usize, span: Span) -> R<Value> {
    match v {
        Value::Null => Ok(Value::Null),
        Value::Char(c) => fit_text(Value::text_of(&[c]), n, span),
        Value::Array(items) if items.is_text() && items.capacity() == n => {
            // Already fitted: keep sharing it (a view's window is
            // copied, so a kept text never holds its array alive).
            Ok(Value::Array(items).kept())
        }
        Value::Array(items) => Ok(Value::Array(value::fit_into_text(items, n, span)?).kept()),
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
        Value::Array(items) if depth == 0 => items.is_text() && items.capacity() == n,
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
        // A whole number beyond 64 bits among them (LN-1403, LN-1940).
        (
            Value::Int(_) | Value::Wide(_) | Value::Huge(_),
            Value::Int(_) | Value::Wide(_) | Value::Huge(_),
        ) => a.whole().cmp(&b.whole()),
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
    for (k, &cut) in cuts.iter().enumerate() {
        let dim = crate::value::dimension(k, cuts.len());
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
                    return Err(rt(
                        "L1001",
                        span,
                        crate::value::outside(i, n as usize, dim),
                    ));
                }
                Sel::Index(i as usize)
            }
            Cut::Range(start, length) => {
                // Positions from `first`, lengths as counts (LN-1482).
                let from = crate::value::from_first(start);
                let within = crate::value::in_dimension(dim);
                if start < 0 {
                    return Err(rt(
                        "L1001",
                        span,
                        format!("a view starts at {from}, before first{within}"),
                    ));
                }
                // Native code's order (`fail_bounds`): an empty array,
                // then `last`; a view may start just past it, empty.
                if start > n {
                    let message = if n == 0 {
                        format!("a view starts at {from}, in an empty array{within}")
                    } else {
                        format!(
                            "a view starts at {from}, past last ({}){within}",
                            crate::value::from_first(n - 1)
                        )
                    };
                    return Err(rt("L1001", span, message));
                }
                let length = length.unwrap_or(n - start);
                if length < 0 || length > n - start {
                    return Err(rt(
                        "L1001",
                        span,
                        format!(
                            "the view from {from}, {length} long, goes past the end of an array of {n}{within}"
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
                .with_help("an array is stored whole, from an array of its length"));
            }
            let items = items.make_mut();
            for (k, row) in rows.iter().enumerate() {
                view_write(&mut items[s + k], rest, row.clone(), span)?;
            }
            Ok(())
        }
    }
}

/// The characters of a text (LN-195): every character in use is data,
/// trailing spaces too; a single character is itself.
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
}

/// `t.find(other)`: the first position of `other` in `t`. The text is
/// read in place from its start, so finding a line break near the start
/// of a long text costs only the characters up to it. A pattern's
/// trailing spaces are part of it (LN-128).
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
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// `t.find_last(other)`: the last position of `other` in `t`.
pub fn find_last(t: &Value, other: &Value, span: Span) -> R<Option<usize>> {
    let p = text_bytes(other, span)?;
    let t = TextRef::of(t, span)?;
    let used = t.len();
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
    Ok(p.len() <= t.len() && t.matches(0, &p, span)?)
}

/// `t.parse_integer()`: an optional sign (`-` or `+`) and digits at the
/// start of `t`, stopping at the first character that isn't a digit.
/// `None` if there are no digits, or if they don't fit 64 bits
/// (-9_223_372_036_854_775_808 to 9_223_372_036_854_775_807). Only those
/// characters are read.
pub fn parse_integer(t: &Value, span: Span) -> R<Option<i64>> {
    Ok(parse_whole(t, false, span)?.and_then(|v| i64::try_from(v).ok()))
}

/// `t.parse_integer()` stored straight into a 128-bit whole number
/// (LN-1403): as `parse_integer`, with `None` only for digits that don't
/// fit 128 bits.
pub fn parse_wide(t: &Value, span: Span) -> R<Option<i128>> {
    parse_whole(t, true, span)
}

/// `t.parse_integer()` where a whole number of `bits` bits beyond 128 is
/// wanted (LN-1571, LN-1940): the sign and digits at its start, if they
/// fit; else null, as beyond 64 or 128 bits.
pub fn parse_huge(t: &Value, bits: u32, span: Span) -> R<Option<crate::semantics::Huge>> {
    let t = TextRef::of(t, span)?;
    let mut text = String::new();
    for i in 0..t.len() {
        let b = t.at(i, span)?;
        let sign = i == 0 && (b == b'-' || b == b'+');
        if !sign && !b.is_ascii_digit() {
            break;
        }
        text.push(char::from(b));
    }
    Ok(crate::semantics::Huge::parse(&text).filter(|v| v.fits(bits)))
}

/// The sign and digits at the start of `t`, if they fit 64 bits (or 128,
/// `wide`).
fn parse_whole(t: &Value, wide: bool, span: Span) -> R<Option<i128>> {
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
    // Built negative, so the smallest number parses.
    let mut value: i128 = 0;
    for d in &digits[..count] {
        let Some(v) = value
            .checked_mul(10)
            .and_then(|v| v.checked_sub(i128::from(d - b'0')))
        else {
            return Ok(None);
        };
        value = v;
        if !wide && value < i128::from(i64::MIN) {
            return Ok(None);
        }
    }
    Ok(if negative {
        Some(value)
    } else {
        value.checked_neg()
    }
    .filter(|v| wide || i64::try_from(*v).is_ok()))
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
        // A pattern's match is a record of the language's recipe, which
        // the VM builds before it gets here (`regex::engine`).
        Method::FindBasic
        | Method::FindExtended
        | Method::FindBacktrackingBasic
        | Method::FindBacktrackingExtended
        | Method::MatchesBasic
        | Method::MatchesExtended
        | Method::FindCompiled
        | Method::FindBacktrackingCompiled
        | Method::MatchesCompiled
        | Method::FindCompiledFrom
        | Method::FindBacktrackingCompiledFrom
        | Method::FindCompiledWithin
        | Method::FindBacktrackingCompiledWithin => Err(rt(
            "L1010",
            span,
            format!("`{}` needs the language's recipe", m.name()),
        )),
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
        Value::text_of(s.as_bytes())
    }

    #[test]
    fn text_helpers_read_every_character_in_use() {
        // Trailing spaces are data (LN-128, LN-195).
        let s = Span::default();
        let t = text("ab cd   ");
        assert_eq!(find(&t, &text("cd"), s).unwrap(), Some(3));
        assert_eq!(find(&t, &Value::Char(b' '), s).unwrap(), Some(2));
        assert_eq!(find(&text("ab  "), &Value::Char(b' '), s).unwrap(), Some(2));
        assert_eq!(find(&text(" and"), &text(" a "), s).unwrap(), None);
        assert_eq!(
            find_last(&text("a-b-c  "), &Value::Char(b'-'), s).unwrap(),
            Some(3)
        );
        assert_eq!(find_last(&text("abab"), &text("ab  "), s).unwrap(), None);
        assert_eq!(
            find_last(&text("ab  "), &Value::Char(b' '), s).unwrap(),
            Some(3)
        );
        assert!(!starts_with(&text("ab"), &text("ab "), s).unwrap());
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
