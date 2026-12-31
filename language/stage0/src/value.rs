//! Values as the engines hold them, and the rules for storing them.
//!
//! The VM (`vm.rs`), the built-ins (`builtins.rs`), the collections, and
//! the process interface all use these, so a value means one thing
//! everywhere. The operators on values are in `operators.rs`; the typing
//! rules of storing are `types.rs`.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::*;
use crate::collections::{self, Collection};
use crate::diag::Diagnostic;
use crate::span::Span;

/// A value. Arrays, records, and collections are shared, not copied, when
/// a value is copied (`Rc`): a copy is a reference count, and a change
/// copies first only if the value is shared (`Rc::make_mut`). Parameters
/// are read-only (R37), so an argument is never copied at all; a copy is
/// still a copy as far as any program can tell.
#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    /// A whole number whose range goes beyond 64 bits (LN-1403): 128 bits.
    /// It is the same number as an `Int` of the same value (`==`, order,
    /// display); the static type of an operation, not which of the two
    /// holds its operands, says how wide its arithmetic is.
    Wide(i128),
    /// A whole number beyond 128 bits (LN-1940), up to the widest a
    /// program may hold (`semantics::MAX_BITS`): only a value that doesn't
    /// fit 128 bits is held so, as only one that doesn't fit 64 bits is a
    /// `Wide`; the static type of an operation still says how wide its
    /// arithmetic is.
    Huge(Rc<crate::semantics::Huge>),
    /// A float (`_f`, R59): binary64, never NaN or infinite (`floats.rs`).
    Float(f64),
    /// A float of a unit whose recipe says `float 32` (LN-620): binary32,
    /// never NaN or infinite.
    Float32(f32),
    Char(u8),
    Bool(bool),
    /// A bit pattern of `width` bits (8/16/32/64). Width 0 marks a literal
    /// whose width comes from where it is used.
    Bits {
        value: u64,
        width: u8,
    },
    Array(Arr),
    /// No value, held by a nullable name (R82).
    Null,
    /// A choice member (R80). Members are numbered in order; the name is
    /// kept for printing.
    Choice {
        index: u32,
        member: Rc<str>,
    },
    /// A record (R79): its fields in declaration order.
    Record(Rc<RecordValue>),
    /// A queue, set, or map (R92).
    Collection(Rc<Collection>),
}

impl PartialEq for Value {
    fn eq(&self, o: &Value) -> bool {
        use Value::*;
        match (self, o) {
            (Int(a), Int(b)) => a == b,
            (Wide(a), Wide(b)) => a == b,
            (Int(a), Wide(b)) | (Wide(b), Int(a)) => i128::from(*a) == *b,
            (Huge(_), Int(_) | Wide(_) | Huge(_)) | (Int(_) | Wide(_), Huge(_)) => {
                self.whole() == o.whole()
            }
            (Float(a), Float(b)) => a == b,
            (Float32(a), Float32(b)) => a == b,
            (Char(a), Char(b)) => a == b,
            (Bool(a), Bool(b)) => a == b,
            (Bits { value: a, width: x }, Bits { value: b, width: y }) => a == b && x == y,
            (Array(a), Array(b)) => a == b,
            (Null, Null) => true,
            (
                Choice {
                    index: a,
                    member: m,
                },
                Choice {
                    index: b,
                    member: n,
                },
            ) => a == b && m == n,
            (Record(a), Record(b)) => a == b,
            (Collection(a), Collection(b)) => a == b,
            _ => false,
        }
    }
}

impl Value {
    /// A whole number's value, as the widest (an `Int`, a `Wide` or a
    /// `Huge`).
    pub(crate) fn whole(&self) -> Option<crate::semantics::Huge> {
        match self {
            Value::Int(i) => Some((*i).into()),
            Value::Wide(w) => Some((*w).into()),
            Value::Huge(h) => Some(**h),
            _ => None,
        }
    }

    /// A whole number's value as 128 bits, if it is one that fits.
    pub(crate) fn wide(&self) -> Option<i128> {
        match self {
            Value::Int(i) => Some(i128::from(*i)),
            Value::Wide(w) => Some(*w),
            _ => None,
        }
    }

