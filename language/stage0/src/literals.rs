//! LN-317, LN-1144: a number carries its name. `0` is the only number
//! written bare, in every use; every other number is written with its unit
//! and letter after `__`: `1__count_i`, `5__metres_i`, `2.5__volts_q`,
//! `0.5__count_f`, and a raw code in binary or hex, `0xFFF__kilopascals_i`
//! (LN-994). A named number stands anywhere a number does: in an
//! expression (`offset__count_i + 3__count_i`), a constant's or variable's
//! value, a range's bounds (`range 0 .. 120__metres_i`), a size (`[80__count_i]`),
//! a contract, a proof line, and a recursion's depth. A bare number other
//! than `0` is L0311, whose help gives the named form from the unit of
//! where it stands (`units.rs` works that out; `main.rs` writes it in).
//!
//! What a number carries is checked here; that its unit is the one where it
//! stands is the unit checker's (`units.rs`). So renaming a value into a
//! new unit leaves the numbers beside it in the old one, which the unit
//! checker refuses, never a number that silently changes its meaning.
//!
//! Not numbers of a unit, and written bare: a fixed-point value's `delta`
//! (part of its type, as a size of `bits8` is), the recipes' unit
//! declarations (`unit kilometres equals 1_000 * metres;`) and encodings,
//! and bit patterns. A bit pattern (`0xFF` into a `bits32`) has no unit:
//! its meaning is what its name says, so one other than 0 and 1 is named
//! by a constant, `LOW_BYTE__BITS32 := 0xFF`, and written only there
//! (L0851, R108). Characters and text are not numbers.

use crate::ast::*;
use crate::diag::Diagnostic;

/// Report every bare number but `0` in the program's own items, recipes'
/// records, outcomes, and text types included (imported items were
/// checked in their modules), and every bit pattern written in an
/// expression.
pub fn check(items: &[Item]) -> Vec<Diagnostic> {
    let mut c = Checker {
        diags: Vec::new(),
        in_const: false,
        hint: None,
    };
    for item in items {
        let before = c.diags.len();
        let file = match item {
            Item::Decl(d) => {
                c.decl(d);
                None
            }
            Item::Function(f) if f.generated.is_none() => {
                c.function(f);
                None
            }
            Item::Record(r) => {
                for f in &r.fields {
                    c.shape(&f.name, &f.dims, f.range.as_ref());
                    c.delta(f.delta.as_ref());
                }
                r.file.clone()
            }
            Item::Outcome(o) => {
                for m in &o.members {
                    for p in &m.payloads {
                        c.shape(&p.name, &p.dims, p.range.as_ref());
                        c.delta(p.delta.as_ref());
                    }
                }
                o.file.clone()
            }
            Item::TextType(t) => {
                c.hinted(Some("count_i".into()), |c| c.expr(&t.size));
                t.file.clone()
            }
            _ => None,
        };
        for d in &mut c.diags[before..] {
            d.file.clone_from(&file);
        }
    }
    c.diags
}

/// The same rule in one expression: a view's end (LN-010), which the
/// parser reads and turns into the view's length, so the walk below never
/// sees it.
pub fn in_expr(e: &Expr) -> Vec<Diagnostic> {
    // A view's end is an anchor and counts after it.
    let mut c = Checker {
        diags: Vec::new(),
        in_const: false,
        hint: Some("count_i".into()),
    };
    c.expr(e);
    c.diags
}

/// L0311 with the named form to write: `5__metres_i` (`unit` is
/// `metres_i`).
pub fn bare_named(e: &Expr, shown: &str, unit: &str) -> Diagnostic {
    let digits = shown.strip_suffix('f').unwrap_or(shown);
    Diagnostic::error(
        "L0311",
        e.span,
        format!("`{shown}` is a number without its name"),
    )
    .with_help(format!(
        "write `{digits}__{unit}`, the number with the unit and letter of where it stands; only `0` is written bare (LN-1144)"
    ))
}

