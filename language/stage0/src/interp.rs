//! Stage 0 tree-walking interpreter.
//!
//! Until the prover exists, properties that will eventually be proven at
//! compile time (array bounds, division by zero, overflow, exclusive guards)
//! are checked at run time instead, and reported as coded errors.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;

use crate::ast::*;
use crate::builtins::{self, Method};
use crate::collections::{self, Collection, Spec};
use crate::diag::Diagnostic;
use crate::names;
use crate::span::Span;

/// A value. Arrays, records, and collections are shared, not copied, when
/// a value is copied (`Rc`): a copy is a reference count, and a change
/// copies first only if the value is shared (`Rc::make_mut`). Parameters
/// are read-only (R37), so an argument is never copied at all; a copy is
/// still a copy as far as any program can tell.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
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

impl Value {
    /// An array of these items.
    pub(crate) fn array(items: Vec<Value>) -> Value {
        Value::Array(Arr::new(items))
    }

    /// The value to keep in a variable, a field, an element, or a
    /// collection: a view's window copied out of its array (R84), so a
    /// kept value never holds a large array alive or makes a later change
    /// to it copy the whole array. Anything else is itself.
    pub(crate) fn kept(self) -> Value {
        match self {
            Value::Array(a) if !a.is_whole() => Value::array(a.to_vec()),
            other => other,
        }
    }
}

/// The items of an array value: shared (`Rc`), and possibly a window of a
/// larger array (a view, R84: a pointer and a length). Making a view
/// copies nothing; a view is only ever read, and changing an array that
/// is a window copies the window first (`make_mut`).
#[derive(Clone)]
pub struct Arr {
    data: Rc<Vec<Value>>,
    start: usize,
    len: usize,
}

impl Arr {
    pub(crate) fn new(items: Vec<Value>) -> Arr {
        let len = items.len();
        Arr {
            data: Rc::new(items),
            start: 0,
            len,
        }
    }

    /// Is this the whole of its array, not a window of a larger one?
    pub(crate) fn is_whole(&self) -> bool {
        self.start == 0 && self.len == self.data.len()
    }

    /// The window of `len` items from `start` (checked by the caller),
    /// sharing the items.
    pub(crate) fn window(&self, start: usize, len: usize) -> Arr {
        debug_assert!(start + len <= self.len);
        Arr {
            data: Rc::clone(&self.data),
            start: self.start + start,
            len,
        }
    }

    /// The items, for changing: copied first if they are shared or a
    /// window (copy on write, as `Rc::make_mut`).
    pub(crate) fn make_mut(&mut self) -> &mut [Value] {
        if !self.is_whole() {
            *self = Arr::new(self.to_vec());
        }
        Rc::make_mut(&mut self.data).as_mut_slice()
    }

    /// Pad (or cut) to `n` items of `fill`, copying first as `make_mut`.
    pub(crate) fn resize(&mut self, n: usize, fill: Value) {
        if !self.is_whole() {
            *self = Arr::new(self.to_vec());
        }
        Rc::make_mut(&mut self.data).resize(n, fill);
        self.len = n;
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
    /// As declared (`Wheel_State`).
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

/// The types declared in a program's recipes. Shared by both engines.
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

/// Follow `steps` into `v`.
pub(crate) fn navigate<'v>(mut v: &'v Value, steps: &[Step], span: Span) -> R<&'v Value> {
    for step in steps {
        v = match step {
            Step::Index(i) => Interp::index_into(v, &[*i], span)?,
            Step::Field(f) => field_ref(v, f, span)?,
        };
    }
    Ok(v)
}

/// L1001's message: the positions an array has, or that it has none.
pub(crate) fn outside(i: i64, len: usize) -> String {
    if len == 0 {
        format!("index {i} is outside an empty array")
    } else {
        format!("index {i} is outside 0..{}", len - 1)
    }
}

/// Follow `steps` into `v`, for writing.
pub(crate) fn navigate_mut<'v>(
    mut v: &'v mut Value,
    steps: &[Step],
    span: Span,
) -> R<&'v mut Value> {
    for step in steps {
        v = match step {
            Step::Index(i) => {
                let i = *i;
                match v {
                    Value::Array(items) => {
                        if i < 0 || i as usize >= items.len() {
                            return Err(rt("L1001", span, outside(i, items.len())));
                        }
                        &mut items.make_mut()[i as usize]
                    }
                    _ => return Err(rt("L1010", span, "indexing something that is not an array")),
                }
            }
            Step::Field(f) => match v {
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
            },
        };
    }
    Ok(v)
}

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

/// `to_byte(x)`: a byte (held as an 8-bit pattern) from a whole number in
/// 0..255 or a character. Shared by the tree-walker and the VM.
pub(crate) fn to_byte(v: Value, span: Span) -> R<Value> {
    match v {
        Value::Int(n) if (0..=255).contains(&n) => Ok(Value::Bits {
            value: n as u64,
            width: 8,
        }),
        Value::Int(n) => Err(rt("L1017", span, format!("{n} does not fit in a byte"))),
        Value::Char(c) => Ok(Value::Bits {
            value: c as u64,
            width: 8,
        }),
        v => Err(rt(
            "L1010",
            span,
            format!("expected a number or a character, found a {}", v.kind()),
        )),
    }
}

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
            Value::Int(_) => "number",
            Value::Char(_) => "character",
            Value::Bool(_) => "condition",
            Value::Bits { .. } => "bit pattern",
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
                if !items.is_empty() && items.iter().all(|v| matches!(v, Value::Char(_))) {
                    // Character arrays print as text; trailing padding is not data (R21).
                    let s: String = items
                        .iter()
                        .map(|v| {
                            if let Value::Char(c) = v {
                                *c as char
                            } else {
                                ' '
                            }
                        })
                        .collect();
                    s.trim_end_matches(' ').to_string()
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

pub(crate) type R<T> = Result<T, Diagnostic>;

enum Flow {
    Normal,
    Leave(String),
    Restart(String),
    Return(Option<Value>),
}

/// A writable location: a variable plus array indices and fields.
struct Place {
    name: String,
    steps: Vec<Step>,
    span: Span,
}

/// Where a path expression starts: a variable, or a computed value.
enum Base {
    Var(String, Span),
    Value(Value),
}

pub struct Interp<'a> {
    functions: HashMap<String, &'a Function>,
    records: HashMap<String, Rc<RecordInfo>>,
    record_decls: HashMap<String, &'a RecordDecl>,
    members: HashMap<String, Value>,
    texts: HashMap<String, usize>,
    globals: HashMap<String, Value>,
    frames: Vec<Vec<HashMap<String, Value>>>,
    base_dir: PathBuf,
    out: &'a mut dyn Write,
    /// Active contexts and how many times each has restarted (R77).
    restart_counts: Vec<(String, i64)>,
    /// Arguments, standard input and error, and the exit status.
    pub process: crate::process::Process<'a>,
}

pub(crate) fn rt(code: &'static str, span: Span, msg: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, span, msg)
}