    /// A whole number in the narrowest form that holds it (LN-1940).
    pub(crate) fn of_whole(v: crate::semantics::Huge) -> Value {
        match v.to_i128() {
            Some(w) => match i64::try_from(w) {
                Ok(i) => Value::Int(i),
                Err(_) => Value::Wide(w),
            },
            None => Value::Huge(Rc::new(v)),
        }
    }

    /// The value as 128 bits if it is a 64-bit whole number (LN-1403),
    /// else as it is.
    pub(crate) fn widened(self) -> Value {
        match self {
            Value::Int(i) => Value::Wide(i128::from(i)),
            v => v,
        }
    }

    /// The value as the widest whole number if it is a narrower one
    /// (LN-1940), else as it is.
    pub(crate) fn hugened(self) -> Value {
        match self {
            Value::Int(_) | Value::Wide(_) => {
                Value::Huge(Rc::new(self.whole().expect("a whole number")))
            }
            v => v,
        }
    }

    /// A whole number in the narrowest form that holds it (a `Wide` stored
    /// where a 64-bit range is checked), else as it is.
    pub(crate) fn narrowed(self) -> Value {
        match self {
            Value::Wide(w) => match i64::try_from(w) {
                Ok(i) => Value::Int(i),
                Err(_) => Value::Wide(w),
            },
            Value::Huge(h) => Value::of_whole(*h),
            v => v,
        }
    }

    /// An array of these items.
    pub(crate) fn array(items: Vec<Value>) -> Value {
        Value::Array(Arr::new(items))
    }

    /// Text (LN-195): these characters in use, of capacity `cap`.
    pub(crate) fn text(bytes: &[u8], cap: usize) -> Value {
        Value::Array(Arr::text(
            bytes.iter().map(|&b| Value::Char(b)).collect(),
            cap,
        ))
    }

    /// Text whose capacity is its length: a literal, a view, a hole's
    /// result, what `read_file` gives.
    pub(crate) fn text_of(bytes: &[u8]) -> Value {
        Value::text(bytes, bytes.len())
    }

    /// The value to keep in a variable, a field, an element, or a
    /// collection: a view's window copied out of its array (R84), so a
    /// kept value never holds a large array alive or makes a later change
    /// to it copy the whole array. Anything else is itself.
    pub(crate) fn kept(self) -> Value {
        match self {
            // An empty view keeps its rows' shape (LN-433).
            Value::Array(a) if a.is_text() => {
                if a.is_whole() {
                    Value::Array(a)
                } else {
                    Value::Array(Arr::text(a.to_vec(), a.capacity()))
                }
            }
            Value::Array(a) if a.is_empty() => match a.shape_row() {
                Some(row) if matches!(row, Value::Array(_)) => {
                    Value::Array(Arr::empty_like(row.clone().kept()))
                }
                _ => Value::array(Vec::new()),
            },
            Value::Array(a) if !a.is_whole() => Value::array(a.to_vec()),
            other => other,
        }
    }
}

/// The items of an array value: shared (`Rc`), and possibly a window of a
/// larger array (a view, R84: a pointer and a length). Making a view
/// copies nothing; a view is only ever read, and changing an array that
/// is a window copies the window first (`make_mut`).
///
/// Text (LN-195, LN-230) is an array of the characters in use, with its
/// capacity beside them (`cap`): every read (an index, a view, a
/// for-each, `==`, a hole) sees only the used part, so `last` is the last
/// character in use, and a store checks the capacity (LN-232). A plain
/// array (a character array among them) has no capacity of its own.
#[derive(Clone)]
pub struct Arr {
    data: Rc<Vec<Value>>,
    start: usize,
    len: usize,
    cap: Option<usize>,
}

impl Arr {
    pub(crate) fn new(items: Vec<Value>) -> Arr {
        let len = items.len();
        Arr {
            data: Rc::new(items),
            start: 0,
            len,
            cap: None,
        }
    }

