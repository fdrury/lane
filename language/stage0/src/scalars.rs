//! Type errors in single values, found when checking (L0834).
//!
//! The checker leaves the types of numbers, flags, characters and bit
//! patterns to run time (`check.rs`, `Kind::Plain`). Some type errors are
//! certain from the program alone, whatever its input: `"a" + 1`, a number
//! as a condition, `+` on bit patterns. The VM would stop at them with
//! L1010 or L1017 every time it got there, and the native back end would
//! have to compile a run-time stop with no other path, code that can never
//! do anything else (R100). This pass reports them when checking instead,
//! with the VM's own message: it types each expression from the names'
//! units and the literals, asks the VM's semantics (`operators::binary`,
//! `bits_op`, `store_into`, `size_bits`) about sample values of those
//! types, and reports what they refuse.
//!
//! It is deliberately conservative: an expression whose type it can't be
//! sure of (a name without a unit, a call, a field, an array) is not
//! checked. Whatever it doesn't catch, the native back end refuses to
//! compile (L0701) rather than compiling a stop.
//!
//! It also keeps bytes apart (L0835, LN-246). A byte (`data__byte`) is raw
//! data, 0 to 255; every engine holds it as an 8-bit pattern, so the VM
//! would let it be added to or masked. Here a byte compares only with
//! another byte (`==`, `!=`), and is stored only where a byte is held:
//! `to_byte(x)` makes one from a whole number or a character, `to_count(b)`
//! gives its value. A byte is known by its name's unit wherever the name
//! is: a variable, a parameter, an element, a field, or a call.

use std::collections::HashMap;

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::names;
use crate::operators;
use crate::span::Span;
use crate::value::{self, Value};

/// The type of a single value, as far as this pass is sure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum T {
    Number,
    Flag,
    Char,
    /// A bit pattern; width 0 is a literal that takes its width from where
    /// it is used.
    Bits(u8),
    /// A byte of raw data (held as an 8-bit pattern).
    Byte,
    Unknown,
}

impl T {
    fn sample(self) -> Option<Value> {
        Some(match self {
            T::Number => Value::Int(1),
            T::Flag => Value::Bool(true),
            T::Char => Value::Char(b'a'),
            T::Bits(width) => Value::Bits { value: 0, width },
            T::Byte => Value::Bits { value: 0, width: 8 },
            T::Unknown => return None,
        })
    }

    fn of(v: &Value) -> T {
        match v {
            Value::Int(_) => T::Number,
            Value::Bool(_) => T::Flag,
            Value::Char(_) => T::Char,
            Value::Bits { width, .. } => T::Bits(*width),
            _ => T::Unknown,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            T::Byte => "byte",
            _ => self.sample().map_or("value", |v| v.kind()),
        }
    }
}

/// A name in scope: its element type and number of dimensions.
#[derive(Clone, Copy)]
struct Var {
    t: T,
    dims: usize,
}

/// The type a name's unit gives (R70, R96): `None` if it says nothing
/// this pass relies on. Text is an array of characters.
fn unit_type(norm: &str) -> Option<(T, usize)> {
    let unit = names::unit(norm)?;
    Some(match unit {
        "flag" => (T::Flag, 0),
        "character" => (T::Char, 0),
        "text" => (T::Char, 1),
        "bits8" => (T::Bits(8), 0),
        "bits16" => (T::Bits(16), 0),
        "bits32" => (T::Bits(32), 0),
        "bits64" => (T::Bits(64), 0),
        "byte" => (T::Byte, 0),
        u if u.ends_with("_i") && names::number_unit(u).is_some() => (T::Number, 0),
        _ => return None,
    })
}

struct Pass {
    scopes: Vec<HashMap<String, Var>>,
    diags: Vec<Diagnostic>,
}

/// Report every certain type error in `program` (L0834).
pub fn check(program: &Program) -> Vec<Diagnostic> {
    let mut p = Pass {
        scopes: vec![HashMap::new()],
        diags: Vec::new(),
    };
    for item in &program.items {
        if let Item::Decl(d) = item {
            p.decl(d);
        }
    }
    for item in &program.items {
        if let Item::Function(f) = item {
            p.scopes.push(HashMap::new());
            for prm in &f.params {
                if let Some((t, d)) = unit_type(&prm.name.norm) {
                    let dims = if d == 1 { 1 } else { prm.dims.len() };
                    p.declare(&prm.name.norm, Var { t, dims });
                }
            }
            for c in f.requires.iter().chain(&f.ensures) {
                p.cond(c);
            }
            p.block(&f.body);
            p.scopes.pop();
        }
    }
    p.diags
}

impl Pass {
    fn err(&mut self, span: Span, msg: String) {
        self.diags
            .push(Diagnostic::error("L0834", span, msg).with_help(
                "this would stop the program every time it runs here (L1010 or L1017 in `lane \
                 run`), so it is reported now (R100)",
            ));
    }

