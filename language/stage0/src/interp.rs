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
    Array(Vec<Value>),
}

impl Value {
    fn kind(&self) -> &'static str {
        match self {
            Value::Int(_) => "number",
            Value::Char(_) => "character",
            Value::Bool(_) => "condition",
            Value::Array(_) => "array",
        }
    }

    pub fn display(&self) -> String {
        match self {
            Value::Int(i) => i.to_string(),
            Value::Char(c) => (*c as char).to_string(),
            Value::Bool(b) => b.to_string(),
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

type R<T> = Result<T, Diagnostic>;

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
}

fn rt(code: &'static str, span: Span, msg: impl Into<String>) -> Diagnostic {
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
        self.init_value(&d.init, &sizes)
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
                self.eval(e)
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

    fn filled(v: &Value, sizes: &[usize]) -> Value {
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

    fn index_into<'v>(mut v: &'v Value, indices: &[i128], span: Span) -> R<&'v Value> {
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
                arms,
                default,
                ..
            } => loop {
                // Arms are checked on every entry, including after `restart`.
                let body = match self.choose_arm(arms)? {
                    Some(i) => &arms[i].body,
                    None => match default {
                        Some(d) => d,
                        None => return Ok(Flow::Normal), // no arm true: skip
                    },
                };
                match self.block(body)? {
                    Flow::Leave(n) if n == name.norm => return Ok(Flow::Normal),
                    Flow::Restart(n) if n == name.norm => continue,
                    Flow::Normal => return Ok(Flow::Normal),
                    other => return Ok(other),
                }
            },
        }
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
            "floor_divide" | "modulo" => {
                let a = int_arg(self, 0)?;
                let b = int_arg(self, 1)?;
                if b == 0 {
                    return Err(rt("L1002", args[1].span, "division by zero"));
                }
                let mut q = a / b;
                if (a % b != 0) && ((a < 0) != (b < 0)) {
                    q -= 1;
                }
                let v = if name == "floor_divide" { q } else { a - b * q };
                Ok(Some(Value::Int(v)))
            }
            "minimum" | "maximum" => {
                let a = self.eval(&args[0])?;
                let b = self.eval(&args[1])?;
                let less = Self::less(&a, &b, span)?;
                Ok(Some(if (name == "minimum") == less { a } else { b }))
            }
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

    fn less(a: &Value, b: &Value, span: Span) -> R<bool> {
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

    fn equal(a: &Value, b: &Value, span: Span) -> R<bool> {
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
            _ if std::mem::discriminant(a) == std::mem::discriminant(b) => Ok(a == b),
            _ => Err(rt(
                "L1010",
                span,
                format!("cannot compare a {} and a {}", a.kind(), b.kind()),
            )),
        }
    }

    fn eval(&mut self, e: &Expr) -> R<Value> {
        match &e.kind {
            ExprKind::Int(s) => s
                .parse::<i128>()
                .map(Value::Int)
                .map_err(|_| rt("L1009", e.span, "number too large")),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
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
                        "`.length()` is for text; use `.length`",
                    ));
                }
                Ok(Value::Int(n as i128))
            }
            ExprKind::Call { callee, args } => self
                .call(callee, args, e.span)?
                .ok_or_else(|| rt("L0611", e.span, "procedure has no value")),
            ExprKind::Unary { op, operand } => match (op, self.eval(operand)?) {
                (UnOp::Neg, Value::Int(i)) => Ok(Value::Int(-i)),
                (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
                (_, v) => Err(rt(
                    "L1010",
                    e.span,
                    format!("invalid operand: a {}", v.kind()),
                )),
            },
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    // Evaluated left to right, stopping early (like Ada's
                    // `and then` / `or else`). Provisional.
                    let l = self.cond(lhs)?;
                    if (*op == BinOp::And && !l) || (*op == BinOp::Or && l) {
                        return Ok(Value::Bool(l));
                    }
                    return Ok(Value::Bool(self.cond(rhs)?));
                }
                let l = self.eval(lhs)?;
                let r = self.eval(rhs)?;
                let span = e.span;
                match op {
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
                                    return Err(rt("L1002", rhs.span, "division by zero"));
                                }
                                if a % b != 0 {
                                    return Err(rt(
                                        "L1003",
                                        span,
                                        format!("{a} / {b} is not a whole number"),
                                    )
                                    .with_help(
                                        "rounding must be explicit: use `floor_divide` or `modulo`",
                                    ));
                                }
                                Some(a / b)
                            }
                        };
                        v.map(Value::Int)
                            .ok_or_else(|| rt("L1009", span, "arithmetic overflow"))
                    }
                    BinOp::And | BinOp::Or => unreachable!(),
                }
            }
        }
    }
}