    /// Text: these characters in use, of capacity `cap` (at least as many).
    pub(crate) fn text(items: Vec<Value>, cap: usize) -> Arr {
        let mut a = Arr::new(items);
        a.cap = Some(cap.max(a.len));
        a
    }

    /// Is this text?
    pub(crate) fn is_text(&self) -> bool {
        self.cap.is_some()
    }

    /// Text's capacity; an array's length.
    pub(crate) fn capacity(&self) -> usize {
        self.cap.unwrap_or(self.len)
    }

    /// The same items as text of capacity `cap`, or as a plain array.
    pub(crate) fn with_capacity(mut self, cap: Option<usize>) -> Arr {
        self.cap = cap.map(|c| c.max(self.len));
        self
    }

    /// An empty array of rows shaped like `row`: a view of no rows keeps
    /// the length of its later dimensions (LN-433), as native code's
    /// sizes do. The row is held but is never an item.
    pub(crate) fn empty_like(row: Value) -> Arr {
        Arr {
            data: Rc::new(vec![row]),
            start: 0,
            len: 0,
            cap: None,
        }
    }

    /// A row with this array's shape, even when it has none of its own:
    /// any item of the array it is a window of (every row of a dimension
    /// has the same shape), or the row an empty view keeps.
    pub(crate) fn shape_row(&self) -> Option<&Value> {
        self.data.get(self.start).or_else(|| self.data.last())
    }

    /// Is this the whole of its array, not a window of a larger one?
    pub(crate) fn is_whole(&self) -> bool {
        self.start == 0 && self.len == self.data.len()
    }

    /// The window of `len` items from `start` (checked by the caller),
    /// sharing the items. A view of text is text, as long as it is.
    pub(crate) fn window(&self, start: usize, len: usize) -> Arr {
        debug_assert!(start + len <= self.len);
        Arr {
            data: Rc::clone(&self.data),
            start: self.start + start,
            len,
            cap: self.cap.map(|_| len),
        }
    }

    /// Where the items this array shares are kept, and all of them (more
    /// than its own, for a window): for a debugger measuring what its
    /// copies of the program's state keep (LN-1585).
    pub(crate) fn storage(&self) -> (*const Vec<Value>, &[Value]) {
        (Rc::as_ptr(&self.data), self.data.as_slice())
    }

    /// The items, for changing: copied first if they are shared or a
    /// window (copy on write, as `Rc::make_mut`).
    pub(crate) fn make_mut(&mut self) -> &mut [Value] {
        if self.len == 0 {
            // Nothing to change; an empty view keeps its shape.
            return &mut [];
        }
        if !self.is_whole() {
            *self = Arr::new(self.to_vec()).with_capacity(self.cap);
        }
        Rc::make_mut(&mut self.data).as_mut_slice()
    }

    /// The items, taken out without a copy when nothing else shares them.
    pub(crate) fn into_vec(self) -> Vec<Value> {
        if self.is_whole() {
            Rc::unwrap_or_clone(self.data)
        } else {
            self.to_vec()
        }
    }
}

impl std::ops::Deref for Arr {
    type Target = [Value];
    fn deref(&self) -> &[Value] {
        &self.data[self.start..self.start + self.len]
    }
}

impl PartialEq for Arr {
    fn eq(&self, other: &Arr) -> bool {
        **self == **other
    }
}

impl std::fmt::Debug for Arr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(cap) = self.cap {
            write!(f, "text{cap}")?;
        }
        f.debug_list().entries(self.iter()).finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecordValue {
    pub info: Rc<RecordInfo>,
    pub fields: Vec<Value>,
}

/// A record type from a recipe, as the engines need it.
#[derive(Debug, PartialEq)]
pub struct RecordInfo {
    /// As declared (`wheel_state`).
    pub name: String,
    /// Field names, lowercased, in declaration order.
    pub fields: Vec<String>,
    /// Field names as declared, for printing.
    pub texts: Vec<String>,
}

