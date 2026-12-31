//! Where a whole number beyond 64 bits may stand (LN-1403, LN-1940,
//! L0866).
//!
//! A whole number whose declared range goes beyond 64 bits is held in 128
//! or 256, the narrowest that holds it (`types::Type::Wide`): a literal or
//! a constant beyond 64 bits is one, and so is an operation with one as
//! an operand. It is computed with,
//! compared, stored, passed, returned, held in arrays, records and
//! collections, shown in a hole, converted between units, and parsed from
//! text (`parse_integer()` stored straight into one). A 64-bit value
//! widens to it exactly, wherever they meet.
//!
//! It narrows to 64 bits only where it is stored into a declared range of
//! 64 bits, which is checked (L1020) or proved (5.2a). Everywhere else a
//! 64-bit number is needed, a 128-bit one is this error, rather than a
//! narrowing nobody wrote: an index or a view's bracket, an array's size,
//! the argument of a built-in other than `minimum`, `maximum`,
//! `absolute_value`, `to_count`, `compare` and `to_float` (rounded to the
//! nearest float, ties to even, LN-1575), a shift's amount, the value
//! an `on` chooses by, a recursion's measure, a hole with a bakery format,
//! and an array operation (LN-590) on 128-bit elements. The help says to
//! store it in a 64-bit name first, which is where its range is checked.
//!
//! How others do it: Rust converts explicitly (`as`, `try_from`) and
//! indexes with `usize` only; Ada converts explicitly between integer
//! types and checks the range; C converts silently, and `_BitInt(128)`
//! narrows silently too; Zig refuses a narrowing coercion at compile time
//! and asks for `@intCast`, checked in safe builds. Lane widens silently
//! (it is exact) and narrows only through a declared range.

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::typed::Table;
use crate::types::Type;

/// The longest decimal form of a whole number of `w` bits: a sign and
/// the digits of `2^(w - 1)`, 40 characters at 128 bits
/// (`-170141183460469231731687303715884105728`), 78 at 256.
fn wide_digits(w: crate::types::Width) -> usize {
    (-crate::semantics::Huge::pow2(w.bits() - 1))
        .to_string()
        .len()
}

/// The longest decimal form of a whole number whose range the sizes
/// (`sizes.rs`) didn't know: a 64-bit one's, 20 characters.
const NARROW_DIGITS: usize = 20;

/// Make room in each literal with holes for its 128-bit whole numbers
/// (LN-1403): the sizes work out a hole's longest form before the types
/// are known, as 20 characters for a whole number whose range they don't
/// know, so each 128-bit one gets 20 more, the 40 of its longest form
/// whatever they counted. A literal's text is never cut, so its capacity
/// must hold every form it can give.
pub fn widen_hole_caps(program: &mut Program) {
    let table = std::mem::take(&mut program.typed);
    struct Caps<'t>(&'t Table);
    impl crate::walk::VisitMut for Caps<'_> {
        fn expr(&mut self, e: &mut Expr) {
            crate::walk::walk_expr(self, e);
            if let ExprKind::Holes {
                parts,
                cap: Some(cap),
            } = &mut e.kind
            {
                *cap += HolePart::values(parts)
                    .filter_map(|h| match self.0.ty(h).present() {
                        Type::Wide(w) => Some(wide_digits(*w) - NARROW_DIGITS),
                        _ => None,
                    })
                    .sum::<usize>();
            }
        }
    }
    crate::walk::walk_items(&mut Caps(&table), &mut program.items);
    program.typed = table;
}

/// The built-ins that take a 128-bit whole number (LN-1403), and
/// `to_float`, which rounds it to the nearest float, ties to even, as it
/// rounds a 64-bit one beyond 2^53 (LN-1575).
const TAKES_WIDE: &[&str] = &[
    "minimum",
    "maximum",
    "absolute_value",
    "to_count",
    "compare",
    "to_float",
    crate::floats::TO_FLOAT32,
    crate::floats::FIXED_TO_FLOAT,
    crate::floats::FIXED_TO_FLOAT32,
];

/// Every place in the program where a 128-bit whole number stands where a
/// 64-bit one is needed (L0866).
pub fn check(program: &Program) -> Vec<Diagnostic> {
    let table = &program.typed;
    let mut c = Checker {
        table,
        diags: Vec::new(),
    };
    crate::typed::each_expr(program, &mut |e| c.expr(e));
    for item in &program.items {
        match item {
            Item::Decl(d) => c.decl(d),
            Item::Function(f) => {
                for e in &f.decreases {
                    c.need(e, "a recursion's measure");
                }
                c.block(&f.body);
            }
            _ => {}
        }
    }
    c.diags
}

struct Checker<'t> {
    table: &'t Table,
    diags: Vec<Diagnostic>,
}