/// Whether a number's digits say 0: `0`, `0.0`, `0.000`, `0.0e+0`.
pub fn is_zero(digits: &str) -> bool {
    let mantissa = digits.split(['e', 'E']).next().unwrap_or("");
    mantissa
        .bytes()
        .all(|b| b == b'0' || b == b'.' || b == b'_')
}

/// The value of a whole-number literal, as written (`255`, `-1`,
/// `255__count_i`, `0xFF__count_i`, whose digits the lexer gives in
/// decimal), with how it was written for a message: `None` for anything
/// else.
fn whole_literal(e: &Expr) -> Option<(i128, String)> {
    match &e.kind {
        ExprKind::Int(n) => {
            let v = n.digits.replace('_', "").parse::<i128>().ok()?;
            Some((v, n.written(false)))
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => {
            let (v, shown) = whole_literal(operand)?;
            Some((-v, format!("-{shown}")))
        }
        _ => None,
    }
}

/// LN-1344, LN-1395, R61: a whole-number literal where a bit pattern of
/// `width` bits is held or compared (`variable mask__bits8 := 255;`,
/// `flags__bits8 == 0`). A bit pattern is written in hex or binary,
/// never in decimal; a named number is a whole number wherever it stands.
/// L0315, whose help writes the pattern in hex (its two's complement in
/// `width` bits, for a negative number). `None` if `e` is no such literal.
/// `constant`: the place is a constant, whose value may be any pattern.
pub fn decimal_bits(e: &Expr, width: u8, place: &str, constant: bool) -> Option<Diagnostic> {
    let (v, shown) = whole_literal(e)?;
    let bits = (v as u128) & u128::from(crate::types::mask(width.max(8)));
    let hex = format!("0x{}", crate::lexer::grouped(&format!("{bits:X}"), 4));
    let what = if shown.contains("__") {
        "a whole number"
    } else {
        "a decimal number"
    };
    let write = if bits > 1 && !constant {
        format!("declare a constant, `constant MASK__BITS{width} := {hex};`, and write its name (L0851)")
    } else {
        format!("write `{hex}`")
    };
    Some(
        Diagnostic::error(
            "L0315",
            e.span,
            format!("`{shown}` is {what}, and {place} is a bit pattern, written in hex or binary"),
        )
        .with_help(format!(
            "{write}: a bit pattern is written in hex (`0xFF`) or binary (`0b1010`), never in decimal, and a named number is a whole number (R61, LN-1344); `to_bits{width}(n)` makes a pattern of a whole number"
        )),
    )
}

/// L0315 for each whole-number literal beside a bit pattern in an operator
/// (`flags__bits8 or 16`, `word__bits32 == 0`): it is meant as a pattern,
/// so its help writes it in hex (a bare one's L0311 is dropped for it, in
/// `main.rs`).
pub fn beside_bits(program: &Program) -> Vec<Diagnostic> {
    let table = &program.typed;
    let mut found: Vec<Diagnostic> = Vec::new();
    crate::typed::each_expr(program, &mut |e| {
        let ExprKind::Binary { op, lhs, rhs } = &e.kind else {
            return;
        };
        // A shift's or rotation's amount is a count of bits.
        if matches!(
            op,
            BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
        ) {
            return;
        }
        for (number, other) in [(lhs, rhs), (rhs, lhs)] {
            if let crate::types::Type::Bits(w @ 8..) = table.ty(other).present() {
                if let Some(d) = decimal_bits(number, *w, "the other side", false) {
                    found.push(d);
                }
            }
        }
    });
    found
}

/// A bare number other than `0` (L0311), at `e`, written `shown`. The help
/// is filled in from the unit checker's work (`main.rs`); this one stands
/// when no unit is known there.
pub fn bare(e: &Expr, shown: &str) -> Diagnostic {
    Diagnostic::error(
        "L0311",
        e.span,
        format!("`{shown}` is a number without its name"),
    )
    .with_help({
        // One wording with `bare_named`'s (LN-1485).
        let digits = shown.strip_suffix('f').unwrap_or(shown);
        let letter = if shown.ends_with('f') {
            'f'
        } else if shown.contains('.') {
            'q'
        } else {
            'i'
        };
        format!(
            "write `{digits}__count_{letter}` if it counts, or `{digits}__metres_{letter}` beside metres: the number with the unit and letter of where it stands; only `0` is written bare (LN-1144)"
        )
    })
}

struct Checker {
    diags: Vec<Diagnostic>,
    /// Inside a constant's value, where a bit pattern gets its name.
    in_const: bool,
    /// The unit and letter a bare number takes where it stands, when the
    /// declaration says it (a size is a count, a bound is in the value's
    /// unit): the help of L0311 where the unit checker doesn't run, in a
    /// `.liner`.
    hint: Option<String>,
}

/// A number alone, or negated.
fn lone_number(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Decimal(_) | ExprKind::Float { .. } => true,
        ExprKind::Unary { operand, .. } => lone_number(operand),
        _ => false,
    }
}