/// The types declared in a program's recipes, as the engines need them.
pub(crate) struct ProgramTypes {
    /// Record types, by lowercased name.
    pub records: HashMap<String, Rc<RecordInfo>>,
    /// Choice members, by lowercased name, with their values.
    pub members: HashMap<String, Value>,
    /// Named text types (R95), by lowercased name, with their sizes.
    pub texts: HashMap<String, usize>,
}

/// The types declared in a program's recipes.
pub(crate) fn program_types(program: &Program) -> ProgramTypes {
    let mut records = HashMap::new();
    let mut members = HashMap::new();
    let mut texts = HashMap::new();
    for item in &program.items {
        match item {
            Item::TextType(t) => {
                if let ExprKind::Int(s) = &t.size.kind {
                    texts.insert(t.name.norm.clone(), s.parse().unwrap_or(1));
                }
            }
            Item::Record(r) => {
                records.insert(
                    r.name.norm.clone(),
                    Rc::new(RecordInfo {
                        name: r.name.text.clone(),
                        fields: r.fields.iter().map(|f| f.name.norm.clone()).collect(),
                        texts: r.fields.iter().map(|f| f.name.text.clone()).collect(),
                    }),
                );
            }
            Item::Choice(c) => {
                for (i, m) in c.members.iter().enumerate() {
                    members.insert(
                        m.norm.clone(),
                        Value::Choice {
                            index: i as u32,
                            member: Rc::from(m.text.as_str()),
                        },
                    );
                }
            }
            _ => {}
        }
    }
    ProgramTypes {
        records,
        members,
        texts,
    }
}

/// Does an `on` branch label match the value?
pub(crate) fn label_matches(label: &OnLabel, v: &Value) -> bool {
    match label {
        OnLabel::Null(_) => *v == Value::Null,
        OnLabel::NotNull(_) => *v != Value::Null,
        OnLabel::Member(n) => {
            matches!(v, Value::Choice { member, .. } if member.eq_ignore_ascii_case(&n.norm))
        }
    }
}

/// One step into a value: an array element or a record field.
pub(crate) enum Step {
    Index(i64),
    Field(String),
}

/// A position as a program writes it, from `first` (LN-1482): `first`,
/// `first + 4`, `first - 1`. Where counting starts stays hidden (R99).
pub(crate) fn from_first(i: i64) -> String {
    match i {
        0 => "first".to_string(),
        i if i < 0 => format!("first - {}", i.unsigned_abs()),
        i => format!("first + {i}"),
    }
}

/// L1001's message for position `i` of a dimension of `len` positions:
/// before `first`, past `last`, or in an empty array, in that order, as
/// native code decides (`fail_bounds`), with the dimension (1 for the
/// first) when the array has more than one (LN-1482).
pub(crate) fn outside(i: i64, len: usize, dim: Option<usize>) -> String {
    let at = from_first(i);
    let message = if i < 0 {
        format!("{at} is before first")
    } else if len == 0 {
        format!("{at} is outside an empty array")
    } else {
        format!("{at} is past last ({})", from_first(len as i64 - 1))
    };
    message + &in_dimension(dim)
}

/// ` in dimension k`, for an array of more than one dimension.
pub(crate) fn in_dimension(dim: Option<usize>) -> String {
    dim.map(|k| format!(" in dimension {k}"))
        .unwrap_or_default()
}

/// The dimension, 1 for the first, of the `k`th index into an array of
/// `rank` dimensions: none for an array of one.
pub(crate) fn dimension(k: usize, rank: usize) -> Option<usize> {
    (rank > 1).then_some(k + 1)
}

/// How many dimensions the array `v` has, its rows' included, as native
/// code counts them for a message (a row index into a grid still names
/// dimension 1).
pub(crate) fn rank_of(mut v: &Value) -> usize {
    let mut rank = 0;
    while let Value::Array(items) = v {
        rank += 1;
        // Text is a value of its own, not a dimension of its array.
        match items.shape_row() {
            Some(row @ Value::Array(r)) if !r.is_text() => v = row,
            _ => break,
        }
    }
    rank
}

