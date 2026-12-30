//! Type errors in single values, found when checking (L0834).
//!
//! Some type errors are certain from the program alone, whatever its
//! input: `"a" + 1`, a number as a condition, `+` on bit patterns. The VM
//! would stop at them with L1010 or L1017 every time it got there, and the
//! native back end would have to compile a run-time stop with no other
//! path, code that can never do anything else (R100). This pass reports
//! them when checking instead, with the VM's own message: it types each
//! expression from the names' units and the literals, and applies the
//! typing rules of the operators, of storing, and of the built-ins'
//! arguments (`types.rs`, pure functions of types, checked against the
//! engines by their tests), and reports what they refuse.
//!
//! It runs on the lowered program, reading each name's symbol from the
//! type table (`typed.rs`), and is deliberately conservative: it reports
//! only what the names' units and the literals decide (a name without a
//! unit, a call, a field, or an array is not relied on), so `lane check`
//! accepts what it accepted before the table was complete. The table
//! knows the rest; the native back end refuses to compile such a
//! statement (with the VM's message) rather than compiling a stop. Moving
//! every certain error to the checker is LN-380.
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
use crate::span::Span;
use crate::typed::{SymbolId, Table};
use crate::types::{self, Operand};

/// The type of a single value, as far as this pass is sure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum T {
    Number,
    /// A float (`_f`, R59).
    Float,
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
    /// What the typing rules see (a bit-pattern literal's value is left
    /// out unless given).
    fn operand(self) -> Option<Operand> {
        Some(match self {
            T::Number => Operand::Whole,
            T::Float => Operand::Float,
            T::Flag => Operand::Flag,
            T::Char => Operand::Character,
            T::Bits(width) => Operand::Bits {
                width,
                literal: None,
            },
            T::Byte => Operand::Bits {
                width: 8,
                literal: None,
            },
            T::Unknown => return None,
        })
    }

    fn of(o: Operand) -> T {
        match o {
            Operand::Whole => T::Number,
            Operand::Float => T::Float,
            Operand::Flag => T::Flag,
            Operand::Character => T::Char,
            Operand::Bits { width, .. } => T::Bits(width),
            _ => T::Unknown,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            T::Byte => "byte",
            _ => self.operand().map_or("value", Operand::kind),
        }
    }
}

/// A name's element type and number of dimensions.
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
        u if (u.ends_with("_i") || u.ends_with("_q")) && names::number_unit(u).is_some() => {
            (T::Number, 0)
        }
        u if u.ends_with("_f") && names::number_unit(u).is_some() => (T::Float, 0),
        _ => return None,
    })
}

struct Pass<'t> {
    table: &'t Table,
    /// What this pass relies on for each value symbol, from its
    /// declaration.
    vars: HashMap<SymbolId, Var>,
    /// What each routine's single-value parameters hold, by the routine's
    /// name, from their names (`symbol__character`); `None` for a
    /// parameter that is an array or says nothing here (LN-1567).
    params: HashMap<String, Vec<Option<T>>>,
    diags: Vec<Diagnostic>,
}

/// What a routine's parameters hold, for its calls (LN-1567).
fn param_types(f: &Function) -> Vec<Option<T>> {
    f.params
        .iter()
        .map(|prm| match unit_type(&prm.name.norm) {
            Some((t, 0)) if prm.dims.is_empty() => Some(t),
            _ => None,
        })
        .collect()
}