    /// L0835: a byte used as something other than a byte (LN-246).
    fn byte_err(&mut self, span: Span, msg: String, help: &str) {
        self.diags
            .push(Diagnostic::error("L0835", span, msg).with_help(help));
    }

    fn declare(&mut self, norm: &str, v: Var) {
        if let Some(s) = self.scopes.last_mut() {
            s.insert(norm.to_string(), v);
        }
    }

    fn lookup(&self, norm: &str) -> Option<Var> {
        self.scopes.iter().rev().find_map(|s| s.get(norm).copied())
    }

    fn block(&mut self, b: &Block) {
        self.scopes.push(HashMap::new());
        for s in &b.stmts {
            self.stmt(s);
        }
        self.scopes.pop();
    }

    fn decl(&mut self, d: &Decl) {
        let named = unit_type(&d.name.norm);
        let value = match &d.init {
            Some(Init::Expr(e) | Init::Fill { value: e, .. }) => Some((self.ty(e), e)),
            Some(init @ Init::List { .. }) => {
                self.init_items(init);
                None
            }
            // Declared with no value (R112).
            None => None,
        };
        if let (Some((want, wd)), Some((t, e))) = (named, value) {
            // A single value, or the value that fills each item.
            let single = match d.init {
                Some(Init::Fill { .. }) => true,
                _ => d.dims.is_empty() && wd == 0,
            };
            if single {
                self.store(want, t, e, true);
            }
        }
        // A name without a unit takes its value's type, which may change
        // with each assignment in stage 0: not relied on.
        let var = match named {
            Some((t, 1)) => Var {
                t,
                dims: d.dims.len().max(1),
            },
            Some((t, _)) => Var {
                t,
                dims: d.dims.len(),
            },
            None => Var {
                t: T::Unknown,
                dims: d.dims.len(),
            },
        };
        self.declare(&d.name.norm, var);
    }

    fn init_items(&mut self, init: &Init) {
        match init {
            Init::Expr(e) | Init::Fill { value: e, .. } => {
                self.ty(e);
            }
            Init::List { items, .. } => {
                for i in items {
                    self.init_items(i);
                }
            }
        }
    }

    /// A value of type `t` stored where a `want` is held (VM:
    /// `store_into`; a declaration sizes a bit-pattern literal with
    /// `size_bits`).
    fn store(&mut self, want: T, t: T, e: &Expr, declare: bool) {
        let literal = matches!(e.kind, ExprKind::Bits(_));
        if (want == T::Byte) != (t == T::Byte) && t != T::Unknown && want != T::Unknown && !literal
        {
            let help = if want == T::Byte {
                "make a byte with `to_byte(x)`, from a whole number in 0..255 or a character"
            } else {
                "a byte gives its value with `to_count(b)`, and its bits with `to_bits8(to_count(b))`"
            };
            self.byte_err(
                e.span,
                format!(
                    "cannot store a {} where a {} is held",
                    t.kind(),
                    want.kind()
                ),
                help,
            );
            return;
        }
        let (Some(w), Some(mut v)) = (want.sample(), t.sample()) else {
            return;
        };
        if let ExprKind::Bits(lit) = &e.kind {
            v = Value::Bits {
                value: *lit,
                width: 0,
            };
        }
        let r = match want {
            T::Byte if declare && t == T::Bits(0) => value::size_bits(v, 8, e.span).map(|_| ()),
            T::Bits(width) if declare && t == T::Bits(0) => {
                value::size_bits(v, width, e.span).map(|_| ())
            }
            _ => {
                let mut w = w;
                value::store_into(&mut w, v, e.span)
            }
        };
        if let Err(d) = r {
            if matches!(d.code, "L1010" | "L1017") {
                self.err(e.span, d.message);
            }
        }
    }