/// Follow `steps` into `v`, for writing.
pub(crate) fn navigate_mut<'v>(
    mut v: &'v mut Value,
    steps: &[Step],
    span: Span,
) -> R<&'v mut Value> {
    // Which dimension each index is of: the indices in a row, between
    // fields, index one array; `k` of them so far.
    let mut k = 0;
    for step in steps {
        v = match step {
            Step::Index(i) => {
                let i = *i;
                if let Value::Array(items) = &*v {
                    if i < 0 || i as usize >= items.len() {
                        // The array's dimensions, counted only for the
                        // message (LN-1582): those above this one, and
                        // this one's own unless it is text.
                        let below = if items.is_text() { 0 } else { rank_of(v) };
                        let dim = dimension(k, k + below);
                        return Err(rt("L1001", span, outside(i, items.len(), dim)));
                    }
                }
                k += 1;
                match v {
                    Value::Array(items) => &mut items.make_mut()[i as usize],
                    _ => return Err(rt("L1010", span, "indexing something that is not an array")),
                }
            }
            Step::Field(f) => {
                k = 0;
                match v {
                    Value::Record(r) => match r.info.fields.iter().position(|x| x == f) {
                        Some(k) => &mut Rc::make_mut(r).fields[k],
                        None => return Err(rt("L1010", span, format!("no field `{f}`"))),
                    },
                    _ => {
                        return Err(rt(
                            "L1010",
                            span,
                            "a field of something that is not a record",
                        ))
                    }
                }
            }
        };
    }
    Ok(v)
}

/// The field `f` of the record `v`.
pub(crate) fn field_ref<'v>(v: &'v Value, f: &str, span: Span) -> R<&'v Value> {
    match v {
        Value::Record(r) => match r.info.fields.iter().position(|x| x == f) {
            Some(k) => Ok(&r.fields[k]),
            None => Err(rt("L1010", span, format!("no field `{f}`"))),
        },
        Value::Null => Err(rt("L1010", span, "a field of `null`")),
        _ => Err(rt(
            "L1010",
            span,
            "a field of something that is not a record",
        )),
    }
}

/// The bits a pattern of `width` bits can hold.
pub(crate) fn mask(width: u8) -> u64 {
    if width >= 64 {
        u64::MAX
    } else {
        (1u64 << width) - 1
    }
}

/// The bit width a name declares through its unit (`state__bits32`, or
/// nullable `state__bits32_n`).
pub(crate) fn bits_width(norm: &str) -> Option<u8> {
    let unit = norm.rsplit_once("__")?.1;
    match unit.strip_suffix("_n").unwrap_or(unit) {
        // A byte (raw data, LN-246) is held as an 8-bit pattern.
        "bits8" | "byte" => Some(8),
        "bits16" => Some(16),
        "bits32" => Some(32),
        "bits64" => Some(64),
        _ => None,
    }
}

impl Value {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Value::Int(_) | Value::Wide(_) | Value::Huge(_) => "number",
            Value::Float(_) => "float",
            Value::Float32(_) => "binary32 float",
            Value::Char(_) => "character",
            Value::Bool(_) => "condition",
            Value::Bits { .. } => "bit pattern",
            Value::Array(a) if a.is_text() => "text",
            Value::Array(_) => "array",
            Value::Null => "null",
            Value::Choice { .. } => "choice",
            Value::Record(_) => "record",
            Value::Collection(c) => c.kind_word(),
        }
    }

    pub fn display(&self) -> String {
        match self {
            Value::Int(i) => i.to_string(),
            Value::Wide(w) => w.to_string(),
            Value::Huge(h) => h.to_string(),
            Value::Float(x) => crate::floats::show(*x),
            Value::Float32(x) => crate::floats::show(f64::from(*x)),
            Value::Char(c) => (*c as char).to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Bits { value, width } => {
                let digits = if *width == 0 {
                    1
                } else {
                    (*width as usize) / 4
                };
                format!("0x{value:0digits$x}")
            }
            Value::Array(items) => {
                if items.is_text()
                    || (!items.is_empty() && items.iter().all(|v| matches!(v, Value::Char(_))))
                {
                    // Text shows its characters in use, and a character
                    // array all of its characters (LN-195).
                    items
                        .iter()
                        .map(|v| {
                            if let Value::Char(c) = v {
                                *c as char
                            } else {
                                ' '
                            }
                        })
                        .collect()
                } else {
                    let parts: Vec<String> = items.iter().map(Value::display).collect();
                    format!("{{{}}}", parts.join(", "))
                }
            }
            Value::Null => "null".to_string(),
            Value::Choice { member, .. } => member.to_string(),
            Value::Record(r) => {
                let parts: Vec<String> = r
                    .info
                    .texts
                    .iter()
                    .zip(&r.fields)
                    .map(|(name, v)| format!("{name} := {}", v.display()))
                    .collect();
                format!("{} {{ {} }}", r.info.name, parts.join(", "))
            }
            Value::Collection(c) => c.display(),
        }
    }
}