/// Report every certain type error in `program` (L0834), whose names and
/// types are `table`.
pub fn check(program: &Program, table: &Table) -> Vec<Diagnostic> {
    let mut p = Pass {
        table,
        vars: HashMap::new(),
        params: HashMap::new(),
        diags: Vec::new(),
    };
    let own = program.items.iter();
    let imported = program.imported.iter().map(|i| &i.item);
    for item in own.chain(imported) {
        if let Item::Function(f) = item {
            p.params.insert(f.name.norm.clone(), param_types(f));
        }
    }
    for item in &program.items {
        if let Item::Decl(d) = item {
            p.decl(d);
        }
    }
    for item in &program.items {
        if let Item::Function(f) = item {
            for prm in &f.params {
                if let Some((t, d)) = unit_type(&prm.name.norm) {
                    let dims = if d == 1 { 1 } else { prm.dims.len() };
                    p.declare(&prm.name, Var { t, dims });
                }
            }
            for c in f.requires.iter().chain(&f.ensures) {
                p.cond(c);
            }
            for e in f.decreases.iter().chain(&f.recursion) {
                p.measure(e);
            }
            p.block(&f.body);
        }
    }
    p.diags
}

/// The help for an operator on types it never takes, where a habit from
/// another language explains it (LN-1468).
fn binary_help(op: BinOp, l: T, r: T) -> Option<&'static str> {
    let shift = matches!(
        op,
        BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
    );
    match (op, l, r) {
        (BinOp::Add, T::Char, _) | (BinOp::Add, _, T::Char) => Some(
            "`+` adds numbers; text is built with holes, `\"{a__text}{b__text}\"` (LN-234), and a character's code is `character_code(c)`",
        ),
        (BinOp::Sub, T::Char, T::Char) => Some(
            "a character isn't a number: a digit's value is `character_code(c__character) - character_code(\"0\")`, a whole number",
        ),
        _ if shift && (l == T::Number || r == T::Number) && !matches!(l, T::Bits(_)) => Some(
            "`<<`, `>>`, `<<%` and `>>%` shift a bit pattern (`bits8` to `bits64`) by a count, `to_bits64(n) << 2__count_i`; to scale a whole number, multiply it, `n * 4__count_i`",
        ),
        _ => None,
    }
}