    fn cond(&mut self, e: &Expr) {
        let t = self.ty(e);
        if !matches!(t, T::Flag | T::Unknown) {
            self.err(
                e.span,
                format!("expected a condition, found a {}", t.kind()),
            );
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => {
                let want = self.ty(target);
                let t = self.ty(value);
                self.store(want, t, value, false);
            }
            StmtKind::AssignList { target, init } => {
                self.ty(target);
                self.init_items(init);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => {
                self.ty(e);
            }
            StmtKind::Return { value, cond } => {
                if let Some(v) = value {
                    self.ty(v);
                }
                if let Some(c) = cond {
                    self.cond(c);
                }
            }
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                if let Some(c) = cond {
                    self.cond(c);
                }
            }
            StmtKind::Context {
                each,
                arms,
                default,
                ..
            } => {
                for arm in arms {
                    self.cond(&arm.cond);
                    self.block(&arm.body);
                }
                if let Some(d) = default {
                    self.scopes.push(HashMap::new());
                    if let Some(fe) = each {
                        self.ty(&fe.array);
                        let item = match unit_type(&fe.item.norm) {
                            Some((t, 0)) => Var { t, dims: 0 },
                            _ => Var {
                                t: T::Unknown,
                                dims: 0,
                            },
                        };
                        // Only a one-dimensional array gives single items.
                        let one = match &fe.array.kind {
                            ExprKind::Name(n) => self.lookup(&n.norm).is_some_and(|v| v.dims == 1),
                            _ => false,
                        };
                        let item = if one {
                            item
                        } else {
                            Var {
                                t: T::Unknown,
                                dims: 0,
                            }
                        };
                        self.declare(&fe.item.norm, item);
                    }
                    self.block(d);
                    self.scopes.pop();
                }
            }
            StmtKind::On {
                value, branches, ..
            } => {
                self.ty(value);
                for b in branches {
                    self.block(&b.body);
                }
            }
        }
    }

    /// The type of `e` (checking inside it), or `Unknown`.
    fn ty(&mut self, e: &Expr) -> T {
        match &e.kind {
            ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
            ExprKind::Int(_) => T::Number,
            ExprKind::Bool(_) => T::Flag,
            ExprKind::Bits(_) => T::Bits(0),
            ExprKind::Str(s) if s.len() == 1 => T::Char,
            ExprKind::Str(_) | ExprKind::Decimal(_) | ExprKind::Null => T::Unknown,
            ExprKind::Holes { parts, .. } => {
                for h in HolePart::values(parts) {
                    self.ty(h);
                }
                T::Unknown
            }
            ExprKind::Name(n) => match self.lookup(&n.norm) {
                Some(Var { t, dims: 0 }) => t,
                _ => T::Unknown,
            },
            ExprKind::Index { base, indices } => {
                for i in indices {
                    self.ty(i);
                }
                match self.lookup(&base.norm) {
                    Some(Var { t, dims }) if dims == indices.len() && dims > 0 => t,
                    _ => T::Unknown,
                }
            }
            ExprKind::Restarts(_) | ExprKind::First => T::Number,
            ExprKind::Length { base, .. } | ExprKind::Last { length: base } => {
                self.ty(base);
                T::Number
            }
            ExprKind::IsNull { value, .. } => {
                self.ty(value);
                T::Flag
            }
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => self.ty(value),
            ExprKind::Unary { op, operand } => {
                let t = self.ty(operand);
                let r = match (op, t) {
                    (_, T::Unknown) => return T::Unknown,
                    (_, T::Byte) => {
                        self.byte_err(
                            e.span,
                            format!("`{}` doesn't apply to a byte", if matches!(op, UnOp::Neg) { "-" } else { "not" }),
                            "a byte is raw data: compare it with `==` or `!=`; `to_count(b)` gives its value",
                        );
                        return T::Unknown;
                    }
                    (UnOp::Neg, T::Number) => T::Number,
                    (UnOp::Not, T::Flag) => T::Flag,
                    (UnOp::Not, T::Bits(w)) if w != 0 => T::Bits(w),
                    // `not` on a literal takes its width from where it is used.
                    (UnOp::Not, T::Bits(0)) => return T::Unknown,
                    _ => {
                        self.err(e.span, format!("invalid operand: a {}", t.kind()));
                        return T::Unknown;
                    }
                };
                r
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.ty(lhs);
                if matches!(op, BinOp::And | BinOp::Or) && l == T::Flag {
                    // Conditions, stopping early.
                    self.cond(rhs);
                    return T::Flag;
                }
                let r = self.ty(rhs);
                if l == T::Byte || r == T::Byte {
                    let compare = matches!(op, BinOp::Eq | BinOp::Ne);
                    let other = if l == T::Byte { r } else { l };
                    if compare && matches!(other, T::Byte | T::Unknown) {
                        return T::Flag;
                    }
                    if compare && !matches!(rhs.kind, ExprKind::Bits(_)) {
                        self.byte_err(
                            e.span,
                            format!("a byte compares only with another byte, not with a {}", other.kind()),
                            "make a byte to compare with: `b == to_byte(\"-\")`, or compare values: `to_count(b) == n`",
                        );
                    } else if !compare {
                        self.byte_err(
                            e.span,
                            format!("`{}` doesn't apply to a byte", op.symbol()),
                            "a byte is raw data: compare it with `==` or `!=`; `to_count(b)` gives its value, and `to_bits8(to_count(b))` its bits",
                        );
                    }
                    return if compare { T::Flag } else { T::Unknown };
                }
                let (Some(ls), Some(rs)) = (l.sample(), r.sample()) else {
                    return T::Unknown;
                };
                let result = if matches!(op, BinOp::And | BinOp::Or) {
                    operators::bits_op(*op, ls, rs, e.span)
                } else {
                    operators::binary(*op, ls, rs, e.span)
                };
                match result {
                    Ok(v) => T::of(&v),
                    Err(d) if matches!(d.code, "L1010" | "L1017") => {
                        self.err(e.span, d.message);
                        T::Unknown
                    }
                    Err(_) => T::Unknown,
                }
            }
            ExprKind::Call { callee, args } => {
                let ts: Vec<T> = args.iter().map(|a| self.ty(a)).collect();
                match callee.norm.as_str() {
                    "character_code" | "to_count" | "absolute_value" => T::Number,
                    "character_from_code" => T::Char,
                    "to_bits8" => T::Bits(8),
                    "to_bits16" => T::Bits(16),
                    "to_bits32" => T::Bits(32),
                    "to_bits64" => T::Bits(64),
                    "to_byte" => T::Byte,
                    "minimum" | "maximum" if ts.len() == 2 && ts[0] == ts[1] => ts[0],
                    // A function or procedure that gives a byte.
                    n if names::unit(n) == Some("byte") => T::Byte,
                    _ => T::Unknown,
                }
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                self.ty(receiver);
                for a in args {
                    self.ty(a);
                }
                T::Unknown
            }
            ExprKind::Field { base, .. } => {
                self.ty(base);
                T::Unknown
            }
            ExprKind::Element { base, indices } => {
                self.ty(base);
                for i in indices {
                    self.ty(i);
                }
                // An element of a field of bytes (`read.data__byte[first]`).
                match &base.kind {
                    ExprKind::Field { field, .. } if names::unit(&field.norm) == Some("byte") => {
                        T::Byte
                    }
                    _ => T::Unknown,
                }
            }
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                self.ty(base);
                self.ty(start);
                if let Some(l) = length {
                    self.ty(l);
                }
                for part in rest {
                    self.ty(&part.start);
                    if let Some(l) = part.count() {
                        self.ty(l);
                    }
                }
                T::Unknown
            }
            ExprKind::RecordLit { fields, .. } => {
                for f in fields {
                    self.init_items(&f.init);
                }
                T::Unknown
            }
        }
    }
}