/// The unit and letter of the whole numbers a name holds: `metres_i` for
/// `d__metres_i`, an item's for a collection, `None` for anything else.
fn number_of(name: &Name) -> Option<String> {
    let unit = crate::names::unit(&name.norm)?;
    let item = match crate::names::collection(unit) {
        Some((crate::names::CollKind::Map, inner)) => {
            crate::names::map_parts(inner).map_or(inner, |(_, v)| v)
        }
        Some((_, inner)) => inner,
        None => crate::names::connection(unit).map_or(unit, |(_, inner)| inner),
    };
    let plain = item.strip_suffix("_n").unwrap_or(item);
    crate::names::number_unit(plain)?;
    Some(plain.to_string())
}

impl Checker {
    fn hinted(&mut self, hint: Option<String>, f: impl FnOnce(&mut Self)) {
        let old = std::mem::replace(&mut self.hint, hint);
        f(self);
        self.hint = old;
    }

    /// Sizes and a range: a declaration's shape.
    fn shape(&mut self, name: &Name, dims: &[Expr], range: Option<&RangeSpec>) {
        self.hinted(Some("count_i".into()), |c| {
            for d in dims {
                c.expr(d);
            }
        });
        self.bounds(name, range);
    }

    fn bounds(&mut self, name: &Name, range: Option<&RangeSpec>) {
        if let Some(RangeSpec::Bounds { low, high, .. }) = range {
            self.hinted(number_of(name), |c| {
                c.expr(low);
                c.expr(high);
            });
        }
    }

    /// A fixed-point delta is part of a value's type, as a size of `bits8`
    /// is, so it is written bare: `delta 0.01`, `delta 1/256`.
    fn delta(&mut self, d: Option<&Delta>) {
        fn named(e: &Expr) -> bool {
            match &e.kind {
                ExprKind::Int(n) | ExprKind::Decimal(n) | ExprKind::Float { digits: n, .. } => {
                    n.unit.is_some()
                }
                ExprKind::Binary { lhs, rhs, .. } => named(lhs) || named(rhs),
                ExprKind::Unary { operand, .. } => named(operand),
                _ => false,
            }
        }
        if let Some(d) = d {
            if named(&d.value) {
                self.diags.push(
                    Diagnostic::error(
                        "L0312",
                        d.value.span,
                        format!("`{}` is a delta, written bare", crate::units::show(&d.value)),
                    )
                    .with_help("a delta is the step of a fixed-point value, part of its type as a size is: `delta 0.01`, `delta 1/256`; the range before it names its unit (LN-1144)"),
                );
            }
        }
    }