impl Pass<'_> {
    fn err(&mut self, span: Span, msg: String) {
        self.diags
            .push(Diagnostic::error("L0834", span, msg).with_help(
                "this would stop the program every time it runs here (L1010 or L1017 in `lane \
                 run`), so it is reported now (R100)",
            ));
    }

    /// L0881: floats compared with an operator (R17, LN-025).
    fn float_err(&mut self, span: Span, what: &str) {
        let f = types::float_order();
        self.diags.push(
            Diagnostic::error("L0881", span, format!("{what}: {}", f.message))
                .with_help(f.help.unwrap_or_default()),
        );
    }

    /// L0835: a byte used as something other than a byte (LN-246).
    fn byte_err(&mut self, span: Span, msg: String, help: &str) {
        self.diags
            .push(Diagnostic::error("L0835", span, msg).with_help(help));
    }

    /// A built-in's arguments, against the rule every engine applies to
    /// them (`types::builtin`, LN-916): a type it refuses would stop the
    /// program each time (L1010), so it is reported here. A refused byte
    /// takes the byte message (L0835): of the built-ins only `to_count`
    /// reads one. `compare`, and `minimum` and `maximum` of a float, are
    /// reported where their results are typed.
    fn builtin_arguments(&mut self, span: Span, name: &str, ts: &[T]) {
        if name == "compare" || (matches!(name, "minimum" | "maximum") && ts.contains(&T::Float)) {
            return;
        }
        // `write_output` and `write_error` (`process::bytes_of`, LN-940):
        // a flag, or a bit pattern wider than a byte, alone or in an array,
        // has no bytes to write.
        if matches!(name, "write_output" | "write_error") {
            if let [t @ (T::Flag | T::Bits(16 | 32 | 64))] = ts {
                self.err(
                    span,
                    format!(
                        "`{name}` takes bytes (`byte` or `bits8`), text, a character, or a number, not a {}",
                        t.kind()
                    ),
                );
            }
            return;
        }
        let Some(ops) = ts.iter().map(|t| t.operand()).collect::<Option<Vec<_>>>() else {
            return;
        };
        let Some(Err(f)) = types::builtin(name, &ops) else {
            return;
        };
        if ts.contains(&T::Byte) {
            self.byte_err(
                span,
                format!("`{name}` doesn't take a byte"),
                "a byte is raw data: `to_count(b)` gives its value (0 to 255), and \
                 `to_bits8(to_count(b))` its bits",
            );
        } else {
            self.err(span, f.message);
        }
    }

    /// LN-292: a whole number computed by an operator or a built-in and
    /// written without a hole (L0250). `check.rs` reports the rest (a
    /// name, an element, a field, a call of the program's own), whose
    /// types it knows.
    fn number_written(&mut self, name: &str, arg: &Expr) {
        if !matches!(name, "write_output" | "write_error") {
            return;
        }
        let computed = match &arg.kind {
            ExprKind::Unary { .. } | ExprKind::Binary { .. } => true,
            ExprKind::Call { callee, .. } => crate::builtins::find(&callee.norm).is_some(),
            _ => false,
        };
        // The unit of the first whole number named in it, `count_i` if
        // none; a fixed-point value has its own rules.
        let mut units = Vec::new();
        names_in(arg, &mut units);
        if !computed || units.iter().any(|u| u.ends_with("_q")) {
            return;
        }
        let unit = units.into_iter().find(|u| u.ends_with("_i"));
        self.diags.push(
            Diagnostic::error(
                "L0250",
                arg.span,
                format!("`{name}` doesn't write a number itself"),
            )
            .with_help(crate::check::number_hole_help(name, arg, unit.as_deref())),
        );
    }

    fn declare(&mut self, name: &Name, v: Var) {
        if let Some(id) = self.table.symbol_of(name) {
            self.vars.insert(id, v);
        }
    }

    fn lookup(&self, name: &Name) -> Option<Var> {
        self.table
            .symbol_of(name)
            .and_then(|id| self.vars.get(&id).copied())
    }

    fn block(&mut self, b: &Block) {
        for p in b.loop_proofs() {
            self.proof(p);
        }
        for s in &b.stmts {
            self.stmt(s);
            if let StmtKind::Decl(d) = &s.kind {
                for p in b.predicates_of(d) {
                    self.proof(p);
                }
            }
        }
    }

    /// A proof line in a block: a condition, or a loop's measure.
    fn proof(&mut self, p: &Proof) {
        match p.kind {
            ProofKind::Invariant => self.cond(&p.expr),
            ProofKind::Decreases => self.measure(&p.expr),
        }
    }

    /// A loop's or a recursion's measure, or a depth: a whole number
    /// (L0908).
    fn measure(&mut self, e: &Expr) {
        let t = self.ty(e);
        if !matches!(t, T::Number | T::Unknown) {
            self.diags.push(
                Diagnostic::error(
                    "L0908",
                    e.span,
                    format!("a measure is a whole number, not a {}", t.kind()),
                )
                .with_help("`-- decreases` gives a whole number that is at least 0 and smaller at each pass; `-- recursion <= N;` a whole number"),
            );
        }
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
        self.declare(&d.name, var);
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
            // A byte's literal is a bit-pattern literal of at most 8 bits,
            // `0x2D` (LN-919): a whole-number literal is shown in that form.
            let byte_literal = match &e.kind {
                ExprKind::Int(digits) if want == T::Byte => crate::semantics::literal(digits)
                    .filter(|v| (0..=255).contains(v))
                    .map(|v| format!("0x{v:02X}")),
                _ => None,
            };
            let help = match byte_literal {
                Some(hex) => format!(
                    "a byte's literal is written in hex, `{hex}`, as a constant's value; or make a byte with `to_byte(x)`, from a whole number in 0..255 or a character"
                ),
                None if want == T::Byte && matches!(e.kind, ExprKind::Int(_)) => {
                    "a byte holds 0 to 255, and its literal is written in hex, `0x00` to `0xFF`".into()
                }
                None if want == T::Byte => {
                    "make a byte with `to_byte(x)`, from a whole number in 0..255 or a character, or write a byte literal in hex, `0x2D`".into()
                }
                None => "a byte gives its value with `to_count(b)`, and its bits with `to_bits8(to_count(b))`".into(),
            };
            self.byte_err(
                e.span,
                format!(
                    "cannot store a {} where a {} is held",
                    t.kind(),
                    want.kind()
                ),
                &help,
            );
            return;
        }
        let (Some(w), Some(mut v)) = (want.operand(), t.operand()) else {
            return;
        };
        if let ExprKind::Bits(lit) = &e.kind {
            v = Operand::Bits {
                width: 0,
                literal: Some(*lit),
            };
        }
        let r = match want {
            T::Byte if declare && t == T::Bits(0) => types::size_bits(v, 8).map(|_| ()),
            T::Bits(width) if declare && t == T::Bits(0) => types::size_bits(v, width).map(|_| ()),
            _ => types::store(w, v),
        };
        if let Err(f) = r {
            if literal && want == T::Number {
                // LN-994: a raw code is written in binary or hex only as
                // a whole-number constant's or variable's whole value.
                self.diags.push(
                    Diagnostic::error("L0834", e.span, f.message).with_help(
                        "a bare binary or hex literal is a bit pattern (R61); a whole number written in binary or hex carries its name, as any number does: `0b1111_1111_1111__kilopascals_i` (LN-994, LN-1144)",
                    ),
                );
            } else if matches!(f.code, "L1010" | "L1017") {
                self.err(e.span, f.message);
            }
        }
    }

    /// The arguments of a call of one of the program's routines, each
    /// stored into its parameter (LN-1567): a byte, a count or a flag
    /// passed for a character, or a character for a count, is refused
    /// here, not when the program runs (L1010).
    fn arguments<'a>(&mut self, callee: &str, args: impl Iterator<Item = (&'a Expr, &'a T)>) {
        let Some(params) = self.params.get(callee).cloned() else {
            return;
        };
        for ((arg, &t), want) in args.zip(params) {
            if let Some(want) = want {
                self.store(want, t, arg, false);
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
                // An array operation is stored element by element (LN-590).
                let want = if self.array_op(value) {
                    self.operand_ty(target)
                } else {
                    self.ty(target)
                };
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
                            ExprKind::Name(n) => self.lookup(n).is_some_and(|v| v.dims == 1),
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
                        self.declare(&fe.item, item);
                    }
                    self.block(d);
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

    /// The type of `e`, or of each element when `e` is an array of single
    /// values other than characters (text is compared whole): what an
    /// array operation's operator works on (LN-590).
    fn operand_ty(&mut self, e: &Expr) -> T {
        let elem = |this: &Self, n: &Name, indexed: usize| match this.lookup(n) {
            Some(Var { t, dims }) if dims > indexed && t != T::Char => Some(t),
            _ => None,
        };
        let found = match &e.kind {
            ExprKind::Name(n) => elem(self, n, 0),
            ExprKind::Index { base, indices } => elem(self, base, indices.len()),
            ExprKind::View { base, .. } | ExprKind::Transposed { base, .. } => match &base.kind {
                ExprKind::Name(n) => elem(self, n, 0),
                ExprKind::Index { base, indices } => elem(self, base, indices.len()),
                _ => None,
            },
            _ => None,
        };
        let t = self.ty(e);
        found.unwrap_or(t)
    }

    /// Whether `e` is an operation on arrays (LN-590), as far as names say.
    fn array_op(&self, e: &Expr) -> bool {
        let array = |this: &Self, x: &Expr| match &x.kind {
            ExprKind::Name(n) => this.lookup(n).is_some_and(|v| v.dims > 0 && v.t != T::Char),
            ExprKind::View { .. } => true,
            _ => this.array_op(x),
        };
        match &e.kind {
            ExprKind::Binary { op, .. } if crate::arrays::elementwise(*op) => {
                e.operands().into_iter().any(|o| array(self, o))
            }
            ExprKind::Unary { operand, .. } => array(self, operand),
            _ => false,
        }
    }

    /// A binary operator whose left side has the type `l`.
    fn binary(&mut self, e: &Expr, l: T) -> T {
        let ExprKind::Binary { op, rhs, .. } = &e.kind else {
            return T::Unknown;
        };
        // On arrays, element by element (LN-590): the elements' types meet
        // the same rules.
        let arrays = crate::arrays::elementwise(*op);
        if matches!(op, BinOp::And | BinOp::Or) && l == T::Flag {
            // Conditions, stopping early.
            let r = self.operand_ty(rhs);
            if !matches!(r, T::Flag | T::Unknown) {
                self.err(
                    rhs.span,
                    format!("expected a condition, found a {}", r.kind()),
                );
            }
            return T::Flag;
        }
        let r = if arrays {
            self.operand_ty(rhs)
        } else {
            self.ty(rhs)
        };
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
        let comparison = matches!(
            op,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        );
        if comparison && (l == T::Float || r == T::Float) {
            self.float_err(e.span, &format!("`{}` on a float", op.symbol()));
            return T::Flag;
        }
        // R61, LN-1344: a whole-number literal beside a bit pattern is
        // L0315 (`literals::beside_bits`), not reported again here.
        let shift = matches!(
            op,
            BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
        );
        if let (ExprKind::Binary { lhs, .. }, false) = (&e.kind, shift) {
            let beside = match (l, r) {
                (T::Bits(w), T::Number) if w != 0 => {
                    crate::literals::decimal_bits(rhs, w, "", false)
                }
                (T::Number, T::Bits(w)) if w != 0 => {
                    crate::literals::decimal_bits(lhs, w, "", false)
                }
                _ => None,
            };
            if beside.is_some() {
                return T::Unknown;
            }
        }
        let (Some(ls), Some(rs)) = (l.operand(), r.operand()) else {
            return T::Unknown;
        };
        let result = if matches!(op, BinOp::And | BinOp::Or) {
            types::bits(*op, ls, rs)
        } else {
            types::binary(*op, ls, rs)
        };
        match result {
            Ok(o) => T::of(o),
            Err(f) if matches!(f.code, "L1010" | "L1017") => {
                match binary_help(*op, l, r) {
                    Some(help) => self
                        .diags
                        .push(Diagnostic::error("L0834", e.span, f.message).with_help(help)),
                    None => self.err(e.span, f.message),
                }
                T::Unknown
            }
            Err(_) => T::Unknown,
        }
    }

    /// The type of `e` (checking inside it), or `Unknown`.
    fn ty(&mut self, e: &Expr) -> T {
        match &e.kind {
            ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
            ExprKind::Stop { .. } => T::Unknown,
            ExprKind::Transposed { base, .. } => self.ty(base),
            ExprKind::Int(_) => T::Number,
            ExprKind::Float { .. } => T::Float,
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
            ExprKind::Name(n) => match self.lookup(n) {
                Some(Var { t, dims: 0 }) => t,
                _ => T::Unknown,
            },
            ExprKind::Index { base, indices } => {
                for i in indices {
                    self.ty(i);
                }
                match self.lookup(base) {
                    Some(Var { t, dims }) if dims == indices.len() && dims > 0 => t,
                    _ => T::Unknown,
                }
            }
            ExprKind::Restarts(_) | ExprKind::First => T::Number,
            ExprKind::Length { base, .. }
            | ExprKind::DimLength { base, .. }
            | ExprKind::Last { length: base } => {
                self.ty(base);
                T::Number
            }
            ExprKind::IsNull { value, .. } => {
                self.ty(value);
                T::Flag
            }
            // A conversion rounded as written replaced the rounding method
            // after its value (`x.round_toward_zero()`), whose result this
            // pass doesn't rely on.
            ExprKind::Convert {
                value, rounding, ..
            } if *rounding != Rounding::Exact => {
                self.ty(value);
                T::Unknown
            }
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => self.ty(value),
            ExprKind::Unary { op, operand } => {
                let t = self.operand_ty(operand);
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
                    (UnOp::Neg, T::Float) => T::Float,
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
            // A chain is typed from its left end in a loop (LN-758).
            ExprKind::Binary { op, .. } => {
                let arrays = crate::arrays::elementwise(*op);
                let (base, nodes) = e.chain();
                let mut l = if arrays {
                    self.operand_ty(base)
                } else {
                    self.ty(base)
                };
                for n in nodes {
                    l = self.binary(n, l);
                }
                l
            }
            ExprKind::Call { callee, args } => {
                let ts: Vec<T> = args.iter().map(|a| self.ty(a)).collect();
                self.builtin_arguments(e.span, &callee.norm, &ts);
                self.arguments(&callee.norm, args.iter().zip(&ts));
                if let ([arg], [T::Number]) = (args.as_slice(), ts.as_slice()) {
                    self.number_written(&callee.norm, arg);
                }
                match callee.norm.as_str() {
                    "character_code" | "to_count" | "absolute_value" => T::Number,
                    "character_from_code" => T::Char,
                    "to_bits8" => T::Bits(8),
                    "to_bits16" => T::Bits(16),
                    "to_bits32" => T::Bits(32),
                    "to_bits64" => T::Bits(64),
                    "to_byte" => T::Byte,
                    "square_root" => T::Float,
                    // LN-923: fixed point made a float, and a float made
                    // fixed point (its stored whole number).
                    crate::floats::FIXED_TO_FLOAT | crate::floats::FIXED_TO_FLOAT32 => T::Float,
                    n if crate::floats::to_fixed_rounding(n).is_some() => T::Number,
                    "to_float" => {
                        if !matches!(ts.first(), Some(T::Number | T::Unknown)) {
                            let t = ts.first().copied().unwrap_or(T::Unknown);
                            self.err(e.span, format!("expected a number, found a {}", t.kind()));
                        }
                        T::Float
                    }
                    "minimum" | "maximum" if ts.contains(&T::Float) => {
                        self.float_err(e.span, &format!("`{}` of a float", callee.text));
                        T::Unknown
                    }
                    "compare" if ts.len() == 2 => {
                        if let (Some(a), Some(b)) = (ts[0].operand(), ts[1].operand()) {
                            if let Some(Err(f)) = types::builtin("compare", &[a, b]) {
                                self.err(e.span, f.message);
                            }
                        }
                        T::Unknown
                    }
                    "minimum" | "maximum" if ts.len() == 2 && ts[0] == ts[1] => ts[0],
                    // A function or procedure that gives a byte.
                    n if names::unit(n) == Some("byte") => T::Byte,
                    _ => T::Unknown,
                }
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                let r = self.ty(receiver);
                let ts: Vec<T> = args.iter().map(|a| self.ty(a)).collect();
                // `x.f(a)` is `f(x, a)` (R85).
                self.arguments(
                    &method.norm,
                    std::iter::once((&**receiver, &r)).chain(args.iter().zip(&ts)),
                );
                // A float rounded is a whole number (LN-202).
                if r == T::Float && Rounding::from_method(&method.norm).is_some() {
                    return T::Number;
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
        format!("procedure main(void) {{\n{body}    return;\n}} end main;\n")
    }

    #[test]
    fn certain_type_errors_are_check_errors() {
        for (body, line) in [
            ("    write_output(\"a\" + 1__count_i);\n", 2),
            ("    variable a__bits32 := 0x1;\n    write_output(a__bits32 + 0x1);\n", 3),
            ("    variable f__flag := true;\n    write_output(-f__flag);\n", 3),
            ("    constant TOO_WIDE__BITS8 := 0x1ff;\n", 2),
            ("    variable c__character := \"a\";\n    write_output(c__character < 1__count_i);\n", 3),
            (
                "    variable n__count_i range ? := 1__count_i;\n    start context_x if n__count_i {\n        leave context_x;\n    } end context_x;\n",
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
            "    variable x := 1;\n    variable same__flag := false;\n    x := \"a\";\n    same__flag := x == \"a\";\n",
            "    constant LOW_NIBBLE__BITS8 := 0x0f;\n    variable a__bits8 := LOW_NIBBLE__BITS8;\n    variable same__flag := a__bits8 == LOW_NIBBLE__BITS8;\n    write_output(a__bits8 +% 0x01);\n",
            "    constant START__COUNT_I := 3__count_i;\n    constant LIMIT__COUNT_I := 4__count_i;\n    variable n__count_i range ? := START__COUNT_I;\n    variable inside__flag := (n__count_i < LIMIT__COUNT_I) and (n__count_i > 1__count_i);\n",
            "    variable t__text[4__count_i] := \"ab\";\n    variable starts__flag := t__text[first] == \"a\";\n",
            "    constant SAMPLE__COUNT_I := 7__count_i;\n    start context_written_1 {\n        constant SHOWN_1__COUNT_I := to_count(to_bits8(SAMPLE__COUNT_I)) + 1__count_i;\n        write_output(\"{SHOWN_1__COUNT_I}\");\n        leave context_written_1;\n    } end context_written_1;\n",
        ] {
            let src = main_with(body);
            let got = codes(&src);
            assert!(!got.iter().any(|c| c.0 == "L0834"), "{src}\n{got:?}");
        }
    }

    /// A byte, a flag and a character constant, then `body` in `main`
    /// (its first line is line 5).
    fn with_constants(body: &str) -> String {
        format!(
            "constant B__BYTE := 0xFB;\nconstant F__FLAG := true;\nconstant C__CHARACTER := \"a\";\nprocedure main(void) {{\n{body}    return;\n}} end main;\n"
        )
    }

    /// LN-919, LN-917: a whole-number literal where a byte is held names
    /// the byte literal, in hex; a byte in a hole names `to_count`.
    #[test]
    fn byte_literals_and_holes_say_how_to_write_them() {
        let help = |src: &str, code: &str| -> String {
            let (_, diags) = crate::front_end(src);
            let d = diags
                .iter()
                .find(|d| d.code == code)
                .unwrap_or_else(|| panic!("{src}\n{diags:#?}"));
            d.help.clone().unwrap_or_default()
        };
        let main = "procedure main(void) {\n    return;\n} end main;\n";
        assert!(help(&format!("constant DASH__BYTE := 45;\n{main}"), "L0835").contains("`0x2D`"));
        assert!(help(&format!("constant BIG__BYTE := 300;\n{main}"), "L0835").contains("0 to 255"));
        let hole = "constant DASH__BYTE := 0x2D;\nprocedure main(void) {\n    write_output(\"{DASH__BYTE}\\n\");\n    return;\n} end main;\n";
        assert!(help(hole, "L0860").contains("`to_count(b)`"));
        assert_eq!(codes("constant DASH__BYTE := 0x2D;\nconstant FRAME__BYTE[2__count_i] := {\n    0x12,\n    0xFB,\n};\nprocedure main(void) {\n    write_output(DASH__BYTE);\n    write_output(FRAME__BYTE);\n    return;\n} end main;\n"), vec![]);
    }

    /// LN-984: an array of numbers, flags, or wide bit patterns has no
    /// bytes to write, so `write_output` of one is a check error, not a
    /// stop on every engine (L1010); bytes and text are written.
    #[test]
    fn writing_an_array_takes_bytes_or_text() {
        let src = "constant SEVEN__COUNT_I := 7__count_i;
constant A__BITS8 := 0x41;
procedure main(void) {
    variable n__count_i[3__count_i] range 0 .. 9__count_i := { all := SEVEN__COUNT_I };
    variable f__flag[2__count_i] := { all := true };
    variable w__bits16[2__count_i] := { all := 0x0 };
    variable b__bits8[2__count_i] := { all := A__BITS8 };
    variable t__text[4__count_i] := \"ab\";
    write_output(n__count_i);
    write_error(f__flag);
    write_output(w__bits16);
    write_output(b__bits8);
    write_output(t__text);
    write_output(\"{n__count_i[first]}\");
    return;
} end main;
";
        let found: Vec<(&str, u32)> = crate::check_source(src)
            .iter()
            .map(|d| (d.code, d.span.line))
            .collect();
        assert_eq!(found, [("L0834", 9), ("L0834", 10), ("L0834", 11)]);
    }

    /// LN-916: a built-in's argument of a type its rule refuses is a check
    /// error, as every engine would stop at it (L1010); a byte refused
    /// takes the byte message, and `to_count` of a byte stays fine.
    #[test]
    fn a_builtin_argument_its_rule_refuses_is_a_check_error() {
        for (body, code) in [
            ("    write_output(to_count(to_bits8(B__BYTE)));\n", "L0835"),
            ("    write_output(absolute_value(B__BYTE));\n", "L0835"),
            ("    write_output(character_from_code(B__BYTE));\n", "L0835"),
            ("    write_output(to_bits8(F__FLAG));\n", "L0834"),
            ("    write_output(to_count(C__CHARACTER));\n", "L0834"),
            ("    write_output(absolute_value(C__CHARACTER));\n", "L0834"),
            // LN-940: nothing to write.
            ("    write_output(F__FLAG);\n", "L0834"),
            ("    write_error(to_bits16(to_count(B__BYTE)));\n", "L0834"),
        ] {
            let src = with_constants(body);
            let got = codes(&src);
            assert!(got.contains(&(code, 5)), "{src}\n{got:?}");
        }
        for body in [
            "    write_output(\"{to_count(B__BYTE)}\");\n",
            "    write_output(to_bits8(to_count(B__BYTE)));\n",
            "    write_output(to_bits8(to_count(B__BYTE)));\n    write_output(B__BYTE);\n    write_output(C__CHARACTER);\n",
        ] {
            let src = with_constants(body);
            assert_eq!(codes(&src), vec![], "{src}");
        }
    }
}

/// The units of the names in `e`, without a nullable `_n` (`count_i`).
fn names_in(e: &Expr, out: &mut Vec<String>) {
    let mut name = |n: &Name| {
        if let Some((_, unit)) = n.norm.rsplit_once("__") {
            out.push(unit.strip_suffix("_n").unwrap_or(unit).to_string());
        }
    };
    match &e.kind {
        ExprKind::Name(n) => name(n),
        ExprKind::Index { base, indices } => {
            name(base);
            indices.iter().for_each(|i| names_in(i, out));
        }
        ExprKind::Call { callee, args } => {
            name(callee);
            args.iter().for_each(|a| names_in(a, out));
        }
        ExprKind::Unary { operand, .. } => names_in(operand, out),
        ExprKind::Binary { lhs, rhs, .. } => {
            names_in(lhs, out);
            names_in(rhs, out);
        }
        ExprKind::Field { base, field } => {
            names_in(base, out);
            if let Some((_, unit)) = field.norm.rsplit_once("__") {
                out.push(unit.strip_suffix("_n").unwrap_or(unit).to_string());
            }
        }
        ExprKind::Element { base, .. } => names_in(base, out),
        ExprKind::MethodCall {
            receiver,
            method,
            args,
        } => {
            names_in(receiver, out);
            if let Some((_, unit)) = method.norm.rsplit_once("__") {
                out.push(unit.to_string());
            }
            args.iter().for_each(|a| names_in(a, out));
        }
        _ => {}
    }
}