impl Checker<'_> {
    /// The width of `e`, a whole number beyond 64 bits (or a nullable
    /// one), if it is one.
    fn wide(&self, e: &Expr) -> Option<crate::types::Width> {
        match self.table.ty(e).present() {
            Type::Wide(w) => Some(*w),
            _ => None,
        }
    }

    /// Are `e`'s elements whole numbers beyond 64 bits (an array
    /// operation's)?
    fn wide_elements(&self, e: &Expr) -> bool {
        matches!(crate::typed::elements(self.table.ty(e)), Some((t, _)) if matches!(t.present(), Type::Wide(_)))
    }

    /// `e` stands where a 64-bit whole number is needed, as `what`.
    fn need(&mut self, e: &Expr, what: &str) {
        let Some(w) = self.wide(e) else {
            return;
        };
        self.diags.push(
            Diagnostic::error(
                "L0866",
                e.span,
                format!(
                    "`{}` is a {w}-bit whole number, and {what} is a 64-bit one",
                    crate::units::show(e)
                ),
            )
            .with_help(
                "store it first in a variable whose declared range fits 64 bits, `variable n__count_i range 0 .. 1_000__count_i := ...;`, which checks that it fits (L1020): a wider number narrows only where a narrower range is checked (LN-1403, LN-1940)",
            ),
        );
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            // A map's key is no index.
            ExprKind::Index { base, .. }
                if self
                    .table
                    .sym(base)
                    .is_some_and(|s| matches!(s.ty.present(), Type::Collection(_))) => {}
            ExprKind::Index { indices, .. } | ExprKind::Element { indices, .. } => {
                for i in indices {
                    self.need(i, "an index");
                }
            }
            ExprKind::View {
                start,
                length,
                rest,
                ..
            } => {
                self.need(start, "a view's bracket");
                if let Some(l) = length {
                    self.need(l, "a view's bracket");
                }
                for p in rest {
                    self.need(&p.start, "a view's bracket");
                    if let Some(l) = p.count() {
                        self.need(l, "a view's bracket");
                    }
                }
            }
            ExprKind::Call { callee, args } if crate::builtins::find(&callee.norm).is_some() => {
                if !TAKES_WIDE.contains(&callee.norm.as_str()) {
                    let what = format!("the argument of `{}`", callee.text);
                    for a in args {
                        self.need(a, &what);
                    }
                }
                // A binary32 float holds a whole number of 128 bits (its
                // largest is about 2^128), not every one of 256 (LN-1940);
                // nor is a fixed-point value held beyond 128 bits.
                let beyond = |a: &Expr| self.wide(a).is_some_and(|w| w > crate::types::Width::W128);
                if TAKES_WIDE[5..].contains(&callee.norm.as_str()) && callee.norm != "to_float" {
                    if let Some(a) = args.first().filter(|a| beyond(a)) {
                        self.too_wide_for_float(a, &callee.text);
                    }
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(
                    op,
                    BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
                ) {
                    self.need(rhs, "a shift's amount");
                }
                if crate::arrays::elementwise(*op)
                    && (self.wide_elements(lhs) || self.wide_elements(rhs))
                {
                    self.array_op(e);
                }
            }
            ExprKind::Unary { operand, .. } if self.wide_elements(operand) => self.array_op(e),
            ExprKind::MethodCall {
                receiver, method, ..
            } if self.wide_elements(receiver)
                && crate::builtins::Method::find(&method.norm).is_none()
                && Rounding::from_method(&method.norm).is_none() =>
            {
                self.array_op(e)
            }
            ExprKind::Holes { parts, .. } => {
                for p in parts {
                    if let HolePart::Formatted(v, _) = p {
                        self.need(v, "a hole with a bakery format");
                    }
                }
            }
            _ => {}
        }
    }

    /// `to_float` into a binary32 unit (or a fixed-point value's) of a
    /// number beyond 128 bits (LN-1940).
    fn too_wide_for_float(&mut self, e: &Expr, callee: &str) {
        self.diags.push(
            Diagnostic::error(
                "L0866",
                e.span,
                format!(
                    "`{}` is a {}-bit whole number, and `{callee}` of one gives a binary32 float, which holds whole numbers of up to 128 bits",
                    crate::units::show(e),
                    self.wide(e).map_or(256, |w| w.bits())
                ),
            )
            .with_help(
                "make it a binary64 float, `to_float(n)` into a unit whose floats are 64 bits, or store it first in a variable whose declared range fits 128 bits (LN-1940)",
            ),
        );
    }

    /// An array operation (LN-590) on 128-bit elements.
    fn array_op(&mut self, e: &Expr) {
        self.diags.push(
            Diagnostic::error(
                "L0866",
                e.span,
                format!(
                    "`{}` is an array operation on whole numbers beyond 64 bits, which works on 64-bit ones only",
                    crate::units::show(e)
                ),
            )
            .with_help(
                "write the loop: `start loop_each for x__count_i in xs__count_i { ... }`, computing with each item (LN-1403)",
            ),
        );
    }

    fn decl(&mut self, d: &Decl) {
        for x in &d.dims {
            self.need(x, "an array's size");
        }
    }

    fn block(&mut self, b: &Block) {
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Decl(d) => self.decl(d),
                StmtKind::On {
                    value, branches, ..
                } => {
                    // A nullable one's `on` asks only whether it is null.
                    if matches!(self.table.ty(value), Type::Wide(_)) {
                        self.need(value, "the value an `on` chooses by");
                    }
                    for br in branches {
                        self.block(&br.body);
                    }
                }
                StmtKind::Context { arms, default, .. } => {
                    for a in arms {
                        self.block(&a.body);
                    }
                    if let Some(d) = default {
                        self.block(d);
                    }
                }
                _ => {}
            }
        }
    }
}