/// A result, or the coded error that stopped the program.
pub(crate) type R<T> = Result<T, Diagnostic>;

/// A run-time error with `code` at `span`.
pub(crate) fn rt(code: &'static str, span: Span, msg: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, span, msg)
}

/// Give bit-pattern literals the width of where they are stored.
pub(crate) fn size_bits(v: Value, width: u8, span: Span) -> R<Value> {
    match v {
        Value::Null => Ok(Value::Null),
        Value::Bits { value, width: 0 } if value <= mask(width) => Ok(Value::Bits { value, width }),
        Value::Bits { width: 0, value } => Err(rt(
            "L1017",
            span,
            format!("0x{value:x} does not fit in {width} bits"),
        )),
        Value::Bits { width: w, .. } if w == width => Ok(v),
        Value::Bits { width: w, .. } => Err(rt(
            "L1017",
            span,
            format!("a {w}-bit pattern can't be stored as {width} bits"),
        )
        .with_help(format!(
            "convert explicitly with `to_bits{width}(to_count(x))`"
        ))),
        Value::Array(items) => Ok(Value::array(
            items
                .into_vec()
                .into_iter()
                .map(|i| size_bits(i, width, span))
                .collect::<R<Vec<_>>>()?,
        )),
        other => Err(rt(
            "L1010",
            span,
            format!(
                "a `__bits{width}` value needs a bit pattern, found a {}",
                other.kind()
            ),
        )
        .with_help("write `0x...`/`0b...`, or convert with `to_bits32(n)`")),
    }
}

/// R113: what `{ all := value }` gives the place that now holds
/// `template`: an array of the same sizes, every element `fill`, with
/// bit patterns sized as the place's are. Arrays are rectangular, so
/// one element is built and shared.
pub(crate) fn filled_like(template: &Value, fill: &Value, span: Span) -> R<Value> {
    match template {
        Value::Array(items) if !items.is_empty() => {
            let first = filled_like(&items[0], fill, span)?;
            Ok(Value::array(vec![first; items.len()]))
        }
        // A fill of an empty view stores nothing, on every engine (LN-410).
        Value::Array(_) => Ok(Value::array(Vec::new())),
        Value::Bits { width, .. } => size_bits(fill.clone(), *width, span),
        _ => Ok(fill.clone().kept()),
    }
}

/// R113: a list (`{ item, item, }`, nested for more dimensions) fitted
/// to the place that now holds `template`, as a declaration fits it:
/// text takes the characters in use (no more than its capacity), other
/// arrays have every item, and bit patterns take the place's width.
pub(crate) fn fitted_like(template: &Value, value: Value, span: Span) -> R<Value> {
    match (template, value) {
        (Value::Array(t), Value::Char(c)) if t.is_text() => Ok(Value::Array(fit_into_text(
            Arr::text(vec![Value::Char(c)], 1),
            t.capacity(),
            span,
        )?)),
        (Value::Array(t), Value::Array(v)) if t.is_text() => {
            Ok(Value::Array(fit_into_text(v, t.capacity(), span)?))
        }
        (Value::Array(t), Value::Array(v)) => {
            if v.len() != t.len() {
                return Err(rt(
                    "L1011",
                    span,
                    format!("{} items can't fill an array of {}", v.len(), t.len()),
                ));
            }
            let items = t
                .iter()
                .zip(v.into_vec())
                .map(|(t, v)| fitted_like(t, v, span))
                .collect::<R<Vec<_>>>()?;
            Ok(Value::array(items))
        }
        (Value::Bits { width, .. }, v) => size_bits(v, *width, span),
        // `q := {};` empties a collection, which keeps its capacity
        // (R121; the checker allows only `{}`).
        (Value::Collection(c), _) => Ok(Value::Collection(Rc::new(collections::Collection::new(
            c.spec.clone(),
            c.capacity,
        )))),
        (_, v) => Ok(v.kept()),
    }
}