    fn decl(&mut self, d: &Decl) {
        self.shape(&d.name, &d.dims, d.range.as_ref());
        self.delta(d.delta.as_ref());
        if let Some(init) = &d.init {
            // A number alone stored where no number goes (`constant
            // DASH__BYTE := 45;`) is the type checker's, whose help says
            // what to write (L0835): it has no unit to carry.
            // A name with no unit (L0406) has no unit to give it either.
            let not_a_number = crate::names::unit(&d.name.norm)
                .is_none_or(|u| crate::names::NON_NUMERIC_UNITS.contains(&u));
            if not_a_number && matches!(init, Init::Expr(e) if lone_number(e)) {
                return;
            }
            // Binary or hex as a whole number's value is a whole number,
            // and carries its name as any other does (LN-994, LN-1395).
            if let (Init::Expr(e), Some(unit)) = (init, number_of(&d.name)) {
                if let ExprKind::Bits(v) = e.kind {
                    if unit.ends_with("_i") {
                        if v != 0 {
                            self.diags.push(bare_named(e, &show_bits(v), &unit));
                        }
                        return;
                    }
                }
            }
            self.in_const = d.is_const;
            // A value that is a number alone takes the name's unit.
            self.hinted(number_of(&d.name), |c| c.init(init));
            self.in_const = false;
        }
    }

    fn function(&mut self, f: &Function) {
        for p in &f.params {
            for d in p.dims.iter().flatten() {
                self.hinted(Some("count_i".into()), |c| c.expr(d));
            }
            self.bounds(&p.name, p.range.as_ref());
            self.delta(p.delta.as_ref());
        }
        self.bounds(&f.name, f.result_range.as_ref());
        self.delta(f.result_delta.as_ref());
        for e in f
            .requires
            .iter()
            .chain(&f.ensures)
            .chain(&f.decreases)
            .chain(f.recursion.iter())
        {
            self.expr(e);
        }
        self.block(&f.body);
    }

    fn block(&mut self, b: &Block) {
        for p in &b.proofs {
            self.expr(&p.expr);
        }
        for s in &b.stmts {
            self.stmt(s);
        }
    }

    fn init(&mut self, init: &Init) {
        match init {
            Init::Expr(e) => self.expr(e),
            Init::List { items, .. } => {
                for i in items {
                    self.init(i);
                }
            }
            Init::Fill { value, .. } => self.expr(value),
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => {
                self.expr(target);
                self.expr(value);
            }
            StmtKind::AssignList { target, init } => {
                self.expr(target);
                self.init(init);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => self.expr(e),
            StmtKind::Return { value, cond } => {
                if let Some(e) = value {
                    self.expr(e);
                }
                if let Some(c) = cond {
                    self.expr(c);
                }
            }
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                if let Some(c) = cond {
                    self.expr(c);
                }
            }
            StmtKind::Context {
                each,
                arms,
                default,
                ..
            } => {
                if let Some(fe) = each {
                    self.expr(&fe.array);
                }
                for arm in arms {
                    self.expr(&arm.cond);
                    self.block(&arm.body);
                }
                if let Some(d) = default {
                    self.block(d);
                }
            }
            StmtKind::On {
                value, branches, ..
            } => {
                self.expr(value);
                for b in branches {
                    self.block(&b.body);
                }
            }
        }
    }

    fn number(&mut self, e: &Expr, n: &Num, float: bool) {
        if n.unit.is_none() && !is_zero(n) {
            let shown = n.written(float);
            let hint = self.hint.as_deref().map(|h| {
                // The letter is the number's form where it says one.
                let (unit, letter) = h.rsplit_once('_').unwrap_or((h, "i"));
                let letter = match &e.kind {
                    ExprKind::Float { .. } => "f",
                    ExprKind::Decimal(_) => "q",
                    _ => letter,
                };
                format!("{unit}_{letter}")
            });
            self.diags.push(match hint {
                Some(h) => bare_named(e, &shown, &h),
                None => bare(e, &shown),
            });
        }
    }

