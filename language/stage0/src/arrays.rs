//! Array operations (LN-068, LN-590 to LN-599; design notes 10.7).
//!
//! The operators work on whole arrays and views, one element at a time:
//! `c__count_i := a__count_i + b__count_i;`, `hot__flag := temperature__count_i
//! > LIMIT__COUNT_I;`. The operands have one shape (the same dimension
//! names, in order, with the same lengths), or one of them is a single
//! value, which stands beside every element; nothing else broadcasts
//! (LN-591). `==` and `!=` keep their meaning on two arrays: one flag for
//! the whole (R19, LN-680). Six reductions turn an array into one value:
//! `.sum()`, `.minimum()`, `.maximum()`, `.count_of(v)`, `.all_of(v)`, and
//! `.any_of(v)` (LN-592); `x.each(f, extra...)` applies a named pure
//! function to every element, passing the extra arguments unchanged to
//! every call (LN-599).
//!
//! **Where each part is checked.** `dims.rs` checks the operands'
//! dimension names, and renames a view's dimensions (`x is row`, LN-596);
//! `check.rs` where an array operation may stand, the kinds of its
//! elements, and that its target doesn't overlap a source at another
//! offset (LN-595); `units.rs` the units, element by element, as for single
//! values; `typed.rs` and `scalars.rs` the element types; `ranges.rs` the
//! range of every result, from the operands' declared ranges and lengths,
//! and lengths that differ when compiling.
//!
//! **How it runs (`lower`).** After every check, each array operation
//! becomes the loop it stands for, before the engines see the program, so
//! the VM and native code run the same loops: an assignment becomes one
//! pass over its target's elements, first dimension slowest, each element
//! computed and stored in place (no array is built for a part of the
//! expression, R5); a reduction or `.each` read inside an expression
//! becomes a call of a function made for it, which takes the arrays and
//! the single values the expression reads as its parameters (a view is
//! passed in place, nothing copied). Lengths known only when the program
//! runs are compared before the pass (L1011).

use crate::ast::*;

mod lint;
mod lower;
mod shapes;
pub use lint::lint;
pub use lower::lower;
pub use shapes::check;

/// A reduction (LN-592): what it gives for an array of elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reduction {
    /// `a.sum()`: the total, in the elements' unit.
    Sum,
    /// `a.minimum()`: the smallest element; null for an empty array unless
    /// its length is known above 0 (LN-593).
    Minimum,
    /// `a.maximum()`: the largest element, likewise.
    Maximum,
    /// `a.count_of(v)`: how many elements equal `v`, a count.
    CountOf,
    /// `a.all_of(v)`: whether every element equals `v` (true when empty).
    AllOf,
    /// `a.any_of(v)`: whether some element equals `v` (false when empty).
    AnyOf,
}

impl Reduction {
    /// The reduction a method's name and argument count write, if any:
    /// `minimum()` and `maximum()` take no argument (with one, they are
    /// the built-ins of two numbers, R85).
    pub fn find(norm: &str, args: usize) -> Option<Reduction> {
        let r = match norm {
            "sum" => Reduction::Sum,
            "minimum" => Reduction::Minimum,
            "maximum" => Reduction::Maximum,
            "count_of" => Reduction::CountOf,
            "all_of" => Reduction::AllOf,
            "any_of" => Reduction::AnyOf,
            _ => return None,
        };
        (args == r.arity()).then_some(r)
    }

    /// Whether `norm` names a reduction, with any number of arguments.
    pub fn named(norm: &str) -> bool {
        HELPERS.contains(&norm) && norm != EACH
    }

    pub fn arity(self) -> usize {
        match self {
            Reduction::Sum | Reduction::Minimum | Reduction::Maximum => 0,
            Reduction::CountOf | Reduction::AllOf | Reduction::AnyOf => 1,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Reduction::Sum => "sum",
            Reduction::Minimum => "minimum",
            Reduction::Maximum => "maximum",
            Reduction::CountOf => "count_of",
            Reduction::AllOf => "all_of",
            Reduction::AnyOf => "any_of",
        }
    }

    /// Whether it compares each element with a value (`count_of`,
    /// `all_of`, `any_of`), rather than adding or ordering them.
    pub fn compares(self) -> bool {
        self.arity() == 1
    }
}

/// `x.each(f, extra...)` (LN-599).
pub const EACH: &str = "each";

/// The helper names of array operations, reserved as `find` is (K18): a
/// procedure may not take one as its name.
pub const HELPERS: &[&str] = &[
    "sum", "minimum", "maximum", "count_of", "all_of", "any_of", EACH,
];

/// Whether `op` works element by element on arrays (LN-590). `==` and
/// `!=` compare two whole arrays and give one flag (LN-680).
pub fn elementwise(op: BinOp) -> bool {
    !matches!(op, BinOp::Eq | BinOp::Ne)
}