impl<'a> Interp<'a> {
    pub fn new(program: &'a Program, base_dir: PathBuf, out: &'a mut dyn Write) -> R<Self> {
        let types = program_types(program);
        let mut it = Interp {
            functions: HashMap::new(),
            records: types.records,
            record_decls: HashMap::new(),
            members: types.members,
            texts: types.texts,
            globals: HashMap::new(),
            frames: Vec::new(),
            base_dir,
            out,
            restart_counts: Vec::new(),
            process: crate::process::Process::real(Vec::new()),
        };
        for item in &program.items {
            match item {
                Item::Function(f) => {
                    it.functions.insert(f.name.norm.clone(), f);
                }
                Item::Record(r) => {
                    it.record_decls.insert(r.name.norm.clone(), r);
                }
                _ => {}
            }
        }
        for item in &program.items {
            if let Item::Decl(d) = item {
                let v = it.decl_value(d)?;
                it.globals.insert(d.name.norm.clone(), v);
            }
        }
        Ok(it)
    }

    /// Run the named entry procedure, which must take `(void)`.
    pub fn run_entry(&mut self, entry: &str) -> R<()> {
        let norm = entry.to_ascii_lowercase();
        let Some(f) = self.functions.get(&norm).copied() else {
            return Err(rt(
                "L0623",
                Span::default(),
                format!("no procedure `{entry}` to start at"),
            ));
        };
        if !f.is_procedure || !f.params.is_empty() {
            return Err(rt(
                "L0623",
                f.name.span,
                format!("the entry point must be `procedure {entry}(void)`"),
            ));
        }
        let result = self.call_user(f, Vec::new(), f.name.span)?;
        let _ = self.out.flush();
        // The start's result is a member of its status choice, which
        // leaves the process as that member's exit code (R37, R122).
        if let Some(Value::Choice { index, .. }) = result {
            self.process.set_status(index);
        }
        Ok(())
    }

    // ----- variables -------------------------------------------------------

    fn get(&self, norm: &str) -> Option<&Value> {
        if let Some(frame) = self.frames.last() {
            for scope in frame.iter().rev() {
                if let Some(v) = scope.get(norm) {
                    return Some(v);
                }
            }
        }
        self.globals.get(norm)
    }

    fn get_mut(&mut self, norm: &str) -> Option<&mut Value> {
        if let Some(frame) = self.frames.last_mut() {
            for scope in frame.iter_mut().rev() {
                if let Some(v) = scope.get_mut(norm) {
                    return Some(v);
                }
            }
        }
        self.globals.get_mut(norm)
    }

    fn declare(&mut self, norm: &str, v: Value) {
        let frame = self.frames.last_mut().expect("frame");
        frame.last_mut().expect("scope").insert(norm.to_string(), v);
    }

    fn decl_value(&mut self, d: &Decl) -> R<Value> {
        // A collection (R92), with a set's order (R103): the one size is
        // its capacity.
        if let Some(spec) =
            collections::spec_with_order(&d.name.norm, &d.order, &self.texts, &self.records)
        {
            let capacity = self.int(&d.dims[0])?;
            return self.make_collection(spec, capacity, d.value(), d.span);
        }
        self.fitted(&d.name.norm, &d.dims, d.value(), d.span)
    }

    /// The starting value of a declaration or record field named `norm`.
    fn fitted(&mut self, norm: &str, dims: &[Expr], init: &Init, span: Span) -> R<Value> {
        if let Some(spec) = names::unit(norm).and_then(|u| collections::spec_for(u, &self.texts)) {
            // A collection (R92): the one size is its capacity.
            let capacity = self.int(&dims[0])?;
            return self.make_collection(spec, capacity, init, span);
        }
        let mut sizes = Vec::new();
        for dim in dims {
            let n = self.int(dim)?;
            sizes.push(n as usize);
        }
        // Declared text is padded from any text, as an assignment pads it
        // (R21, R97: a declaration carries its computation).
        let text = sizes.len() == 1 && names::is_text_unit(norm);
        let v = self.init_value(init, &sizes, text)?;
        let v = match bits_width(norm) {
            Some(w) => Self::size_bits(v, w, span)?,
            None => v,
        };
        // A named text type (R95) pads each text to its size.
        match collections::text_size(norm, &self.texts) {
            Some(n) => collections::fit_text_at(v, dims.len(), n, span),
            None => Ok(v),
        }
    }

    /// A collection's starting value: empty (`{}`), the listed items, or a
    /// copy of another collection.
    fn make_collection(&mut self, spec: Spec, capacity: i64, init: &Init, span: Span) -> R<Value> {
        if capacity <= 0 {
            return Err(rt("L0615", span, "a capacity must be positive"));
        }
        let mut c = Collection::new(spec, capacity as usize);
        match init {
            Init::List { items, .. } => {
                for item in items {
                    let Init::Expr(e) = item else {
                        return Err(rt("L0820", item.span(), "one item per line"));
                    };
                    let v = self.arg_value(e)?;
                    c.add(v, e.span)?;
                }
                Ok(Value::Collection(Rc::new(c)))
            }
            Init::Expr(e) => {
                let v = self.arg_value(e)?;
                let mut target = Value::Collection(Rc::new(c));
                Self::store_into(&mut target, v, span)?;
                Ok(target)
            }
            Init::Fill { span, .. } => Err(rt(
                "L0820",
                *span,
                "a collection starts empty (`{}`) or with a list of items",
            )),
        }
    }