#[cfg(test)]
mod tests {
    fn codes(src: &str) -> Vec<(&'static str, u32)> {
        let (_, diags) = crate::front_end(src);
        diags
            .iter()
            .filter(|d| d.severity == crate::diag::Severity::Error)
            .map(|d| (d.code, d.span.line))
            .collect()
    }

    fn main_with(body: &str) -> String {
        format!("procedure main(void) {{\n{body}    return;\n}}\n")
    }

    #[test]
    fn certain_type_errors_are_check_errors() {
        for (body, line) in [
            ("    write_output(\"a\" + 1);\n", 2),
            ("    variable a__bits32 := 0x1;\n    write_output(a__bits32 + 0x1);\n", 3),
            ("    variable f__flag := true;\n    write_output(-f__flag);\n", 3),
            ("    constant TOO_WIDE__BITS8 := 0x1ff;\n", 2),
            ("    variable c__character := \"a\";\n    write_output(c__character < 1);\n", 3),
            (
                "    variable n__count_i range ? := 1;\n    start context_x if n__count_i {\n        leave context_x;\n    } end context_x\n",
                3,
            ),
        ] {
            let src = main_with(body);
            let got = codes(&src);
            assert!(got.contains(&("L0834", line)), "{src}\n{got:?}");
        }
    }

    #[test]
    fn uncertain_types_are_left_alone() {
        for body in [
            // A name without a unit may change type in stage 0.
            "    variable x := 1;\n    x := \"a\";\n    write_output(x == \"a\");\n",
            "    constant LOW_NIBBLE__BITS8 := 0x0f;\n    variable a__bits8 := LOW_NIBBLE__BITS8;\n    write_output(a__bits8 +% 0x01);\n    write_output(a__bits8 == LOW_NIBBLE__BITS8);\n",
            "    constant START__COUNT_I := 3;\n    constant LIMIT__COUNT_I := 4;\n    variable n__count_i range ? := START__COUNT_I;\n    write_output((n__count_i < LIMIT__COUNT_I) and (n__count_i > 1));\n",
            "    variable t__text[4] := \"ab\";\n    write_output(t__text[first] == \"a\");\n",
            "    constant SAMPLE__COUNT_I := 7;\n    write_output(to_count(to_bits8(SAMPLE__COUNT_I)) + 1);\n",
        ] {
            let src = main_with(body);
            let got = codes(&src);
            assert!(!got.iter().any(|c| c.0 == "L0834"), "{src}\n{got:?}");
        }
    }
}
