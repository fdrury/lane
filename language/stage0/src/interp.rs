//! Stage 0 tree-walking interpreter.
//!
//! Until the prover exists, properties that will eventually be proven at
//! compile time (array bounds, division by zero, overflow, exclusive guards)
//! are checked at run time instead, and reported as coded errors.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;

use crate::ast::*;
use crate::builtins;
use crate::diag::Diagnostic;
use crate::span::Span;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i128),
    Char(u8),
    Bool(bool),
    /// A bit pattern of `width` bits (8/16/32/64). Width 0 marks a literal
    /// whose width comes from where it is used.
    Bits {
        value: u64,
        width: u8,
    },
    Array(Vec<Value>),
}

pub(crate) fn mask(width: u8) -> u64 {
    if width >= 64 {
        u64::MAX
    } else {
        (1u64 << width) - 1
    }
}

/// The bit width a name declares through its unit (`state__bits32`).
pub(crate) fn bits_width(norm: &str) -> Option<u8> {
    match norm.rsplit_once("__")?.1 {
        "bits8" => Some(8),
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

/// A writable location: a variable plus array indices.
struct Place {
    name: String,
    indices: Vec<i128>,
    span: Span,
}

pub struct Interp<'a> {
    functions: HashMap<String, &'a Function>,
    globals: HashMap<String, Value>,
    frames: Vec<Vec<HashMap<String, Value>>>,
    base_dir: PathBuf,
    out: &'a mut dyn Write,
    /// Active contexts and how many times each has restarted (R77).
    restart_counts: Vec<(String, i128)>,
}

pub(crate) fn rt(code: &'static str, span: Span, msg: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, span, msg)
}

impl<'a> Interp<'a> {
    pub fn new(program: &'a Program, base_dir: PathBuf, out: &'a mut dyn Write) -> R<Self> {
        let mut it = Interp {
            functions: HashMap::new(),
            globals: HashMap::new(),
            frames: Vec::new(),
            base_dir,
            out,
            restart_counts: Vec::new(),
        };
        for item in &program.items {
            if let Item::Function(f) = item {
                it.functions.insert(f.name.norm.clone(), f);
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
        if f.result.is_some() || !f.params.is_empty() {
            return Err(rt(
                "L0623",
                f.name.span,
                format!("the entry point must be `procedure {entry}(void)`"),
            ));
        }
        self.call_user(f, Vec::new(), f.name.span)?;
        let _ = self.out.flush();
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
        let mut sizes = Vec::new();
        for dim in &d.dims {
            let n = self.int(dim)?;
            sizes.push(n as usize);
        }
        let v = self.init_value(&d.init, &sizes)?;
        match bits_width(&d.name.norm) {
            Some(w) => Self::size_bits(v, w, d.span),
            None => Ok(v),
        }
    }

    /// Give bit-pattern literals the width of where they are stored.
    pub(crate) fn size_bits(v: Value, width: u8, span: Span) -> R<Value> {
        match v {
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
            Value::Array(items) => Ok(Value::Array(
                items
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

    fn init_value(&mut self, init: &Init, sizes: &[usize]) -> R<Value> {
        match init {
            Init::Expr(e) => {
                if let (ExprKind::Str(s), Some(&n)) = (&e.kind, sizes.first()) {
                    let mut chars: Vec<Value> = s.bytes().map(Value::Char).collect();
                    if chars.len() > n {
                        return Err(rt("L0620", e.span, "text is longer than the array"));
                    }
                    chars.resize(n, Value::Char(b' '));
                    return Ok(Value::Array(chars));
                }
                let v = self.arg_value(e)?;
                if let (Some(&n), Value::Array(items)) = (sizes.first(), &v) {
                    if items.len() != n {
                        return Err(rt(
                            "L1011",
                            e.span,
                            format!("{} items can't initialize an array of {n}", items.len()),
                        ));
                    }
                }
                Ok(v)
            }
            Init::Fill { value, .. } => {
                let v = self.eval(value)?;
                Ok(Self::filled(&v, sizes))
            }
            Init::List { items, .. } => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.init_value(item, sizes.get(1..).unwrap_or(&[]))?);
                }
                Ok(Value::Array(out))
            }
        }
    }

    pub(crate) fn filled(v: &Value, sizes: &[usize]) -> Value {
        match sizes.split_first() {
            None => v.clone(),
            Some((&n, rest)) => Value::Array(vec![Self::filled(v, rest); n]),
        }
    }

    fn place(&mut self, e: &Expr) -> R<Place> {
        match &e.kind {
            ExprKind::Name(n) => Ok(Place {
                name: n.norm.clone(),
                indices: Vec::new(),
                span: e.span,
            }),
            ExprKind::Index { base, indices } => {
                let mut idx = Vec::new();
                for i in indices {
                    idx.push(self.int(i)?);
                }
                Ok(Place {
                    name: base.norm.clone(),
                    indices: idx,
                    span: e.span,
                })
            }
            _ => Err(rt("L0621", e.span, "not a writable place")),
        }
    }

    pub(crate) fn index_into<'v>(mut v: &'v Value, indices: &[i128], span: Span) -> R<&'v Value> {
        for &i in indices {
            match v {
                Value::Array(items) => {
                    if i < 0 || i as usize >= items.len() {
                        return Err(rt(
                            "L1001",
                            span,
                            format!("index {i} is outside 0..{}", items.len().saturating_sub(1)),
                        ));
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
        let mut v = self
            .get_mut(&name)
            .ok_or_else(|| rt("L0605", span, format!("`{name}` is not declared")))?;
        for &i in &p.indices {
            match v {
                Value::Array(items) => {
                    if i < 0 || i as usize >= items.len() {
                        return Err(rt(
                            "L1001",
                            span,
                            format!("index {i} is outside 0..{}", items.len().saturating_sub(1)),
                        ));
                    }
                    v = &mut items[i as usize];
                }
                _ => return Err(rt("L1010", span, "indexing something that is not an array")),
            }
        }
        Self::store_into(v, value, span)
    }

    /// Store `value` into an existing slot, with Lane's assignment rules:
    /// bit-pattern width, matching kind, and text padding (R21).
    pub(crate) fn store_into(v: &mut Value, value: Value, span: Span) -> R<()> {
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
        *v = value;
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
            StmtKind::Assign { target, value } => {
                let v = self.eval(value)?;
                let p = self.place(target)?;
                self.write_place(&p, v)?;
                Ok(Flow::Normal)
            }
            StmtKind::Call(e) => {
                if let ExprKind::Call { callee, args } = &e.kind {
                    self.call(callee, args, e.span)?;
                }
                Ok(Flow::Normal)
            }
            StmtKind::Return(v) => {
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

    /// `start context_x for item in array { ... }` (R76).
    fn run_each(&mut self, name: &str, fe: &ForEach, body: Option<&Block>) -> R<Flow> {
        let Some(body) = body else {
            return Ok(Flow::Normal);
        };
        let items = match self.arg_value(&fe.array)? {
            Value::Array(items) => items,
            v => {
                return Err(rt(
                    "L1010",
                    fe.array.span,
                    format!("`for ... in` needs an array, found a {}", v.kind()),
                ))
            }
        };
        for item in items {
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
        if let Some(b) = builtins::find(&callee.norm) {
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
        for a in args {
            values.push(self.arg_value(a)?);
        }
        self.call_user(f, values, span)
    }

    fn arg_value(&mut self, a: &Expr) -> R<Value> {
        if let ExprKind::Name(n) = &a.kind {
            if let Some(v) = self.get(&n.norm) {
                return Ok(v.clone());
            }
        }
        self.eval(a)
    }

    fn call_user(&mut self, f: &Function, values: Vec<Value>, span: Span) -> R<Option<Value>> {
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
                    Value::Array(items) => items.len() as i128,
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
        let int_arg = |it: &mut Self, i: usize| -> R<i128> { it.int(&args[i]) };
        match name {
            "print" => {
                let v = self.arg_value(&args[0])?;
                let _ = writeln!(self.out, "{}", v.display());
                Ok(None)
            }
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
                    return Ok(Some(Value::Int(bytes.len() as i128)));
                }
                Ok(Some(Value::Array(
                    bytes.into_iter().map(Value::Char).collect(),
                )))
            }
            "character_code" => match self.eval(&args[0])? {
                Value::Char(c) => Ok(Some(Value::Int(c as i128))),
                v => Err(rt(
                    "L1010",
                    args[0].span,
                    format!("expected a character, found a {}", v.kind()),
                )),
            },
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
            "to_count" => match self.eval(&args[0])? {
                Value::Bits { value, .. } => Ok(Some(Value::Int(value as i128))),
                v => Err(rt(
                    "L1010",
                    args[0].span,
                    format!("expected a bit pattern, found a {}", v.kind()),
                )),
            },
            "absolute_value" => {
                let a = int_arg(self, 0)?;
                a.checked_abs()
                    .map(|v| Some(Value::Int(v)))
                    .ok_or_else(|| rt("L1009", span, "overflow"))
            }
            _ => Err(rt("L0605", span, format!("unknown built-in `{name}`"))),
        }
    }

    // ----- expressions -----------------------------------------------------

    fn int(&mut self, e: &Expr) -> R<i128> {
        match self.eval(e)? {
            Value::Int(i) => Ok(i),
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
                for (p, q) in x.iter().zip(y) {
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
            if n >= wa as i128 && matches!(op, BinOp::ShiftLeft | BinOp::ShiftRight) {
                return Ok(Value::Bits {
                    value: 0,
                    width: wa,
                });
            }
            let n = (n % wa as i128) as u32;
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
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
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

    fn eval(&mut self, e: &Expr) -> R<Value> {
        match &e.kind {
            ExprKind::Int(s) => s
                .parse::<i128>()
                .map(Value::Int)
                .map_err(|_| rt("L1009", e.span, "number too large")),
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
                    Ok(Value::Array(bytes))
                }
            }
            ExprKind::Name(n) => self
                .get(&n.norm)
                .cloned()
                .ok_or_else(|| rt("L0605", n.span, format!("`{}` is not declared", n.text))),
            ExprKind::Index { base, indices } => {
                let mut idx = Vec::new();
                for i in indices {
                    idx.push(self.int(i)?);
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
                let Value::Array(items) = value else {
                    return Err(rt("L1010", base.span, "`.length` needs an array"));
                };
                if !*used {
                    return Ok(Value::Int(items.len() as i128));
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
                Ok(Value::Int(n as i128))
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
                (UnOp::Neg, Value::Int(i)) => Ok(Value::Int(-i)),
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
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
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
                let (a, b) = (*a, *b);
                let v = match op {
                    BinOp::Add => a.checked_add(b),
                    BinOp::Sub => a.checked_sub(b),
                    BinOp::Mul => a.checked_mul(b),
                    _ => {
                        if b == 0 {
                            return Err(rt("L1002", span, "division by zero"));
                        }
                        // Whole-number division truncates toward zero,
                        // as in C, Ada, Java, and Rust (R65).
                        a.checked_div(b)
                    }
                };
                v.map(Value::Int)
                    .ok_or_else(|| rt("L1009", span, "arithmetic overflow"))
            }
            BinOp::Rem | BinOp::Mod => {
                let (Value::Int(a), Value::Int(b)) = (&l, &r) else {
                    return Err(rt(
                        "L1010",
                        span,
                        format!("`{}` needs numbers", op.symbol()),
                    ));
                };
                if *b == 0 {
                    return Err(rt("L1002", span, "division by zero"));
                }
                let r = a % b; // remainder: sign of a
                let v = if *op == BinOp::Mod && r != 0 && ((r < 0) != (*b < 0)) {
                    r + b // modulo: sign of b
                } else {
                    r
                };
                Ok(Value::Int(v))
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