    fn expr(&mut self, e: &Expr) {
        // A hint holds for a number alone, or added or subtracted; inside
        // a product, a call, or an index it is another place's.
        let keeps = match &e.kind {
            ExprKind::Binary { .. } => e.chain().1.iter().all(|n| {
                matches!(
                    n.kind,
                    ExprKind::Binary {
                        op: BinOp::Add | BinOp::Sub,
                        ..
                    }
                )
            }),
            ExprKind::Int(_)
            | ExprKind::Decimal(_)
            | ExprKind::Float { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Bits(_) => true,
            _ => false,
        };
        if !keeps && self.hint.is_some() {
            self.hinted(None, |c| c.expr(e));
            return;
        }
        match &e.kind {
            ExprKind::Int(n) | ExprKind::Decimal(n) => self.number(e, n, false),
            ExprKind::Float { digits, .. } => self.number(e, digits, true),
            // A bit pattern other than 0 and 1 is named by a constant
            // (R108): it is written as a constant's value.
            ExprKind::Bits(v) => {
                if *v > 1 && !self.in_const {
                    self.diags.push(
                        Diagnostic::error(
                            "L0851",
                            e.span,
                            format!("`{}` is a bit pattern in an expression: name it", show_bits(*v)),
                        )
                        .with_help(format!(
                            "declare it once and use its name, e.g. `constant MEANING__BITS32 := {0};`, named for what it selects; a bit pattern has no unit to carry, so only `0x0` and `0x1` are written in expressions (R108); a whole number written in hex carries its name, `{0}__count_i` (LN-994)",
                            show_bits(*v)
                        )),
                    );
                }
            }
            // A hole's value is an expression like any other.
            ExprKind::Holes { parts, .. } => {
                for v in crate::ast::HolePart::values(parts) {
                    self.expr(v);
                }
            }
            ExprKind::Bool(_)
            | ExprKind::Str(_)
            | ExprKind::Name(_)
            | ExprKind::Restarts(_)
            | ExprKind::Stop { .. }
            | ExprKind::Null
            | ExprKind::First => {}
            ExprKind::Index { indices, .. } => {
                for i in indices {
                    self.expr(i);
                }
            }
            ExprKind::Call { args, .. } => {
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::Length { base, .. }
            | ExprKind::DimLength { base, .. }
            | ExprKind::Transposed { base, .. } => self.expr(base),
            ExprKind::Unary { operand, .. } => self.expr(operand),
            ExprKind::Binary { .. } => {
                // A chain's operands in order, in a loop (LN-758).
                let (base, nodes) = e.chain();
                self.expr(base);
                for n in nodes {
                    if let ExprKind::Binary { rhs, .. } = &n.kind {
                        self.expr(rhs);
                    }
                }
            }
            ExprKind::Field { base, .. } => self.expr(base),
            ExprKind::Element { base, indices } => {
                self.expr(base);
                for i in indices {
                    self.expr(i);
                }
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                self.expr(receiver);
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::RecordLit { fields, .. } => {
                for f in fields {
                    self.init(&f.init);
                }
            }
            ExprKind::IsNull { value, .. } => self.expr(value),
            // `last` holds the array's `.capacity()`, filled in by the parser.
            ExprKind::Last { .. } => {}
            ExprKind::View {
                base, start, rest, ..
            } => {
                // A length is worked out from the view's start and end
                // (LN-010), whose numbers the parser checked (`in_expr`).
                self.expr(base);
                self.expr(start);
                for part in rest {
                    self.expr(&part.start);
                }
            }
            ExprKind::Named { base, parts } => {
                self.expr(base);
                for part in parts {
                    // A range's length is worked out from its ends
                    // (LN-010), whose numbers the parser checked.
                    match &part.kind {
                        NamedKind::Index(e) | NamedKind::Range(e, _) => self.expr(e),
                        NamedKind::All(_) | NamedKind::Rename(_) => {}
                    }
                }
            }
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.expr(value)
            }
        }
    }
}

/// `0xFF` as written in a message: hex, grouped by fours (R105).
fn show_bits(v: u64) -> String {
    let hex = format!("{v:X}");
    let mut groups: Vec<String> = Vec::new();
    let bytes = hex.as_bytes();
    let mut end = bytes.len();
    while end > 0 {
        let start = end.saturating_sub(4);
        groups.push(hex[start..end].to_string());
        end = start;
    }
    groups.reverse();
    format!("0x{}", groups.join("_"))
}