    /// Give bit-pattern literals the width of where they are stored.
    pub(crate) fn size_bits(v: Value, width: u8, span: Span) -> R<Value> {
        match v {
            Value::Null => Ok(Value::Null),
            Value::Bits { value, width: 0 } if value <= mask(width) => {
                Ok(Value::Bits { value, width })
            }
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
                    .map(|i| Self::size_bits(i, width, span))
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

    fn init_value(&mut self, init: &Init, sizes: &[usize], text: bool) -> R<Value> {
        match init {
            Init::Expr(e) => {
                if let (ExprKind::Str(s), Some(&n)) = (&e.kind, sizes.first()) {
                    let mut chars: Vec<Value> = s.bytes().map(Value::Char).collect();
                    if chars.len() > n {
                        return Err(rt("L0620", e.span, "text is longer than the array"));
                    }
                    chars.resize(n, Value::Char(b' '));
                    return Ok(Value::array(chars));
                }
                let mut v = self.arg_value(e)?;
                if let (Some(&n), Value::Array(items)) = (sizes.first(), &mut v) {
                    // Text copied from a view is padded, like a literal (R84),
                    // and so is any text declared as text.
                    let text = (text || matches!(e.kind, ExprKind::View { .. }))
                        && items.iter().all(|x| matches!(x, Value::Char(_)));
                    if text {
                        if items.len() > n {
                            return Err(rt("L0620", e.span, "text is longer than the array"));
                        }
                        items.resize(n, Value::Char(b' '));
                    } else if items.len() != n {
                        return Err(rt(
                            "L1011",
                            e.span,
                            format!("{} items can't initialize an array of {n}", items.len()),
                        ));
                    }
                }
                Ok(v.kept())
            }
            Init::Fill { value, .. } => {
                let v = self.eval(value)?;
                Ok(Self::filled(&v, sizes))
            }
            Init::List { items, .. } => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.init_value(item, sizes.get(1..).unwrap_or(&[]), false)?);
                }
                Ok(Value::array(out))
            }
        }
    }

    /// R113: what `{ all value }` gives the place that now holds
    /// `template`: an array of the same sizes, every element `fill`, with
    /// bit patterns sized as the place's are. Arrays are rectangular, so
    /// one element is built and shared.
    pub(crate) fn filled_like(template: &Value, fill: &Value, span: Span) -> R<Value> {
        match template {
            Value::Array(items) if !items.is_empty() => {
                let first = Self::filled_like(&items[0], fill, span)?;
                Ok(Value::array(vec![first; items.len()]))
            }
            Value::Bits { width, .. } => Self::size_bits(fill.clone(), *width, span),
            _ => Ok(fill.clone().kept()),
        }
    }

    /// R113: a list (`{ item, item, }`, nested for more dimensions) fitted
    /// to the place that now holds `template`, as a declaration fits it:
    /// text rows are padded with spaces, other arrays have every item, and
    /// bit patterns take the place's width.
    pub(crate) fn fitted_like(template: &Value, value: Value, span: Span) -> R<Value> {
        let chars = |a: &[Value]| a.iter().all(|x| matches!(x, Value::Char(_)));
        match (template, value) {
            (Value::Array(t), Value::Char(c)) if !t.is_empty() && chars(t) => {
                let mut row = vec![Value::Char(c)];
                row.resize(t.len(), Value::Char(b' '));
                Ok(Value::array(row))
            }
            (Value::Array(t), Value::Array(v)) => {
                if !t.is_empty() && chars(t) && chars(&v) {
                    if v.len() > t.len() {
                        return Err(rt("L0620", span, "text is longer than the array"));
                    }
                    let mut row = v.into_vec();
                    row.resize(t.len(), Value::Char(b' '));
                    return Ok(Value::array(row));
                }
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
                    .map(|(t, v)| Self::fitted_like(t, v, span))
                    .collect::<R<Vec<_>>>()?;
                Ok(Value::array(items))
            }
            (Value::Bits { width, .. }, v) => Self::size_bits(v, *width, span),
            // `q := {};` empties a collection, which keeps its capacity
            // (R121; the checker allows only `{}`).
            (Value::Collection(c), _) => Ok(Value::Collection(Rc::new(
                collections::Collection::new(c.spec.clone(), c.capacity),
            ))),
            (_, v) => Ok(v.kept()),
        }
    }

    pub(crate) fn filled(v: &Value, sizes: &[usize]) -> Value {
        match sizes.split_first() {
            None => v.clone(),
            Some((&n, rest)) => Value::array(vec![Self::filled(v, rest); n]),
        }
    }

    /// A view's brackets, evaluated in order: the first range's start and
    /// length, then each later bracket's (R84).
    fn view_brackets(&mut self, e: &Expr) -> R<Vec<collections::Cut>> {
        let ExprKind::View {
            start,
            length,
            rest,
            ..
        } = &e.kind
        else {
            return Ok(Vec::new());
        };
        let start = self.int(start)?;
        let length = match length {
            Some(l) => Some(self.int(l)?),
            None => None,
        };
        let mut cuts = vec![collections::Cut::Range(start, length)];
        for part in rest {
            let s = self.int(&part.start)?;
            cuts.push(match &part.length {
                None => collections::Cut::Index(s),
                Some(None) => collections::Cut::Range(s, None),
                Some(Some(l)) => collections::Cut::Range(s, Some(self.int(l)?)),
            });
        }
        Ok(cuts)
    }

    /// `view := value;` (R84, R113): the view's array changes in place.
    /// The path's indices, then the brackets, are evaluated after the
    /// value, as for any other place.
    fn write_view(&mut self, target: &Expr, value: Value) -> R<()> {
        let ExprKind::View { base, .. } = &target.kind else {
            return Err(rt("L0621", target.span, "not a writable place"));
        };
        let p = self.place(base)?;
        let cuts = self.view_brackets(target)?;
        let span = target.span;
        let root = self
            .get_mut(&p.name)
            .ok_or_else(|| rt("L0605", span, format!("`{}` is not declared", p.name)))?;
        let array = navigate_mut(root, &p.steps, base.span)?;
        let sels = collections::view_cuts(array, &cuts, span)?;
        collections::view_write(array, &sels, value, span)
    }

    fn place(&mut self, e: &Expr) -> R<Place> {
        let mut steps = Vec::new();
        match self.path(e, &mut steps)? {
            Base::Var(name, _) => Ok(Place {
                name,
                steps,
                span: e.span,
            }),
            Base::Value(_) => Err(rt("L0621", e.span, "not a writable place")),
        }
    }

    /// Split a path expression (`a[i].b.c[j]`) into where it starts and
    /// the steps from there, evaluating indices from the root outward.
    /// Anything that is not a variable path is evaluated as the base.
    fn path(&mut self, e: &Expr, steps: &mut Vec<Step>) -> R<Base> {
        match &e.kind {
            ExprKind::Name(n) if !self.members.contains_key(&n.norm) => {
                Ok(Base::Var(n.norm.clone(), n.span))
            }
            ExprKind::Index { base, indices } => {
                for i in indices {
                    let i = self.position(i)?;
                    steps.push(Step::Index(i));
                }
                Ok(Base::Var(base.norm.clone(), base.span))
            }
            ExprKind::Field { base, field } => {
                let b = self.path(base, steps)?;
                steps.push(Step::Field(field.norm.clone()));
                Ok(b)
            }
            ExprKind::Element { base, indices } => {
                let b = self.path(base, steps)?;
                for i in indices {
                    let i = self.position(i)?;
                    steps.push(Step::Index(i));
                }
                Ok(b)
            }
            _ => Ok(Base::Value(self.eval(e)?)),
        }
    }

    /// The value of a field or element path.
    fn eval_path(&mut self, e: &Expr) -> R<Value> {
        let mut steps = Vec::new();
        match self.path(e, &mut steps)? {
            Base::Var(name, span) => {
                let root = self
                    .get(&name)
                    .ok_or_else(|| rt("L0605", span, format!("`{name}` is not declared")))?;
                navigate(root, &steps, e.span).cloned()
            }
            Base::Value(v) => navigate(&v, &steps, e.span).cloned(),
        }
    }

    pub(crate) fn index_into<'v>(mut v: &'v Value, indices: &[i64], span: Span) -> R<&'v Value> {
        for &i in indices {
            match v {
                Value::Array(items) => {
                    if i < 0 || i as usize >= items.len() {
                        return Err(rt("L1001", span, outside(i, items.len())));
                    }
                    v = &items[i as usize];
                }
                _ => return Err(rt("L1010", span, "indexing something that is not an array")),
            }
        }
        Ok(v)
    }

    fn write_place(&mut self, p: &Place, value: Value) -> R<()> {
        let span = p.span;
        let name = p.name.clone();
        let root = self
            .get_mut(&name)
            .ok_or_else(|| rt("L0605", span, format!("`{name}` is not declared")))?;
        let v = navigate_mut(root, &p.steps, span)?;
        Self::store_into(v, value, span)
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
            (Value::Array(a), Value::Char(c))
                if !a.is_empty() && a.iter().all(|x| matches!(x, Value::Char(_))) =>
            {
                Value::array(vec![Value::Char(c)])
            }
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
            (Value::Bits { width, .. }, b @ Value::Bits { .. }) => {
                Self::size_bits(b, *width, span)?
            }
            (_, other) => other,
        };
        if std::mem::discriminant(v) != std::mem::discriminant(&value) {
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
            let is_text = b.iter().all(|x| matches!(x, Value::Char(_)))
                && a.iter().all(|x| matches!(x, Value::Char(_)));
            if is_text && b.len() < a.len() {
                // Shorter text is padded with spaces (R21).
                b.resize(a.len(), Value::Char(b' '));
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
                .with_help("text longer than its array is never truncated silently"));
            }
        }
        *v = value.kept();
        Ok(())
    }

    // ----- statements ------------------------------------------------------

    fn block(&mut self, b: &Block) -> R<Flow> {
        self.frames.last_mut().expect("frame").push(HashMap::new());
        let mut result = Flow::Normal;
        for s in &b.stmts {
            match self.stmt(s) {
                Ok(Flow::Normal) => {}
                Ok(flow) => {
                    result = flow;
                    break;
                }
                Err(e) => {
                    self.frames.last_mut().expect("frame").pop();
                    return Err(e);
                }
            }
        }
        self.frames.last_mut().expect("frame").pop();
        Ok(result)
    }

    fn cond(&mut self, e: &Expr) -> R<bool> {
        match self.eval(e)? {
            Value::Bool(b) => Ok(b),
            v => Err(rt(
                "L1010",
                e.span,
                format!("expected a condition, found a {}", v.kind()),
            )),
        }
    }

    fn stmt(&mut self, s: &Stmt) -> R<Flow> {
        match &s.kind {
            StmtKind::Decl(d) => {
                let v = self.decl_value(d)?;
                self.declare(&d.name.norm, v);
                Ok(Flow::Normal)
            }
            StmtKind::Assign { target, value }
                if builtins::in_place_method(target, value).is_some() =>
            {
                // `q := q.add(item);` changes `q` in place (R92): the
                // arguments first, then the change.
                let (x, m, args) = builtins::in_place_method(target, value).expect("checked");
                let mut values = Vec::with_capacity(args.len());
                for a in args {
                    values.push(self.arg_value(a)?);
                }
                let v = self
                    .get_mut(&x.norm)
                    .ok_or_else(|| rt("L0605", x.span, format!("`{}` is not declared", x.text)))?;
                collections::in_place(m, v, values, value.span)?;
                Ok(Flow::Normal)
            }
            StmtKind::Assign { target, value } => {
                let v = self.arg_value(value)?;
                if let ExprKind::Index { base, indices } = &target.kind {
                    if matches!(self.get(&base.norm), Some(Value::Collection(_))) {
                        // `m[key] := value;` inserts or updates (R92).
                        let key = self.arg_value(&indices[0])?;
                        let Some(Value::Collection(c)) = self.get_mut(&base.norm) else {
                            unreachable!("checked above");
                        };
                        Rc::make_mut(c).set(key, v, target.span)?;
                        return Ok(Flow::Normal);
                    }
                }
                if matches!(target.kind, ExprKind::View { .. }) {
                    self.write_view(target, v)?;
                    return Ok(Flow::Normal);
                }
                let p = self.place(target)?;
                self.write_place(&p, v)?;
                Ok(Flow::Normal)
            }
            StmtKind::AssignList { target, init } => {
                // R113: the place's own sizes are the declaration's.
                let current = self.eval(target)?;
                let v = match init {
                    Init::Fill { value, .. } => {
                        let fill = self.eval(value)?;
                        Self::filled_like(&current, &fill, s.span)?
                    }
                    _ => {
                        let raw = self.init_value(init, &[], false)?;
                        Self::fitted_like(&current, raw, s.span)?
                    }
                };
                // A view's window shares its array's rows: let it go before
                // writing them, so they aren't copied first.
                drop(current);
                if matches!(target.kind, ExprKind::View { .. }) {
                    self.write_view(target, v)?;
                    return Ok(Flow::Normal);
                }
                let p = self.place(target)?;
                self.write_place(&p, v)?;
                Ok(Flow::Normal)
            }
            StmtKind::Discard(e) => {
                self.eval(e)?;
                Ok(Flow::Normal)
            }
            StmtKind::On {
                name,
                value,
                branches,
                ..
            } => {
                self.restart_counts.push((name.norm.clone(), 0));
                let flow = self.run_on(&name.norm, value, branches);
                self.restart_counts.pop();
                flow
            }
            StmtKind::Call(e) => {
                if let ExprKind::Call { callee, args } = &e.kind {
                    self.call(callee, args, e.span)?;
                }
                Ok(Flow::Normal)
            }
            StmtKind::Return { value: v, cond } => {
                if let Some(c) = cond {
                    if !self.cond(c)? {
                        return Ok(Flow::Normal);
                    }
                }
                let value = match v {
                    Some(e) => Some(self.eval(e)?),
                    None => None,
                };
                Ok(Flow::Return(value))
            }
            StmtKind::Leave { target, cond } | StmtKind::Restart { target, cond } => {
                if let Some(c) = cond {
                    if !self.cond(c)? {
                        return Ok(Flow::Normal);
                    }
                }
                Ok(if matches!(s.kind, StmtKind::Leave { .. }) {
                    Flow::Leave(target.norm.clone())
                } else {
                    Flow::Restart(target.norm.clone())
                })
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                ..
            } => {
                self.restart_counts.push((name.norm.clone(), 0));
                let flow = match each {
                    Some(fe) => self.run_each(&name.norm, fe, default.as_ref()),
                    None => self.run_context(&name.norm, arms, default.as_ref()),
                };
                self.restart_counts.pop();
                flow
            }
        }
    }

    fn bump_restarts(&mut self) {
        if let Some(last) = self.restart_counts.last_mut() {
            last.1 += 1;
        }
    }

    fn run_context(&mut self, name: &str, arms: &[Branch], default: Option<&Block>) -> R<Flow> {
        loop {
            // Arms are checked on every entry, including after `restart`.
            let body = match self.choose_arm(arms)? {
                Some(i) => &arms[i].body,
                None => match default {
                    Some(d) => d,
                    None => return Ok(Flow::Normal), // no arm true: skip
                },
            };
            match self.block(body)? {
                Flow::Leave(n) if n == name => return Ok(Flow::Normal),
                Flow::Restart(n) if n == name => {
                    self.bump_restarts();
                    continue;
                }
                Flow::Normal => return Ok(Flow::Normal),
                other => return Ok(other),
            }
        }
    }

    /// `start context_x on value { ... }` (R81): run the branch whose
    /// labels match; `restart` evaluates the value again.
    fn run_on(&mut self, name: &str, value: &Expr, branches: &[OnBranch]) -> R<Flow> {
        loop {
            let v = self.eval(value)?;
            let Some(branch) = branches
                .iter()
                .find(|b| b.labels.iter().any(|l| label_matches(l, &v)))
            else {
                return Err(rt(
                    "L1005",
                    value.span,
                    format!("no branch of `on` matches {}", v.display()),
                ));
            };
            match self.block(&branch.body)? {
                Flow::Leave(n) if n == name => return Ok(Flow::Normal),
                Flow::Restart(n) if n == name => {
                    self.bump_restarts();
                    continue;
                }
                Flow::Normal => return Ok(Flow::Normal),
                other => return Ok(other),
            }
        }
    }

    /// `start context_x for item in array { ... }` (R76).
    fn run_each(&mut self, name: &str, fe: &ForEach, body: Option<&Block>) -> R<Flow> {
        let Some(body) = body else {
            return Ok(Flow::Normal);
        };
        let items = collections::items_of(self.arg_value(&fe.array)?, fe.array.span)?;
        for item in items.iter().cloned() {
            let mut scope = HashMap::new();
            scope.insert(fe.item.norm.clone(), item);
            self.frames.last_mut().expect("frame").push(scope);
            let flow = self.block(body);
            self.frames.last_mut().expect("frame").pop();
            match flow? {
                Flow::Leave(n) if n == name => return Ok(Flow::Normal),
                Flow::Restart(n) if n == name => {
                    self.bump_restarts();
                    continue;
                }
                Flow::Normal => return Ok(Flow::Normal),
                other => return Ok(other),
            }
        }
        Ok(Flow::Normal)
    }

    /// Pick the first arm whose condition is true (R55: C-style first match).
    /// Later conditions are not evaluated, so `if i >= n ... else if a[i] == 0`
    /// is safe.
    fn choose_arm(&mut self, arms: &[Branch]) -> R<Option<usize>> {
        for (i, arm) in arms.iter().enumerate() {
            if self.cond(&arm.cond)? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    // ----- calls -----------------------------------------------------------

    fn call(&mut self, callee: &Name, args: &[Expr], span: Span) -> R<Option<Value>> {
        self.call_on(None, callee, args, span)
    }

    /// A call, or with `receiver` a method call `receiver.f(args)`, which
    /// means `f(receiver, args)` (R85).
    fn call_on(
        &mut self,
        receiver: Option<&Expr>,
        callee: &Name,
        args: &[Expr],
        span: Span,
    ) -> R<Option<Value>> {
        if let (Some(b), None) = (builtins::find(&callee.norm), receiver) {
            return self.call_builtin(b.name, args, span);
        }
        let f = *self.functions.get(&callee.norm).ok_or_else(|| {
            rt(
                "L0605",
                callee.span,
                format!("`{}` is not declared", callee.text),
            )
        })?;
        let mut values = Vec::new();
        if let Some(r) = receiver {
            values.push(self.arg_value(r)?);
        }
        for a in args {
            values.push(self.arg_value(a)?);
        }
        self.call_user(f, values, span)
    }

    /// A language-provided method (collections and text). A receiver that
    /// is a plain name is read in place, not copied; otherwise the
    /// receiver is evaluated first, then the arguments.
    fn lang_method(&mut self, receiver: &Expr, m: Method, args: &[Expr], span: Span) -> R<Value> {
        let named = match &receiver.kind {
            ExprKind::Name(n) if !self.members.contains_key(&n.norm) => Some(n),
            _ => None,
        };
        let owned = match named {
            Some(_) => None,
            None => Some(self.arg_value(receiver)?),
        };
        let mut values = Vec::with_capacity(args.len());
        for a in args {
            values.push(self.arg_value(a)?);
        }
        if let Some(v) = owned {
            return collections::read(m, &v, &values, span);
        }
        let n = named.expect("a name");
        let v = self
            .get(&n.norm)
            .ok_or_else(|| rt("L0605", n.span, format!("`{}` is not declared", n.text)))?;
        collections::read(m, v, &values, span)
    }

    /// A text literal with holes (LN-253), padded to `cap` if given.
    fn holes(&mut self, parts: &[HolePart], cap: Option<usize>) -> R<Value> {
        let mut values = Vec::new();
        for h in HolePart::values(parts) {
            values.push(self.arg_value(h)?);
        }
        let texts: Vec<Option<&str>> = parts
            .iter()
            .map(|p| match p {
                HolePart::Text(t) => Some(t.as_str()),
                HolePart::Value(_) => None,
            })
            .collect();
        Ok(collections::holes_text(&texts, values, cap))
    }

    fn arg_value(&mut self, a: &Expr) -> R<Value> {
        if let ExprKind::Name(n) = &a.kind {
            if let Some(v) = self.get(&n.norm) {
                return Ok(v.clone());
            }
        }
        self.eval(a)
    }

    fn call_user(&mut self, f: &Function, mut values: Vec<Value>, span: Span) -> R<Option<Value>> {
        // A single character passed as text is a text of one (R21).
        for (p, v) in f.params.iter().zip(values.iter_mut()) {
            if collections::is_text_param(&p.name.norm, p.dims.len()) {
                *v = collections::char_as_text(std::mem::replace(v, Value::Null));
            }
        }
        // R75: `name[32]` parameters take exactly that many elements.
        for (p, v) in f.params.iter().zip(&values) {
            for (depth, d) in p.dims.iter().enumerate() {
                let Some(d) = d else { continue };
                let want = self.int(d)?;
                let mut at = v;
                for _ in 0..depth {
                    if let Value::Array(items) = at {
                        if let Some(first) = items.first() {
                            at = first;
                        }
                    }
                }
                let got = match at {
                    Value::Array(items) => items.len() as i64,
                    _ => -1,
                };
                if got != want {
                    return Err(rt(
                        "L1011",
                        span,
                        format!(
                            "`{}` needs {want} elements but the argument has {got}",
                            p.name.text
                        ),
                    ));
                }
            }
        }
        let mut scope = HashMap::new();
        for (p, v) in f.params.iter().zip(values) {
            // A named text type's parameter holds text of its size (R95).
            let v = match collections::text_size(&p.name.norm, &self.texts) {
                Some(n) => collections::fit_text_at(v, p.dims.len(), n, span)?,
                None => v,
            };
            scope.insert(p.name.norm.clone(), v);
        }
        self.frames.push(vec![scope]);
        let result = self.run_body(f, span);
        self.frames.pop();
        result
    }

    /// Run a function body, checking its contracts (stage 0 checks them at
    /// run time; the prover will prove them at compile time).
    fn run_body(&mut self, f: &Function, span: Span) -> R<Option<Value>> {
        for c in &f.requires {
            if !self.cond(c)? {
                return Err(rt(
                    "L1013",
                    c.span,
                    format!("precondition of `{}` failed at the call", f.name.text),
                )
                .with_help(format!("called from line {}", span.line)));
            }
        }
        let value = match self.block(&f.body)? {
            Flow::Return(v) => v,
            _ => {
                return Err(rt(
                    "L0504",
                    span,
                    format!("`{}` ended without `return`", f.name.text),
                ))
            }
        };
        if !f.ensures.is_empty() {
            let frame = self.frames.last_mut().expect("frame");
            let mut scope = HashMap::new();
            if let (Some(r), Some(v)) = (&f.result, &value) {
                scope.insert(r.norm.clone(), v.clone());
            }
            frame.push(scope);
            for c in &f.ensures {
                let ok = self.cond(c);
                if !matches!(ok, Ok(true)) {
                    self.frames.last_mut().expect("frame").pop();
                    return Err(ok.err().unwrap_or_else(|| {
                        rt(
                            "L1014",
                            c.span,
                            format!("postcondition of `{}` failed", f.name.text),
                        )
                        .with_help(format!("called from line {}", span.line))
                    }));
                }
            }
            self.frames.last_mut().expect("frame").pop();
        }
        Ok(value)
    }

    fn call_builtin(&mut self, name: &str, args: &[Expr], span: Span) -> R<Option<Value>> {
        let int_arg = |it: &mut Self, i: usize| -> R<i64> { it.int(&args[i]) };
        if crate::process::NAMES.contains(&name) {
            let mut values = Vec::new();
            for a in args {
                // Text with holes is written exactly (LN-253).
                values.push(match &a.kind {
                    ExprKind::Holes { parts, .. } => self.holes(parts, None)?,
                    _ => self.arg_value(a)?,
                });
            }
            let records = &self.records;
            let find = |n: &str| records.get(&n.to_ascii_lowercase()).cloned();
            return self.process.call(name, values, self.out, &find, span);
        }
        match name {
            "read_file" | "file_length" => {
                let path = self.arg_value(&args[0])?.display();
                let full = self.base_dir.join(&path);
                let bytes = std::fs::read(&full).map_err(|e| {
                    rt(
                        "L1008",
                        args[0].span,
                        format!("cannot read `{}`: {e}", full.display()),
                    )
                })?;
                if let Some(pos) = bytes.iter().position(|b| !b.is_ascii()) {
                    return Err(rt(
                        "L1008",
                        args[0].span,
                        format!("`{path}` is not ASCII (byte {pos})"),
                    ));
                }
                if name == "file_length" {
                    return Ok(Some(Value::Int(bytes.len() as i64)));
                }
                Ok(Some(Value::array(
                    bytes.into_iter().map(Value::Char).collect(),
                )))
            }
            "character_code" => match self.eval(&args[0])? {
                Value::Char(c) => Ok(Some(Value::Int(c as i64))),
                v => Err(rt(
                    "L1010",
                    args[0].span,
                    format!("expected a character, found a {}", v.kind()),
                )),
            },
            "character_from_code" => {
                let n = int_arg(self, 0)?;
                collections::character_from_code(n, args[0].span).map(Some)
            }
            "minimum" | "maximum" => {
                let a = self.eval(&args[0])?;
                let b = self.eval(&args[1])?;
                let less = Self::less(&a, &b, span)?;
                Ok(Some(if (name == "minimum") == less { a } else { b }))
            }
            "to_bits8" | "to_bits16" | "to_bits32" | "to_bits64" => {
                let n = int_arg(self, 0)?;
                let width: u8 = name[7..].parse().unwrap_or(64);
                if n < 0 || (n as u128) > mask(width) as u128 {
                    return Err(rt(
                        "L1017",
                        args[0].span,
                        format!("{n} does not fit in {width} bits"),
                    ));
                }
                Ok(Some(Value::Bits {
                    value: n as u64,
                    width,
                }))
            }
            "to_byte" => {
                let v = self.eval(&args[0])?;
                Ok(Some(to_byte(v, args[0].span)?))
            }
            "to_count" => match self.eval(&args[0])? {
                Value::Bits { value, .. } => Ok(Some(Value::Int(value as i64))),
                // A whole number in any unit: the same number, as a count.
                Value::Int(n) => Ok(Some(Value::Int(n))),
                v => Err(rt(
                    "L1010",
                    args[0].span,
                    format!("expected a bit pattern or a number, found a {}", v.kind()),
                )),
            },
            "absolute_value" => {
                let a = int_arg(self, 0)?;
                crate::semantics::absolute(a)
                    .map(|v| Some(Value::Int(v)))
                    .map_err(|f| rt(f.code(), span, f.message()))
            }
            _ => Err(rt("L0605", span, format!("unknown built-in `{name}`"))),
        }
    }

    // ----- expressions -----------------------------------------------------

    fn int(&mut self, e: &Expr) -> R<i64> {
        match self.eval(e)? {
            Value::Int(i) => Ok(i),
            v => Err(rt(
                "L1010",
                e.span,
                format!("expected a number, found a {}", v.kind()),
            )),
        }
    }

    /// An index: a whole number, or a choice member, whose position in its
    /// choice indexes an array declared with that choice (R102).
    fn position(&mut self, e: &Expr) -> R<i64> {
        match self.eval(e)? {
            Value::Int(i) => Ok(i),
            Value::Choice { index, .. } => Ok(index as i64),
            v => Err(rt(
                "L1010",
                e.span,
                format!("expected a number, found a {}", v.kind()),
            )),
        }
    }

    pub(crate) fn less(a: &Value, b: &Value, span: Span) -> R<bool> {
        match (a, b) {
            (Value::Int(x), Value::Int(y)) => Ok(x < y),
            (Value::Char(x), Value::Char(y)) => Ok(x < y),
            _ => Err(rt(
                "L1010",
                span,
                format!("cannot order a {} and a {}", a.kind(), b.kind()),
            )),
        }
    }

    pub(crate) fn equal(a: &Value, b: &Value, span: Span) -> R<bool> {
        match (a, b) {
            // Inside records, a nullable field may be null on one side.
            (Value::Null, Value::Null) => Ok(true),
            (Value::Null, _) | (_, Value::Null) => Ok(false),
            (Value::Record(x), Value::Record(y)) => {
                if x.info.name != y.info.name {
                    return Err(rt(
                        "L1010",
                        span,
                        format!(
                            "cannot compare a `{}` record and a `{}` record",
                            x.info.name, y.info.name
                        ),
                    ));
                }
                // Field by field (R79).
                for (p, q) in x.fields.iter().zip(&y.fields) {
                    if !Self::equal(p, q, span)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() {
                    return Err(rt(
                        "L1011",
                        span,
                        format!(
                            "cannot compare text of different lengths ({} and {})",
                            x.len(),
                            y.len()
                        ),
                    )
                    .with_help("strings must be the same length to compare"));
                }
                for (p, q) in x.iter().zip(y.iter()) {
                    if !Self::equal(p, q, span)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            (
                Value::Bits {
                    value: x,
                    width: wx,
                },
                Value::Bits {
                    value: y,
                    width: wy,
                },
            ) => {
                if *wx != 0 && *wy != 0 && wx != wy {
                    return Err(rt(
                        "L1017",
                        span,
                        format!("cannot compare {wx}-bit and {wy}-bit patterns"),
                    ));
                }
                Ok(x == y)
            }
            _ if std::mem::discriminant(a) == std::mem::discriminant(b) => Ok(a == b),
            _ => Err(rt(
                "L1010",
                span,
                format!("cannot compare a {} and a {}", a.kind(), b.kind()),
            )),
        }
    }

    /// Operations on bit patterns (R63): per-bit logic, shifts and rotations
    /// (`<<%`/`>>%`), and wrapping arithmetic (`+%`, `-%`, `*%`).
    pub(crate) fn bits_op(op: BinOp, l: Value, r: Value, span: Span) -> R<Value> {
        let Value::Bits {
            value: a,
            width: wa,
        } = l
        else {
            return Err(rt(
                "L1010",
                span,
                format!("`{}` needs bit patterns", op.symbol()),
            ));
        };
        if matches!(
            op,
            BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
        ) {
            let Value::Int(n) = r else {
                return Err(rt(
                    "L1010",
                    span,
                    "a shift or rotation amount is a number of bits",
                ));
            };
            if wa == 0 {
                return Err(rt(
                    "L1017",
                    span,
                    "store the literal in a `__bitsN` value before shifting it",
                ));
            }
            if n < 0 {
                return Err(rt("L1015", span, format!("shift amount {n} is negative")));
            }
            // Defined for every amount (R63): shifting by the width or more
            // gives 0 (every bit falls off); rotating by n is rotating by
            // n mod width.
            let m = mask(wa);
            if n >= wa as i64 && matches!(op, BinOp::ShiftLeft | BinOp::ShiftRight) {
                return Ok(Value::Bits {
                    value: 0,
                    width: wa,
                });
            }
            let n = (n % wa as i64) as u32;
            let value = match op {
                BinOp::ShiftLeft => (a << n) & m,
                BinOp::ShiftRight => a >> n,
                BinOp::RotateLeft if n == 0 => a,
                BinOp::RotateRight if n == 0 => a,
                BinOp::RotateLeft => ((a << n) | (a >> (wa as u32 - n))) & m,
                _ => ((a >> n) | (a << (wa as u32 - n))) & m,
            };
            return Ok(Value::Bits { value, width: wa });
        }
        let Value::Bits {
            value: b,
            width: wb,
        } = r
        else {
            return Err(rt(
                "L1010",
                span,
                format!(
                    "`{}` needs two bit patterns, found a {}",
                    op.symbol(),
                    r.kind()
                ),
            )
            .with_help("convert numbers with `to_bits32(n)`; write literals as `0x...`"));
        };
        let width = match (wa, wb) {
            (0, w) | (w, 0) => w,
            (x, y) if x == y => x,
            (x, y) => {
                return Err(rt(
                    "L1017",
                    span,
                    format!("cannot combine {x}-bit and {y}-bit patterns"),
                ))
            }
        };
        if width == 0 {
            return Err(rt(
                "L1017",
                span,
                "store a literal in a `__bitsN` value first",
            ));
        }
        let m = mask(width);
        if a > m || b > m {
            return Err(rt(
                "L1017",
                span,
                format!("a literal does not fit in {width} bits"),
            ));
        }
        let value = match op {
            BinOp::And => a & b,
            BinOp::Or => a | b,
            BinOp::Xor => a ^ b,
            BinOp::WrapAdd => a.wrapping_add(b) & m,
            BinOp::WrapSub => a.wrapping_sub(b) & m,
            BinOp::WrapMul => a.wrapping_mul(b) & m,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) => {
                return Err(rt(
                    "L1010",
                    span,
                    format!("`{}` is not defined on bit patterns", op.symbol()),
                )
                .with_help("bit patterns wrap: use `+%`, `-%`, `*%`"))
            }
            _ => {
                return Err(rt(
                    "L1010",
                    span,
                    format!("`{}` is not defined on bit patterns", op.symbol()),
                ))
            }
        };
        Ok(Value::Bits { value, width })
    }

    /// A range check (R22, R98), shared with the VM: a whole number
    /// stored into `dest`, whose range is `low..=high`, must lie in it
    /// (L1020). `null` passes.
    pub(crate) fn range_check(v: Value, low: i64, high: i64, dest: &str, span: Span) -> R<Value> {
        if let Value::Int(n) = v {
            if n < i64::from(low) || n > i64::from(high) {
                return Err(rt(
                    "L1020",
                    span,
                    format!("{n} is outside the range {low} to {high} of {dest}"),
                ));
            }
        }
        Ok(v)
    }

    /// A unit conversion (R25, R101), shared with the VM:
    /// `(v * num + add) / den`, computed exactly and rounded once in the
    /// direction the program wrote (down, up, or nearest with ties to even).
    /// `null` stays `null`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn convert(
        v: Value,
        num: i64,
        add: i64,
        den: i64,
        rounding: Rounding,
        from: &str,
        to: &str,
        span: Span,
    ) -> R<Value> {
        let x = match v {
            Value::Int(x) => x,
            Value::Null => return Ok(Value::Null),
            v => {
                return Err(rt(
                    "L1010",
                    span,
                    format!("only numbers convert, found a {}", v.kind()),
                ))
            }
        };
        crate::semantics::convert(x, num, add, den, rounding)
            .map(Value::Int)
            .map_err(|f| {
                rt(
                    f.code(),
                    span,
                    format!("{} converting {from} to {to}", f.message()),
                )
            })
    }

    fn eval(&mut self, e: &Expr) -> R<Value> {
        match &e.kind {
            ExprKind::Convert {
                value,
                num,
                add,
                den,
                rounding,
                from,
                to,
            } => {
                let v = self.eval(value)?;
                Self::convert(v, *num, *add, *den, *rounding, from, to, e.span)
            }
            ExprKind::RangeCheck {
                value,
                low,
                high,
                dest,
                audit,
            } => {
                let v = self.eval(value)?;
                let checked = Self::range_check(v, *low, *high, dest, e.span);
                match audit {
                    Some(proof) => {
                        checked.map_err(|d| crate::ranges::audit_error("range", proof, &d))
                    }
                    None => checked,
                }
            }
            ExprKind::Int(s) => crate::semantics::literal(s)
                .map(Value::Int)
                .ok_or_else(|| rt("L1009", e.span, "number too large")),
            // `-9_223_372_036_854_775_808`: the smallest whole number, whose
            // digits alone don't fit.
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } if matches!(&operand.kind, ExprKind::Int(s) if crate::semantics::negative_literal(s).is_some()) =>
            {
                let ExprKind::Int(s) = &operand.kind else {
                    unreachable!()
                };
                Ok(Value::Int(
                    crate::semantics::negative_literal(s).expect("matched"),
                ))
            }
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Bits(v) => Ok(Value::Bits {
                value: *v,
                width: 0,
            }),
            ExprKind::Decimal(_) => Err(rt(
                "L1012",
                e.span,
                "decimal numbers are not supported by the stage 0 interpreter yet",
            )),
            ExprKind::Str(s) => {
                let bytes: Vec<Value> = s.bytes().map(Value::Char).collect();
                if bytes.len() == 1 {
                    Ok(bytes.into_iter().next().unwrap())
                } else {
                    Ok(Value::array(bytes))
                }
            }
            ExprKind::Holes { parts, cap } => self.holes(parts, *cap),
            ExprKind::Name(n) => self
                .get(&n.norm)
                .or_else(|| self.members.get(&n.norm))
                .cloned()
                .ok_or_else(|| rt("L0605", n.span, format!("`{}` is not declared", n.text))),
            ExprKind::Index { base, indices } => {
                if matches!(self.get(&base.norm), Some(Value::Collection(_))) {
                    // `m[key]`: the value, or null (R92).
                    let key = self.arg_value(&indices[0])?;
                    let Some(Value::Collection(c)) = self.get(&base.norm) else {
                        unreachable!("checked above");
                    };
                    return c.get(key, e.span);
                }
                let mut idx = Vec::new();
                for i in indices {
                    idx.push(self.position(i)?);
                }
                let root = self.get(&base.norm).ok_or_else(|| {
                    rt(
                        "L0605",
                        base.span,
                        format!("`{}` is not declared", base.text),
                    )
                })?;
                Self::index_into(root, &idx, e.span).cloned()
            }
            ExprKind::Null => Ok(Value::Null),
            ExprKind::Field { .. } | ExprKind::Element { .. } => self.eval_path(e),
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => match Method::find(&method.norm) {
                Some(m) => self.lang_method(receiver, m, args, e.span),
                None => self
                    .call_on(Some(receiver), method, args, e.span)?
                    .ok_or_else(|| rt("L0611", e.span, "procedure has no value")),
            },
            ExprKind::View { base, .. } => {
                // An array read through a variable (`line__text`, a row
                // `grid[1]`, a field) is read in place, not copied first,
                // so a view costs only its window (R84). Indices are
                // evaluated first, then the brackets, and the path is
                // followed last. Anything else is evaluated as a value.
                let in_place = match &base.kind {
                    ExprKind::Index { base: b, .. } => {
                        !matches!(self.get(&b.norm), Some(Value::Collection(_)))
                    }
                    ExprKind::Name(_) | ExprKind::Field { .. } | ExprKind::Element { .. } => true,
                    _ => false,
                };
                let mut steps = Vec::new();
                let root = if in_place {
                    self.path(base, &mut steps)?
                } else {
                    Base::Value(self.arg_value(base)?)
                };
                let cuts = self.view_brackets(e)?;
                let array = match &root {
                    Base::Value(v) => navigate(v, &steps, base.span)?,
                    Base::Var(name, span) => {
                        let v = self.get(name).ok_or_else(|| {
                            rt("L0605", *span, format!("`{name}` is not declared"))
                        })?;
                        navigate(v, &steps, base.span)?
                    }
                };
                let sels = collections::view_cuts(array, &cuts, e.span)?;
                Ok(collections::view_read(array, &sels))
            }
            ExprKind::RecordLit { ty, fields, .. } => {
                let (Some(info), Some(decl)) = (
                    self.records.get(&ty.norm).cloned(),
                    self.record_decls.get(&ty.norm).copied(),
                ) else {
                    return Err(rt("L0805", ty.span, format!("no record `{}`", ty.text)));
                };
                let mut values = vec![Value::Null; info.fields.len()];
                // Fields are evaluated in the order the literal lists them.
                for f in fields {
                    let Some(k) = info.fields.iter().position(|x| *x == f.name.norm) else {
                        return Err(rt("L0806", f.name.span, "no such field"));
                    };
                    values[k] = self.fitted(&f.name.norm, &decl.fields[k].dims, &f.init, f.span)?;
                }
                Ok(Value::Record(Rc::new(RecordValue {
                    info,
                    fields: values,
                })))
            }
            ExprKind::IsNull { value, negated } => {
                let v = self.eval(value)?;
                Ok(Value::Bool((v == Value::Null) != *negated))
            }
            // R99: the first position.
            ExprKind::First => Ok(Value::Int(0)),
            // R99: the last position, the length of what is indexed less one.
            ExprKind::Last { length } => match self.eval(length)? {
                Value::Int(n) => Ok(Value::Int(n - 1)),
                v => Err(rt(
                    "L1010",
                    e.span,
                    format!("`last` needs an array, not a {}", v.kind()),
                )),
            },
            ExprKind::Length { base, used } => {
                let owned;
                let value = match &base.kind {
                    ExprKind::Name(n) => self.get(&n.norm).ok_or_else(|| {
                        rt("L0605", n.span, format!("`{}` is not declared", n.text))
                    })?,
                    _ => {
                        owned = self.eval(base)?;
                        &owned
                    }
                };
                if let Value::Collection(c) = value {
                    // R58: the capacity, or how many items are in it now.
                    let n = if *used { c.len() } else { c.capacity };
                    return Ok(Value::Int(n as i64));
                }
                let Value::Array(items) = value else {
                    return Err(rt("L1010", base.span, "`.length` needs an array"));
                };
                if !*used {
                    return Ok(Value::Int(items.len() as i64));
                }
                // Used length of padded text: up to the last non-space (R21).
                let mut n = items.len();
                while n > 0 && items[n - 1] == Value::Char(b' ') {
                    n -= 1;
                }
                if items.iter().any(|v| !matches!(v, Value::Char(_))) {
                    return Err(rt(
                        "L1010",
                        base.span,
                        "`.size()` is for text; use `.length`",
                    ));
                }
                Ok(Value::Int(n as i64))
            }
            ExprKind::Restarts(ctx) => self
                .restart_counts
                .iter()
                .rev()
                .find(|(n, _)| *n == ctx.norm)
                .map(|(_, c)| Value::Int(*c))
                .ok_or_else(|| rt("L0501", ctx.span, "not an enclosing context")),
            ExprKind::Call { callee, args } => self
                .call(callee, args, e.span)?
                .ok_or_else(|| rt("L0611", e.span, "procedure has no value")),
            ExprKind::Unary { op, operand } => match (op, self.eval(operand)?) {
                (UnOp::Neg, Value::Int(i)) => negate(i, e.span),
                (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
                (UnOp::Not, Value::Bits { value, width }) if width != 0 => Ok(Value::Bits {
                    value: !value & mask(width),
                    width,
                }),
                (_, v) => Err(rt(
                    "L1010",
                    e.span,
                    format!("invalid operand: a {}", v.kind()),
                )),
            },
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    let l = self.eval(lhs)?;
                    if let Value::Bool(l) = l {
                        // Conditions: left to right, stopping early (like
                        // Ada's `and then` / `or else`). Provisional.
                        if (*op == BinOp::And && !l) || (*op == BinOp::Or && l) {
                            return Ok(Value::Bool(l));
                        }
                        return Ok(Value::Bool(self.cond(rhs)?));
                    }
                    // Bit patterns: per bit (R63).
                    let r = self.eval(rhs)?;
                    return Self::bits_op(*op, l, r, e.span);
                }
                let l = self.eval(lhs)?;
                let r = self.eval(rhs)?;
                Self::binary(*op, l, r, e.span)
            }
        }
    }

    /// Every binary operator except the short-circuiting `and`/`or` on
    /// conditions. Shared by the tree-walker and the VM.
    pub(crate) fn binary(op: BinOp, l: Value, r: Value, span: Span) -> R<Value> {
        let op = &op;
        if let Value::Bits { .. } = l {
            if !matches!(op, BinOp::Eq | BinOp::Ne) {
                return Self::bits_op(*op, l, r, span);
            }
        }
        match &op {
            BinOp::Eq => Ok(Value::Bool(Self::equal(&l, &r, span)?)),
            BinOp::Ne => Ok(Value::Bool(!Self::equal(&l, &r, span)?)),
            BinOp::Lt => Ok(Value::Bool(Self::less(&l, &r, span)?)),
            BinOp::Ge => Ok(Value::Bool(!Self::less(&l, &r, span)?)),
            BinOp::Gt => Ok(Value::Bool(Self::less(&r, &l, span)?)),
            BinOp::Le => Ok(Value::Bool(!Self::less(&r, &l, span)?)),
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) => {
                let (Value::Int(a), Value::Int(b)) = (&l, &r) else {
                    return Err(rt(
                        "L1010",
                        span,
                        format!(
                            "arithmetic needs numbers, found a {} and a {}",
                            l.kind(),
                            r.kind()
                        ),
                    ));
                };
                // Whole-number division rounds as written after it (R104);
                // with no method, the checker proved it exact.
                arithmetic(*op, *a, *b, span)
            }
            BinOp::Rem | BinOp::Mod => {
                let (Value::Int(a), Value::Int(b)) = (&l, &r) else {
                    return Err(rt(
                        "L1010",
                        span,
                        format!("`{}` needs numbers", op.symbol()),
                    ));
                };
                arithmetic(*op, *a, *b, span)
            }
            BinOp::Xor
            | BinOp::ShiftLeft
            | BinOp::ShiftRight
            | BinOp::RotateLeft
            | BinOp::RotateRight
            | BinOp::WrapAdd
            | BinOp::WrapSub
            | BinOp::WrapMul => Err(rt(
                "L1010",
                span,
                format!("`{}` needs bit patterns, found a {}", op.symbol(), l.kind()),
            )
            .with_help("bit operations work on `__bits8/16/32/64` values")),
            BinOp::And | BinOp::Or => unreachable!(),
        }
    }
}

/// A whole-number operator on two whole numbers, by the one definition of
/// arithmetic every engine shares (`semantics`, LN-350).
pub(crate) fn arithmetic(op: BinOp, a: i64, b: i64, span: Span) -> R<Value> {
    match crate::semantics::binary(op, a, b) {
        Some(Ok(v)) => Ok(Value::Int(v)),
        Some(Err(f)) => Err(rt(f.code(), span, f.message())),
        None => Err(rt(
            "L1010",
            span,
            format!("`{}` is not whole-number arithmetic", op.symbol()),
        )),
    }
}

/// `-a` on a whole number (`semantics::negate`).
pub(crate) fn negate(a: i64, span: Span) -> R<Value> {
    crate::semantics::negate(a)
        .map(Value::Int)
        .map_err(|f| rt(f.code(), span, f.message()))
}