/// An array of `sizes`, every element `v` (`{ all := v }` in a declaration).
pub(crate) fn filled(v: &Value, sizes: &[usize]) -> Value {
    match sizes.split_first() {
        None => v.clone(),
        Some((&n, rest)) => Value::array(vec![filled(v, rest); n]),
    }
}

/// The element of `v` at `indices`, one per dimension.
/// The length of dimension `k` of the array `v` (`grid.y.capacity()`, and
/// `last` in a later dimension): every row of a dimension has the same
/// length, so it is read from any row, or from the shape an empty view
/// keeps; no row is indexed, so none is checked (LN-430, LN-433).
pub(crate) fn dim_length(v: &Value, k: usize, span: Span) -> R<i64> {
    let mut at = v;
    for _ in 0..k {
        at = match at {
            Value::Array(items) => match items.shape_row() {
                Some(row) => row,
                // An array with no rows ever: its later dimensions have
                // no positions either.
                None => return Ok(0),
            },
            _ => return Err(rt("L1010", span, "`.capacity()` needs an array")),
        };
    }
    match at {
        Value::Array(items) => Ok(items.len() as i64),
        _ => Err(rt("L1010", span, "`.capacity()` needs an array")),
    }
}

/// `v` with its dimensions reordered (LN-475): dimension `j` of the
/// result is `v`'s dimension `order[j]`, so the element at `[i0, i1, ...]`
/// is `v`'s at the positions put back in `v`'s order.
pub(crate) fn transposed(v: &Value, order: &[u8]) -> Value {
    let rank = order.len();
    let mut sizes = Vec::with_capacity(rank);
    let mut at = Some(v);
    for _ in 0..rank {
        match at {
            Some(Value::Array(items)) => {
                sizes.push(items.len());
                at = items.shape_row();
            }
            _ => {
                sizes.push(0);
                at = None;
            }
        }
    }
    fn element<'v>(mut v: &'v Value, positions: &[usize]) -> &'v Value {
        for &k in positions {
            if let Value::Array(items) = v {
                v = &items[k];
            }
        }
        v
    }
    fn rows(v: &Value, order: &[u8], sizes: &[usize], at: &mut Vec<usize>) -> Value {
        let depth = at.len();
        if depth == order.len() {
            let mut positions = vec![0; order.len()];
            for (j, &k) in order.iter().enumerate() {
                positions[k as usize] = at[j];
            }
            return element(v, &positions).clone();
        }
        let n = sizes[order[depth] as usize];
        if n == 0 && depth + 1 < order.len() {
            // No rows: keep the shape of one, as a view does (LN-433).
            let rest: Vec<usize> = order[depth + 1..]
                .iter()
                .map(|&k| sizes[k as usize])
                .collect();
            return Value::Array(Arr::empty_like(filled(&Value::Int(0), &rest)));
        }
        let mut items = Vec::with_capacity(n);
        for i in 0..n {
            at.push(i);
            items.push(rows(v, order, sizes, at));
            at.pop();
        }
        Value::array(items)
    }
    rows(v, order, &sizes, &mut Vec::with_capacity(rank))
}

pub(crate) fn index_into<'v>(mut v: &'v Value, indices: &[i64], span: Span) -> R<&'v Value> {
    let root = v;
    for (k, &i) in indices.iter().enumerate() {
        match v {
            Value::Array(items) => {
                if i < 0 || i as usize >= items.len() {
                    // Counted only for the message (LN-1582).
                    let dim = dimension(k, rank_of(root));
                    return Err(rt("L1001", span, outside(i, items.len(), dim)));
                }
                v = &items[i as usize];
            }
            _ => return Err(rt("L1010", span, "indexing something that is not an array")),
        }
    }
    Ok(v)
}

/// Store `value` into an existing slot, with Lane's assignment rules:
/// bit-pattern width, matching kind, and text padding (R21).
pub(crate) fn store_into(v: &mut Value, value: Value, span: Span) -> R<()> {
    // A nullable name holds either `null` or a value (the checker
    // allows `null` only in nullable names).
    if value == Value::Null || *v == Value::Null {
        *v = value.kept();
        return Ok(());
    }
    // Collections copy their items; the target keeps its capacity.
    if let (Value::Collection(a), Value::Collection(b)) = (&mut *v, &value) {
        return Rc::make_mut(a).assign(b, span);
    }
    // A single character stored in text is a text of one (R21).
    let value = match (&*v, value) {
        (Value::Array(a), Value::Char(c)) if a.is_text() => Value::text_of(&[c]),
        (_, other) => other,
    };
    if let (Value::Record(a), Value::Record(b)) = (&*v, &value) {
        if !Rc::ptr_eq(&a.info, &b.info) && a.info.name != b.info.name {
            return Err(rt(
                "L1010",
                span,
                format!(
                    "cannot store a `{}` record where a `{}` is held",
                    b.info.name, a.info.name
                ),
            ));
        }
    }
    let value = match (&*v, value) {
        (Value::Bits { width, .. }, b @ Value::Bits { .. }) => size_bits(b, *width, span)?,
        // A whole number is held as 64 or 128 bits, whichever it fits
        // (LN-1403): the static type of an operation, not the form, says
        // how wide its arithmetic is.
        (
            Value::Wide(_) | Value::Int(_) | Value::Huge(_),
            w @ (Value::Wide(_) | Value::Huge(_)),
        ) => w.narrowed(),
        (Value::Wide(_) | Value::Huge(_), Value::Int(i)) => Value::Int(i),
        (_, other) => other,
    };
    if std::mem::discriminant(v) != std::mem::discriminant(&value)
        && !(v.whole().is_some() && value.whole().is_some())
    {
        return Err(rt(
            "L1010",
            span,
            format!(
                "cannot store a {} where a {} is held",
                value.kind(),
                v.kind()
            ),
        ));
    }
    let mut value = value;
    if let (Value::Array(a), Value::Array(b)) = (&*v, &mut value) {
        if a.is_text() {
            // Text keeps its capacity and takes the characters in use
            // (LN-232): a longer text never fits, and is never cut.
            *b = fit_into_text(b.clone(), a.capacity(), span)?;
        } else if a.len() != b.len() {
            return Err(rt(
                "L1011",
                span,
                format!(
                    "cannot store {} items into an array of {}",
                    b.len(),
                    a.len()
                ),
            )
            .with_help("an array is stored whole, from an array of its length"));
        } else if b.is_text() {
            // Text stored in a character array of its length (LN-234).
            *b = b.clone().with_capacity(None);
        }
    }
    *v = value.kept();
    Ok(())
}

/// The characters of `b` as text of capacity `cap` (LN-232): a character
/// array is not text (a hole makes it text, LN-234), and text with more
/// characters than `cap` stops (L1011), never cut.
pub(crate) fn fit_into_text(b: Arr, cap: usize, span: Span) -> R<Arr> {
    if !b.is_text() {
        return Err(crate::types::text_from_characters().at(span));
    }
    if b.len() > cap {
        return Err(rt(
            "L1011",
            span,
            format!(
                "text of {} characters doesn't fit in a text of {cap}",
                b.len()
            ),
        )
        .with_help("text longer than where it is stored is never cut (LN-232)"));
    }
    Ok(b.with_capacity(Some(cap)))
}
