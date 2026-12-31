//! Ranges of whole numbers (R22, R86, R98). Checking is compile time; what
//! reaches the engines and native code is a range check
//! (`ExprKind::RangeCheck`), wrapped by `apply` around a stored value the
//! checker can't prove in range.
//!
//! **Where ranges are written.** A whole number (`_i`, or nullable `_i_n`)
//! declares its range after its name and any sizes: `range LOW .. HIGH`,
//! with bounds that are constant expressions, or `range ?`. Parameters,
//! function results, record fields (and outcome payloads), and module-level
//! variables declare an explicit range; local variables declare one or
//! `range ?`; constants declare none, since their value is their range.
//! Omitting a required range is L0720; a range where none belongs (on a
//! constant, on something that isn't a whole number, or `?` outside a
//! local variable) is L0721; bad bounds are L0722. For an array the range
//! is each element's; for a collection it covers every whole number it
//! holds (a queue's or set's items, a map's keys and values).
//!
//! **Intervals.** Every whole-number expression has an interval, from the
//! declared ranges of what it reads (variables, parameters, fields,
//! function results), the values of constants, and interval arithmetic:
//! `+ - * / rem mod`, `minimum`, `maximum`, `absolute_value`, conversions
//! (R25), `.capacity()` and `.used()` (from declared sizes and capacities),
//! `character_code` (0 to 127), `find`, `find_last`, and `index_of` (0 to
//! the length minus 1), `loop_x.restarts()` (from the context's pass
//! bound), and `parse_integer()` (any 64-bit number: a value from outside
//! is validated where it is stored, R100). Inside an arm, the arm's
//! condition narrows the variables it compares (`if i < 10` gives `i <=
//! 9`), as does a guard after it (`leave context_x if i >= 10;`), until the
//! variable is stored again.
//!
//! **`range ?`.** A local's range is calculated from every value stored in
//! it: its initializer and its assignments. Stores are
//! iterated to a fixed point. A store that keeps growing the range (a
//! running total) is bounded only if it is `x + d` or `x - d` (possibly
//! inside `minimum`/`maximum`, which clamp it) and the number of times it
//! can run is bounded: the product, over the restarting contexts around it
//! (inside the variable's block), of each context's pass bound. A context's
//! passes are bounded by a for-each over something of known length or
//! capacity, by `loop_x.restarts() < N` (or `<= N - 1`) on its arm or a
//! guard, or by a counter: an arm condition or guard `i < LIMIT` where
//! every store of `i` in the context adds at least 1 and every `restart`
//! comes after one (the decreasing mirror image too). The range is then the
//! stored values' hull plus the passes times each store's step. Anything
//! else is L0723, naming the variable, the store, and the fix. A 64-bit
//! local whose range can't be calculated, or passes 64 bits, is
//! calculated again with every calculation exact (`speculate_wide`): one
//! whose range then fits 128 bits holds 128 (LN-1753, `Report::widen`),
//! and the program is checked again with it so; a range beyond what a
//! local can hold (64 bits, or 128) is L0723.
//!
//! **Run-time checks.** Every store into a ranged whole number (a variable,
//! an array element, a field, a parameter, a result, a collection item) is
//! checked while the program runs until the prover exists (L1020), unless
//! its interval proves it in range: then no check is emitted (R100). A
//! value whose interval lies wholly outside is L0724, and an array or
//! collection stored whole must have its range inside the destination's
//! (L0725). `lane ranges` lists every range and every check, kept or
//! omitted.
//!
//! **Checks on arithmetic and indices (design notes 5.2a).** The same
//! intervals prove, for native code, that a result fits 64 bits (L1009),
//! a divisor isn't zero (L1002), and an index, a view, or an argument
//! position is inside its array (L1001); each proof is in
//! `Report::proofs`, by position, and the back end leaves out the check
//! (R100). Two additions help the intervals: the sizes an array
//! parameter can have, from every call of its function (not for a
//! module's public ones), and a relational bound, `e <= length(a) + c`,
//! from facts such as `i < xs.capacity()` and `x + 4 <= xs.capacity()`. A check
//! the ranges can't prove keeps a reason in plain words, which
//! `--proven` and the native listing show. `lane run --audit-checks`
//! evaluates every left-out check on the VM (L1090).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::*;
use crate::diag::{Diagnostic, Severity};
use crate::names::{self, CollKind};
use crate::semantics::{self, Huge};
use crate::span::Span;
use crate::typed::{SymbolId, Table};
use crate::units::show;

pub mod big;
mod conditions;
#[cfg(test)]
pub use conditions::allow_constant_conditions_here;
mod congruence;

pub use big::Big;
mod relations;
mod solve;

/// The "array" `argument_count()` is the length of, in relational bounds.
const ARGUMENTS: usize = usize::MAX;

/// Beyond any whole number a program holds, the widest included
/// (`semantics::MAX_BITS`, LN-1940): an interval bound this large is
/// unbounded. Bounds are `Big`s (twice the widest and a word), so the
/// arithmetic on two bounds of the widest numbers, their product
/// included, is exact up to here.
pub const INF: Big = Big::pow2(INF_BITS);

/// The bits beyond which a bound saturates: above the product of two of
/// the widest whole numbers, below `Big`'s own limit.
const INF_BITS: u32 = 2 * semantics::MAX_BITS + 8;

/// A whole number's value as a bound.
pub fn big(v: Huge) -> Big {
    v.widen()
}

/// A bound as a whole number, clamped to the widest.
pub fn clamp_huge(b: Big) -> Huge {
    b.resize().unwrap_or(if b.is_negative() {
        Huge::MIN
    } else {
        Huge::MAX
    })
}

fn sat(x: Big) -> Big {
    x.clamp(-INF, INF)
}

fn add_b(a: impl Into<Big>, b: impl Into<Big>) -> Big {
    let (a, b) = (a.into(), b.into());
    if a.abs() >= INF {
        return a.signum() * INF;
    }
    if b.abs() >= INF {
        return b.signum() * INF;
    }
    sat(a + b)
}

fn mul_b(a: impl Into<Big>, b: impl Into<Big>) -> Big {
    let (a, b) = (a.into(), b.into());
    if a == 0 || b == 0 {
        return Big::ZERO;
    }
    let negative = a.is_negative() != b.is_negative();
    let sign = if negative { -INF } else { INF };
    if a.abs() >= INF || b.abs() >= INF {
        return sign;
    }
    match a.checked_mul_below(b, INF_BITS) {
        Some(p) => sat(p),
        None => sign,
    }
}

/// Division rounded as written (R104), with unbounded operands. An
/// unbounded divisor leaves a value smaller than 1 in size, with the
/// quotient's sign, rounded.
fn div_b(a: Big, b: Big, rounding: Rounding) -> Big {
    if b.abs() >= INF {
        let sign = (a.signum() * b.signum()).to_i128().unwrap_or(0);
        return Big::from(rounding.divide(sign, 2));
    }
    if a.abs() >= INF {
        return a.signum() * b.signum() * INF;
    }
    Big::divide(a, b, rounding)
}

/// A closed interval of whole numbers; a bound of `INF` in size is
/// unbounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Iv {
    pub lo: Big,
    pub hi: Big,
}

impl Iv {
    pub fn new(lo: impl Into<Big>, hi: impl Into<Big>) -> Iv {
        Iv {
            lo: sat(lo.into()),
            hi: sat(hi.into()),
        }
    }

    pub fn point(v: impl Into<Big>) -> Iv {
        let v = v.into();
        Iv::new(v, v)
    }

    pub fn full() -> Iv {
        Iv::new(-INF, INF)
    }

    fn i64_full() -> Iv {
        Iv::new(semantics::MIN, semantics::MAX)
    }

    /// Every whole number of `bits` bits (LN-1403, LN-1940).
    fn bits_full(bits: u32) -> Iv {
        let half = Big::pow2(bits - 1);
        Iv::new(-half, half - Big::ONE)
    }

    pub fn hull(self, o: Iv) -> Iv {
        Iv::new(self.lo.min(o.lo), self.hi.max(o.hi))
    }

    pub fn meet(self, o: Iv) -> Option<Iv> {
        let (lo, hi) = (self.lo.max(o.lo), self.hi.min(o.hi));
        (lo <= hi).then_some(Iv { lo, hi })
    }

    pub fn contains(self, o: Iv) -> bool {
        self.lo <= o.lo && o.hi <= self.hi
    }

    pub fn bounded(self) -> bool {
        self.lo > -INF && self.hi < INF
    }

    pub fn fits64(self) -> bool {
        self.lo.to_i64().is_some() && self.hi.to_i64().is_some()
    }

    /// Does every value fit 128 bits (LN-1403)?
    pub fn fits128(self) -> bool {
        self.fits(128)
    }

    /// Does every value fit `bits` bits (LN-1940)?
    pub fn fits(self, bits: u32) -> bool {
        self.lo.fits(bits) && self.hi.fits(bits)
    }

    /// The narrowest width beyond 64 bits that holds every value: `None`
    /// if 64 bits do, `Some(None)` if none does (LN-1940).
    pub fn wide_width(self) -> Option<Option<crate::types::Width>> {
        let need = self.lo.min_width().max(self.hi.min_width());
        (need > 64).then(|| crate::types::Width::holding(need))
    }

    /// The bounds as `i128`s, if they are (a declared range's always are).
    pub fn bounds128(self) -> Option<(i128, i128)> {
        Some((self.lo.to_i128()?, self.hi.to_i128()?))
    }

    fn add(self, o: Iv) -> Iv {
        Iv::new(add_b(self.lo, o.lo), add_b(self.hi, o.hi))
    }

    fn neg(self) -> Iv {
        Iv::new(-self.hi, -self.lo)
    }

    fn sub(self, o: Iv) -> Iv {
        self.add(o.neg())
    }

    fn mul(self, o: Iv) -> Iv {
        let c = [
            mul_b(self.lo, o.lo),
            mul_b(self.lo, o.hi),
            mul_b(self.hi, o.lo),
            mul_b(self.hi, o.hi),
        ];
        Iv::new(*c.iter().min().unwrap(), *c.iter().max().unwrap())
    }

    /// `/` truncates toward zero (R65); a divisor of 0 is a run-time error,
    /// so it gives no value.
    /// Every rounding is monotonic, so the quotient's bounds are the
    /// rounded quotients of the corners.
    fn div(self, o: Iv, rounding: Rounding) -> Option<Iv> {
        let mut parts = Vec::new();
        if o.lo <= -1 {
            parts.push((o.lo, o.hi.min(-Big::ONE)));
        }
        if o.hi >= 1 {
            parts.push((o.lo.max(Big::ONE), o.hi));
        }
        let mut out: Option<Iv> = None;
        for (p, q) in parts {
            for a in [self.lo, self.hi] {
                for b in [p, q] {
                    let v = Iv::point(div_b(a, b, rounding));
                    out = Some(out.map_or(v, |x| x.hull(v)));
                }
            }
        }
        out
    }

    /// `rem` has the sign of the left side and is smaller than the right
    /// side in size (R64).
    fn rem(self, o: Iv) -> Option<Iv> {
        let m = o.lo.abs().max(o.hi.abs()) - 1;
        if m < 0 {
            return None;
        }
        let lo = if self.lo >= 0 {
            Big::ZERO
        } else {
            self.lo.max(-m)
        };
        let hi = if self.hi <= 0 {
            Big::ZERO
        } else {
            self.hi.min(m)
        };
        Some(Iv::new(lo, hi))
    }

    /// `mod` has the sign of the right side (R64).
    fn modulo(self, o: Iv) -> Option<Iv> {
        let mut out: Option<Iv> = None;
        if o.hi >= 1 {
            let hi = add_b(o.hi, -Big::ONE);
            let hi = if self.lo >= 0 { hi.min(self.hi) } else { hi };
            out = Some(Iv::new(0, hi));
        }
        if o.lo <= -1 {
            let lo = add_b(o.lo, Big::ONE);
            let lo = if self.hi <= 0 { lo.max(self.lo) } else { lo };
            let v = Iv::new(lo, 0);
            out = Some(out.map_or(v, |x| x.hull(v)));
        }
        out
    }

    fn abs(self) -> Iv {
        if self.lo >= 0 {
            self
        } else if self.hi <= 0 {
            self.neg()
        } else {
            Iv::new(0, (-self.lo).max(self.hi))
        }
    }

    fn min(self, o: Iv) -> Iv {
        Iv::new(self.lo.min(o.lo), self.hi.min(o.hi))
    }

    fn max(self, o: Iv) -> Iv {
        Iv::new(self.lo.max(o.lo), self.hi.max(o.hi))
    }

    /// `LOW to HIGH`, with `unbounded` for a missing bound.
    pub fn show(self) -> String {
        let b = |x: Big| {
            if x <= -INF {
                "-unbounded".to_string()
            } else if x >= INF {
                "unbounded".to_string()
            } else {
                x.to_string()
            }
        };
        format!("{} to {}", b(self.lo), b(self.hi))
    }

    /// The storage a range implies (R86): the smallest unsigned width that
    /// holds it if it has no negatives, else the smallest signed one.
    pub fn width(self) -> &'static str {
        if !self.bounded() {
            return "-";
        }
        if !self.fits(semantics::MAX_BITS) {
            return "over 256 bits";
        }
        // Held in 256 bits, signed (LN-1940).
        if !self.fits128() {
            return "signed 256";
        }
        if self.lo >= 0 {
            match self.hi {
                h if h <= u8::MAX as i128 => "unsigned 8",
                h if h <= u16::MAX as i128 => "unsigned 16",
                h if h <= u32::MAX as i128 => "unsigned 32",
                h if h <= i64::MAX as i128 => "unsigned 64",
                // Held in 128 bits, signed (LN-1403).
                _ => "signed 128",
            }
        } else {
            let fits = |lo: i128, hi: i128| self.lo >= lo && self.hi <= hi;
            if fits(i8::MIN as i128, i8::MAX as i128) {
                "signed 8"
            } else if fits(i16::MIN as i128, i16::MAX as i128) {
                "signed 16"
            } else if fits(i32::MIN as i128, i32::MAX as i128) {
                "signed 32"
            } else if self.fits64() {
                "signed 64"
            } else {
                "signed 128"
            }
        }
    }
}

// ----- names ----------------------------------------------------------------

/// Why a float expression is never below zero, if its form shows it
/// (LN-906): floats have no ranges yet (LN-623), but every engine rounds
/// a product or quotient to the sign its operands give and a sum of two
/// values at least zero to at least zero, and none is ever NaN. So a
/// literal (the parser keeps a sign apart, as `-`), a constant of the
/// module shown so (`nonneg`), a square (`x * x`, its two sides written
/// alike), a sum, product or quotient of such values, a square root, and
/// a conversion with no change of zero are never below zero.
pub fn never_negative(e: &Expr, nonneg: &HashSet<String>) -> Option<&'static str> {
    let ok = |e: &Expr| never_negative(e, nonneg).is_some();
    match &e.kind {
        ExprKind::Float { .. } => Some("a literal at least zero"),
        ExprKind::Name(n) if nonneg.contains(&n.norm) => Some("a constant at least zero"),
        ExprKind::Binary {
            op: BinOp::Mul,
            lhs,
            rhs,
        } if show(lhs) == show(rhs) => Some("a square"),
        ExprKind::Binary {
            op: BinOp::Add | BinOp::Mul | BinOp::Div(_),
            lhs,
            rhs,
        } if ok(lhs) && ok(rhs) => Some("a sum, product or quotient of values never below zero"),
        ExprKind::Call { callee, .. } if callee.norm == "square_root" => Some("a square root"),
        ExprKind::Convert { value, add: 0, .. } | ExprKind::RangeCheck { value, .. } => {
            never_negative(value, nonneg)
        }
        _ => None,
    }
}

/// A unit that is a whole number: `count_i`, `metres_i_n`.
fn whole_unit(unit: &str) -> bool {
    // A fixed-point value's range is of its stored whole numbers (LN-108).
    matches!(names::letter(unit), Some('i' | 'q'))
}

/// Does a value with this name hold whole numbers: a whole number, an
/// array of them, or a collection of them (as items, keys, or values)?
/// What a name that [`holds_whole`] holds, for a message: fixed point
/// (`_q`, a whole number of its delta) or a whole number.
fn number_kind(norm: &str) -> &'static str {
    match names::unit(norm) {
        Some(u) if u.ends_with("_q") => "a fixed-point number",
        _ => "a whole number",
    }
}

/// What the range checker knows of a built-in's result (LN-1342).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinRange {
    /// A whole number whose interval `call_iv` works out by its own rule.
    Rule,
    /// A whole number (or a fixed-point value's stored whole number) that
    /// may be any 64-bit one, so its destination's range is checked.
    Full,
    /// No whole number: text, a character, a bit pattern, a float, an
    /// order, a record, or nothing.
    NotWhole,
}

/// Every built-in's entry for the range checker (LN-1342). A built-in
/// missing here gets the whole 64-bit range in `call_iv`, so each store
/// of it is checked; a test walks `builtins::ALL` so none is missed.
pub fn builtin_range(name: &str) -> Option<BuiltinRange> {
    use crate::floats::{FIXED_TO_FLOAT, FIXED_TO_FLOAT32, TO_FLOAT32};
    use BuiltinRange::*;
    Some(match name {
        "character_code" | "minimum" | "maximum" | "absolute_value" | "file_length"
        | "argument_count" | "standard_input" | "latest" | "received" | "release_time"
        | "clock_time" | "to_count" => Rule,
        // A float made fixed point (LN-923): floats have no ranges yet
        // (LN-623). `to_fixed` of a whole number is removed by the unit
        // checker, so the ranges never see it.
        n if crate::floats::to_fixed_rounding(n).is_some() => Full,
        "to_fixed" => Full,
        "read_file"
        | "argument"
        | "character_from_code"
        | "to_bits8"
        | "to_bits16"
        | "to_bits32"
        | "to_bits64"
        | "to_byte"
        | "to_float"
        | "square_root"
        | "compare"
        | "write_output"
        | "write_error"
        | "open_file"
        | "read_chunk"
        | "close_file"
        | "create_file"
        | "append_file"
        | "write_file"
        | "current_folder"
        | "publish"
        | "read_device"
        | "write_device"
        | "send"
        // A test program's scenario (LN-1265): procedures giving nothing.
        | "run_until"
        | "raise"
        | "overrun"
        | "watch" => NotWhole,
        n if n == TO_FLOAT32 || n == FIXED_TO_FLOAT || n == FIXED_TO_FLOAT32 => NotWhole,
        _ => return None,
    })
}

pub fn holds_whole(norm: &str) -> bool {
    let Some(unit) = names::unit(norm) else {
        return false;
    };
    // A collection whose parts aren't allowed (L0821: an inexact or
    // nullable key or item) is reported there, not here.
    let exact = |u: &str| names::number_unit(u).is_none() || u.ends_with("_i");
    match names::collection(unit) {
        Some((CollKind::Map, inner)) => match names::map_parts(inner) {
            Some((k, v)) => exact(k) && (whole_unit(k) || whole_unit(v)),
            None => false,
        },
        Some((_, inner)) => exact(inner) && whole_unit(inner),
        // A connection carrying whole numbers declares their range on the
        // step's parameter, as a collection's items do (LN-502).
        None => match names::connection(unit) {
            Some((_, inner)) => whole_unit(inner),
            None => whole_unit(unit),
        },
    }
}

fn is_coll(norm: &str) -> bool {
    names::collection_of(norm).is_some()
}

/// The record type a value's name holds, from its unit
/// (`first__point` and `first__point_n` hold `point`).
fn record_unit(norm: &str) -> Option<String> {
    let unit = names::unit(norm)?;
    Some(names::nullable_base(unit).unwrap_or_else(|| unit.to_string()))
}

/// Fold a constant expression (R22: range bounds are folded when
/// compiling). `consts` gives a constant's value by its name.
/// Exact within the widest whole number (LN-1940); `None` beyond.
pub(crate) fn fold(e: &Expr, consts: &dyn Fn(&Name) -> Option<Huge>) -> Option<Huge> {
    match &e.kind {
        ExprKind::Int(s) => semantics::huge::literal(s),
        // `-170_141_183_460_469_231_731_687_303_715_884_105_728`: the
        // smallest number of a width, whose digits alone don't fit it.
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => match &operand.kind {
            ExprKind::Int(s) => semantics::huge::negative_literal(s),
            _ => fold(operand, consts).and_then(Huge::checked_neg),
        },
        // A chain from its left end, in a loop (LN-758).
        ExprKind::Binary { .. } => {
            let (base, nodes) = e.chain();
            let mut a = fold(base, consts)?;
            for n in nodes {
                let ExprKind::Binary { op, rhs, .. } = &n.kind else {
                    return None;
                };
                let b = fold(rhs, consts)?;
                a = fold_op(*op, a, b)?;
            }
            Some(a)
        }
        ExprKind::Name(n) => consts(n),
        ExprKind::Call { callee, args } if callee.norm == "to_count" && args.len() == 1 => {
            fold(&args[0], consts)
        }
        ExprKind::Convert { .. } | ExprKind::RangeCheck { .. } => None,
        _ => None,
    }
}

/// One operator of a constant expression, exact within the widest.
fn fold_op(op: BinOp, a: Huge, b: Huge) -> Option<Huge> {
    semantics::huge::binary(op, a, b, semantics::MAX_BITS)?.ok()
}

/// A folded constant as a 128-bit number, where one is needed (a size).
fn small(v: Option<Huge>) -> Option<i128> {
    v?.to_i128()
}

// ----- the program's signatures ----------------------------------------------

#[derive(Debug, Clone)]
struct PSig {
    text: String,
    whole: bool,
    aggregate: bool,
    /// How many sizes an array parameter has (`x[][]`: 2).
    rank: usize,
    /// `None` if a whole parameter's range is missing or bad (reported).
    iv: Option<Iv>,
}

#[derive(Debug, Clone)]
struct FnSig {
    text: String,
    params: Vec<PSig>,
    result_whole: bool,
    result: Option<Iv>,
    aggregate: bool,
}

#[derive(Debug, Clone)]
struct FieldSig {
    text: String,
    whole: bool,
    iv: Option<Iv>,
    dims: Vec<Option<i128>>,
}

#[derive(Debug, Clone)]
struct GVar {
    /// A constant: the same wherever it is read.
    is_const: bool,
    whole: bool,
    iv: Option<Iv>,
    dims: Vec<Option<i128>>,
    coll: bool,
}

#[derive(Default)]
struct Globals {
    /// Named text types and their sizes (R95): `type molecule is text[1000];`.
    text_sizes: HashMap<String, i128>,
    fns: HashMap<String, FnSig>,
    records: HashMap<String, HashMap<String, FieldSig>>,
    vars: HashMap<String, GVar>,
    consts: HashMap<String, Huge>,
    /// The module's float constants never below zero (`never_negative`),
    /// for `square_root` (LN-906).
    nonneg_floats: HashSet<String>,
    /// The sizes each array parameter can have, from every call of its
    /// function (by function, then parameter, then dimension). A function
    /// called from outside the program (a module's public one) or never
    /// called has none.
    param_lens: HashMap<String, Vec<Vec<Iv>>>,
    /// The functions callers outside the program can call (a module's
    /// public ones): their array parameters may have any size.
    public: Option<HashSet<String>>,
    /// Each function's `-- requires` lines with its parameters' names, to
    /// show them at each call (LN-206, L0909).
    requires: HashMap<String, (Vec<String>, Vec<Expr>)>,
    /// The program's recursive cycles (R5, LN-065), and each recursive
    /// routine's measures (one, or a list compared in order, LN-773) with
    /// its parameters' names, to show them smaller at each recursive call.
    cycles: crate::recursion::Cycles,
    measures: HashMap<String, (String, Vec<String>, Vec<Expr>)>,
    /// Each function's `-- ensures` lines with its parameters' and
    /// result's names: after a call, its result is known to meet them
    /// (LN-600, `relations.rs`).
    ensures: HashMap<String, (Vec<String>, Option<String>, Vec<Expr>)>,
    /// The relations every call of a function passes it (`relations.rs`):
    /// `a - b <= c` between two of its parameters (or a parameter's
    /// length, or `argument_count()`), by function.
    param_rels: HashMap<String, Vec<(PTerm, PTerm, i128)>>,
    /// Each whole-number parameter's congruence from every call
    /// (`congruence.rs`), by function, then parameter.
    param_congs: HashMap<String, Vec<Option<congruence::Cong>>>,
    /// The length of each function's array result, where it is known when
    /// compiling (`Function::result_dims`).
    result_lens: HashMap<String, i128>,
    /// Each choice (by its lowercased name) and its members' names in order,
    /// for the decision procedure: a member is its position.
    choices: HashMap<String, Vec<String>>,
}

/// One side of a relation every call passes a function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PTerm {
    /// Whole-number parameter `k`.
    Param(usize),
    /// The length of array parameter `k`.
    Len(usize),
    /// `argument_count()`.
    Arguments,
}

impl Globals {
    /// A module-level variable (not a constant): a call may change it.
    fn mutable(&self, norm: &str) -> bool {
        self.vars.get(norm).is_some_and(|v| !v.is_const)
    }

    fn field(&self, record: Option<&str>, field: &str) -> Option<&FieldSig> {
        if let Some(r) = record.and_then(|r| self.records.get(r)) {
            if let Some(f) = r.get(field) {
                return Some(f);
            }
        }
        // Without a known record, a field name that means one thing
        // everywhere.
        let mut found = self.records.values().filter_map(|r| r.get(field));
        let first = found.next()?;
        found
            .all(|f| f.iv == first.iv && f.dims == first.dims)
            .then_some(first)
    }
}

// ----- the report -------------------------------------------------------------

/// How a variable got its range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    Declared,
    Calculated,
    Constant,
    Parameter,
    Result,
    Field,
    /// `range ?` that couldn't be calculated (L0723).
    Failed,
}

#[derive(Debug, Clone)]
pub struct VarEntry {
    pub name: String,
    pub span: Span,
    pub how: How,
    pub range: Option<Iv>,
    /// Where a calculated range came from.
    pub sources: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Section {
    /// `function f__count_i`, `procedure solve`, `module level`, or
    /// `record point`.
    pub title: String,
    pub span: Span,
    pub vars: Vec<VarEntry>,
}

#[derive(Debug, Clone)]
pub struct CheckEntry {
    pub span: Span,
    pub value: String,
    pub dest: String,
    pub range: Iv,
    /// The stored value's interval (`None`: only `null`).
    pub interval: Option<Iv>,
    pub kept: bool,
    /// For a check kept: what would prove it, when the analysis knows
    /// (a loop invariant to write, LN-549); for one left out by a
    /// relation or an inferred invariant, why. Empty otherwise.
    pub hint: String,
}

/// Why a `range ?` couldn't be calculated, grouped for the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// A store that adds on every pass of a context with no pass bound.
    UnboundedLoop,
    /// A store whose new value grows from the old other than by `+`/`-`.
    Growth,
    /// A value with no bound, such as the length of an array parameter.
    UnboundedInput,
    /// Computed from another `?` that couldn't be calculated.
    Depends,
    /// Calculated, but wider than the widest (LN-1753, LN-1940).
    TooWide,
}

impl Why {
    pub fn describe(self) -> &'static str {
        match self {
            Why::UnboundedLoop => "adds on every pass of a loop with no pass bound",
            Why::Growth => "grows by other than `+` or `-` (such as `x * 10`)",
            Why::UnboundedInput => "stores a value with no bound (such as an array parameter's length)",
            Why::Depends => "is computed from a value with no bound (another `?` that couldn't be calculated, or a constant with no bound)",
            Why::TooWide => "calculated, but wider than 256 bits",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub sections: Vec<Section>,
    pub checks: Vec<CheckEntry>,
    pub failures: Vec<(String, Span, Why)>,
    /// The brackets of views (R84) whose bounds the ranges prove, so their
    /// checks are left out natively (R100).
    pub views: Vec<ViewProof>,
    /// Every overflow, division, and bounds check, proved or kept.
    pub proofs: Vec<ProofEntry>,
    /// Where each `(span, obligation)` is in `proofs`.
    pub proof_at: HashMap<(Span, Obligation), usize>,
    /// Why a view's bounds aren't proved, by the view's position.
    pub view_whys: HashMap<Span, String>,
    /// The range checks kept in the modules' code (each module is
    /// analysed on its own), for saying why each is kept.
    pub module_checks: Vec<CheckEntry>,
    /// The loops that need a `-- decreases` line and have none (L0955).
    pub unbounded: Vec<UnboundedLoop>,
    /// Each loop's bound on its restarts, from the source, for timing
    /// analysis (section 4.1 of the concurrency proposal, `timing.rs`).
    pub loops: Vec<LoopBound>,
    /// Each `-- requires` at each call, and each `-- ensures`, shown by
    /// the ranges or not (LN-206).
    pub contracts: Vec<ContractEntry>,
    /// The `range ?` locals (their names' spans) whose calculated range
    /// passes what they hold and fits a wider width, with the narrowest
    /// that does (LN-1753, LN-1940): the program is checked again with
    /// them held so (`ast::Program::wide_calculated`).
    pub widen: Vec<(Span, crate::types::Width)>,
}

/// Which contract a `ContractEntry` is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContractKind {
    /// A callee's `-- requires`, at one call.
    Requires,
    /// A function's `-- ensures`, at all its `return`s.
    Ensures,
    /// A recursive routine's measure (R5, LN-065): at least 0 as it is
    /// called (the line's span), and smaller at each recursive call than
    /// the caller's (the call's span).
    Measure,
    /// A cycle's stated depth covers the largest its measures start at.
    Depth,
    /// A loop's `-- decreases` measure: at least 0 where its block starts,
    /// and smaller at each `restart` (LN-012, LN-548).
    Decreases,
    /// A loop's written `-- invariant`: where its block first starts, and
    /// where it starts again after each `restart` (LN-807).
    Invariant,
    /// A variable's predicate, `-- invariant` after its declaration: after
    /// every store into it (LN-546).
    Predicate,
}

/// A loop that isn't bounded by construction (no for-each, no
/// `restarts() < N`, no counter the ranges find): it needs a
/// `-- decreases` line (LN-548, L0955).
#[derive(Debug, Clone)]
pub struct UnboundedLoop {
    pub span: Span,
    pub name: String,
}

/// A loop's bound on its passes, from the source (section 4.1 of the
/// concurrency proposal): a for-each, `.restarts() < N`, or a counter
/// bound it by construction (design notes 5.2), or its `-- decreases`
/// measure does (LN-012). By the context's name.
#[derive(Debug, Clone)]
pub struct LoopBound {
    pub span: Span,
    pub name: String,
    /// The most restarts on one entry (so one more pass); `None`: no bound.
    pub restarts: Option<u128>,
    /// Where the bound comes from, in plain words.
    pub how: String,
}

/// One contract obligation and whether the ranges show it: a callee's
/// `-- requires` line at one call (the span is the call's), or a
/// function's `-- ensures` line at every `return` (the line's span).
#[derive(Debug, Clone)]
pub struct ContractEntry {
    pub span: Span,
    pub kind: ContractKind,
    /// The function whose line it is.
    pub function: String,
    /// The line's condition, as written.
    pub text: String,
    /// Why it holds; `None`: not shown.
    pub proof: Option<String>,
    /// Why it couldn't be shown, in plain words.
    pub why: String,
    /// Shown by the decision procedure (`solve.rs`): its atoms,
    /// hypotheses, and proof, for the certificate (`lane proof`); one block
    /// for each place shown (each `return`, store, or loop entry), the
    /// blocks parted by `NEXT`.
    pub certificate: Option<String>,
}

/// The line that parts one place's proof from the next in a
/// `ContractEntry::certificate`.
pub const NEXT: &str = "  next\n";

impl Report {
    /// Why the check `what` at `span` can never fail, if the ranges prove
    /// it on every path that reaches it.
    pub fn proof(&self, span: Span, what: Obligation) -> Option<&str> {
        let at = *self.proof_at.get(&(span, what))?;
        self.proofs[at].proof.as_deref()
    }

    /// The entry for the check `what` at `span`.
    pub fn proof_entry(&self, span: Span, what: Obligation) -> Option<&ProofEntry> {
        self.proof_at.get(&(span, what)).map(|&k| &self.proofs[k])
    }

    /// Add a proof, or merge it with one at the same place: proved only
    /// if both are.
    fn add_proof(&mut self, entry: ProofEntry) {
        let k = (entry.span, entry.what);
        match self.proof_at.get(&k) {
            Some(&at) => {
                let old = &mut self.proofs[at];
                if old.proof.is_some() && entry.proof.is_none() {
                    old.proof = None;
                    old.why = entry.why;
                }
            }
            None => {
                self.proof_at.insert(k, self.proofs.len());
                self.proofs.push(entry);
            }
        }
    }

    /// Add a module's proofs (each module is analysed on its own, R43).
    pub fn absorb(&mut self, other: &Report) {
        for p in &other.proofs {
            self.add_proof(p.clone());
        }
        self.module_checks.extend(
            other
                .checks
                .iter()
                .chain(&other.module_checks)
                .filter(|c| c.kept)
                .cloned(),
        );
        for (k, w) in &other.view_whys {
            self.view_whys.entry(*k).or_insert_with(|| w.clone());
        }
        self.contracts.extend(other.contracts.iter().cloned());
        self.loops.extend(other.loops.iter().cloned());
        for v in &other.views {
            if !self
                .views
                .iter()
                .any(|w| w.span == v.span && w.bracket == v.bracket)
            {
                self.views.push(v.clone());
            }
        }
    }
}

/// A bracket of a view proved inside its dimension by the ranges: why its
/// start (or index) and its length can't be outside. `None` where the
/// ranges don't prove it (or it has no length).
#[derive(Debug, Clone)]
pub struct ViewProof {
    /// The whole view.
    pub span: Span,
    /// Which bracket, counting from the view's first range.
    pub bracket: usize,
    pub start: Option<String>,
    pub length: Option<String>,
}

/// What a check made on an arithmetic, a divisor, or an index guards
/// against (R86, R100). The native code makes each check unless the
/// ranges prove it can never fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Obligation {
    /// The result of `+ - * /`, unary minus, `absolute_value`, or a unit
    /// conversion fits 64 bits (L1009).
    Fits,
    /// A divisor of `/ rem mod` isn't zero (L1002).
    Divisor,
    /// An index is inside its dimension (L1001); the span is the index's.
    Index,
    /// `argument(k)` names an argument (L1001): `k` is below
    /// `argument_count()`.
    Argument,
    /// The operand of `square_root` isn't below zero (L1110, LN-906).
    Root,
}

impl Obligation {
    /// The diagnostic code of the check.
    pub fn code(self) -> &'static str {
        match self {
            Obligation::Fits => "L1009",
            Obligation::Divisor => "L1002",
            Obligation::Index | Obligation::Argument => "L1001",
            Obligation::Root => "L1110",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Obligation::Fits => "overflow",
            Obligation::Divisor => "division",
            Obligation::Index | Obligation::Argument => "bounds",
            Obligation::Root => "square-root",
        }
    }
}

/// One check on an arithmetic, a divisor, or an index, and whether the
/// ranges prove it never fails. An expression analysed on several paths
/// (or copied by a desugaring) is proved only if it is proved on every one.
#[derive(Debug, Clone)]
pub struct ProofEntry {
    pub span: Span,
    pub what: Obligation,
    /// The expression checked, as written.
    pub text: String,
    /// Why it can never fail (the check is left out); `None`: kept.
    pub proof: Option<String>,
    /// Why it couldn't be proven, in plain words (for a kept check).
    pub why: String,
    /// For an index: the span of the whole indexing expression, where the
    /// VM reports a bounds failure, and whether every index of it is
    /// proved (for `--audit-checks`).
    pub outer: Option<Span>,
}

/// Where `apply` puts run-time checks: by the address of the stored value.
/// For `--audit-checks`, the stores proved in range too, with the proof.
#[derive(Debug, Default)]
pub struct Plan {
    at: HashMap<usize, (Huge, Huge, String)>,
    proved: HashMap<usize, (Huge, Huge, String, String)>,
}

static AUDIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turn on `--audit-checks`: the engines evaluate every check the ranges
/// left out, and report one that fails as a soundness failure (L1090).
pub fn set_audit(on: bool) {
    AUDIT.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Is `--audit-checks` on (by `set_audit`, or by the environment variable
/// `LANE_AUDIT_CHECKS`, which audits a whole test run)?
pub fn audit() -> bool {
    static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    AUDIT.load(std::sync::atomic::Ordering::Relaxed)
        || *ENV.get_or_init(|| std::env::var_os("LANE_AUDIT_CHECKS").is_some())
        || AUDIT_HERE.with(|a| a.get())
}

thread_local! {
    /// `--audit-checks` for this thread alone (a test's, or a debugging
    /// session's).
    static AUDIT_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Audit the checks the ranges left out on this thread only: a test's,
/// or a `lane debug` session's (`auditChecks`, LN-1595).
pub fn set_audit_here(on: bool) {
    AUDIT_HERE.with(|a| a.set(on));
}

static KEEP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turn on `--keep-checks` (LN-1129): every run-time check is kept,
/// whatever the ranges prove, and recorded as kept in the IR, so the IR
/// is the one a compiler with no range prover writes (stage 1's first
/// target, self-hosting.md section 6). The ranges still run: their errors
/// and the ranges they calculate (`range ?`) are unchanged.
pub fn set_keep_checks(on: bool) {
    KEEP.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Is `--keep-checks` on (by `set_keep_checks`, or on this thread alone,
/// a test's or a debugging session's)?
pub fn keep_checks() -> bool {
    KEEP.load(std::sync::atomic::Ordering::Relaxed) || KEEP_HERE.with(|k| k.get())
}

thread_local! {
    /// `--keep-checks` for this thread alone (a test's, or a debugging
    /// session's).
    static KEEP_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Keep every run-time check on this thread only: a test's, or a `lane
/// debug` session's (`keepChecks`, LN-1595).
pub fn set_keep_checks_here(on: bool) {
    KEEP_HERE.with(|k| k.set(on));
}

thread_local! {
    /// A precondition not shown is no error on this thread (a test's).
    static UNSHOWN_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Let a precondition not shown at its call compile, on this thread only:
/// for the tests of the run-time check a development build keeps (L1013,
/// R110), which every other build makes unreachable by L0909 (LN-601).
#[cfg(test)]
pub fn allow_unshown_here(on: bool) {
    UNSHOWN_HERE.with(|a| a.set(on));
}

/// A check the ranges proved never fails, failing when audited (L1090):
/// a bug in the analysis.
pub fn audit_error(kind: &str, proof: &str, failed: &Diagnostic) -> Diagnostic {
    Diagnostic::error(
        "L1090",
        failed.span,
        format!(
            "soundness failure: the {kind} check here was left out as proved, but it fails ({}: {}); the proof was: {proof}",
            failed.code, failed.message
        ),
    )
    .with_help("this is a bug in the compiler's range analysis, not in the program: please report it")
}

/// `--audit-checks`: a bounds or division failure the VM reports where the
/// ranges proved that check never fails becomes a soundness failure.
pub fn audit_remap(report: &Report, d: Diagnostic) -> Diagnostic {
    if !audit() {
        return d;
    }
    let proof: Option<(&str, String)> = match d.code {
        // Every engine computes in 64 bits (`semantics`), so an overflow
        // native code left out as proved stops the VM here first.
        "L1009" => report
            .proof(d.span, Obligation::Fits)
            .map(|p| ("overflow", p.to_string())),
        "L1002" => report
            .proof(d.span, Obligation::Divisor)
            .map(|p| ("division", p.to_string())),
        "L1001" => {
            // The VM reports a failure inside an expression (a row index
            // inside a view) at the whole expression, so every bounds check
            // inside it must be proved for the failure to be one of them.
            let d0 = d.span;
            let inside = |s: Span| {
                s.file == d0.file
                    && (s.line, s.col) >= (d0.line, d0.col)
                    && (s.end_line, s.end_col) <= (d0.end_line, d0.end_col)
            };
            let view_start = d.message.contains("a view starts at");
            let view_end = d.message.contains("past the end");
            let mut proofs: Vec<String> = Vec::new();
            let mut all = true;
            if !view_start && !view_end {
                for p in &report.proofs {
                    let at = match p.what {
                        Obligation::Index => p.outer,
                        Obligation::Argument => Some(p.span),
                        _ => None,
                    };
                    if at.is_some_and(inside) {
                        match &p.proof {
                            Some(x) => proofs.push(x.clone()),
                            None => all = false,
                        }
                    }
                }
            }
            for v in report.views.iter().filter(|v| inside(v.span)) {
                // A bracket with no length to check has none proved either.
                let need_length = !view_start;
                match (&v.start, &v.length) {
                    (Some(_), _) if view_end => {}
                    (Some(s), _) if view_start => proofs.push(s.clone()),
                    (Some(s), Some(_)) if need_length => proofs.push(s.clone()),
                    _ => all = false,
                }
                if view_end {
                    match &v.length {
                        Some(l) => proofs.push(l.clone()),
                        None => all = false,
                    }
                }
            }
            (all && !proofs.is_empty()).then(|| ("bounds", proofs.join("; ")))
        }
        _ => None,
    };
    match proof {
        Some((kind, p)) => audit_error(kind, &p, &d),
        None => d,
    }
}

// ----- analysis of one function -------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rel {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
}

impl Rel {
    fn of(op: BinOp) -> Option<Rel> {
        Some(match op {
            BinOp::Lt => Rel::Lt,
            BinOp::Le => Rel::Le,
            BinOp::Gt => Rel::Gt,
            BinOp::Ge => Rel::Ge,
            BinOp::Eq => Rel::Eq,
            _ => return None,
        })
    }

    /// `a op b` as `b op' a`.
    fn flip(self) -> Rel {
        match self {
            Rel::Lt => Rel::Gt,
            Rel::Le => Rel::Ge,
            Rel::Gt => Rel::Lt,
            Rel::Ge => Rel::Le,
            Rel::Eq => Rel::Eq,
        }
    }

    /// `not (a op b)`; `!=` says nothing about a bound.
    fn negate(self) -> Option<Rel> {
        Some(match self {
            Rel::Lt => Rel::Ge,
            Rel::Le => Rel::Gt,
            Rel::Gt => Rel::Le,
            Rel::Ge => Rel::Lt,
            Rel::Eq => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Subject {
    Var(usize),
    Restarts(usize),
    /// An element of a local array, `a[first + x][first + y]`: the array,
    /// its indices as written, and the variables they read.
    Elem(usize, std::rc::Rc<str>, std::rc::Rc<[usize]>),
    /// A relation between several values, all in its bound
    /// (`Bound::Lin`, prover phase 2).
    Rel,
}

impl Fact<'_> {
    /// The same fact: the same subject and relation, and a bound that is
    /// the same expression (by identity) or the same counter.
    fn same(&self, other: &Fact) -> bool {
        let bound = match (&self.bound, &other.bound) {
            (Bound::Expr(a), Bound::Expr(b)) => std::ptr::eq(*a, *b),
            (Bound::Shifted(a, k), Bound::Shifted(b, j)) => std::ptr::eq(*a, *b) && k == j,
            (
                Bound::Induction {
                    ctx,
                    var,
                    rel,
                    bound,
                    shift,
                },
                Bound::Induction {
                    ctx: c,
                    var: v,
                    rel: r,
                    bound: b,
                    shift: s,
                },
            ) => ctx == c && var == v && rel == r && std::ptr::eq(*bound, *b) && shift == s,
            (Bound::Lin(a), Bound::Lin(b)) => Rc::ptr_eq(a, b),
            (Bound::Cond(a, p, _), Bound::Cond(b, q, _)) => std::ptr::eq(*a, *b) && p == q,
            (Bound::Def(a), Bound::Def(b)) => std::ptr::eq(*a, *b),
            (Bound::Moved(a), Bound::Moved(b)) => Rc::ptr_eq(a, b),
            (Bound::OneOf(a, x, _), Bound::OneOf(b, y, _)) => std::ptr::eq(*a, *b) && x == y,
            (Bound::Store(a, ..), Bound::Store(b, ..)) => std::ptr::eq(*a, *b),
            _ => false,
        };
        bound && self.subject == other.subject && self.rel == other.rel && self.stale == other.stale
    }
}

#[derive(Debug, Clone)]
enum Bound<'p> {
    Expr(&'p Expr),
    /// The expression plus a constant: from `x + 4 <= n`, `x <= n - 4`.
    Shifted(&'p Expr, i128),
    /// A counter (see the module comment): context `ctx`'s pass number is
    /// bounded because `var` moves by at least 1 each pass and is `rel`
    /// `bound` here.
    Induction {
        ctx: usize,
        var: usize,
        rel: Rel,
        bound: &'p Expr,
        /// Added to `bound` (a fact from `x + k < b`).
        shift: i128,
    },
    /// A relation `lin <= 0` between several values (subject
    /// `Subject::Rel`), used only by the relational rules
    /// (`relations.rs`).
    Lin(Rc<relations::Relation>),
    /// A condition known to hold (`true`) or not (`false`) here, as
    /// written, with the variables it reads (subject `Subject::Rel`): what
    /// the facts above can't hold (`or`, `!=`, a flag, a call, a field),
    /// read only by the decision procedure (`solve.rs`, prover phase 3).
    Cond(&'p Expr, bool, Rc<[usize]>),
    /// The subject (a local) was given this value, and nothing it reads
    /// was stored since (stale otherwise): `FULL := groups(kind)`, read
    /// only by the decision procedure.
    Def(&'p Expr),
    /// The value is one of these choice members (an `on` branch's labels),
    /// with the variables it reads (subject `Subject::Rel`), read only by
    /// the decision procedure.
    OneOf(&'p Expr, Rc<[String]>, Rc<[usize]>),
    /// A relation carried across `x := x + e` (subject `Subject::Rel`):
    /// one that held before, with the old `x` written as the new one less
    /// `e`; read only by the decision procedure.
    Moved(Rc<relations::Relation>),
    /// The element store `a[i] := v` just made (subject `Subject::Rel`;
    /// the target, the value, the variables they read, the array among
    /// them, and the store into the same array before it, if its fact
    /// still held): until any of those variables but the array is stored,
    /// `a` is the array before it with `v` at `i`, and so on down the
    /// chain. Read only by the decision procedure, as McCarthy's
    /// read-over-write rules (LN-861, LN-2272).
    Store(&'p Expr, &'p Expr, Rc<[usize]>, Option<Rc<Fact<'p>>>),
}

/// Something known at a point of the program: `subject rel bound`.
#[derive(Debug, Clone)]
struct Fact<'p> {
    subject: Subject,
    rel: Rel,
    bound: Bound<'p>,
    /// Something the bound reads was stored since: the fact still bounds
    /// the subject's interval (every value read is in its declared or
    /// calculated range), but no longer relates it to the bound's value
    /// now, so the relational rules skip it.
    stale: bool,
}

#[derive(Debug, Clone)]
enum VarKind<'p> {
    /// An explicit range; `None` if missing or bad (already reported).
    Declared(Option<Iv>),
    /// `range ?`, or a constant: calculated.
    Calc,
    /// A for-each item: its array's range, evaluated at the context.
    Item(&'p Expr, Vec<Fact<'p>>),
    /// Not a whole number.
    Plain,
}

/// What a size of an array is, evaluated when needed (after `range ?`
/// is solved).
#[derive(Debug, Clone)]
enum Len<'p> {
    Iv(Iv),
    /// A size written as an expression (`x[n]`), evaluated where declared.
    Of(&'p Expr, Vec<Fact<'p>>),
    /// Size `k` of an array expression (a for-each item's).
    DimOf(&'p Expr, usize, Vec<Fact<'p>>),
}

#[derive(Debug, Clone)]
struct Var<'p> {
    name: Name,
    kind: VarKind<'p>,
    is_const: bool,
    is_param: bool,
    rank: usize,
    coll: bool,
    dims: Vec<Option<i128>>,
    /// Each size's possible values, where `dims` doesn't know it (an array
    /// parameter's, from its callers).
    lens: Vec<Len<'p>>,
    /// The contexts around the declaration.
    outer: Vec<usize>,
    sites: Vec<usize>,
    /// The bits its whole numbers are held in: 64, 128 or 256 (LN-1403,
    /// LN-1940).
    bits: u32,
}

#[derive(Debug, Clone)]
struct Ctx<'p> {
    name: Name,
    each: Option<(&'p Expr, Vec<Fact<'p>>)>,
    /// The facts at each `restart` of this context (with its guard).
    restarts: Vec<Vec<Fact<'p>>>,
    /// The blocks that may restart it.
    blocks: Vec<&'p Block>,
    /// The facts where its one block starts (its condition and written
    /// invariants included), for its `-- decreases` measure.
    start: Option<Vec<Fact<'p>>>,
    /// A for-each's array's length, when nothing it reads is stored in
    /// the loop: `restarts()` is below it (`relations.rs`).
    each_len: Option<relations::Lin>,
    /// For a loop of one block (an arm with no `else`, or a plain block):
    /// what is known where the block first starts, and its arm's condition,
    /// to prove its written invariants (`solve.rs`, LN-807).
    first: Option<(Vec<Fact<'p>>, Option<&'p Expr>)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Dest {
    /// A local variable (or an element or item of one).
    Var(usize),
    /// A parameter, result, field, or module-level variable.
    Fixed(Option<Iv>),
}

#[derive(Debug, Clone)]
struct Site<'p> {
    value: &'p Expr,
    facts: Vec<Fact<'p>>,
    ctxs: Vec<usize>,
    dest: Dest,
    aggregate: bool,
    /// The destination, for messages: `` `x__count_i` ``.
    what: String,
}

struct Fa<'p, 'g> {
    g: &'g Globals,
    title: String,
    span: Span,
    result: Option<(bool, Option<Iv>, bool, String)>,
    vars: Vec<Var<'p>>,
    ctxs: Vec<Ctx<'p>>,
    sites: Vec<Site<'p>>,
    /// Every name's symbol (`typed.rs`).
    table: &'p Table,
    /// The variable each local symbol is, and the context.
    sym_vars: HashMap<SymbolId, usize>,
    sym_ctxs: HashMap<SymbolId, usize>,
    /// Local constants' values, by symbol.
    consts: HashMap<SymbolId, Huge>,
    stack: Vec<usize>,
    r: Vec<Option<Iv>>,
    frozen: Vec<bool>,
    /// Closed form: this variable reads as unbounded; and these not yet
    /// solved ones too.
    full: Option<usize>,
    unsolved: HashSet<usize>,
    ub_cache: RefCell<HashMap<usize, Big>>,
    ub_busy: RefCell<HashSet<usize>>,
    diags: Vec<Diagnostic>,
    /// Range-checking messages (L0723-L0725) are reported only for a
    /// program without other errors, to avoid cascades.
    quiet: bool,
    /// For a store calculated in closed form: how far it moves the
    /// variable, and how many times.
    notes: HashMap<usize, String>,
    failures: Vec<(usize, Why)>,
    /// Each view read (R84), with what is known where it is read.
    views: Vec<(&'p Expr, Vec<Fact<'p>>)>,
    /// Each arithmetic and index the native code checks (overflow,
    /// division, bounds), with what is known where it is evaluated:
    /// shared by neighbouring checks that know the same, so the
    /// arithmetic of a long chain is evaluated once (`memo`).
    obligations: Vec<(&'p Expr, Rc<Vec<Fact<'p>>>)>,
    /// While proving checks: the interval of each arithmetic expression
    /// already evaluated, by the expression and its facts (by address),
    /// so a chain `a + b + c + ...` of n operands takes n steps, not n²
    /// (LN-474).
    memo: RefCell<Option<HashMap<(usize, usize, usize), Option<Iv>>>>,
    /// Each call passing an array to a function of the program: the
    /// callee, the arguments, and what is known there.
    calls: Vec<(String, Vec<&'p Expr>, Vec<Fact<'p>>)>,
    /// Each call of a function with a whole-number parameter: the
    /// relations it passes are found from them (`relations.rs`).
    rel_calls: Vec<(String, Vec<&'p Expr>, Vec<Fact<'p>>)>,
    /// Proving checks rather than calculating ranges (`unknown_len`).
    proving: std::cell::Cell<bool>,
    /// Each call of a function with `-- requires` lines: the callee, the
    /// arguments, what is known there, and where (LN-206).
    contract_calls: Vec<(String, Vec<&'p Expr>, Vec<Fact<'p>>, Span)>,
    /// The function's `-- ensures` lines and its result's name, and each
    /// value it returns with what is known there.
    ensures: (Vec<&'p Expr>, Option<String>),
    returns: Vec<(&'p Expr, Vec<Fact<'p>>)>,
    /// The routine being analysed (normalized), for its recursive calls.
    routine: String,
    /// Each call of a routine of the same recursive cycle: the callee, the
    /// arguments, what is known there, and where (R5, LN-065).
    rec_calls: Vec<(String, Vec<&'p Expr>, Vec<Fact<'p>>, Span)>,
    /// A recursive routine's measures with what its `-- requires` give at
    /// entry; then each measure's interval there, in order, for its
    /// cycle's depth (LN-065, LN-989).
    entry_measure: Option<(&'p [Expr], Vec<Fact<'p>>)>,
    pub(crate) measure_iv: Vec<Option<Iv>>,
    /// Each variable's congruence (`congruence.rs`), once solved.
    congs: Vec<Option<congruence::Cong>>,
    /// The routine's name, lowercased.
    fnorm: String,
    /// Each variable's predicates (LN-546), to prove at its stores.
    predicates: Vec<(usize, &'p Proof)>,
    /// The texts this routine assigns after their declaration (LN-195):
    /// their length changes, so nothing is related to it. A text no
    /// statement assigns (a parameter, an input read once) keeps the
    /// length it starts with, as an array does.
    changed_texts: HashSet<String>,
    /// Each condition that chooses a path (an arm's, a guard's), with
    /// what is known where it is tested: L0728 (LN-1488).
    conds: Vec<(&'p Expr, Vec<Fact<'p>>)>,
    /// Reading conditions for L0728: an array parameter's sizes are what
    /// the routine states, not what its callers pass.
    modular: std::cell::Cell<bool>,
    /// Working out which `range ?` locals need more bits (LN-1753,
    /// LN-1940): arithmetic is exact, as it is once they hold more and
    /// the calculations stored into them are done in as many (LN-1572).
    exact: std::cell::Cell<bool>,
    /// The `range ?` locals (their names' spans) whose calculated range
    /// passes what they hold, and the narrowest width that holds it.
    widen: Vec<(Span, crate::types::Width)>,
    /// The range calculated for each local found too wide, for its message.
    too_wide_ranges: HashMap<usize, Iv>,
}

/// The names a routine assigns (`x := ...`, `x[i] := ...`, `x.f := ...`).
#[derive(Default)]
struct Assigned(HashSet<String>);

impl crate::walk::VisitMut for Assigned {
    fn stmt(&mut self, s: &mut Stmt) {
        if let StmtKind::Assign { target, .. } | StmtKind::AssignList { target, .. } = &s.kind {
            let mut e = target;
            loop {
                e = match &e.kind {
                    ExprKind::Name(n) => {
                        self.0.insert(n.norm.clone());
                        break;
                    }
                    ExprKind::Index { base, .. } => {
                        self.0.insert(base.norm.clone());
                        break;
                    }
                    ExprKind::Field { base, .. }
                    | ExprKind::Element { base, .. }
                    | ExprKind::View { base, .. } => base,
                    _ => break,
                };
            }
        }
        crate::walk::walk_stmt(self, s);
    }
}

impl<'p, 'g> Fa<'p, 'g> {
    fn new(g: &'g Globals, table: &'p Table, title: String, span: Span, quiet: bool) -> Self {
        Fa {
            g,
            table,
            title,
            span,
            result: None,
            vars: Vec::new(),
            ctxs: Vec::new(),
            sites: Vec::new(),
            sym_vars: HashMap::new(),
            sym_ctxs: HashMap::new(),
            consts: HashMap::new(),
            stack: Vec::new(),
            r: Vec::new(),
            frozen: Vec::new(),
            full: None,
            unsolved: HashSet::new(),
            ub_cache: RefCell::new(HashMap::new()),
            ub_busy: RefCell::new(HashSet::new()),
            diags: Vec::new(),
            quiet,
            notes: HashMap::new(),
            failures: Vec::new(),
            views: Vec::new(),
            obligations: Vec::new(),
            memo: RefCell::new(None),
            calls: Vec::new(),
            rel_calls: Vec::new(),
            contract_calls: Vec::new(),
            ensures: (Vec::new(), None),
            returns: Vec::new(),
            routine: String::new(),
            rec_calls: Vec::new(),
            entry_measure: None,
            measure_iv: Vec::new(),
            congs: Vec::new(),
            fnorm: String::new(),
            proving: std::cell::Cell::new(false),
            predicates: Vec::new(),
            changed_texts: HashSet::new(),
            conds: Vec::new(),
            modular: std::cell::Cell::new(false),
            exact: std::cell::Cell::new(false),
            widen: Vec::new(),
            too_wide_ranges: HashMap::new(),
        }
    }

    fn const_of(&self, n: &Name) -> Option<Huge> {
        if let Some(v) = self.table.symbol_of(n).and_then(|s| self.consts.get(&s)) {
            return Some(*v);
        }
        self.g.consts.get(&n.norm).copied()
    }

    /// A constant expression's value, if it is one within 128 bits (a
    /// size, a shift, a divisor ...).
    fn fold(&self, e: &Expr) -> Option<i128> {
        small(self.fold_huge(e))
    }

    /// A constant expression's value (LN-1940).
    fn fold_huge(&self, e: &Expr) -> Option<Huge> {
        fold(e, &|n| self.const_of(n))
    }

    /// The highest node of a chain (`chain`'s `base` and `nodes`) that
    /// folds to a constant, if any: worked out from the left end in one
    /// pass, not once for each node (LN-758).
    fn folding_prefix(&self, base: &Expr, nodes: &[&Expr]) -> Option<usize> {
        let mut acc = self.fold_huge(base);
        let mut best = None;
        for (i, n) in nodes.iter().enumerate() {
            let ExprKind::Binary { op, rhs, .. } = &n.kind else {
                break;
            };
            acc = match (acc, self.fold_huge(rhs)) {
                (Some(a), Some(b)) => fold_op(*op, a, b),
                _ => None,
            };
            if acc.is_none() {
                break;
            }
            best = Some(i);
        }
        best
    }

    /// The local variable `n` names, by its symbol.
    fn var_of(&self, n: &Name) -> Option<usize> {
        let s = self.table.symbol_of(n)?;
        self.sym_vars.get(&s).copied()
    }

    /// The context `n` names, by its symbol.
    fn ctx_of(&self, n: &Name) -> Option<usize> {
        let s = self.table.symbol_of(n)?;
        self.sym_ctxs.get(&s).copied()
    }

    // ----- walking a body: names, facts, contexts, and stores ----------------

    fn declare(&mut self, var: Var<'p>) -> usize {
        let id = self.vars.len();
        if let Some(s) = self.table.symbol_of(&var.name) {
            self.sym_vars.insert(s, id);
        }
        self.vars.push(var);
        self.r.push(None);
        self.frozen.push(false);
        id
    }

    fn site(
        &mut self,
        value: &'p Expr,
        facts: &[Fact<'p>],
        dest: Dest,
        aggregate: bool,
        what: String,
    ) {
        let id = self.sites.len();
        if let Dest::Var(v) = dest {
            self.vars[v].sites.push(id);
        }
        // An array operation is stored element by element (LN-590): each
        // element is checked, as a single value is.
        let aggregate = aggregate && !self.array_op(value);
        self.sites.push(Site {
            value,
            facts: facts.to_vec(),
            ctxs: self.stack.clone(),
            dest,
            aggregate,
            what,
        });
    }

    /// The sites of an initializer of a value of `rank` sizes.
    fn init_sites(
        &mut self,
        init: &'p Init,
        rank: usize,
        coll: bool,
        facts: &[Fact<'p>],
        dest: Dest,
        what: &str,
    ) {
        match init {
            Init::Expr(e) => self.site(e, facts, dest, rank > 0 || coll, what.to_string()),
            Init::Fill { value, .. } => self.site(value, facts, dest, false, what.to_string()),
            Init::List { items, .. } => {
                for i in items {
                    match i {
                        Init::List { .. } => {
                            self.init_sites(i, rank.saturating_sub(1), false, facts, dest, what)
                        }
                        _ => self.init_sites(i, rank.saturating_sub(1), false, facts, dest, what),
                    }
                }
            }
        }
    }

    fn scan_init(&mut self, init: &'p Init, facts: &[Fact<'p>]) {
        match init {
            Init::Expr(e) | Init::Fill { value: e, .. } => self.scan(e, facts),
            Init::List { items, .. } => {
                for i in items {
                    self.scan_init(i, facts);
                }
            }
        }
    }

    /// Bind the names in `e` and note the stores inside it: arguments of
    /// calls and fields of record literals.
    fn scan(&mut self, e: &'p Expr, facts: &[Fact<'p>]) {
        self.obligation(e, facts);
        if let ExprKind::Binary { .. } = &e.kind {
            // A chain: its nodes' obligations down its left side, then its
            // operands in order, in loops (LN-758).
            let (_, nodes) = e.chain();
            for n in nodes.iter().rev().skip(1) {
                self.obligation(n, facts);
            }
            for o in e.operands() {
                self.scan(o, facts);
            }
            return;
        }
        self.scan_inside(e, facts);
    }

    /// Note that `e` is checked, with the facts that hold where it stands.
    fn obligation(&mut self, e: &'p Expr, facts: &[Fact<'p>]) {
        let checked = match &e.kind {
            ExprKind::Binary { op, .. } => matches!(
                op,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) | BinOp::Rem | BinOp::Mod
            ),
            ExprKind::Unary { op, .. } => *op == UnOp::Neg,
            ExprKind::Call { callee, .. } => {
                matches!(
                    callee.norm.as_str(),
                    "absolute_value" | "argument" | "square_root"
                )
            }
            ExprKind::Convert { .. } | ExprKind::Element { .. } => true,
            ExprKind::Index { base, .. } => !is_coll(&base.norm),
            _ => false,
        };
        if checked {
            let shared = match self.obligations.last() {
                Some((_, last))
                    if last.len() == facts.len()
                        && last.iter().zip(facts).all(|(a, b)| a.same(b)) =>
                {
                    Rc::clone(last)
                }
                _ => Rc::new(facts.to_vec()),
            };
            self.obligations.push((e, shared));
        }
    }

    fn scan_inside(&mut self, e: &'p Expr, facts: &[Fact<'p>]) {
        match &e.kind {
            ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
            // Names are bound by their symbols (`var_of`, `ctx_of`).
            ExprKind::Name(_) | ExprKind::Restarts(_) => {}
            ExprKind::Index { indices, .. } => {
                for i in indices {
                    self.scan(i, facts);
                }
            }
            ExprKind::Call { callee, args } => {
                for a in args {
                    self.scan(a, facts);
                }
                let args: Vec<&'p Expr> = args.iter().collect();
                self.call_sites(callee, &args, facts, e.span);
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                self.scan(receiver, facts);
                for a in args {
                    self.scan(a, facts);
                }
                if crate::builtins::Method::find(&method.norm).is_none() {
                    let mut all: Vec<&'p Expr> = vec![receiver];
                    all.extend(args.iter());
                    self.call_sites(method, &all, facts, e.span);
                }
            }
            ExprKind::RecordLit { ty, fields, .. } => {
                for f in fields {
                    self.scan_init(&f.init, facts);
                    let Some(sig) = self.g.field(Some(&ty.norm), &f.name.norm).cloned() else {
                        continue;
                    };
                    if sig.whole {
                        let what = format!("the field `{}` of `{}`", sig.text, ty.text);
                        self.init_sites(
                            &f.init,
                            sig.dims.len(),
                            false,
                            facts,
                            Dest::Fixed(sig.iv),
                            &what,
                        );
                    }
                }
            }
            ExprKind::Length { base, .. }
            | ExprKind::DimLength { base, .. }
            | ExprKind::Transposed { base, .. }
            | ExprKind::Unary { operand: base, .. }
            | ExprKind::Field { base, .. }
            | ExprKind::IsNull { value: base, .. }
            | ExprKind::Last { length: base }
            | ExprKind::Convert { value: base, .. }
            | ExprKind::RangeCheck { value: base, .. } => match crate::fixed::fused_product(e) {
                // A fixed-point product converted is one operation
                // (LN-1746): the product has no check of its own.
                Some((lhs, rhs)) => {
                    self.scan(lhs, facts);
                    self.scan(rhs, facts);
                }
                None => self.scan(base, facts),
            },
            ExprKind::Binary { .. } => unreachable!("`scan` reads a chain"),
            ExprKind::Element { base, indices } => {
                self.scan(base, facts);
                for i in indices {
                    self.scan(i, facts);
                }
            }
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                self.views.push((e, facts.to_vec()));
                self.scan(base, facts);
                self.scan(start, facts);
                if let Some(l) = length {
                    self.scan(l, facts);
                }
                for part in rest {
                    self.scan(&part.start, facts);
                    if let Some(l) = part.count() {
                        self.scan(l, facts);
                    }
                }
            }
            ExprKind::Holes { parts, .. } => {
                for h in HolePart::values(parts) {
                    self.scan(h, facts);
                }
            }
            ExprKind::Int(_)
            | ExprKind::Bits(_)
            | ExprKind::Bool(_)
            | ExprKind::Decimal(_)
            | ExprKind::Float { .. }
            | ExprKind::Str(_)
            | ExprKind::Stop { .. }
            | ExprKind::Null
            | ExprKind::First => {}
        }
    }

    fn call_sites(&mut self, callee: &Name, args: &[&'p Expr], facts: &[Fact<'p>], span: Span) {
        if self.g.cycles.same(&self.routine, &callee.norm)
            && self.g.measures.contains_key(&callee.norm)
        {
            self.rec_calls
                .push((callee.norm.clone(), args.to_vec(), facts.to_vec(), span));
        }
        if self
            .g
            .requires
            .get(&callee.norm)
            .is_some_and(|(_, r)| !r.is_empty())
        {
            self.contract_calls
                .push((callee.norm.clone(), args.to_vec(), facts.to_vec(), span));
        }
        // `publish(x_shared, v)` and `send(c_channel, v)` store `v` in the
        // connection: it is in the range the parameter declares.
        if matches!(callee.norm.as_str(), "publish" | "send") {
            if let (Some(ExprKind::Name(n)), Some(v)) = (args.first().map(|a| &a.kind), args.get(1))
            {
                if let Some(var) = self.var_of(n) {
                    if let VarKind::Declared(iv) = self.vars[var].kind {
                        let what = format!("the connection `{}`", n.text);
                        self.site(v, facts, Dest::Fixed(iv), false, what);
                    }
                }
            }
        }
        let Some(sig) = self.g.fns.get(&callee.norm).cloned() else {
            return;
        };
        if sig.params.iter().any(|p| p.rank > 0) {
            self.calls
                .push((callee.norm.clone(), args.to_vec(), facts.to_vec()));
        }
        if sig.params.iter().any(|p| p.whole && p.rank == 0) {
            self.rel_calls
                .push((callee.norm.clone(), args.to_vec(), facts.to_vec()));
        }
        for (p, a) in sig.params.iter().zip(args) {
            if p.whole {
                let what = format!("the parameter `{}` of `{}`", p.text, sig.text);
                self.site(a, facts, Dest::Fixed(p.iv), p.aggregate, what);
            }
        }
    }

    /// The facts a condition gives when it is true (`positive`) or false.
    fn facts_of(&self, cond: &'p Expr, positive: bool, out: &mut Vec<Fact<'p>>) {
        match &cond.kind {
            // A chain's operands in order, in a loop (LN-758).
            ExprKind::Binary { op: BinOp::And, .. } if positive => {
                for o in cond.operands() {
                    self.facts_of(o, true, out);
                }
            }
            ExprKind::Binary { op: BinOp::Or, .. } if !positive => {
                for o in cond.operands() {
                    self.facts_of(o, false, out);
                }
            }
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => self.facts_of(operand, !positive, out),
            ExprKind::Binary {
                op: BinOp::And | BinOp::Or,
                ..
            } => self.cond_fact(cond, positive, out),
            ExprKind::Binary { op, lhs, rhs } => {
                let rel =
                    Rel::of(*op).and_then(|rel| if positive { Some(rel) } else { rel.negate() });
                let Some(rel) = rel else {
                    // `!=`, or `==` denied: for the decision procedure.
                    self.cond_fact(cond, positive, out);
                    return;
                };
                let before = out.len();
                if let Some(s) = self.subject(lhs) {
                    out.push(Fact {
                        subject: s,
                        rel,
                        bound: Bound::Expr(rhs),
                        stale: false,
                    });
                }
                if let Some(s) = self.subject(rhs) {
                    out.push(Fact {
                        subject: s,
                        rel: rel.flip(),
                        bound: Bound::Expr(lhs),
                        stale: false,
                    });
                }
                // `x + k rel b` (or `x - k`, `k + x`) with `k` constant:
                // `x rel b - k`.
                for (side, other, rel) in [(lhs, rhs, rel), (rhs, lhs, rel.flip())] {
                    // A shift of the smallest 128-bit number has no negation.
                    if let Some((s, k)) = self
                        .shifted_subject(side)
                        .and_then(|(s, k)| Some((s, k.checked_neg()?)))
                    {
                        out.push(Fact {
                            subject: s,
                            rel,
                            bound: Bound::Shifted(other, k),
                            stale: false,
                        });
                    }
                }
                // Anything else linear in terms (`first + 2__count_i + 1__count_i < length`)
                // is a relation (`relations.rs`); and what isn't, a
                // condition for the decision procedure (a call, a field, a
                // product, a character).
                if out.len() == before {
                    self.cond_relations(lhs, rhs, rel, out);
                    self.cond_fact(cond, positive, out);
                }
            }
            // A flag: a name, a field, a call, an element, `is null`.
            _ => self.cond_fact(cond, positive, out),
        }
    }

    /// After `x := e`: for the decision procedure, `x` is `e` (a whole
    /// number, a character, a flag, or a choice, as long as `e` doesn't
    /// read `x`); a text given a literal has the literal's used size.
    fn def_facts(&self, v: usize, e: &'p Expr, facts: &mut Vec<Fact<'p>>) {
        let var = &self.vars[v];
        if var.coll || self.mentions(e, v) {
            return;
        }
        if var.rank == 0 {
            let unit = names::unit(&var.name.norm).unwrap_or("");
            let fits = holds_whole(&var.name.norm)
                || matches!(unit, "character" | "flag")
                || self.g.choices.contains_key(unit);
            let mut known = true;
            self.each_name(e, &mut |n: &Name| {
                if self.var_of(n).is_none() && self.g.mutable(&n.norm) {
                    known = false;
                }
            });
            if fits && known {
                facts.push(Fact {
                    subject: Subject::Var(v),
                    rel: Rel::Eq,
                    bound: Bound::Def(e),
                    stale: false,
                });
            }
        } else if let ExprKind::Str(text) = &e.kind {
            if var.rank == 1 && text.is_ascii() {
                let n = text.trim_end_matches(' ').len() as i128;
                let size = relations::Lin::term(relations::Term::Size(v));
                let why = format!("`{}.used()` is {n}", var.name.text);
                self.add_relations(
                    vec![
                        relations::Relation {
                            lin: size.plus(&relations::Lin::konst(-n), 1),
                            why: why.clone(),
                        },
                        relations::Relation {
                            lin: size.scaled(-1).plus(&relations::Lin::konst(n), 1),
                            why,
                        },
                    ],
                    facts,
                );
            }
        }
    }

    /// The condition `cond` (or its denial) as written, for the decision
    /// procedure (`solve.rs`), when every name it reads is a local or a
    /// constant: it ends when any of those locals is stored.
    fn cond_fact(&self, cond: &'p Expr, positive: bool, out: &mut Vec<Fact<'p>>) {
        let mut vars = Vec::new();
        let mut known = true;
        self.each_name(cond, &mut |n: &Name| match self.var_of(n) {
            Some(v) => vars.push(v),
            None if self.g.mutable(&n.norm) => known = false,
            None => {}
        });
        if !known {
            return;
        }
        vars.sort_unstable();
        vars.dedup();
        out.push(Fact {
            subject: Subject::Rel,
            rel: Rel::Le,
            bound: Bound::Cond(cond, positive, vars.into()),
            stale: false,
        });
    }

    /// The element store `target := value` into local array `v`, as a fact
    /// for the decision procedure (LN-861), when every name the position
    /// and the value read is a local or a constant and neither reads the
    /// array itself (whose value the store changes): it ends when any of
    /// them is stored, or the array other than by an element store whose
    /// fact this one becomes the next link of. `before`, the store into the
    /// array before this one while its fact held, stays in the chain (up
    /// to 8 links, a count, R110), its variables with it (LN-2272).
    fn store_fact(
        &self,
        v: usize,
        target: &'p Expr,
        value: &'p Expr,
        before: Option<Fact<'p>>,
        out: &mut Vec<Fact<'p>>,
    ) {
        let ExprKind::Index { indices, .. } = &target.kind else {
            return;
        };
        let mut vars = vec![v];
        let mut known = true;
        let mut read = |n: &Name| match self.var_of(n) {
            Some(w) if w == v => known = false,
            Some(w) => vars.push(w),
            None if self.g.mutable(&n.norm) => known = false,
            None => {}
        };
        for i in indices {
            self.each_name(i, &mut read);
        }
        self.each_name(value, &mut read);
        if !known {
            return;
        }
        let mut chain = before;
        let mut links = 0;
        let mut link = chain.as_ref();
        while let Some(Fact {
            bound: Bound::Store(_, _, old, next),
            ..
        }) = link
        {
            links += 1;
            vars.extend(old.iter().copied());
            link = next.as_deref();
        }
        if links >= 8 {
            chain = None;
        }
        vars.sort_unstable();
        vars.dedup();
        out.push(Fact {
            subject: Subject::Rel,
            rel: Rel::Le,
            bound: Bound::Store(target, value, vars.into(), chain.map(Rc::new)),
            stale: false,
        });
    }

    /// `x + k`, `k + x`, or `x - k`, with `x` a subject and `k` constant:
    /// `(x, k)` (`-k` for `-`).
    /// Also nested: `x + 2 + 1` is `(x, 3)`.
    fn shifted_subject(&self, e: &Expr) -> Option<(Subject, i128)> {
        let ExprKind::Binary { op, lhs, rhs } = &e.kind else {
            return None;
        };
        let inner = |x: &Expr| {
            self.subject(x)
                .map(|s| (s, 0))
                .or_else(|| self.shifted_subject(x))
        };
        match op {
            // A shift beyond 128 bits is no shift the facts use.
            BinOp::Add => match self.fold(rhs) {
                Some(k) => inner(lhs).and_then(|(s, j)| Some((s, j.checked_add(k)?))),
                None => {
                    let k = self.fold(lhs)?;
                    inner(rhs).and_then(|(s, j)| Some((s, j.checked_add(k)?)))
                }
            },
            BinOp::Sub => {
                let k = self.fold(rhs)?;
                inner(lhs).and_then(|(s, j)| Some((s, j.checked_sub(k)?)))
            }
            _ => None,
        }
    }

    /// A value a fact can be about: a local whole number (or parameter),
    /// or a context's `restarts()`.
    fn subject(&self, e: &Expr) -> Option<Subject> {
        match &e.kind {
            ExprKind::Name(n) => {
                let v = self.var_of(n)?;
                let var = &self.vars[v];
                (var.rank == 0 && !var.coll && !matches!(var.kind, VarKind::Plain))
                    .then_some(Subject::Var(v))
            }
            ExprKind::Restarts(n) => self.ctx_of(n).map(Subject::Restarts),
            ExprKind::Index { .. } => self.elem_subject(e),
            _ => None,
        }
    }

    /// `a[i]...` with every index, of a local array of whole numbers.
    fn elem_subject(&self, e: &Expr) -> Option<Subject> {
        let ExprKind::Index { base, indices } = &e.kind else {
            return None;
        };
        let a = self.var_of(base)?;
        let var = &self.vars[a];
        if var.coll || var.rank != indices.len() || matches!(var.kind, VarKind::Plain) {
            return None;
        }
        let text: Vec<String> = indices.iter().map(show).collect();
        let mut vars = Vec::new();
        for i in indices {
            self.each_name(i, &mut |n| {
                if let Some(v) = self.var_of(n) {
                    vars.push(v);
                }
            });
            // A context's pass number changes with every restart, which
            // leaves the block the fact belongs to.
        }
        Some(Subject::Elem(a, text.join("][").into(), vars.into()))
    }

    /// Add facts, and for each bound on a variable, the counter facts it
    /// gives the contexts around (checked when evaluated).
    fn add_facts(&self, new: Vec<Fact<'p>>, facts: &mut Vec<Fact<'p>>) {
        for f in new {
            let bound = match &f.bound {
                Bound::Expr(b) => Some((*b, 0)),
                Bound::Shifted(b, k) => Some((*b, *k)),
                _ => None,
            };
            if let (Subject::Var(v), Some((b, shift))) = (f.subject.clone(), bound) {
                if !self.vars[v].is_param && f.rel != Rel::Eq {
                    for &c in &self.stack {
                        if !self.vars[v].outer.contains(&c) {
                            facts.push(Fact {
                                subject: Subject::Restarts(c),
                                rel: Rel::Le,
                                bound: Bound::Induction {
                                    ctx: c,
                                    var: v,
                                    rel: f.rel,
                                    bound: b,
                                    shift,
                                },
                                stale: false,
                            });
                        }
                    }
                }
            }
            facts.push(f);
        }
    }

    fn kill(&self, v: usize, facts: &mut Vec<Fact<'p>>) {
        self.forget(&|w| w == v, facts);
    }

    /// After a store into each variable `stored` says: the facts about it
    /// end, the relations that read it end, and a fact whose bound reads
    /// it is stale (it still bounds an interval, not a relation).
    fn forget(&self, stored: &dyn Fn(usize) -> bool, facts: &mut Vec<Fact<'p>>) {
        facts.retain(|f| !match &f.subject {
            Subject::Var(w) => stored(*w),
            Subject::Restarts(_) => false,
            Subject::Elem(a, _, vars) => stored(*a) || vars.iter().any(|&w| stored(w)),
            Subject::Rel => match &f.bound {
                Bound::Lin(r) | Bound::Moved(r) => r.lin.terms.iter().any(|(t, _)| t.reads(stored)),
                Bound::Cond(_, _, vars)
                | Bound::OneOf(_, _, vars)
                | Bound::Store(_, _, vars, _) => vars.iter().any(|&w| stored(w)),
                _ => false,
            },
        });
        for f in facts.iter_mut() {
            if f.stale {
                continue;
            }
            let b = match &f.bound {
                Bound::Expr(b) | Bound::Shifted(b, _) | Bound::Def(b) => *b,
                _ => continue,
            };
            let mut read = false;
            self.each_name(b, &mut |n| {
                if self.var_of(n).is_some_and(stored) {
                    read = true;
                }
            });
            f.stale = read;
        }
    }

    fn function(&mut self, f: &'p Function) {
        self.fnorm = f.name.norm.clone();
        let mut body = f.body.clone();
        let mut assigned = Assigned::default();
        crate::walk::walk_block(&mut assigned, &mut body);
        self.changed_texts = assigned
            .0
            .into_iter()
            .filter(|n| self.is_text_name(n))
            .collect();
        for (k, p) in f.params.iter().enumerate() {
            let whole = holds_whole(&p.name.norm);
            let iv = self.g.fns.get(&f.name.norm).and_then(|s| {
                s.params
                    .iter()
                    .find(|q| q.text.eq_ignore_ascii_case(&p.name.text))
                    .and_then(|q| q.iv)
            });
            let var = Var {
                name: p.name.clone(),
                kind: if whole {
                    VarKind::Declared(iv)
                } else {
                    VarKind::Plain
                },
                is_const: false,
                is_param: true,
                rank: p.dims.len(),
                coll: is_coll(&p.name.norm),
                dims: vec![None; p.dims.len()],
                lens: self
                    .g
                    .param_lens
                    .get(&f.name.norm)
                    .and_then(|ps| ps.get(k))
                    .filter(|l| l.len() == p.dims.len())
                    .map(|l| l.iter().map(|iv| Len::Iv(*iv)).collect())
                    .unwrap_or_else(|| vec![Len::Iv(Iv::new(0, INF)); p.dims.len()]),
                outer: Vec::new(),
                sites: Vec::new(),
                bits: self.held_bits(&p.name),
            };
            self.declare(var);
        }
        if let Some(sig) = self.g.fns.get(&f.name.norm) {
            self.result = Some((
                sig.result_whole,
                sig.result,
                sig.aggregate,
                format!("the result of `{}`", sig.text),
            ));
        }
        let mut facts = Vec::new();
        if let Some(rels) = self.g.param_rels.get(&f.name.norm) {
            let term = |p: PTerm| match p {
                PTerm::Param(k) => relations::Term::Var(k),
                PTerm::Len(k) => relations::Term::Len(k),
                PTerm::Arguments => relations::Term::Len(ARGUMENTS),
            };
            let name = |p: PTerm| match p {
                PTerm::Param(k) | PTerm::Len(k) => {
                    let n = &f.params[k].name.text;
                    if matches!(p, PTerm::Len(_))
                        && text_named(&f.params[k].name.norm, &self.g.text_sizes)
                    {
                        // Text's length is its characters in use (LN-195).
                        format!("{n}.used()")
                    } else if matches!(p, PTerm::Len(_)) {
                        format!("{n}.capacity()")
                    } else {
                        n.clone()
                    }
                }
                PTerm::Arguments => "argument_count()".into(),
            };
            let mut out = Vec::new();
            for &(x, y, c) in rels {
                let lin = relations::Lin::term(term(x))
                    .plus(&relations::Lin::term(term(y)), -1)
                    .plus(&relations::Lin::konst(-c), 1);
                let off = match c {
                    0 => String::new(),
                    c if c > 0 => format!(" + {c}"),
                    c => format!(" - {}", -c),
                };
                out.push(relations::Relation {
                    lin,
                    why: format!("`{} <= {}{off}` at every call", name(x), name(y)),
                });
            }
            self.add_relations(out, &mut facts);
        }
        for c in &f.requires {
            self.scan(c, &facts);
            let mut new = Vec::new();
            self.facts_of(c, true, &mut new);
            self.add_facts(new, &mut facts);
        }
        self.ensures = (
            f.ensures.iter().collect(),
            f.result.as_ref().map(|r| r.norm.clone()),
        );
        self.routine = f.name.norm.clone();
        if !f.decreases.is_empty() && self.g.measures.contains_key(&f.name.norm) {
            self.entry_measure = Some((&f.decreases, facts.clone()));
        }
        self.block(&f.body, &mut facts);
        self.solve_congruences();
    }

    fn block(&mut self, b: &'p Block, facts: &mut Vec<Fact<'p>>) {
        for s in &b.stmts {
            self.stmt(s, facts);
            // A declaration's predicates, to prove at its stores.
            if let StmtKind::Decl(d) = &s.kind {
                let v = self
                    .table
                    .symbol_of(&d.name)
                    .and_then(|sym| self.sym_vars.get(&sym).copied());
                if let Some(v) = v {
                    for p in b.predicates_of(d) {
                        self.predicates.push((v, p));
                    }
                }
            }
        }
    }

    fn decl(&mut self, d: &'p Decl, facts: &mut Vec<Fact<'p>>, module_level: bool) {
        for dim in &d.dims {
            self.scan(dim, facts);
        }
        if let Some(init) = &d.init {
            self.scan_init(init, facts);
        }
        let whole = holds_whole(&d.name.norm);
        let mut dims: Vec<Option<i128>> = d.dims.iter().map(|x| self.fold(x)).collect();
        // Text's length is the characters in use, which every store
        // changes (LN-195): its size is its capacity, not its length.
        let text_cap = if self.is_text_name(&d.name.norm) {
            let cap = dims.first().copied().flatten();
            dims = vec![None; dims.len()];
            Some(cap)
        } else {
            None
        };
        let coll = is_coll(&d.name.norm);
        let what = format!("`{}`", d.name.text);
        if module_level {
            if let (true, false, Some(init)) = (whole, d.is_const, &d.init) {
                let iv = self.g.vars.get(&d.name.norm).and_then(|g| g.iv);
                self.init_sites(init, d.dims.len(), coll, facts, Dest::Fixed(iv), &what);
            }
            return;
        }
        let kind = if !whole {
            VarKind::Plain
        } else if d.is_const {
            VarKind::Calc
        } else {
            match &d.range {
                Some(RangeSpec::Calculated { .. }) => VarKind::Calc,
                Some(RangeSpec::Bounds { low, high, .. }) => {
                    VarKind::Declared(self.bounds(low, high))
                }
                None => VarKind::Declared(None),
            }
        };
        // A size known only when the program runs is fixed when the
        // array is made.
        // A constant holding a view (LN-1103) has the view's lengths.
        let held = match (&d.init, d.holds_view) {
            (Some(Init::Expr(e)), true) => Some(e),
            _ => None,
        };
        let lens = match text_cap {
            Some(cap) => vec![Len::Iv(Iv::new(0, cap.map_or(INF, Big::from))); dims.len()],
            None => d
                .dims
                .iter()
                .zip(&dims)
                .enumerate()
                .map(|(k, (x, n))| match (n, held) {
                    (Some(n), _) => Len::Iv(Iv::point(*n)),
                    (None, Some(e)) => Len::DimOf(e, k, facts.clone()),
                    (None, None) => Len::Of(x, facts.clone()),
                })
                .collect(),
        };
        let var = Var {
            name: d.name.clone(),
            kind,
            is_const: d.is_const,
            is_param: false,
            rank: d.dims.len(),
            coll,
            dims,
            lens,
            outer: self.stack.clone(),
            sites: Vec::new(),
            bits: self.held_bits(&d.name),
        };
        // The initializer is read before the name exists.
        let id = self.vars.len();
        self.vars.push(var);
        self.r.push(None);
        self.frozen.push(false);
        // A variable declared with no value (R112) gets its values from
        // its assignments alone.
        if let (true, Some(init)) = (whole, &d.init) {
            self.init_sites(init, d.dims.len(), coll, facts, Dest::Var(id), &what);
        }
        let sym = self.table.symbol_of(&d.name);
        if let Some(s) = sym {
            self.sym_vars.insert(s, id);
        }
        if let (true, Some(Init::Expr(e))) = (whole, &d.init) {
            self.value_facts(id, e, facts);
        }
        if let Some(Init::Expr(e)) = &d.init {
            self.def_facts(id, e, facts);
        }
        if d.is_const && d.dims.is_empty() {
            if let (Some(Init::Expr(e)), Some(s)) = (&d.init, sym) {
                if let Some(v) = self.fold_huge(e) {
                    self.consts.insert(s, v);
                }
            }
        }
    }

    /// A declared range's bounds: within the widest (LN-1403, LN-1940).
    fn bounds(&self, low: &Expr, high: &Expr) -> Option<Iv> {
        let (l, h) = (self.fold_huge(low)?, self.fold_huge(high)?);
        (l <= h).then(|| Iv::new(big(l), big(h)))
    }

    /// The local variable a place stores into, if any: the root of
    /// `x`, `x[i]`, `x.f`, `x.f[i]`.
    fn root(&self, e: &Expr) -> Option<usize> {
        match &e.kind {
            ExprKind::Name(n) => self.var_of(n),
            ExprKind::Index { base, .. } => self.var_of(base),
            ExprKind::Field { base, .. }
            | ExprKind::Element { base, .. }
            | ExprKind::View { base, .. } => self.root(base),
            _ => None,
        }
    }

    /// The local variables assigned anywhere in `stmts` (declared outside).
    fn stored_in(&self, stmts: &[Stmt], out: &mut HashSet<usize>) {
        for s in stmts {
            match &s.kind {
                StmtKind::Assign { target, .. } | StmtKind::AssignList { target, .. } => {
                    if let Some(v) = self.root(target) {
                        out.insert(v);
                    }
                }
                StmtKind::Context { arms, default, .. } => {
                    for a in arms {
                        self.stored_in(&a.body.stmts, out);
                    }
                    if let Some(d) = default {
                        self.stored_in(&d.stmts, out);
                    }
                }
                StmtKind::On { branches, .. } => {
                    for b in branches {
                        self.stored_in(&b.body.stmts, out);
                    }
                }
                _ => {}
            }
        }
    }

    fn restarts_in(stmts: &[Stmt], name: &str) -> bool {
        stmts.iter().any(|s| match &s.kind {
            StmtKind::Restart { target, .. } => target.norm == name,
            StmtKind::Context { arms, default, .. } => {
                arms.iter().any(|a| Self::restarts_in(&a.body.stmts, name))
                    || default
                        .as_ref()
                        .is_some_and(|d| Self::restarts_in(&d.stmts, name))
            }
            StmtKind::On { branches, .. } => branches
                .iter()
                .any(|b| Self::restarts_in(&b.body.stmts, name)),
            _ => false,
        })
    }

    fn stmt(&mut self, s: &'p Stmt, facts: &mut Vec<Fact<'p>>) {
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d, facts, false),
            StmtKind::Assign { target, value } => {
                self.scan(target, facts);
                self.scan(value, facts);
                self.assign(target, value, facts);
                if let Some(v) = self.root(target) {
                    let moved = if matches!(target.kind, ExprKind::Name(_)) {
                        self.moved_relations(v, value, facts)
                    } else {
                        Vec::new()
                    };
                    // The store into the array before this one, while its
                    // fact holds: the chain the new one extends.
                    let before = facts
                        .iter()
                        .find(
                            |f| matches!(&f.bound, Bound::Store(t, ..) if self.root(t) == Some(v)),
                        )
                        .cloned();
                    self.kill(v, facts);
                    if matches!(target.kind, ExprKind::Name(_)) {
                        self.value_facts(v, value, facts);
                        self.def_facts(v, value, facts);
                    }
                    if matches!(target.kind, ExprKind::Index { .. }) {
                        self.store_fact(v, target, value, before, facts);
                    }
                    facts.extend(moved);
                }
            }
            StmtKind::AssignList { target, init } => {
                // R113: each item, or the fill value, is stored into the
                // place, as a declaration's are.
                self.scan(target, facts);
                self.scan_init(init, facts);
                if let Some((dest, rank, what)) = self.list_dest(target) {
                    self.init_sites(init, rank, false, facts, dest, &what);
                }
                if let Some(v) = self.root(target) {
                    self.kill(v, facts);
                }
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => self.scan(e, facts),
            StmtKind::Return { value, cond } => {
                let mut at = facts.clone();
                if let Some(c) = cond {
                    self.scan(c, facts);
                    self.conds.push((c, facts.clone()));
                    let mut new = Vec::new();
                    self.facts_of(c, true, &mut new);
                    self.add_facts(new, &mut at);
                }
                if let Some(v) = value {
                    self.scan(v, &at);
                    if !self.ensures.0.is_empty() {
                        self.returns.push((v, at.clone()));
                    }
                    if let Some((true, iv, _, what)) = self.result.clone() {
                        let aggregate = self.is_aggregate(v);
                        self.site(v, &at, Dest::Fixed(iv), aggregate, what);
                    }
                }
                if let Some(c) = cond {
                    let mut new = Vec::new();
                    self.facts_of(c, false, &mut new);
                    self.add_facts(new, facts);
                }
            }
            StmtKind::Leave { cond, .. } => {
                if let Some(c) = cond {
                    self.scan(c, facts);
                    self.conds.push((c, facts.clone()));
                    let mut new = Vec::new();
                    self.facts_of(c, false, &mut new);
                    self.add_facts(new, facts);
                }
            }
            StmtKind::Restart { target, cond } => {
                let mut at = facts.clone();
                if let Some(c) = cond {
                    self.scan(c, facts);
                    self.conds.push((c, facts.clone()));
                    let mut new = Vec::new();
                    self.facts_of(c, true, &mut new);
                    self.add_facts(new, &mut at);
                }
                if let Some(&c) = self
                    .stack
                    .iter()
                    .rev()
                    .find(|&&c| self.ctxs[c].name.norm == target.norm)
                {
                    self.ctxs[c].restarts.push(at);
                }
                if let Some(c) = cond {
                    let mut new = Vec::new();
                    self.facts_of(c, false, &mut new);
                    self.add_facts(new, facts);
                }
            }
            StmtKind::Context {
                name,
                each,
                arms,
                default,
                ..
            } => {
                let mut blocks: Vec<&'p Block> = arms.iter().map(|a| &a.body).collect();
                blocks.extend(default.iter());
                self.context(
                    name,
                    each.as_ref(),
                    arms,
                    default.as_ref(),
                    blocks,
                    None,
                    facts,
                );
            }
            StmtKind::On {
                name,
                value,
                branches,
                ..
            } => {
                self.scan(value, facts);
                let blocks: Vec<&'p Block> = branches.iter().map(|b| &b.body).collect();
                self.context(
                    name,
                    None,
                    &[],
                    None,
                    blocks,
                    Some((value, branches)),
                    facts,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn context(
        &mut self,
        name: &'p Name,
        each: Option<&'p ForEach>,
        arms: &'p [Branch],
        default: Option<&'p Block>,
        blocks: Vec<&'p Block>,
        branches: Option<(&'p Expr, &'p [OnBranch])>,
        facts: &mut Vec<Fact<'p>>,
    ) {
        let mut stored = HashSet::new();
        // Stored on a path that reaches the end of the context: not in a
        // block that always leaves it for an outer context (or returns).
        let mut stored_after = HashSet::new();
        let mut restarting = false;
        for b in &blocks {
            self.stored_in(&b.stmts, &mut stored);
            if !Self::escapes(&b.stmts, &name.norm) {
                self.stored_in(&b.stmts, &mut stored_after);
            }
            restarting |= Self::restarts_in(&b.stmts, &name.norm);
        }
        let mut entry = facts.clone();
        if restarting || each.is_some() {
            self.forget(&|v| stored.contains(&v), &mut entry);
        }
        if let Some(fe) = each {
            self.scan(&fe.array, &entry);
        }
        let each_len = each.and_then(|fe| {
            if self.mentions_any_of(&fe.array, &stored) {
                return None;
            }
            let (lin, rest) = self.len_lin(&fe.array, &entry)?;
            rest.lo
                .to_i128()
                .map(|lo| lin.plus(&relations::Lin::konst(lo), 1))
        });
        let id = self.ctxs.len();
        if let Some(s) = self.table.symbol_of(name) {
            self.sym_ctxs.insert(s, id);
        }
        self.ctxs.push(Ctx {
            name: name.clone(),
            each: each.map(|fe| (&fe.array, entry.clone())),
            restarts: Vec::new(),
            blocks: blocks.clone(),
            each_len,
            start: None,
            first: None,
        });
        self.stack.push(id);
        if let Some(fe) = each {
            // The item: a read-only copy of each element.
            let whole = holds_whole(&fe.item.norm);
            let dims = self.item_dims(&fe.array);
            let lens = (1..=dims.len())
                .map(|k| Len::DimOf(&fe.array, k, entry.clone()))
                .collect();
            let var = Var {
                name: fe.item.clone(),
                kind: if whole {
                    VarKind::Item(&fe.array, entry.clone())
                } else {
                    VarKind::Plain
                },
                is_const: true,
                is_param: false,
                rank: dims.len(),
                coll: false,
                dims,
                lens,
                outer: self.stack.clone(),
                sites: Vec::new(),
                bits: self.held_bits(&fe.item),
            };
            self.declare(var);
            if let Some(b) = default {
                let mut f = entry.clone();
                self.assume_invariants(b, &mut f);
                self.block(b, &mut f);
            }
        } else if let Some((value, branches)) = branches {
            for b in branches {
                let mut f = entry.clone();
                // The value is one of the branch's members, for the
                // decision procedure.
                let members: Vec<String> = b
                    .labels
                    .iter()
                    .filter_map(|l| match l {
                        OnLabel::Member(m) => Some(m.norm.clone()),
                        _ => None,
                    })
                    .collect();
                if !members.is_empty() && members.len() == b.labels.len() {
                    let mut vars = Vec::new();
                    let mut known = true;
                    self.each_name(value, &mut |n: &Name| match self.var_of(n) {
                        Some(v) => vars.push(v),
                        None if self.g.mutable(&n.norm) => known = false,
                        None => {}
                    });
                    if known {
                        f.push(Fact {
                            subject: Subject::Rel,
                            rel: Rel::Le,
                            bound: Bound::OneOf(value, members.into(), vars.into()),
                            stale: false,
                        });
                    }
                }
                self.block(&b.body, &mut f);
            }
        } else {
            let mut negated: Vec<Fact<'p>> = Vec::new();
            for arm in arms {
                let mut at = entry.clone();
                at.extend(negated.iter().cloned());
                self.scan(&arm.cond, &at);
                self.conds.push((&arm.cond, at.clone()));
                let mut new = Vec::new();
                self.facts_of(&arm.cond, true, &mut new);
                let mut inside = at.clone();
                if arms.len() == 1 && default.is_none() {
                    let mut first = facts.clone();
                    self.add_facts(new.clone(), &mut first);
                    self.ctxs[id].first = Some((first, Some(&arm.cond)));
                }
                self.add_facts(new, &mut inside);
                self.assume_invariants(&arm.body, &mut inside);
                if arms.len() == 1 && default.is_none() {
                    self.ctxs[id].start = Some(inside.clone());
                }
                self.block(&arm.body, &mut inside);
                let mut not = Vec::new();
                self.facts_of(&arm.cond, false, &mut not);
                let mut with = Vec::new();
                self.add_facts(not, &mut with);
                negated.extend(with);
            }
            if let Some(d) = default {
                let mut at = entry.clone();
                at.extend(negated.iter().cloned());
                if arms.is_empty() {
                    self.ctxs[id].first = Some((facts.clone(), None));
                }
                self.assume_invariants(d, &mut at);
                if arms.is_empty() {
                    self.ctxs[id].start = Some(at.clone());
                }
                self.block(d, &mut at);
            }
        }
        self.stack.pop();
        self.forget(&|v| stored_after.contains(&v), facts);
        // The context ends only when no arm is taken (every arm restarts
        // it, leaves for an outer one, or returns): the last time its
        // conditions were tested, each was false, and nothing has been
        // stored since. This is the exit condition after a `while` loop.
        if each.is_none()
            && branches.is_none()
            && default.is_none()
            && !arms.is_empty()
            && arms
                .iter()
                .all(|a| !Self::falls_out(&a.body.stmts, &name.norm))
        {
            for arm in arms {
                let mut not = Vec::new();
                self.facts_of(&arm.cond, false, &mut not);
                self.add_facts(not, facts);
            }
        }
    }

    /// Does every path through `stmts` leave context `ctx` for an outer
    /// one, or return: its last statement is an unconditional `restart` or
    /// `leave` of another context, or `return`, and nothing in it restarts
    /// or leaves `ctx`?
    fn escapes(stmts: &[Stmt], ctx: &str) -> bool {
        let ends = match stmts.last().map(|s| &s.kind) {
            Some(StmtKind::Restart { target, cond: None })
            | Some(StmtKind::Leave { target, cond: None }) => target.norm != ctx,
            Some(StmtKind::Return { cond: None, .. }) => true,
            _ => false,
        };
        ends && !Self::names_ctx(stmts, ctx)
    }

    /// Can a block of context `ctx` reach the context's end: its last
    /// statement isn't an unconditional `restart ctx`, or an exit for an
    /// outer context, or a `return`, or something in it leaves `ctx`?
    fn falls_out(stmts: &[Stmt], ctx: &str) -> bool {
        if Self::escapes(stmts, ctx) {
            return false;
        }
        let restarts = matches!(
            stmts.last().map(|s| &s.kind),
            Some(StmtKind::Restart { target, cond: None }) if target.norm == ctx
        );
        !restarts || Self::leaves(stmts, ctx)
    }

    /// Does anything in `stmts` leave context `ctx`?
    fn leaves(stmts: &[Stmt], ctx: &str) -> bool {
        stmts.iter().any(|s| match &s.kind {
            StmtKind::Leave { target, .. } => target.norm == ctx,
            StmtKind::Context { arms, default, .. } => {
                arms.iter().any(|a| Self::leaves(&a.body.stmts, ctx))
                    || default
                        .as_ref()
                        .is_some_and(|d| Self::leaves(&d.stmts, ctx))
            }
            StmtKind::On { branches, .. } => {
                branches.iter().any(|b| Self::leaves(&b.body.stmts, ctx))
            }
            _ => false,
        })
    }

    /// A loop's written `-- invariant` lines hold where its block starts:
    /// a development build checks them there (L1023), and a proven build
    /// proves them or is refused (L0917).
    fn assume_invariants(&self, b: &'p Block, facts: &mut Vec<Fact<'p>>) {
        for p in b.loop_proofs() {
            if p.kind == ProofKind::Invariant {
                let mut new = Vec::new();
                self.facts_of(&p.expr, true, &mut new);
                self.add_facts(new, facts);
            }
        }
    }

    /// Does anything in `stmts` restart or leave context `ctx`?
    fn names_ctx(stmts: &[Stmt], ctx: &str) -> bool {
        stmts.iter().any(|s| match &s.kind {
            StmtKind::Restart { target, .. } | StmtKind::Leave { target, .. } => target.norm == ctx,
            StmtKind::Context { arms, default, .. } => {
                arms.iter().any(|a| Self::names_ctx(&a.body.stmts, ctx))
                    || default
                        .as_ref()
                        .is_some_and(|d| Self::names_ctx(&d.stmts, ctx))
            }
            StmtKind::On { branches, .. } => {
                branches.iter().any(|b| Self::names_ctx(&b.body.stmts, ctx))
            }
            _ => false,
        })
    }

    /// The sizes of a for-each item: its array's after the first.
    fn item_dims(&self, array: &Expr) -> Vec<Option<i128>> {
        let dims = self.dims_of(array);
        dims.into_iter().skip(1).collect()
    }

    /// The sizes of an array expression, as far as declarations tell.
    fn dims_of(&self, e: &Expr) -> Vec<Option<i128>> {
        let dims = self.declared_dims(e);
        if !dims.is_empty() {
            return dims;
        }
        // Text (a named text type's too) has a length known only when the
        // program runs: its characters in use (LN-195).
        let norm = match &e.kind {
            ExprKind::Name(n) => &n.norm,
            ExprKind::Field { field, .. } => &field.norm,
            _ => return dims,
        };
        match record_unit(norm).and_then(|u| self.g.text_sizes.get(&u).copied()) {
            Some(_) => vec![None],
            None => dims,
        }
    }

    /// Whether a value named `norm` holds text (LN-195): `__text`, or a
    /// named text type, nullable or not.
    fn is_text_name(&self, norm: &str) -> bool {
        text_named(norm, &self.g.text_sizes)
    }

    /// Whether `norm` is text whose length may change here: assigned in
    /// this routine after its declaration, or module-level (LN-195).
    pub(super) fn text_changes(&self, norm: &str) -> bool {
        self.is_text_name(norm)
            && (self.changed_texts.contains(norm)
                || (self.g.vars.contains_key(norm)
                    && !self.vars.iter().any(|v| v.name.norm == norm)))
    }

    fn declared_dims(&self, e: &Expr) -> Vec<Option<i128>> {
        match &e.kind {
            ExprKind::Name(n) => match self.var_of(n) {
                Some(v) => self.vars[v].dims.clone(),
                None => self
                    .g
                    .vars
                    .get(&n.norm)
                    .map_or(Vec::new(), |g| g.dims.clone()),
            },
            ExprKind::Index { base, indices } => {
                let dims = match self.var_of(base) {
                    Some(v) => self.vars[v].dims.clone(),
                    None => self
                        .g
                        .vars
                        .get(&base.norm)
                        .map_or(Vec::new(), |g| g.dims.clone()),
                };
                dims.into_iter().skip(indices.len()).collect()
            }
            ExprKind::Field { base, field } => self
                .g
                .field(self.record_of(base).as_deref(), &field.norm)
                .map_or(Vec::new(), |f| f.dims.clone()),
            ExprKind::Element { base, indices } => {
                self.dims_of(base).into_iter().skip(indices.len()).collect()
            }
            ExprKind::Str(s) => vec![Some(s.len() as i128)],
            ExprKind::Holes { cap, .. } => vec![cap.map(|c| c as i128)],
            ExprKind::View { .. } => vec![None],
            _ => vec![None],
        }
    }

    /// The record type of a record-valued expression, from names.
    fn record_of(&self, e: &Expr) -> Option<String> {
        match &e.kind {
            ExprKind::Name(n) => record_unit(&n.norm),
            ExprKind::Index { base, .. } => {
                let unit = names::unit(&base.norm)?;
                match names::collection(unit) {
                    Some((CollKind::Map, inner)) => {
                        let (_, v) = names::map_parts(inner)?;
                        Some(names::nullable_base(v).unwrap_or_else(|| v.to_string()))
                    }
                    Some((_, inner)) => Some(inner.to_string()),
                    None => record_unit(&base.norm),
                }
            }
            ExprKind::Field { field, .. } => record_unit(&field.norm),
            ExprKind::Element { base, .. } => self.record_of(base),
            ExprKind::Call { callee, .. } => record_unit(&callee.norm),
            ExprKind::MethodCall {
                receiver, method, ..
            } => match crate::builtins::Method::find(&method.norm) {
                Some(_) => self
                    .record_of(receiver)
                    .map(|u| match names::collection(&u) {
                        Some((CollKind::Map, inner)) => {
                            names::map_parts(inner).map_or(u.clone(), |(_, v)| v.to_string())
                        }
                        Some((_, inner)) => inner.to_string(),
                        None => u,
                    }),
                None => record_unit(&method.norm),
            },
            ExprKind::RecordLit { ty, .. } => Some(ty.norm.clone()),
            _ => None,
        }
    }

    fn is_aggregate(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Name(n) => match self.var_of(n) {
                Some(v) => self.vars[v].rank > 0 || self.vars[v].coll,
                None => self
                    .g
                    .vars
                    .get(&n.norm)
                    .is_some_and(|g| !g.dims.is_empty() || g.coll),
            },
            ExprKind::Index { base, indices } => {
                if is_coll(&base.norm) {
                    return false;
                }
                !self.dims_of(e).is_empty() && {
                    let _ = indices;
                    true
                }
            }
            ExprKind::Field { .. } | ExprKind::Element { .. } => !self.dims_of(e).is_empty(),
            ExprKind::View { .. } => true,
            ExprKind::Call { callee, .. } => {
                self.g.fns.get(&callee.norm).is_some_and(|f| f.aggregate)
            }
            ExprKind::MethodCall { method, .. } => {
                match crate::builtins::Method::find(&method.norm) {
                    Some(m) => m.gives_collection(),
                    None => self.g.fns.get(&method.norm).is_some_and(|f| f.aggregate),
                }
            }
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.is_aggregate(value)
            }
            _ => false,
        }
    }

    /// The stores of an assignment.
    /// Where `grid := { all := 0 };` (R113) stores its items: the range of
    /// the place's whole numbers, the place's rank, and its description.
    /// `None` if it holds none.
    fn list_dest(&self, target: &Expr) -> Option<(Dest, usize, String)> {
        // A view's place (R84) holds its array's elements, one dimension
        // fewer for each index after its first range.
        if let ExprKind::View { base, rest, .. } = &target.kind {
            let (dest, rank, what) = self.list_dest(base)?;
            let dropped = rest.iter().filter(|p| !p.is_range()).count();
            return Some((dest, rank.saturating_sub(dropped), what));
        }
        let (n, indices) = match &target.kind {
            ExprKind::Name(n) => (n, 0),
            ExprKind::Index { base, indices } => (base, indices.len()),
            ExprKind::Field { base, field } => {
                let sig = self.g.field(self.record_of(base).as_deref(), &field.norm)?;
                let what = format!("the field `{}`", sig.text);
                return sig
                    .whole
                    .then_some((Dest::Fixed(sig.iv), sig.dims.len(), what));
            }
            ExprKind::Element { base, indices } => {
                let ExprKind::Field { base: rb, field } = &base.kind else {
                    return None;
                };
                let sig = self.g.field(self.record_of(rb).as_deref(), &field.norm)?;
                let what = format!("the field `{}`", sig.text);
                let rank = sig.dims.len().saturating_sub(indices.len());
                return sig.whole.then_some((Dest::Fixed(sig.iv), rank, what));
            }
            _ => return None,
        };
        let what = format!("`{}`", n.text);
        match self.var_of(n) {
            Some(v) => {
                let var = &self.vars[v];
                let whole = !matches!(var.kind, VarKind::Plain) && !var.coll;
                let rank = var.rank.saturating_sub(indices);
                whole.then_some((Dest::Var(v), rank, what))
            }
            None => {
                let g = self.g.vars.get(&n.norm)?;
                let rank = g.dims.len().saturating_sub(indices);
                (g.whole && !g.coll).then_some((Dest::Fixed(g.iv), rank, what))
            }
        }
    }

    fn assign(&mut self, target: &'p Expr, value: &'p Expr, facts: &[Fact<'p>]) {
        match &target.kind {
            // An array or view stored into a view (R84): whole, so its
            // range lies inside the array's (L0725).
            ExprKind::View { base, .. } => {
                if let Some((dest, _, what)) = self.list_dest(base) {
                    self.site(value, facts, dest, true, what);
                }
            }
            ExprKind::Name(n) => {
                if let Some(v) = self.var_of(n) {
                    if matches!(self.vars[v].kind, VarKind::Plain) {
                        return;
                    }
                    let what = format!("`{}`", n.text);
                    let var = &self.vars[v];
                    let aggregate = var.rank > 0 || var.coll;
                    // `q := q.add(item);` stores one item.
                    if let (
                        true,
                        VarKind::Declared(_),
                        ExprKind::MethodCall {
                            receiver,
                            method,
                            args,
                        },
                    ) = (var.coll, &var.kind, &value.kind)
                    {
                        if method.norm == "add" && args.len() == 1 {
                            self.site(
                                &args[0],
                                facts,
                                Dest::Var(v),
                                false,
                                format!("an item of {what}"),
                            );
                            self.site(receiver, facts, Dest::Var(v), true, what);
                            return;
                        }
                    }
                    self.site(value, facts, Dest::Var(v), aggregate, what);
                } else if let Some(g) = self.g.vars.get(&n.norm).cloned() {
                    if g.whole {
                        let aggregate = !g.dims.is_empty() || g.coll;
                        let what = format!("`{}`", n.text);
                        if let (
                            true,
                            ExprKind::MethodCall {
                                receiver,
                                method,
                                args,
                            },
                        ) = (g.coll, &value.kind)
                        {
                            if method.norm == "add" && args.len() == 1 {
                                self.site(
                                    &args[0],
                                    facts,
                                    Dest::Fixed(g.iv),
                                    false,
                                    format!("an item of {what}"),
                                );
                                self.site(receiver, facts, Dest::Fixed(g.iv), true, what);
                                return;
                            }
                        }
                        self.site(value, facts, Dest::Fixed(g.iv), aggregate, what);
                    }
                }
            }
            ExprKind::Index { base, indices } => {
                let what = format!("`{}`", base.text);
                let (dest, rank, coll, whole) = match self.var_of(base) {
                    Some(v) => {
                        let var = &self.vars[v];
                        (
                            Dest::Var(v),
                            var.rank,
                            var.coll,
                            !matches!(var.kind, VarKind::Plain),
                        )
                    }
                    None => match self.g.vars.get(&base.norm) {
                        Some(g) => (Dest::Fixed(g.iv), g.dims.len(), g.coll, g.whole),
                        None => return,
                    },
                };
                if !whole {
                    return;
                }
                if coll {
                    // `m[key] := value;`: a map's value, and its key if that
                    // is a whole number.
                    let unit = names::unit(&base.norm).unwrap_or("");
                    let (k, val) = names::collection(unit)
                        .and_then(|(_, inner)| names::map_parts(inner))
                        .unwrap_or(("", ""));
                    if whole_unit(val) {
                        self.site(value, facts, dest, false, format!("a value of {what}"));
                    }
                    if whole_unit(k) {
                        if let Some(i) = indices.first() {
                            self.site(i, facts, dest, false, format!("a key of {what}"));
                        }
                    }
                    return;
                }
                self.site(value, facts, dest, rank > indices.len(), what);
            }
            ExprKind::Field { base, field } => {
                let Some(sig) = self
                    .g
                    .field(self.record_of(base).as_deref(), &field.norm)
                    .cloned()
                else {
                    return;
                };
                if sig.whole {
                    let what = format!("the field `{}`", sig.text);
                    self.site(
                        value,
                        facts,
                        Dest::Fixed(sig.iv),
                        !sig.dims.is_empty(),
                        what,
                    );
                }
            }
            ExprKind::Element { base, indices } => {
                let ExprKind::Field { base: rb, field } = &base.kind else {
                    return;
                };
                let Some(sig) = self
                    .g
                    .field(self.record_of(rb).as_deref(), &field.norm)
                    .cloned()
                else {
                    return;
                };
                if sig.whole {
                    let what = format!("the field `{}`", sig.text);
                    let aggregate = sig.dims.len() > indices.len();
                    self.site(value, facts, Dest::Fixed(sig.iv), aggregate, what);
                }
            }
            _ => {}
        }
    }

    // ----- intervals ------------------------------------------------------------

    fn var_iv(&self, v: usize) -> Option<Iv> {
        if self.full == Some(v) || self.unsolved.contains(&v) {
            return match self.vars[v].kind {
                VarKind::Plain => None,
                _ => Some(Iv::full()),
            };
        }
        match &self.vars[v].kind {
            VarKind::Declared(iv) => Some(iv.unwrap_or_else(Iv::full)),
            VarKind::Calc => self.r[v],
            VarKind::Item(array, facts) => self.eval(array, facts),
            VarKind::Plain => None,
        }
    }

    /// The constraint a fact puts on its subject.
    fn constraint(&self, f: &Fact) -> Iv {
        match &f.bound {
            Bound::Expr(e) => {
                let Some(b) = self.eval(e, &[]) else {
                    return Iv::full();
                };
                match f.rel {
                    Rel::Lt => Iv::new(-INF, add_b(b.hi, -1)),
                    Rel::Le => Iv::new(-INF, b.hi),
                    Rel::Gt => Iv::new(add_b(b.lo, 1), INF),
                    Rel::Ge => Iv::new(b.lo, INF),
                    Rel::Eq => b,
                }
            }
            Bound::Shifted(e, k) => {
                let Some(b) = self.eval(e, &[]) else {
                    return Iv::full();
                };
                let b = b.add(Iv::point(*k));
                match f.rel {
                    Rel::Lt => Iv::new(-INF, add_b(b.hi, -1)),
                    Rel::Le => Iv::new(-INF, b.hi),
                    Rel::Gt => Iv::new(add_b(b.lo, 1), INF),
                    Rel::Ge => Iv::new(b.lo, INF),
                    Rel::Eq => b,
                }
            }
            Bound::Induction {
                ctx,
                var,
                rel,
                bound,
                shift,
            } => Iv::new(-INF, self.induction(*ctx, *var, *rel, bound, *shift)),
            Bound::Lin(_)
            | Bound::Cond(..)
            | Bound::Def(_)
            | Bound::OneOf(..)
            | Bound::Store(..)
            | Bound::Moved(_) => Iv::full(),
        }
    }

    fn narrow(&self, subject: Subject, base: Iv, facts: &[Fact]) -> Option<Iv> {
        let mut iv = base;
        for f in facts.iter().filter(|f| f.subject == subject) {
            iv = iv.meet(self.constraint(f))?;
        }
        Some(iv)
    }

    /// The most a context's `restarts()` can be inside its body.
    fn ctx_ub(&self, c: usize) -> Big {
        if let Some(&u) = self.ub_cache.borrow().get(&c) {
            return u;
        }
        if !self.ub_busy.borrow_mut().insert(c) {
            return INF;
        }
        let ctx = &self.ctxs[c];
        let mut ub = Big::ZERO;
        for facts in &ctx.restarts {
            let at = self
                .narrow(Subject::Restarts(c), Iv::new(0, INF), facts)
                .map_or(-Big::ONE, |iv| iv.hi);
            ub = ub.max(add_b(at, 1));
        }
        if let Some((array, facts)) = &ctx.each {
            let len = self.length(array, facts);
            ub = ub.min(add_b(len.hi, -1).max(Big::ZERO));
        }
        self.ub_busy.borrow_mut().remove(&c);
        self.ub_cache.borrow_mut().insert(c, ub);
        ub
    }

    fn restarts_iv(&self, c: usize, facts: &[Fact]) -> Option<Iv> {
        self.narrow(Subject::Restarts(c), Iv::new(0, self.ctx_ub(c)), facts)
    }

    /// A counter's bound on context `c`'s pass number: `var rel bound`
    /// here, and `var` moves at least 1 on each pass (see `counter`).
    fn induction(&self, c: usize, var: usize, rel: Rel, bound: &Expr, shift: i128) -> Big {
        let up = matches!(rel, Rel::Lt | Rel::Le);
        if !self.counter(c, var, up) {
            return INF;
        }
        let (Some(b), Some(v)) = (self.eval(bound, &[]), self.var_iv(var)) else {
            return INF;
        };
        let b = b.add(Iv::point(shift));
        let k = match rel {
            Rel::Lt => add_b(add_b(b.hi, -1), -v.lo),
            Rel::Le => add_b(b.hi, -v.lo),
            Rel::Gt => add_b(v.hi, -add_b(b.lo, 1)),
            Rel::Ge => add_b(v.hi, -b.lo),
            Rel::Eq => INF,
        };
        k.max(Big::ZERO)
    }

    /// Is `var` a counter of context `c`: declared outside it, every store
    /// of it inside `c` adds at least 1 (`up`) or takes at least 1, and
    /// every `restart` of `c` comes after such a store?
    fn counter(&self, c: usize, var: usize, up: bool) -> bool {
        let v = &self.vars[var];
        if v.outer.contains(&c) || v.is_param || v.sites.is_empty() {
            return false;
        }
        for &s in &v.sites {
            let site = &self.sites[s];
            if !site.ctxs.contains(&c) {
                continue;
            }
            let Some(step) = self.step(site.value, var, &site.facts) else {
                return false;
            };
            if (up && step.lo < 1) || (!up && step.hi > -1) {
                return false;
            }
        }
        let ctx = &self.ctxs[c];
        ctx.blocks
            .iter()
            .all(|b| self.covers(&b.stmts, var, &ctx.name.norm, false))
    }

    /// `x + d`, `d + x`, or `x - d`: the step `d` (negated for `-`).
    /// Also any sum in which `x` appears once, added (`x + (n + 1)`,
    /// `n + x + 1`): the rest is the step.
    fn step(&self, e: &Expr, var: usize, facts: &[Fact]) -> Option<Iv> {
        let ExprKind::Binary { op, lhs, rhs } = &e.kind else {
            return None;
        };
        let is_var = |x: &Expr| matches!(&x.kind, ExprKind::Name(n) if self.var_of(n) == Some(var));
        match op {
            BinOp::Add if is_var(lhs) && !self.mentions(rhs, var) => self.eval(rhs, facts),
            BinOp::Add if is_var(rhs) && !self.mentions(lhs, var) => self.eval(lhs, facts),
            BinOp::Sub if is_var(lhs) && !self.mentions(rhs, var) => {
                self.eval(rhs, facts).map(Iv::neg)
            }
            BinOp::Add | BinOp::Sub => self.lin_step(e, var, facts),
            _ => None,
        }
    }

    /// Does every `restart` of the context come after a step of `var`?
    fn covers(&self, stmts: &[Stmt], var: usize, ctx: &str, done: bool) -> bool {
        self.covered(stmts, var, ctx, done).is_some()
    }

    /// `None` if a `restart` of `ctx` in `stmts` can come before a step of
    /// `var`; otherwise whether every path through `stmts` that goes on
    /// after them has stepped it. A nested context steps it on every such
    /// path if it isn't a for-each (which may run no pass), every arm
    /// steps it, and an `else` (or, for `on`, every case) is there; a
    /// conditional exit before the step, other than leaving `ctx`, keeps
    /// it unknown.
    fn covered(&self, stmts: &[Stmt], var: usize, ctx: &str, mut done: bool) -> Option<bool> {
        let mut sure = true;
        for s in stmts {
            match &s.kind {
                StmtKind::Assign {
                    target:
                        Expr {
                            kind: ExprKind::Name(n),
                            ..
                        },
                    value,
                } if self.var_of(n) == Some(var) => {
                    if self.step(value, var, &[]).is_some() {
                        done = true;
                    }
                }
                StmtKind::Restart { target, cond } => {
                    if target.norm == ctx {
                        if !done {
                            return None;
                        }
                    } else if cond.is_some() && !done {
                        sure = false;
                    }
                }
                StmtKind::Leave { target, cond } => {
                    if cond.is_some() && target.norm != ctx && !done {
                        sure = false;
                    }
                }
                StmtKind::Context {
                    each,
                    arms,
                    default,
                    ..
                } => {
                    let mut all = default.is_some() && each.is_none();
                    for b in arms.iter().map(|a| &a.body).chain(default.iter()) {
                        all &= self.covered(&b.stmts, var, ctx, done)?;
                    }
                    done |= all;
                }
                StmtKind::On { branches, .. } => {
                    let mut all = true;
                    for b in branches {
                        all &= self.covered(&b.body.stmts, var, ctx, done)?;
                    }
                    done |= all;
                }
                _ => {}
            }
        }
        Some(done && sure)
    }

    /// Does `e` read local variable `var` (or an element of it)?
    /// Does `e` read a variable in `vars`?
    fn mentions_any_of(&self, e: &Expr, vars: &HashSet<usize>) -> bool {
        let mut found = false;
        self.each_name(e, &mut |n| {
            if self.var_of(n).is_some_and(|v| vars.contains(&v)) {
                found = true;
            }
        });
        found
    }

    fn mentions(&self, e: &Expr, var: usize) -> bool {
        let mut found = false;
        self.each_name(e, &mut |n| {
            if self.var_of(n) == Some(var) {
                found = true;
            }
        });
        found
    }

    fn each_name(&self, e: &Expr, f: &mut dyn FnMut(&Name)) {
        match &e.kind {
            ExprKind::Name(n) => f(n),
            ExprKind::Holes { parts, .. } => {
                for h in HolePart::values(parts) {
                    self.each_name(h, f);
                }
            }
            ExprKind::Index { base, indices } => {
                f(base);
                for i in indices {
                    self.each_name(i, f);
                }
            }
            ExprKind::Call { args, .. } => {
                for a in args {
                    self.each_name(a, f);
                }
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                self.each_name(receiver, f);
                for a in args {
                    self.each_name(a, f);
                }
            }
            ExprKind::Length { base, .. }
            | ExprKind::DimLength { base, .. }
            | ExprKind::Transposed { base, .. }
            | ExprKind::Unary { operand: base, .. }
            | ExprKind::Field { base, .. }
            | ExprKind::IsNull { value: base, .. }
            | ExprKind::Last { length: base }
            | ExprKind::Convert { value: base, .. }
            | ExprKind::RangeCheck { value: base, .. } => self.each_name(base, f),
            ExprKind::Binary { .. } => {
                for o in e.operands() {
                    self.each_name(o, f);
                }
            }
            ExprKind::Element { base, indices } => {
                self.each_name(base, f);
                for i in indices {
                    self.each_name(i, f);
                }
            }
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                self.each_name(base, f);
                self.each_name(start, f);
                if let Some(l) = length {
                    self.each_name(l, f);
                }
                for part in rest {
                    self.each_name(&part.start, f);
                    if let Some(l) = part.count() {
                        self.each_name(l, f);
                    }
                }
            }
            ExprKind::RecordLit { fields, .. } => {
                for fi in fields {
                    if let Init::Expr(e) | Init::Fill { value: e, .. } = &fi.init {
                        self.each_name(e, f);
                    }
                }
            }
            _ => {}
        }
    }

    /// The capacity of an array, text, or collection expression.
    fn length(&self, e: &Expr, facts: &[Fact]) -> Iv {
        let len = self.length_of(e, facts);
        // Text holds at most its capacity (LN-195).
        match self.table.ty(e).present() {
            crate::types::Type::Text(crate::types::Dim::Fixed(c)) => {
                let cap = Iv::new(0, *c as i128);
                len.meet(cap).unwrap_or(cap)
            }
            _ => len,
        }
    }

    fn length_of(&self, e: &Expr, facts: &[Fact]) -> Iv {
        let unknown = self.unknown_len();
        match &e.kind {
            ExprKind::View { base, length, .. } => {
                let whole = self.length(base, facts);
                match length {
                    Some(l) => self
                        .eval(l, facts)
                        .and_then(|x| x.meet(Iv::new(0, whole.hi)))
                        .unwrap_or(Iv::new(0, whole.hi)),
                    None => Iv::new(0, whole.hi),
                }
            }
            ExprKind::Str(s) => Iv::point(s.len() as i128),
            // An argument longer than this stops the program where it is
            // read, on every engine (L1011).
            ExprKind::Call { callee, .. } if callee.norm == "argument" => {
                Iv::new(0, crate::process::CHUNK as i128)
            }
            ExprKind::Holes { cap: Some(c), .. } => Iv::point(*c as i128),
            ExprKind::Call { callee, .. } if self.g.result_lens.contains_key(&callee.norm) => {
                Iv::point(self.g.result_lens[&callee.norm])
            }
            ExprKind::Name(_)
            | ExprKind::Index { .. }
            | ExprKind::Field { .. }
            | ExprKind::Element { .. } => {
                self.dim_ivs(e, facts).first().copied().unwrap_or(unknown)
            }
            ExprKind::MethodCall {
                receiver, method, ..
            } if crate::builtins::Method::find(&method.norm)
                .is_some_and(|m| m.gives_collection()) =>
            {
                self.length(receiver, facts)
            }
            _ => unknown,
        }
    }

    // ----- relational bounds: a value against an array's length ------------

    /// `e` is at most the length of local array `a` plus `c`: `(a, c)`.
    /// From `a.capacity()`, `a.used()` (at most its length), a constant added
    /// or taken away, and a local constant holding one of them. An array's
    /// length never changes, so the bound holds wherever `a` is known.
    fn sym(&self, e: &Expr, depth: u32) -> Option<(usize, i128)> {
        if depth > 4 {
            return None;
        }
        match &e.kind {
            ExprKind::Length { base, used } => {
                let ExprKind::Name(n) = &base.kind else {
                    return None;
                };
                // Text's capacity is not its length, and a text whose
                // stores change its length bounds nothing (LN-195).
                if self.is_text_name(&n.norm) && (!*used || self.text_changes(&n.norm)) {
                    return None;
                }
                let a = self.var_of(n)?;
                (!self.vars[a].coll).then_some((a, 0))
            }
            // The arguments never change while the program runs.
            ExprKind::Call { callee, args }
                if callee.norm == "argument_count" && args.is_empty() =>
            {
                Some((ARGUMENTS, 0))
            }
            ExprKind::Binary {
                op: op @ (BinOp::Add | BinOp::Sub),
                lhs,
                rhs,
            } => {
                let (a, c) = self.sym(lhs, depth + 1)?;
                let k = self.eval(rhs, &[])?;
                if !k.bounded() {
                    return None;
                }
                Some((
                    a,
                    if *op == BinOp::Add {
                        c.checked_add(k.hi.to_i128()?)?
                    } else {
                        c.checked_sub(k.lo.to_i128()?)?
                    },
                ))
            }
            ExprKind::Name(n) => {
                let v = self.var_of(n)?;
                let var = &self.vars[v];
                if !var.is_const || var.rank != 0 || var.sites.len() != 1 {
                    return None;
                }
                let site = &self.sites[var.sites[0]];
                if site.aggregate {
                    return None;
                }
                self.sym(site.value, depth + 1)
            }
            _ => None,
        }
    }

    /// Every bound of `t` against an array's length known here: `t` is at
    /// most the length of `a` plus `c`.
    fn sym_bounds(&self, t: &Expr, facts: &[Fact]) -> Vec<(usize, i128)> {
        let mut out: Vec<(usize, i128)> = self.sym(t, 0).into_iter().collect();
        if let Some(subject) = self.subject(t) {
            for f in facts.iter().filter(|f| f.subject == subject) {
                let (b, shift) = match &f.bound {
                    Bound::Expr(b) => (*b, 0),
                    Bound::Shifted(b, k) => (*b, *k),
                    Bound::Induction { .. }
                    | Bound::Lin(_)
                    | Bound::Cond(..)
                    | Bound::Def(_)
                    | Bound::OneOf(..)
                    | Bound::Store(..)
                    | Bound::Moved(_) => continue,
                };
                let less = match f.rel {
                    Rel::Lt => 1,
                    Rel::Le | Rel::Eq => 0,
                    _ => continue,
                };
                if let Some((a, c)) = self.sym(b, 0) {
                    // Beyond 128 bits: no bound worth having.
                    if let Some(k) = c.checked_add(shift).and_then(|k| k.checked_sub(less)) {
                        out.push((a, k));
                    }
                }
            }
        }
        // A for-each's pass number is below its array's length.
        if let ExprKind::Restarts(n) = &t.kind {
            if let Some(c) = self.ctx_of(n) {
                if let Some((array, _)) = &self.ctxs[c].each {
                    if let ExprKind::Name(an) = &array.kind {
                        if let Some(a) = self.var_of(an) {
                            out.push((a, -1));
                        }
                    }
                }
            }
        }
        out
    }

    /// Is the sum of `parts` at most the length of local array `a` plus
    /// `limit`? One term must be bounded by `a`'s length (above); the
    /// others are added by their intervals. Returns how.
    fn sum_within(&self, parts: &[&Expr], a: usize, limit: i128, facts: &[Fact]) -> Option<String> {
        let mut terms: Vec<(&Expr, bool)> = Vec::new();
        fn flatten<'e>(e: &'e Expr, plus: bool, out: &mut Vec<(&'e Expr, bool)>) {
            match &e.kind {
                ExprKind::Binary {
                    op: BinOp::Add,
                    lhs,
                    rhs,
                } => {
                    flatten(lhs, plus, out);
                    flatten(rhs, plus, out);
                }
                ExprKind::Binary {
                    op: BinOp::Sub,
                    lhs,
                    rhs,
                } => {
                    flatten(lhs, plus, out);
                    flatten(rhs, !plus, out);
                }
                ExprKind::First => {}
                _ => out.push((e, plus)),
            }
        }
        for p in parts {
            flatten(p, true, &mut terms);
        }
        for (k, (t, plus)) in terms.iter().enumerate() {
            if !plus {
                continue;
            }
            for (b, c) in self.sym_bounds(t, facts) {
                if b != a {
                    continue;
                }
                let mut rest = Iv::point(0);
                let mut ok = true;
                for (j, (u, up)) in terms.iter().enumerate() {
                    if j == k {
                        continue;
                    }
                    match self.eval(u, facts) {
                        Some(iv) if iv.bounded() => {
                            rest = if *up { rest.add(iv) } else { rest.sub(iv) };
                        }
                        _ => ok = false,
                    }
                }
                if ok && rest.hi + c <= limit {
                    let name = match a {
                        ARGUMENTS => "the arguments",
                        _ => &self.vars[a].name.text,
                    };
                    let off = |x: i128| match x {
                        0 => String::new(),
                        x if x > 0 => format!(" + {x}"),
                        x => format!(" - {}", -x),
                    };
                    return Some(format!(
                        "`{}` is at most the length of `{name}`{} here, and the rest adds at most {}",
                        show(t),
                        off(c),
                        rest.hi
                    ));
                }
            }
        }
        let len = relations::Lin::term(relations::Term::Len(a));
        self.rel_sum_within(parts, (len, Iv::point(0)), limit, facts)
    }

    /// Is the sum of `parts` at most `len + limit`, by the relations
    /// (`relations.rs`)? Returns how.
    fn rel_sum_within(
        &self,
        parts: &[&Expr],
        len: relations::Linear,
        limit: i128,
        facts: &[Fact],
    ) -> Option<String> {
        let mut total = (relations::Lin::default(), Iv::point(0));
        for p in parts {
            let (l, r) = self.lin_of(p, facts)?;
            total = (total.0.plus(&l, 1), total.1.add(r));
        }
        let goal = (total.0.plus(&len.0, -1), total.1.sub(len.1));
        self.rel_le(&goal, limit, facts)
    }

    /// The same against the length of any array expression.
    fn rel_within(
        &self,
        parts: &[&Expr],
        array: &Expr,
        limit: i128,
        facts: &[Fact],
    ) -> Option<String> {
        let len = self.len_lin(array, facts)?;
        self.rel_sum_within(parts, len, limit, facts)
    }

    /// Is `e` at least 0 by the relations?
    fn rel_nonneg(&self, e: &Expr, facts: &[Fact]) -> Option<String> {
        let (l, r) = self.lin_of(e, facts)?;
        self.rel_le(&(l.scaled(-1), r.neg()), 0, facts)
    }

    /// The sizes an array of unknown size can have. While proving checks
    /// (`decide_proofs`), any array's length fits 64 bits, as it does on
    /// every engine; `range ?` is calculated without that, so a range
    /// built from an unknown length stays unbounded (L0723).
    fn unknown_len(&self) -> Iv {
        if self.proving.get() {
            Iv::new(0, i128::from(semantics::MAX))
        } else {
            Iv::new(0, INF)
        }
    }

    /// The local array a name or an array expression is, if it is one.
    fn array_var(&self, e: &Expr) -> Option<usize> {
        match &e.kind {
            ExprKind::Name(n) => {
                let a = self.var_of(n)?;
                (!self.vars[a].coll).then_some(a)
            }
            _ => None,
        }
    }

    /// The sizes each dimension of an array expression can have: a
    /// declared size, an array parameter's sizes from its callers, a size
    /// written as an expression, or a view's length.
    fn dim_ivs(&self, e: &Expr, facts: &[Fact]) -> Vec<Iv> {
        let unknown = self.unknown_len();
        let declared = self.dims_of(e);
        let from_var = |n: &Name, skip: usize| -> Vec<Iv> {
            let v = self.var_of(n);
            declared
                .iter()
                .enumerate()
                .map(|(k, d)| match (d, v) {
                    (Some(n), _) => Iv::point(*n),
                    (None, Some(v)) => self.len_iv(v, k + skip),
                    (None, None) => unknown,
                })
                .collect()
        };
        match &e.kind {
            // Dimension k is the array's `order[k]` (LN-475).
            ExprKind::Transposed { base, order, .. } => {
                let inner = self.dim_ivs(base, facts);
                order
                    .iter()
                    .map(|&k| inner.get(k).copied().unwrap_or(unknown))
                    .collect()
            }
            ExprKind::Name(n) => from_var(n, 0),
            ExprKind::Index { base, indices } => from_var(base, indices.len()),
            ExprKind::Element { base, indices } => {
                let inner = self.dim_ivs(base, facts);
                let mut out: Vec<Iv> = inner.into_iter().skip(indices.len()).collect();
                for (k, d) in declared.iter().enumerate() {
                    match (d, out.get_mut(k)) {
                        (Some(n), Some(o)) => *o = Iv::point(*n),
                        (Some(n), None) => out.push(Iv::point(*n)),
                        _ => {}
                    }
                }
                out
            }
            ExprKind::View { rest, .. } => {
                let ranges = rest.iter().filter(|p| p.is_range()).count();
                let mut out = vec![self.length(e, facts)];
                out.extend(std::iter::repeat_n(unknown, ranges));
                out
            }
            _ => declared
                .iter()
                .map(|d| d.map_or(unknown, Iv::point))
                .collect(),
        }
    }

    /// The sizes dimension `k` of local array `v` can have.
    fn len_iv(&self, v: usize, k: usize) -> Iv {
        let unknown = self.unknown_len();
        if self.modular.get() && self.vars[v].is_param {
            return unknown;
        }
        match self.vars[v].lens.get(k) {
            Some(Len::Iv(iv)) if iv.hi >= INF => unknown,
            Some(Len::Iv(iv)) => *iv,
            Some(Len::Of(e, facts)) => self
                .eval(e, facts)
                .and_then(|iv| iv.meet(unknown))
                .unwrap_or(unknown),
            Some(Len::DimOf(e, j, facts)) => {
                self.dim_ivs(e, facts).get(*j).copied().unwrap_or(unknown)
            }
            None => unknown,
        }
    }

    /// Whether `e` is an array operation (LN-590): an operator on arrays,
    /// or `.each`, whose value is an array.
    fn array_op(&self, e: &Expr) -> bool {
        let shape = match &e.kind {
            ExprKind::Binary { .. } | ExprKind::Unary { .. } => true,
            ExprKind::MethodCall { method, .. } => method.norm == crate::arrays::EACH,
            ExprKind::RangeCheck { value, .. } | ExprKind::Convert { value, .. } => {
                return self.array_op(value)
            }
            _ => false,
        };
        shape && matches!(self.table.ty(e), crate::types::Type::Array(..))
    }

    /// The array whose lengths an array operation has: its first array.
    fn first_array<'e>(&self, mut e: &'e Expr) -> &'e Expr {
        loop {
            e = match &e.kind {
                ExprKind::Binary { lhs, rhs, .. } if self.array_op(e) => {
                    if matches!(self.table.ty(lhs), crate::types::Type::Array(..)) {
                        lhs
                    } else {
                        rhs
                    }
                }
                ExprKind::Unary { operand, .. } if self.array_op(e) => operand,
                ExprKind::MethodCall { receiver, .. } if self.array_op(e) => receiver,
                _ => return e,
            }
        }
    }

    /// How many elements an array has: the product of its lengths.
    fn element_count(&self, e: &Expr, facts: &[Fact]) -> Iv {
        let leaf = self.first_array(e);
        let mut n = Iv::point(1);
        let dims = self.dim_ivs(leaf, facts);
        if dims.is_empty() {
            return self.unknown_len();
        }
        for d in dims {
            n = n.mul(Iv::new(d.lo.max(Big::ZERO), d.hi));
        }
        n
    }

    /// The range of a reduction (LN-592) or of `.each`'s elements (LN-599),
    /// from the elements' declared ranges and the array's lengths: a sum
    /// of `n` elements in `lo .. hi` lies in `n * lo .. n * hi`.
    fn array_method_iv(
        &self,
        receiver: &Expr,
        method: &Name,
        args: &[Expr],
        facts: &[Fact],
    ) -> Option<Option<Iv>> {
        use crate::arrays::Reduction;
        if !matches!(self.table.ty(receiver), crate::types::Type::Array(..)) {
            return None;
        }
        if method.norm == crate::arrays::EACH {
            return Some(match args.first().map(|a| &a.kind) {
                Some(ExprKind::Name(f)) => self.fn_result(&f.norm),
                _ => None,
            });
        }
        let r = Reduction::find(&method.norm, args.len())?;
        Some(match r {
            Reduction::Sum => {
                let elem = self.eval(receiver, facts);
                elem.map(|x| self.element_count(receiver, facts).mul(x))
            }
            Reduction::Minimum | Reduction::Maximum => self.eval(receiver, facts),
            Reduction::CountOf => {
                let n = self.element_count(receiver, facts);
                Some(Iv::new(0, n.hi.max(Big::ZERO)))
            }
            Reduction::AllOf | Reduction::AnyOf => None,
        })
    }

    /// The interval of `e`. A 64-bit expression's bound of `2^100` or more
    /// in size is unbounded, as it was before bounds were `Big`s: no 64-bit
    /// value comes near one, so it says only that the arithmetic leaves 64
    /// bits (LN-1403). A 128-bit expression keeps its bounds exactly.
    fn eval(&self, e: &Expr, facts: &[Fact]) -> Option<Iv> {
        let iv = self.eval_exact(e, facts)?;
        if self.exact.get() || crate::typed::holds_wide(self.table.ty(e)) {
            return Some(iv);
        }
        let limit = Big::pow2(100);
        let cut = |b: Big| {
            if b >= limit {
                INF
            } else if b <= -limit {
                -INF
            } else {
                b
            }
        };
        Some(Iv::new(cut(iv.lo), cut(iv.hi)))
    }

    /// The value conversion `e` converts: `value`'s interval, or for a
    /// fixed-point product converted (LN-1746) the product's exact one,
    /// since it is one operation, exact inside.
    fn convert_operand(&self, e: &Expr, value: &Expr, facts: &[Fact]) -> Option<Iv> {
        match crate::fixed::fused_product(e) {
            Some((lhs, rhs)) => Some(self.eval(lhs, facts)?.mul(self.eval(rhs, facts)?)),
            None => self.eval(value, facts),
        }
    }

    fn eval_exact(&self, e: &Expr, facts: &[Fact]) -> Option<Iv> {
        match &e.kind {
            ExprKind::Int(s) => semantics::huge::literal(s).map(Iv::point),
            // The smallest number of a width (LN-1403, LN-1940).
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } if matches!(&operand.kind, ExprKind::Int(s) if s.parse::<i128>().is_err()) => {
                let ExprKind::Int(s) = &operand.kind else {
                    unreachable!("a literal")
                };
                semantics::huge::negative_literal(s).map(Iv::point)
            }
            ExprKind::Name(n) => self.name_iv(n, facts),
            ExprKind::Index { base, .. } => {
                let iv = self.name_iv(base, facts)?;
                match self.elem_subject(e) {
                    Some(subject) => self.narrow(subject, iv, facts),
                    None => Some(iv),
                }
            }
            ExprKind::Element { base, .. } => self.eval(base, facts),
            ExprKind::Field { base, field } => {
                let f = self.g.field(self.record_of(base).as_deref(), &field.norm)?;
                f.whole.then(|| f.iv.unwrap_or_else(Iv::full))
            }
            ExprKind::Call { callee, args } => self.call_iv(&callee.norm, args, facts),
            // A float rounded to a whole number (LN-202): any whole number,
            // since it is checked for overflow (L1009).
            ExprKind::MethodCall {
                receiver, method, ..
            } if Rounding::from_method(&method.norm).is_some()
                && crate::floats::written_float(receiver) =>
            {
                Some(Iv::full())
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                if let Some(iv) = self.array_method_iv(receiver, method, args, facts) {
                    return iv;
                }
                match crate::builtins::Method::find(&method.norm) {
                    Some(m) => self.method_iv(receiver, m, args, facts, self.bits(e)),
                    None => self.fn_result(&method.norm),
                }
            }
            ExprKind::Restarts(n) => {
                let c = self.ctx_of(n)?;
                self.restarts_iv(c, facts)
            }
            ExprKind::DimLength { base, dim, .. } => Some(
                self.dim_ivs(base, facts)
                    .get(*dim)
                    .copied()
                    .unwrap_or(self.unknown_len()),
            ),
            ExprKind::Length { base, used } => {
                // Text's capacity is its own, not its length (LN-195).
                if let (false, crate::types::Type::Text(crate::types::Dim::Fixed(c))) =
                    (*used, self.table.ty(base).present())
                {
                    return Some(Iv::point(*c as i128));
                }
                let len = self.length(base, facts);
                Some(if *used { Iv::new(0, len.hi) } else { len })
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => self.eval(operand, facts).map(Iv::neg),
            // A chain is worked out from its left end, in a loop (LN-758),
            // from the highest node already worked out.
            ExprKind::Binary { op, .. } => {
                let arithmetic = matches!(
                    op,
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) | BinOp::Rem | BinOp::Mod
                );
                if !arithmetic {
                    return None;
                }
                // Down the chain to the first node already worked out (or
                // its left end), then back up.
                let mut pending: Vec<&Expr> = Vec::new();
                let mut cur = e;
                let mut iv = loop {
                    let memo = self.memo.borrow();
                    let key = (
                        cur as *const Expr as usize,
                        facts.as_ptr() as usize,
                        facts.len(),
                    );
                    if let Some(iv) = memo.as_ref().and_then(|m| m.get(&key)) {
                        break *iv;
                    }
                    drop(memo);
                    match &cur.kind {
                        ExprKind::Binary { op: o, lhs, .. } if o == op => {
                            pending.push(cur);
                            cur = lhs;
                        }
                        _ => break self.eval(cur, facts),
                    }
                };
                while let Some(n) = pending.pop() {
                    iv = self.eval_step(n, iv, facts);
                }
                iv
            }
            ExprKind::First => Some(Iv::point(0)),
            ExprKind::Last { length } => self.eval(length, facts).map(|l| l.add(Iv::point(-1))),
            ExprKind::View { base, .. } => self.eval(base, facts),
            ExprKind::Transposed { base, .. } => self.eval(base, facts),
            ExprKind::Convert {
                value,
                num,
                add,
                den,
                rounding,
                ..
            } => {
                let v = self.convert_operand(e, value, facts)?;
                let conv = |x: Big| -> Big {
                    if x.abs() >= INF {
                        return x.signum() * INF;
                    }
                    let p = mul_b(x, *num);
                    let p = add_b(p, *add);
                    if p.abs() >= INF {
                        return p.signum() * INF;
                    }
                    Big::divide(p, Big::from(*den), *rounding)
                };
                let (a, b) = (conv(v.lo), conv(v.hi));
                Some(Iv::new(a.min(b), a.max(b)))
            }
            ExprKind::RangeCheck {
                value, low, high, ..
            } => self.eval(value, facts)?.meet(Iv::new(*low, *high)),
            _ => None,
        }
    }

    /// Whether `e`, whose interval `eval` doesn't give, has none because
    /// part of its value isn't known (a call whose result isn't known, a
    /// value that isn't a whole number), rather than because no value of
    /// it ever exists (an empty queue's item, a quotient whose divisor is
    /// always 0, a `range ?` no value reaches): `eval`'s `None` is both,
    /// and this tells them apart (LN-1370). A part with an interval adds
    /// nothing; one with none is unknown if any such part is unknown.
    fn unknown(&self, e: &Expr, facts: &[Fact]) -> bool {
        let none = |x: &Expr| self.eval(x, facts).is_none();
        let part = |x: &Expr| none(x) && self.unknown(x, facts);
        match &e.kind {
            ExprKind::Null => false,
            ExprKind::Int(s) => semantics::huge::literal(s).is_none(),
            ExprKind::Name(n) => self.name_unknown(n),
            ExprKind::Index { base, .. } => self.name_unknown(base),
            ExprKind::Element { base, .. }
            | ExprKind::View { base, .. }
            | ExprKind::Transposed { base, .. } => part(base),
            ExprKind::Field { .. } => true,
            ExprKind::Call { callee, args } => match callee.norm.as_str() {
                "minimum" | "maximum" | "absolute_value" | "latest" | "received" | "to_count" => {
                    args.iter().any(part)
                }
                c if crate::builtins::find(c).is_some() => true,
                c => self.g.fns.get(c).is_none_or(|f| !f.result_whole),
            },
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                use crate::builtins::Method;
                if let Some(iv) = self.array_method_iv(receiver, method, args, facts) {
                    return iv.is_none() && (method.norm == crate::arrays::EACH || part(receiver));
                }
                match crate::builtins::Method::find(&method.norm) {
                    Some(
                        Method::First | Method::Last | Method::WithoutFirst | Method::WithoutLast,
                    ) => part(receiver),
                    Some(Method::Add) => part(receiver) || args.iter().any(part),
                    Some(_) => true,
                    None => self.g.fns.get(&method.norm).is_none_or(|f| !f.result_whole),
                }
            }
            ExprKind::Restarts(n) => self.ctx_of(n).is_none(),
            ExprKind::Unary { operand, .. } => part(operand),
            // A chain, down its left side in a loop (LN-758): unknown if a
            // side with no interval is.
            ExprKind::Binary { .. } => {
                let mut cur = e;
                loop {
                    match &cur.kind {
                        ExprKind::Binary {
                            op:
                                BinOp::Add
                                | BinOp::Sub
                                | BinOp::Mul
                                | BinOp::Div(_)
                                | BinOp::Rem
                                | BinOp::Mod,
                            lhs,
                            rhs,
                        } => {
                            if part(rhs) {
                                return true;
                            }
                            if !none(lhs) {
                                return false;
                            }
                            cur = lhs;
                        }
                        ExprKind::Binary { .. } => return true,
                        _ => return self.unknown(cur, facts),
                    }
                }
            }
            ExprKind::First => false,
            ExprKind::Last { length } => part(length),
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => part(value),
            _ => true,
        }
    }

    /// `unknown` for a name: a variable's own stores decide its interval,
    /// so one with none holds no value, unless it isn't a whole number;
    /// an item has its array's; a module's name with none isn't known.
    fn name_unknown(&self, n: &Name) -> bool {
        match self.var_of(n) {
            Some(v) => match &self.vars[v].kind {
                VarKind::Plain => true,
                VarKind::Item(array, facts) => {
                    self.eval(array, facts).is_none() && self.unknown(array, facts)
                }
                VarKind::Declared(_) | VarKind::Calc => false,
            },
            None => !self.g.consts.contains_key(&n.norm),
        }
    }

    /// The range of the operator `e` of a chain, given the range `left` of
    /// its left side.
    fn eval_step(&self, e: &Expr, left: Option<Iv>, facts: &[Fact]) -> Option<Iv> {
        let ExprKind::Binary { op, lhs, rhs } = &e.kind else {
            return None;
        };
        let key = (
            e as *const Expr as usize,
            facts.as_ptr() as usize,
            facts.len(),
        );
        if let Some(memo) = self.memo.borrow().as_ref() {
            if let Some(iv) = memo.get(&key) {
                return *iv;
            }
        }
        let iv = (|| {
            let (a, b) = (left?, self.eval(rhs, facts)?);
            // A remainder the stride decides (`congruence.rs`).
            if let (BinOp::Rem | BinOp::Mod, Some(d)) = (op, self.fold(rhs)) {
                if let Some(r) = self.cong_of(lhs).rem(d) {
                    if *op == BinOp::Mod || a.lo >= 0 {
                        return Some(Iv::point(r));
                    }
                }
            }
            match op {
                BinOp::Add => Some(a.add(b)),
                BinOp::Sub => Some(a.sub(b)),
                BinOp::Mul => Some(a.mul(b)),
                BinOp::Div(rounding) => a.div(b, *rounding),
                BinOp::Rem => a.rem(b),
                _ => a.modulo(b),
            }
        })();
        if let Some(memo) = self.memo.borrow_mut().as_mut() {
            memo.insert(key, iv);
        }
        iv
    }

    fn name_iv(&self, n: &Name, facts: &[Fact]) -> Option<Iv> {
        match self.var_of(n) {
            Some(v) => {
                let base = self.var_iv(v)?;
                self.narrow(Subject::Var(v), base, facts)
            }
            None => {
                if let Some(k) = self.g.consts.get(&n.norm) {
                    return Some(Iv::point(*k));
                }
                let g = self.g.vars.get(&n.norm)?;
                g.whole.then(|| g.iv.unwrap_or_else(Iv::full))
            }
        }
    }

    fn fn_result(&self, norm: &str) -> Option<Iv> {
        let f = self.g.fns.get(norm)?;
        f.result_whole.then(|| f.result.unwrap_or_else(Iv::full))
    }

    fn call_iv(&self, callee: &str, args: &[Expr], facts: &[Fact]) -> Option<Iv> {
        let arg = |k: usize| args.get(k).and_then(|a| self.eval(a, facts));
        match callee {
            "character_code" => match args.first().map(|a| &a.kind) {
                Some(ExprKind::Str(s)) if s.len() == 1 => Some(Iv::point(s.as_bytes()[0] as i128)),
                _ => Some(Iv::new(0, 127)),
            },
            "minimum" => Some(arg(0)?.min(arg(1)?)),
            "maximum" => Some(arg(0)?.max(arg(1)?)),
            "absolute_value" => Some(arg(0)?.abs()),
            "file_length" => Some(Iv::new(0, i128::from(semantics::MAX))),
            // The process built-ins (provisional, 13.10). Linux allows at
            // most 2^31 - 1 argument strings, the program's name included.
            "argument_count" => Some(Iv::new(0, i32::MAX as i128 - 1)),
            // A file number on Linux, a handle on Windows.
            "standard_input" => Some(Iv::new(0, i128::from(semantics::MAX))),
            // A connection's value has the range the step's parameter
            // declares for it, which the writer proved (section 5.1 of the
            // concurrency proposal): rely and guarantee, by the types.
            "latest" | "received" => args.first().and_then(|a| self.eval(a, facts)),
            // Times from the program's start, which is 0 (LN-509).
            "release_time" | "clock_time" => Some(Iv::new(0, i128::from(semantics::MAX))),
            // LN-923: a float made fixed point, its stored whole number;
            // floats have no ranges yet (LN-623), so any whole number, and
            // its destination's range is checked.
            _ if crate::floats::to_fixed_rounding(callee).is_some() => Some(Iv::i64_full()),
            "to_count" => {
                if let Some(v) = arg(0) {
                    return Some(v);
                }
                let width = args.first().map_or(64, bits_width);
                Some(Iv::new(0, (1i128 << width) - 1))
            }
            // LN-1342: any other built-in, by `builtin_range`. One with no
            // interval of its own, listed or not, may be any whole number,
            // so every store of it is checked: never no interval, which
            // would leave the store unchecked.
            _ if crate::builtins::find(callee).is_some() => match builtin_range(callee) {
                Some(BuiltinRange::NotWhole) => None,
                _ => Some(Iv::i64_full()),
            },
            _ => self.fn_result(callee),
        }
    }

    /// The bits the name holds its whole numbers in: 64, 128 or 256
    /// (LN-1403, LN-1940).
    fn held_bits(&self, n: &Name) -> u32 {
        self.table
            .sym(n)
            .and_then(|s| crate::typed::wide_width(&s.ty))
            .map_or(64, |w| w.bits())
    }

    /// The bits `e`, a whole number or a nullable one, is worked out in:
    /// 64, 128 or 256 (LN-1403, LN-1940).
    fn bits(&self, e: &Expr) -> u32 {
        match self.table.ty(e).present() {
            crate::types::Type::Wide(w) => w.bits(),
            _ => 64,
        }
    }

    /// `bits`: the call gives as many bits where it is stored (LN-1403).
    fn method_iv(
        &self,
        receiver: &Expr,
        m: crate::builtins::Method,
        args: &[Expr],
        facts: &[Fact],
        bits: u32,
    ) -> Option<Iv> {
        use crate::builtins::Method;
        match m {
            Method::First | Method::Last => self.eval(receiver, facts),
            Method::Add => {
                let r = self.eval(receiver, facts);
                let a = args.first().and_then(|a| self.eval(a, facts));
                match (r, a) {
                    (Some(r), Some(a)) => Some(r.hull(a)),
                    (r, a) => r.or(a),
                }
            }
            Method::WithoutFirst | Method::WithoutLast => self.eval(receiver, facts),
            Method::IndexOf | Method::Find | Method::FindLast => {
                let len = self.length(receiver, facts);
                Some(Iv::new(0, add_b(len.hi, -1).max(Big::ZERO)))
            }
            // As many bits as its static type has (LN-1403, LN-1940).
            Method::ParseInteger if bits > 64 => Some(Iv::bits_full(bits)),
            Method::ParseInteger => Some(Iv::i64_full()),
            Method::Contains | Method::StartsWith => None,
            // A record, whose fields have their declared ranges (LN-476).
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
            | Method::FindBacktrackingCompiledWithin => None,
            // LN-504: a count that only grows, held in 64 bits.
            Method::Dropped => Some(Iv::new(0, i128::from(semantics::MAX))),
        }
    }

    // ----- solving `range ?` ------------------------------------------------------

    fn calc_vars(&self) -> Vec<usize> {
        (0..self.vars.len())
            .filter(|&v| matches!(self.vars[v].kind, VarKind::Calc))
            .collect()
    }

    /// The interval of a single value stored into a declared range, once
    /// the ranges are settled: `null` has none (R82), and any other value
    /// whose interval isn't known may be any whole number (LN-1342), so
    /// its store is checked and never left out as proved. (A value with
    /// no interval because none ever exists, such as a quotient whose
    /// divisor is always 0, keeps a check that never runs.)
    fn store_iv(&self, value: &Expr, facts: &[Fact]) -> Option<Iv> {
        match self.eval(value, facts) {
            None if !matches!(value.kind, ExprKind::Null) => Some(Iv::full()),
            j => j,
        }
    }

    /// The interval of a store into a `range ?`: none where no value
    /// reaches it, and any whole number where its value isn't known
    /// (LN-1370), so the range can't be worked out and is L0723.
    fn site_iv(&self, s: usize) -> Option<Iv> {
        let site = &self.sites[s];
        match self.eval(site.value, &site.facts) {
            None if self.unknown(site.value, &site.facts) => Some(Iv::full()),
            j => j,
        }
    }

    /// The hull of a variable's stores, evaluated with the current ranges.
    fn stores_hull(&self, v: usize) -> Option<Iv> {
        let mut acc: Option<Iv> = None;
        for &s in &self.vars[v].sites {
            if let Some(iv) = self.site_iv(s) {
                acc = Some(acc.map_or(iv, |a| a.hull(iv)));
            }
        }
        acc
    }

    fn set(&mut self, v: usize, iv: Option<Iv>) -> bool {
        if self.r[v] == iv {
            return false;
        }
        self.r[v] = iv;
        self.ub_cache.borrow_mut().clear();
        true
    }

    /// Calculate every `range ?` of the function. First upward from
    /// nothing, widening a bound that keeps moving to unbounded, until no
    /// store adds anything: then every range holds every value its stores
    /// can make. Then downward: each range is narrowed to its stores'
    /// hull, and a range still unbounded is calculated in closed form
    /// from its steps and pass bounds; both keep every range holding
    /// every value, since they evaluate the stores with ranges that do.
    fn solve(&mut self) {
        let vars = self.calc_vars();
        if vars.is_empty() {
            return;
        }
        let mut settled = false;
        for round in 0..100 {
            let mut grew = false;
            for &v in &vars {
                let before = self.r[v];
                let mut acc = before;
                if let Some(iv) = self.stores_hull(v) {
                    acc = Some(acc.map_or(iv, |a| a.hull(iv)));
                }
                if acc == before {
                    continue;
                }
                // Widen a bound that is still moving after a few rounds.
                if let (true, Some(b), Some(a)) = (round >= 3, before, acc) {
                    acc = Some(Iv::new(
                        if a.lo < b.lo { -INF } else { a.lo },
                        if a.hi > b.hi { INF } else { a.hi },
                    ));
                }
                grew |= self.set(v, acc);
            }
            if !grew {
                settled = true;
                break;
            }
        }
        if !settled {
            for &v in &vars {
                self.set(v, Some(Iv::full()));
            }
        }
        for _ in 0..20 {
            let mut changed = false;
            for &v in &vars {
                let hull = self.stores_hull(v);
                let narrowed = match (hull, self.r[v]) {
                    (Some(h), Some(r)) => h.meet(r),
                    _ => None,
                };
                changed |= self.set(v, narrowed);
            }
            for &v in &vars {
                if self.r[v].is_some_and(|r| !r.bounded()) {
                    if let Ok((iv, notes)) = self.closed_form(v) {
                        let narrowed = self.r[v].and_then(|r| r.meet(iv));
                        if self.set(v, narrowed) {
                            changed = true;
                            for (s, n) in notes {
                                self.notes.insert(s, n);
                            }
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        for &v in &vars {
            let Some(r) = self.r[v] else { continue };
            // A constant needs no range (its value is its range): an
            // unbounded one is checked where it is stored.
            if self.vars[v].is_const {
                continue;
            }
            if !r.bounded() {
                let (why, site, ctx) = match self.closed_form(v) {
                    Err(e) => e,
                    Ok(_) => (Why::Growth, self.vars[v].sites.last().copied(), None),
                };
                self.fail(v, site, why, ctx);
            } else if !r.fits(if self.exact.get() {
                semantics::MAX_BITS
            } else {
                self.vars[v].bits
            }) {
                // Beyond what it holds: 64 bits, 128 or 256 (LN-1403,
                // LN-1753, LN-1940); calculated exactly, beyond the widest.
                let last = self.vars[v].sites.last().copied();
                self.fail(v, last, Why::TooWide, None);
            }
        }
    }

    /// How many times a store can run in one life of `var`: the product
    /// of the pass bounds of the contexts around it, inside `var`'s block.
    fn passes(&self, s: usize, var: usize) -> (Big, Option<usize>) {
        let site = &self.sites[s];
        let mut n = Big::ONE;
        for &c in &site.ctxs {
            if self.vars[var].outer.contains(&c) {
                continue;
            }
            let ub = self
                .restarts_iv(c, &site.facts)
                .map_or(Big::ZERO, |iv| iv.hi);
            if ub >= INF {
                return (INF, Some(c));
            }
            n = mul_b(n, add_b(ub, 1));
        }
        (n, None)
    }

    /// `x + d` with clamps: the step's interval, and the values a clamp
    /// can reset it to.
    fn drift(&self, e: &Expr, var: usize, facts: &[Fact]) -> Option<(Iv, Option<Iv>)> {
        let is_self = |x: &Expr| match &x.kind {
            ExprKind::Name(n) => self.var_of(n) == Some(var),
            ExprKind::Index { base, .. } => self.var_of(base) == Some(var),
            _ => false,
        };
        if is_self(e) {
            return Some((Iv::point(0), None));
        }
        match &e.kind {
            // A collection with one more item holds what it held and the
            // item; one with an item less, only what it held.
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } if is_self(receiver) => match method.norm.as_str() {
                "add" if args.len() == 1 && !self.mentions(&args[0], var) => {
                    Some((Iv::point(0), Some(self.eval(&args[0], facts)?)))
                }
                "without_first" | "without_last" => Some((Iv::point(0), None)),
                _ => None,
            },
            ExprKind::Binary { op, lhs, rhs } => {
                let (l, r) = (self.mentions(lhs, var), self.mentions(rhs, var));
                match (op, l, r) {
                    (BinOp::Add, true, false) | (BinOp::Sub, true, false) => {
                        let (d, reset) = self.drift(lhs, var, facts)?;
                        let k = self.eval(rhs, facts)?;
                        let k = if *op == BinOp::Sub { k.neg() } else { k };
                        Some((d.add(k), reset.map(|x| x.add(k))))
                    }
                    (BinOp::Add, false, true) => {
                        let (d, reset) = self.drift(rhs, var, facts)?;
                        let k = self.eval(lhs, facts)?;
                        Some((d.add(k), reset.map(|x| x.add(k))))
                    }
                    _ => None,
                }
            }
            ExprKind::Call { callee, args }
                if matches!(callee.norm.as_str(), "minimum" | "maximum") && args.len() == 2 =>
            {
                let (a, b) = match (self.mentions(&args[0], var), self.mentions(&args[1], var)) {
                    (true, false) => (&args[0], &args[1]),
                    (false, true) => (&args[1], &args[0]),
                    _ => return None,
                };
                let (d, reset) = self.drift(a, var, facts)?;
                let k = self.eval(b, facts)?;
                Some((d, Some(reset.map_or(k, |x| x.hull(k)))))
            }
            _ => None,
        }
    }

    /// A variable's range from its stores: the hull of what they store
    /// when the variable itself is unbounded, plus, for each store that
    /// steps it (`x + d`), the step times how many times the store can run.
    /// The other variables' current ranges are used. Gives the range and a
    /// note per stepping store, or why it can't be calculated.
    #[allow(clippy::type_complexity)]
    fn closed_form(
        &mut self,
        v: usize,
    ) -> Result<(Iv, Vec<(usize, String)>), (Why, Option<usize>, Option<usize>)> {
        self.full = Some(v);
        self.ub_cache.borrow_mut().clear();
        let result = self.closed_form_inner(v);
        self.full = None;
        self.ub_cache.borrow_mut().clear();
        result
    }

    #[allow(clippy::type_complexity)]
    fn closed_form_inner(
        &self,
        v: usize,
    ) -> Result<(Iv, Vec<(usize, String)>), (Why, Option<usize>, Option<usize>)> {
        let sites = self.vars[v].sites.clone();
        let (mut lo, mut hi) = (INF, -INF);
        let (mut down, mut up) = (Big::ZERO, Big::ZERO);
        let mut notes = Vec::new();
        for &s in &sites {
            // Into a declared range, a store whose interval isn't known
            // may be any whole number (LN-1342), so it is never passed
            // over: an invariant inferred here leaves its check out. (For
            // `range ?`, `site_iv` gives a store no value reaches, such as
            // an empty queue's item, no interval, and one whose value isn't
            // known any whole number; LN-1370.)
            let site = &self.sites[s];
            let j = match self.vars[v].kind {
                VarKind::Declared(_) => self.store_iv(site.value, &site.facts),
                _ => self.site_iv(s),
            };
            let Some(j) = j else { continue };
            if j.lo > -INF {
                lo = lo.min(j.lo);
            }
            if j.hi < INF {
                hi = hi.max(j.hi);
            }
            if j.bounded() {
                continue;
            }
            if !self.mentions(site.value, v) {
                let why = if self.mentions_unbounded(site.value) {
                    Why::Depends
                } else {
                    Why::UnboundedInput
                };
                return Err((why, Some(s), None));
            }
            let Some((d, reset)) = self.drift(site.value, v, &site.facts) else {
                // It reads itself other than as a step: the store grows it
                // (`x * 10 + d`), whatever else it reads.
                return Err((Why::Growth, Some(s), None));
            };
            if !d.bounded() {
                return Err((Why::Depends, Some(s), None));
            }
            let (n, culprit) = self.passes(s, v);
            if let Some(r) = reset {
                lo = lo.min(r.lo);
                hi = hi.max(r.hi);
            }
            if j.hi >= INF && d.hi > 0 {
                if n >= INF {
                    return Err((Why::UnboundedLoop, Some(s), culprit));
                }
                up = add_b(up, mul_b(n, d.hi));
            }
            if j.lo <= -INF && d.lo < 0 {
                if n >= INF {
                    return Err((Why::UnboundedLoop, Some(s), culprit));
                }
                down = add_b(down, mul_b(n, -d.lo));
            }
            let ctxs: Vec<String> = site
                .ctxs
                .iter()
                .filter(|c| !self.vars[v].outer.contains(c) && self.ctx_ub(**c) > 0)
                .map(|&c| self.ctxs[c].name.text.clone())
                .collect();
            notes.push((
                s,
                format!(
                    "`{}` (line {}): a step of {}, at most {} times (passes of {})",
                    show(site.value),
                    site.value.span.line,
                    d.show(),
                    if n >= INF {
                        "unbounded".to_string()
                    } else {
                        n.to_string()
                    },
                    ctxs.join(" x ")
                ),
            ));
        }
        if lo > hi {
            return Err((Why::Growth, sites.last().copied(), None));
        }
        let iv = Iv::new(add_b(lo, -down), add_b(hi, up));
        if !iv.bounded() {
            // A clamp or a store with no bound: name the store.
            let culprit = sites
                .iter()
                .copied()
                .find(|&s| self.mentions_unbounded(self.sites[s].value))
                .map(|s| (Why::Depends, s))
                .or_else(|| {
                    sites
                        .iter()
                        .copied()
                        .find(|&s| self.site_iv(s).is_some_and(|j| !j.bounded()))
                        .map(|s| (Why::UnboundedInput, s))
                });
            return Err(match culprit {
                Some((why, s)) => (why, Some(s), None),
                None => (Why::UnboundedInput, sites.last().copied(), None),
            });
        }
        Ok((iv, notes))
    }

    /// Does `e` read a calculated variable whose range is still unbounded
    /// (other than the one being calculated)?
    fn mentions_unbounded(&self, e: &Expr) -> bool {
        let mut found = false;
        self.each_name(e, &mut |n| {
            if let Some(w) = self.var_of(n) {
                if Some(w) != self.full
                    && matches!(self.vars[w].kind, VarKind::Calc)
                    && self.r[w].is_some_and(|r| !r.bounded())
                {
                    found = true;
                }
            }
        });
        found
    }

    fn fail(&mut self, v: usize, s: Option<usize>, why: Why, culprit: Option<usize>) {
        let calculated = self.r[v];
        if let (Why::TooWide, Some(iv)) = (why, calculated) {
            self.too_wide_ranges.insert(v, iv);
        }
        self.r[v] = Some(Iv::full());
        self.frozen[v] = true;
        if self.failures.iter().any(|(w, _)| *w == v) {
            return;
        }
        self.failures.push((v, why));
        let var = &self.vars[v];
        let name = var.name.text.clone();
        let decl_line = var.name.span.line;
        let store = s.map(|s| {
            let site = &self.sites[s];
            (show(site.value), site.value.span)
        });
        // The loop a store is in, if any: a store outside one runs once
        // (LN-1495).
        let in_loop = s.and_then(|s| {
            self.sites[s]
                .ctxs
                .iter()
                .rev()
                .find(|&&c| !self.ctxs[c].restarts.is_empty() || self.ctxs[c].each.is_some())
                .map(|&c| self.ctxs[c].name.text.clone())
        });
        let (msg, help) = match (why, &store) {
            (Why::UnboundedLoop, Some((text, span))) => {
                let ctx = culprit.map_or("a context".to_string(), |c| {
                    format!("`{}`", self.ctxs[c].name.text)
                });
                (
                    format!(
                        "the range of `{name}` can't be calculated: `{text}` (line {}) moves it on every pass of {ctx}, and nothing bounds how many passes there are",
                        span.line
                    ),
                    format!(
                        "declare a range, `variable {name} range LOW .. HIGH := ...;` (checked where it is stored), or bound the loop: `start {c} if {c}.restarts() < N`, a for-each over an array, or a counter compared with a limit on the start line (`if i__count_i < LIMIT__COUNT_I`) and stepped on every pass",
                        c = culprit.map_or("loop_x".to_string(), |c| self.ctxs[c].name.text.clone())
                    ),
                )
            }
            (Why::Growth, Some((text, span))) => (
                // A store outside a loop runs once (LN-1495).
                match in_loop {
                    Some(l) => format!(
                        "the range of `{name}` can't be calculated: `{text}` (line {}) can make it grow on every pass of `{l}`",
                        span.line
                    ),
                    None => format!(
                        "the range of `{name}` can't be calculated: `{text}` (line {}) computes it from itself by other than `+` or `-`",
                        span.line
                    ),
                },
                format!(
                    "declare a range, `variable {name} range LOW .. HIGH := ...;`, checked where it is stored; only `x + d` and `x - d` (or a clamp with `minimum`/`maximum`) in a bounded loop are calculated"
                ),
            ),
            (Why::Depends, Some((text, span))) => (
                format!(
                    "the range of `{name}` can't be calculated: `{text}` (line {}) uses a value whose range can't be calculated either",
                    span.line
                ),
                "declare that value's range first, or declare this one: `range LOW .. HIGH`".to_string(),
            ),
            (Why::UnboundedInput, Some((text, span))) => (
                format!(
                    "the range of `{name}` can't be calculated: `{text}` (line {}) has no bound",
                    span.line
                ),
                format!(
                    "declare a range, `variable {name} range LOW .. HIGH := ...;`; the value is then checked where it is stored (the length of an array parameter isn't known when compiling, and a value from outside, such as `parse_integer()`, can be any 64-bit number)"
                ),
            ),
            (Why::TooWide, _) => too_wide(
                &name,
                calculated,
                if self.exact.get() {
                    semantics::MAX_BITS
                } else {
                    var.bits
                },
            ),
            (_, None) => (
                format!("the range of `{name}` (line {decl_line}) can't be calculated"),
                format!("declare a range: `variable {name} range LOW .. HIGH := ...;`"),
            ),
        };
        if !self.quiet {
            self.diags
                .push(Diagnostic::error("L0723", var.name.span, msg).with_help(help));
        }
    }

    /// The `range ?` locals narrower than the widest whose range couldn't
    /// be calculated, or passes what they hold, calculated again with
    /// every calculation exact, as it is once a local holds more bits and
    /// what is stored into it is done in as many (LN-1753, LN-1572,
    /// LN-1745, LN-1940). One whose range then passes what it holds and
    /// fits a wider width holds the narrowest that holds it (`widen`: the
    /// program is checked again with it so); one whose range is then
    /// calculated but passes the widest is said to. The ranges are put
    /// back after.
    fn speculate_wide(&mut self) {
        let failed: Vec<usize> = self
            .failures
            .iter()
            .map(|(v, _)| *v)
            .filter(|&v| {
                let var = &self.vars[v];
                matches!(var.kind, VarKind::Calc) && !var.is_const && var.bits < semantics::MAX_BITS
            })
            .collect();
        if failed.is_empty() {
            return;
        }
        let saved = (
            self.r.clone(),
            self.frozen.clone(),
            self.notes.clone(),
            std::mem::take(&mut self.failures),
            self.diags.len(),
            self.quiet,
        );
        self.quiet = true;
        self.exact.set(true);
        self.ub_cache.borrow_mut().clear();
        for v in self.calc_vars() {
            self.r[v] = None;
        }
        self.solve();
        let mut beyond = Vec::new();
        for &v in &failed {
            let why = self.failures.iter().find(|(w, _)| *w == v).map(|f| f.1);
            match (why, self.r[v]) {
                (None, Some(r)) if !r.fits(self.vars[v].bits) => {
                    if let Some(Some(w)) = r.wide_width() {
                        self.widen.push((self.vars[v].name.span, w));
                    }
                }
                (Some(Why::TooWide), _) => {
                    if let Some(iv) = self.too_wide_ranges.get(&v) {
                        beyond.push((v, *iv));
                    }
                }
                _ => {}
            }
        }
        self.exact.set(false);
        let (r, frozen, notes, failures, n, quiet) = saved;
        self.r = r;
        self.frozen = frozen;
        self.notes = notes;
        self.failures = failures;
        self.diags.truncate(n);
        self.quiet = quiet;
        self.ub_cache.borrow_mut().clear();
        // Calculated exactly, but beyond the widest: said so, rather than
        // that it couldn't be calculated at 64.
        for (v, iv) in beyond {
            let name = self.vars[v].name.clone();
            let (msg, help) = too_wide(&name.text, Some(iv), semantics::MAX_BITS);
            if let Some(d) = self
                .diags
                .iter_mut()
                .find(|d| d.code == "L0723" && d.span == name.span)
            {
                d.message = msg;
                d.help = Some(help);
            }
            if let Some(f) = self.failures.iter_mut().find(|(w, _)| *w == v) {
                f.1 = Why::TooWide;
            }
        }
    }

    // ----- deciding the checks ----------------------------------------------------

    /// Which brackets of each view the ranges prove inside their
    /// dimensions (R100): a start in `0..=n` and a length up to what is
    /// left, or an index in `0..n`, for every value the intervals allow.
    fn decide_views(&self, report: &mut Report) -> Vec<Diagnostic> {
        let mut certain = Vec::new();
        for (e, facts) in &self.views {
            let ExprKind::View {
                base,
                start,
                length,
                rest,
            } = &e.kind
            else {
                continue;
            };
            let mut brackets: Vec<(&Expr, Option<Option<&Expr>>)> =
                vec![(start, Some(length.as_deref()))];
            for p in rest {
                brackets.push((&p.start, p.length.as_ref().map(|l| l.as_ref())));
            }
            let dims = self.dim_ivs(base, facts);
            let a = self.array_var(base);
            let name = show(base);
            let mut whys: Vec<String> = Vec::new();
            for (k, (s, l)) in brackets.into_iter().enumerate() {
                // The fewest elements the dimension can have.
                let n = dims.get(k).map_or(0, |d| d.lo.min(INF - 1).clamp_i128());
                let related = |parts: &[&Expr], limit: i128| {
                    if k != 0 {
                        return None;
                    }
                    a.and_then(|a| self.sum_within(parts, a, limit, facts))
                        .or_else(|| self.rel_within(parts, base, limit, facts))
                };
                let nonneg = |x: &Expr, iv: Iv| iv.lo >= 0 || self.rel_nonneg(x, facts).is_some();
                let si = self.eval(s, facts);
                if let Some(d) = self.view_past(e, &name, dims.get(k), si, l, facts) {
                    certain.push(d);
                }
                let (start_ok, length_ok) = match (si, l) {
                    (None, _) => {
                        whys.push(self.unknown_why(s, facts));
                        (None, None)
                    }
                    (Some(si), None) => {
                        let ok = if si.lo >= 0 && si.hi < n {
                            Some(format!(
                                "the index is {}, inside 0 to {} (`lane ranges`)",
                                show_iv(si),
                                n - 1
                            ))
                        } else if nonneg(s, si) {
                            related(&[s], -1)
                        } else {
                            None
                        };
                        if ok.is_none() {
                            whys.push(self.view_why("index", s, si, n, &name));
                        }
                        (ok, None)
                    }
                    (Some(si), Some(l)) => {
                        let start_ok = if si.lo >= 0 && si.hi <= n {
                            Some(format!(
                                "the start is {}, inside 0 to {n} (`lane ranges`)",
                                show_iv(si)
                            ))
                        } else if nonneg(s, si) {
                            related(&[s], 0)
                        } else {
                            None
                        };
                        if start_ok.is_none() {
                            whys.push(self.view_why("start", s, si, n, &name));
                        }
                        let length_ok = l.and_then(|l| {
                            let li = self.eval(l, facts)?;
                            if start_ok.is_none() || !nonneg(l, li) {
                                return None;
                            }
                            if si.hi + li.hi <= n {
                                return Some(format!(
                                    "the start is {} and the length {}, which end inside an array of {n} (`lane ranges`)",
                                    show_iv(si),
                                    show_iv(li)
                                ));
                            }
                            related(&[s, l], 0)
                        });
                        if let (Some(l), None) = (l, &length_ok) {
                            whys.push(match self.eval(l, facts) {
                                Some(li) => format!(
                                    "the view `{}` may end past `{name}`: its start may be {} and its length `{}` {}, but `{name}` may have only {n} element(s), and no condition relates them to its length",
                                    show(e),
                                    si.show(),
                                    show(l),
                                    li.show()
                                ),
                                None => self.unknown_why(l, facts),
                            });
                        }
                        (start_ok, length_ok)
                    }
                };
                // A view read on several paths (or copied by a desugaring)
                // is proved only if it is on every one.
                let span = e.span;
                match report
                    .views
                    .iter_mut()
                    .find(|v| v.span == span && v.bracket == k)
                {
                    Some(v) => {
                        if start_ok.is_none() {
                            v.start = None;
                        }
                        if length_ok.is_none() {
                            v.length = None;
                        }
                    }
                    None => report.views.push(ViewProof {
                        span,
                        bracket: k,
                        start: start_ok,
                        length: length_ok,
                    }),
                }
            }
            if let Some(why) = whys.into_iter().next() {
                report.view_whys.entry(e.span).or_insert(why);
            }
        }
        certain
    }

    /// L0726: a view's bracket is outside a dimension whose size is known
    /// whatever the program does, so the view always stops the program
    /// (LN-431), as L0724 is for a store. `l` is the bracket's length:
    /// `None` for an index, `Some(None)` to the end.
    fn view_past(
        &self,
        e: &Expr,
        name: &str,
        dim: Option<&Iv>,
        si: Option<Iv>,
        l: Option<Option<&Expr>>,
        facts: &[Fact],
    ) -> Option<Diagnostic> {
        let n = dim.filter(|d| d.lo == d.hi && d.hi < INF)?.lo;
        let si = si.filter(|s| s.bounded())?;
        let li = l.flatten().and_then(|l| self.eval(l, facts));
        let what = match l {
            None if si.lo >= n || si.hi < 0 => format!("its index is {}", show_iv(si)),
            Some(_) if si.lo > n || si.hi < 0 => format!("its start is {}", show_iv(si)),
            Some(Some(_)) => match li.filter(|li| li.bounded()) {
                Some(li) if li.hi < 0 => format!("its length is {}", show_iv(li)),
                Some(li) if si.lo + li.lo > n => format!(
                    "it starts at {} and its length is {}",
                    show_iv(si),
                    show_iv(li)
                ),
                _ => return None,
            },
            _ => return None,
        };
        if self.quiet {
            return None;
        }
        Some(
            Diagnostic::error(
                "L0726",
                e.span,
                format!(
                    "the view `{}` always goes past `{name}`: {what}, but that dimension of `{name}` has {n} element(s)",
                    show(e)
                ),
            )
            .with_help("take a view inside the array, or declare the array large enough"),
        )
    }

    /// Why a view's start or index isn't proved inside its dimension.
    fn view_why(&self, part: &str, s: &Expr, si: Iv, n: i128, name: &str) -> String {
        if si.hi < 0 || si.lo < 0 {
            return format!(
                "the view's {part} `{}` may be {}, below 0",
                show(s),
                show_iv(si)
            );
        }
        if n == 0 {
            return format!(
                "the size of `{name}` isn't known when compiling (an array parameter some call doesn't size, a view, or an argument), so the view's {part} `{}` ({}) can't be proved inside it",
                show(s),
                si.show()
            );
        }
        format!(
            "the view's {part} `{}` may be {}, but `{name}` may have only {n} element(s), and no condition relates it to its length",
            show(s),
            si.show()
        )
    }

    /// Prove each overflow, division, and bounds check from the operands'
    /// intervals (R86, R100), or say why it can't be.
    /// Contracts (LN-206): each callee's `-- requires` at each call, with
    /// the arguments put in for its parameters, and each `-- ensures` at
    /// every `return`, with the returned value put in for the result. The
    /// same intervals as the checks (5.2a), so a condition is shown when
    /// it holds for every value the intervals allow.
    fn decide_contracts(&self, report: &mut Report) {
        for (callee, args, facts, span) in &self.contract_calls {
            let Some((params, requires)) = self.g.requires.get(callee) else {
                continue;
            };
            let sub: HashMap<String, &Expr> = params
                .iter()
                .cloned()
                .zip(args.iter().map(|a| &**a))
                .collect();
            let name = self
                .g
                .fns
                .get(callee)
                .map_or(callee.clone(), |f| f.text.clone());
            for c in requires {
                let (proof, why, certificate) = match self.holds(c, &sub, facts) {
                    Ok(p) => (Some(p), String::new(), None),
                    // What the fixed rules leave open, the decision
                    // procedure may show (prover phase 3).
                    Err(w) => match self.decide_line(c, &sub, facts, true) {
                        Ok((p, cert)) => (Some(p), String::new(), Some(cert)),
                        Err(v) => {
                            // The condition in the caller's own words
                            // (LN-1496), when its arguments aren't the
                            // parameters' names.
                            let here = shown(&substituted(c, &sub));
                            if here == shown(c) {
                                (None, format!("{w}; {v}"), None)
                            } else {
                                (
                                    None,
                                    format!("with this call's arguments it is `{here}`: {w}; {v}"),
                                    None,
                                )
                            }
                        }
                    },
                };
                report.contracts.push(ContractEntry {
                    span: *span,
                    kind: ContractKind::Requires,
                    function: name.clone(),
                    text: shown(c),
                    proof,
                    why,
                    certificate,
                });
            }
        }
        let (ensures, result) = &self.ensures;
        let fname = self
            .title
            .split_once(' ')
            .map_or(self.title.clone(), |(_, n)| n.to_string());
        for c in ensures {
            let mut verdict: Result<Vec<String>, String> = Ok(Vec::new());
            let mut certs: Vec<String> = Vec::new();
            for (v, facts) in &self.returns {
                let mut sub: HashMap<String, &Expr> = HashMap::new();
                if let Some(r) = result {
                    sub.insert(r.clone(), *v);
                }
                // The fixed rules first, then the decision procedure
                // (prover phase 3).
                let here = self.holds(c, &sub, facts).or_else(|w| {
                    match self.decide_line(c, &sub, facts, false) {
                        Ok((p, cert)) => {
                            certs.push(cert);
                            Ok(p)
                        }
                        Err(v) => Err(format!("{w}; {v}")),
                    }
                });
                verdict = match (verdict, here) {
                    (Ok(mut all), Ok(p)) => {
                        if !all.contains(&p) {
                            all.push(p);
                        }
                        Ok(all)
                    }
                    (Err(w), _) | (_, Err(w)) => Err(w),
                };
            }
            let (proof, why) = match verdict {
                Ok(all) if !all.is_empty() => (
                    Some(format!("at every `return`: {}", all.join("; "))),
                    String::new(),
                ),
                Ok(_) => (None, "no `return` gives a value to check".to_string()),
                Err(w) => (None, w),
            };
            report.contracts.push(ContractEntry {
                span: c.span,
                kind: ContractKind::Ensures,
                function: fname.clone(),
                text: shown(c),
                certificate: (proof.is_some() && !certs.is_empty()).then(|| certs.join(NEXT)),
                proof,
                why,
            });
        }
    }

    /// A recursive routine's measures (R5, LN-065, LN-773): each at least
    /// 0 as it is called, from its parameters' ranges and what its
    /// `-- requires` give; and at each call of its cycle, the callee's
    /// measures (its parameters standing for the arguments) smaller than
    /// this routine's, in order: the first smaller, or equal and the next
    /// smaller, and so on, as SPARK's `Subprogram_Variant` and Dafny's
    /// `decreases` compare a list. Each difference is written as a sum of
    /// terms, so equal terms cancel (`n__count_i` against `n__count_i - 1__count_i`
    /// leaves 1, `m__count_i` against itself 0), and the rest is bounded by
    /// the intervals known at the call. The list is smaller where the
    /// first difference that is at least 1 comes after differences that
    /// are each at least 0 (each one either smaller, which settles it, or
    /// equal, which passes to the next). All are read where the call is:
    /// a parameter never changes (R37).
    fn decide_recursion(&mut self, report: &mut Report) {
        let Some((own_name, _, own)) = self.g.measures.get(&self.routine) else {
            return;
        };
        if let Some((ms, facts)) = &self.entry_measure {
            self.measure_iv.clear();
            for m in ms.iter() {
                let iv = self.eval(m, facts);
                self.measure_iv.push(iv);
                let (proof, why) = match iv {
                    Some(iv) if iv.lo >= 0 => (
                        Some(format!("`{}` is {} as it is called", shown(m), show_iv(iv))),
                        String::new(),
                    ),
                    Some(iv) => (
                        None,
                        format!("`{}` may be {} as it is called", shown(m), show_iv(iv)),
                    ),
                    None => (
                        None,
                        format!("the ranges give no interval for `{}`", shown(m)),
                    ),
                };
                report.contracts.push(ContractEntry {
                    span: m.span,
                    kind: ContractKind::Measure,
                    function: own_name.clone(),
                    text: format!("{} >= 0", shown(m)),
                    proof,
                    why,
                    certificate: None,
                });
            }
        }
        for (callee, args, facts, span) in &self.rec_calls {
            let Some((callee_name, params, theirs)) = self.g.measures.get(callee) else {
                continue;
            };
            let sub: HashMap<String, &Expr> = params
                .iter()
                .cloned()
                .zip(args.iter().map(|a| &**a))
                .collect();
            let text = if own.len() > 1 {
                format!(
                    "the measures of `{callee_name}` at this call are smaller in order than `{own_name}`'s"
                )
            } else {
                format!(
                    "the measure of `{callee_name}` at this call is smaller than `{own_name}`'s"
                )
            };
            // Each pair's difference, in order, until one is at least 1.
            let mut settled: Result<Vec<String>, String> = Err(String::new());
            let mut equal = Vec::new();
            for (k, (o, t)) in own.iter().zip(theirs.iter()).enumerate() {
                let none = HashMap::new();
                let mut lin = Lin::default();
                let ok = self.lin(o, &none, 1, &mut lin) && self.lin(t, &sub, -1, &mut lin);
                let mut iv = Some(Iv::point(lin.k));
                if ok {
                    for (_, (coeff, e, with_sub)) in &lin.terms {
                        let v = if *with_sub {
                            self.eval_sub(e, &sub, facts)
                        } else {
                            self.eval(e, facts)
                        };
                        iv = match (iv, v) {
                            (Some(a), Some(v)) => Some(a.add(v.mul(Iv::point(*coeff)))),
                            _ => None,
                        };
                    }
                }
                let pair = format!(
                    "this routine's `{}` less the callee's `{}`, with the arguments put in,",
                    shown(o),
                    shown(t)
                );
                match (ok, iv) {
                    (true, Some(d)) if d.lo >= 1 => {
                        equal.push(format!("{pair} is {}", show_iv(d)));
                        settled = Ok(equal);
                        break;
                    }
                    (true, Some(d)) if d.lo >= 0 && k + 1 < own.len() => {
                        equal.push(format!("{pair} is {}", show_iv(d)));
                    }
                    (true, Some(d)) => {
                        settled = Err(format!("{pair} may be {}", show_iv(d)));
                        break;
                    }
                    _ => {
                        settled = Err(format!("{pair} isn't a sum the ranges can bound"));
                        break;
                    }
                }
            }
            let (proof, why) = match settled {
                Ok(steps) => (Some(steps.join("; ")), String::new()),
                Err(why) => (None, why),
            };
            report.contracts.push(ContractEntry {
                span: *span,
                kind: ContractKind::Measure,
                function: callee_name.clone(),
                text,
                proof,
                why,
                certificate: None,
            });
        }
    }

    /// Add `coeff` times `e` to `out`, as a sum of terms (each name in
    /// `sub` standing for its argument): `+`, `-`, negation, and `*` by a
    /// constant are opened up; constants fold; anything else is a term,
    /// keyed by its text. `false` if a coefficient leaves 64 bits.
    fn lin<'e>(
        &self,
        e: &'e Expr,
        sub: &HashMap<String, &'e Expr>,
        coeff: i128,
        out: &mut Lin<'e>,
    ) -> bool {
        let fits = |v: i128| v.unsigned_abs() < 1u128 << 62;
        if !fits(coeff) {
            return false;
        }
        if let Some(v) = self.fold(e) {
            out.k = match coeff.checked_mul(v).and_then(|x| out.k.checked_add(x)) {
                Some(k) if fits(k) => k,
                _ => return false,
            };
            return true;
        }
        match &e.kind {
            ExprKind::Name(n) if sub.contains_key(&n.norm) => {
                let none = HashMap::new();
                self.lin(sub[&n.norm], &none, coeff, out)
            }
            // A chain from the highest of its nodes that folds (or its left
            // end), in a loop (LN-758).
            ExprKind::Binary { op: BinOp::Add, .. } => {
                let (base, nodes) = e.chain();
                let folds = self
                    .folding_prefix(base, &nodes)
                    .filter(|&i| i + 1 < nodes.len());
                let (first, from) = match folds {
                    Some(i) => (nodes[i], i + 1),
                    None => (base, 0),
                };
                if !self.lin(first, sub, coeff, out) {
                    return false;
                }
                nodes[from..].iter().all(|n| match &n.kind {
                    ExprKind::Binary { rhs, .. } => self.lin(rhs, sub, coeff, out),
                    _ => true,
                })
            }
            ExprKind::Binary {
                op: BinOp::Sub,
                lhs,
                rhs,
            } => self.lin(lhs, sub, coeff, out) && self.lin(rhs, sub, -coeff, out),
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => self.lin(operand, sub, -coeff, out),
            ExprKind::Binary {
                op: BinOp::Mul,
                lhs,
                rhs,
            } if self.fold(lhs).is_some() || self.fold(rhs).is_some() => {
                let (k, x) = match self.fold(lhs) {
                    Some(k) => (k, rhs),
                    None => (self.fold(rhs).unwrap_or(0), lhs),
                };
                match coeff.checked_mul(k) {
                    Some(c) => self.lin(x, sub, c, out),
                    None => false,
                }
            }
            _ => {
                let with_sub = self.mentions_any(e, sub);
                let key = format!("{}{}", if with_sub { "callee " } else { "" }, shown(e));
                let t = out.terms.entry(key).or_insert((0, e, with_sub));
                t.0 = match t.0.checked_add(coeff) {
                    Some(c) if fits(c) => c,
                    _ => return false,
                };
                true
            }
        }
    }

    /// Does the condition `c` hold wherever the facts hold, with each name
    /// in `sub` standing for its expression? `Ok` with the reason, or
    /// `Err` with why the intervals can't show it. Conditions of `and`,
    /// `or`, `not`, and comparisons of whole numbers; `true`.
    fn holds(
        &self,
        c: &Expr,
        sub: &HashMap<String, &Expr>,
        facts: &[Fact],
    ) -> Result<String, String> {
        match &c.kind {
            ExprKind::Bool(true) => Ok("`true`".into()),
            ExprKind::Binary {
                op: BinOp::And,
                lhs,
                rhs,
            } => {
                let a = self.holds(lhs, sub, facts)?;
                let b = self.holds(rhs, sub, facts)?;
                Ok(format!("{a}, and {b}"))
            }
            ExprKind::Binary {
                op: BinOp::Or,
                lhs,
                rhs,
            } => match self.holds(lhs, sub, facts) {
                Ok(a) => Ok(a),
                Err(w) => self
                    .holds(rhs, sub, facts)
                    .map_err(|v| format!("{w}; and {v}")),
            },
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => match &operand.kind {
                ExprKind::Binary { op, lhs, rhs } => {
                    let not = match op {
                        BinOp::Lt => BinOp::Ge,
                        BinOp::Le => BinOp::Gt,
                        BinOp::Gt => BinOp::Le,
                        BinOp::Ge => BinOp::Lt,
                        BinOp::Eq => BinOp::Ne,
                        BinOp::Ne => BinOp::Eq,
                        _ => {
                            return Err(format!(
                                "`{}` isn't a comparison the ranges can show",
                                shown(c)
                            ))
                        }
                    };
                    self.compare(c, not, lhs, rhs, sub, facts)
                }
                _ => Err(format!(
                    "`{}` isn't a comparison the ranges can show",
                    shown(c)
                )),
            },
            ExprKind::Binary { op, lhs, rhs } => self.compare(c, *op, lhs, rhs, sub, facts),
            _ => Err(format!(
                "`{}` isn't a comparison of whole numbers, which is what the ranges can show",
                shown(c)
            )),
        }
    }

    /// `lhs rel rhs` for every value the intervals allow.
    fn compare(
        &self,
        c: &Expr,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        sub: &HashMap<String, &Expr>,
        facts: &[Fact],
    ) -> Result<String, String> {
        if !matches!(
            op,
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne
        ) {
            return Err(format!(
                "`{}` isn't a comparison the ranges can show",
                shown(c)
            ));
        }
        let a = self.eval_sub(lhs, sub, facts);
        let b = self.eval_sub(rhs, sub, facts);
        let rel = || {
            self.rel_compare(op, lhs, rhs, sub, facts)
                .map(|why| format!("`{}`: {why}", shown(c)))
        };
        let (Some(a), Some(b)) = (a, b) else {
            if let Some(p) = rel() {
                return Ok(p);
            }
            return Err(format!(
                "`{}`: the ranges give no interval for {}",
                shown(c),
                if a.is_none() { shown(lhs) } else { shown(rhs) }
            ));
        };
        let ok = match op {
            BinOp::Lt => a.hi < b.lo,
            BinOp::Le => a.hi <= b.lo,
            BinOp::Gt => a.lo > b.hi,
            BinOp::Ge => a.lo >= b.hi,
            BinOp::Eq => a.lo == a.hi && b.lo == b.hi && a.lo == b.lo,
            _ => a.hi < b.lo || b.hi < a.lo,
        };
        let shown_c = shown(c);
        if ok {
            Ok(format!(
                "`{shown_c}`: {} against {}",
                show_iv(a),
                show_iv(b)
            ))
        } else if let Some(p) = rel() {
            Ok(p)
        } else {
            Err(format!(
                "`{shown_c}`: the left side may be {} and the right {}",
                show_iv(a),
                show_iv(b)
            ))
        }
    }

    /// The interval of `e`, with each name in `sub` standing for its
    /// expression (a callee's parameter for its argument, a result for the
    /// value returned), evaluated with what is known here.
    fn eval_sub(&self, e: &Expr, sub: &HashMap<String, &Expr>, facts: &[Fact]) -> Option<Iv> {
        let param = |b: &Expr| match &b.kind {
            ExprKind::Name(n) => sub.get(&n.norm).copied(),
            _ => None,
        };
        match &e.kind {
            ExprKind::Name(n) => match sub.get(&n.norm) {
                Some(a) => self.eval(a, facts),
                None if sub.is_empty() || self.var_of(n).is_some() => self.eval(e, facts),
                None => self.g.consts.get(&n.norm).map(|k| Iv::point(*k)),
            },
            ExprKind::Length { base, used } => {
                let len = match param(base) {
                    Some(a) => self.length(a, facts),
                    None if self.mentions_any(base, sub) => return None,
                    None => self.length(base, facts),
                };
                Some(if *used { Iv::new(0, len.hi) } else { len })
            }
            // A later dimension's length, `grid.y.capacity()`: the
            // argument's (LN-1772).
            ExprKind::DimLength { base, dim, .. } => {
                let of = match param(base) {
                    Some(a) => a,
                    None if self.mentions_any(base, sub) => return None,
                    None => base,
                };
                Some(
                    self.dim_ivs(of, facts)
                        .get(*dim)
                        .copied()
                        .unwrap_or(self.unknown_len()),
                )
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => self.eval_sub(operand, sub, facts).map(Iv::neg),
            ExprKind::Binary { op, lhs, rhs } => {
                let (a, b) = (
                    self.eval_sub(lhs, sub, facts)?,
                    self.eval_sub(rhs, sub, facts)?,
                );
                match op {
                    BinOp::Add => Some(a.add(b)),
                    BinOp::Sub => Some(a.sub(b)),
                    BinOp::Mul => Some(a.mul(b)),
                    BinOp::Div(rounding) => a.div(b, *rounding),
                    // Two known whole numbers, neither negative: the
                    // remainder itself (`rem` and `mod` agree there).
                    BinOp::Rem | BinOp::Mod
                        if a.lo == a.hi && b.lo == b.hi && a.lo >= 0 && b.lo > 0 =>
                    {
                        Some(Iv::point(a.lo.to_i128()? % b.lo.to_i128()?))
                    }
                    // A remainder the stride decides (`congruence.rs`).
                    BinOp::Rem | BinOp::Mod
                        if b.lo == b.hi
                            && (*op == BinOp::Mod || a.lo >= 0)
                            && b.lo
                                .to_i128()
                                .is_some_and(|m| self.sub_cong(lhs, sub).rem(m).is_some()) =>
                    {
                        self.sub_cong(lhs, sub).rem(b.lo.to_i128()?).map(Iv::point)
                    }
                    BinOp::Rem => a.rem(b),
                    BinOp::Mod => a.modulo(b),
                    _ => None,
                }
            }
            ExprKind::Call { callee, args }
                if matches!(
                    callee.norm.as_str(),
                    "minimum" | "maximum" | "absolute_value"
                ) =>
            {
                let arg = |k: usize| args.get(k).and_then(|a| self.eval_sub(a, sub, facts));
                match callee.norm.as_str() {
                    "minimum" => Some(arg(0)?.min(arg(1)?)),
                    "maximum" => Some(arg(0)?.max(arg(1)?)),
                    _ => Some(arg(0)?.abs()),
                }
            }
            // A whole-number field holds its declared range whatever
            // record it is read from, which the base's name says (LN-1106).
            ExprKind::Field { .. } => self.eval(e, facts),
            _ if self.mentions_any(e, sub) => None,
            _ => self.eval(e, facts),
        }
    }

    /// Does `e` mention a name in `sub`?
    fn mentions_any(&self, e: &Expr, sub: &HashMap<String, &Expr>) -> bool {
        let mut found = false;
        self.each_name(e, &mut |n: &Name| found |= sub.contains_key(&n.norm));
        found
    }

    /// The checks each obligation needs, and the failures that are
    /// certain (R100, LN-1487): an index always outside an array whose
    /// length is known whatever the program does, a divisor always 0.
    fn decide_proofs(&self, report: &mut Report) -> Vec<Diagnostic> {
        let mut certain = Vec::new();
        let i64_min = i128::from(semantics::MIN);
        *self.memo.borrow_mut() = Some(HashMap::new());
        for (e, facts) in &self.obligations {
            let entry =
                |what: Obligation, span: Span, text: String, verdict: Result<String, String>| {
                    let (proof, why) = match verdict {
                        Ok(p) => (Some(p), String::new()),
                        Err(w) => (None, w),
                    };
                    ProofEntry {
                        span,
                        what,
                        text,
                        proof,
                        why,
                        outer: None,
                    }
                };
            let text = shown(e);
            // The width the operation is done in (LN-1403, LN-1940).
            let bits = self.bits(e);
            let least = if bits > 64 {
                -Big::pow2(bits - 1)
            } else {
                Big::from(i64_min)
            };
            match &e.kind {
                ExprKind::Binary { op, lhs, rhs } => {
                    let (a, b) = (self.eval(lhs, facts), self.eval(rhs, facts));
                    let fits = match (op, a, b) {
                        (_, None, _) => Err(self.unknown_why(lhs, facts)),
                        (_, _, None) => Err(self.unknown_why(rhs, facts)),
                        (BinOp::Div(_), Some(a), Some(b)) => {
                            // Only `MIN / -1` overflows a quotient.
                            if a.lo > least || b.lo > -1 || b.hi < -1 {
                                Ok(format!(
                                    "the dividend is {} and the divisor {}: the quotient fits {bits} bits",
                                    show_iv(a),
                                    show_iv(b)
                                ))
                            } else {
                                Err(format!(
                                    "the quotient may not fit {bits} bits: the dividend `{}` may be {} and the divisor `{}` may be -1",
                                    show(lhs),
                                    a.show(),
                                    show(rhs)
                                ))
                            }
                        }
                        (_, Some(a), Some(b)) => {
                            let r = match op {
                                BinOp::Add => a.add(b),
                                BinOp::Sub => a.sub(b),
                                _ => a.mul(b),
                            };
                            self.fits_verdict(r, &[(lhs, a), (rhs, b)], facts, bits)
                        }
                    };
                    if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_)) {
                        report.add_proof(entry(Obligation::Fits, e.span, text.clone(), fits));
                    }
                    if matches!(op, BinOp::Div(_) | BinOp::Rem | BinOp::Mod) {
                        if b.is_some_and(|b| b.lo == 0 && b.hi == 0) {
                            certain.push(
                                Diagnostic::error(
                                    "L0727",
                                    rhs.span,
                                    format!(
                                        "the divisor `{}` is always 0, so `{}` always stops the program (L1002)",
                                        show(rhs),
                                        op.symbol()
                                    ),
                                )
                                .with_help("divide by a value that can't be 0, or guard the division: `leave context_x if d__count_i == 0;`"),
                            );
                        }
                        let verdict = match b {
                            Some(b) if b.lo > 0 || b.hi < 0 => Ok(format!(
                                "the divisor `{}` is {}, never 0",
                                show(rhs),
                                show_iv(b)
                            )),
                            Some(b) => Err(format!(
                                "the divisor `{}` may be {}, which includes 0",
                                show(rhs),
                                b.show()
                            )),
                            None => Err(self.unknown_why(rhs, facts)),
                        };
                        report.add_proof(entry(Obligation::Divisor, e.span, text, verdict));
                    }
                }
                ExprKind::Unary { operand, .. } => {
                    let verdict = self.negate_verdict(operand, facts, bits);
                    report.add_proof(entry(Obligation::Fits, e.span, text, verdict));
                }
                ExprKind::Call { callee, args } if callee.norm == "argument" => {
                    let Some(k) = args.first() else { continue };
                    let verdict = match self.eval(k, facts) {
                        Some(i) if i.lo >= 0 || self.rel_nonneg(k, facts).is_some() => match self.sum_within(&[k], ARGUMENTS, -1, facts) {
                            Some(how) => Ok(format!(
                                "the position is at least {} and below `argument_count()`: {how}",
                                i.lo
                            )),
                            None => Err(format!(
                                "the position `{}` ({}) isn't known to be below `argument_count()`: no condition such as `if k < argument_count()` holds here",
                                show(k),
                                i.show()
                            )),
                        },
                        Some(i) => Err(format!(
                            "the position `{}` may be {}, below 0",
                            show(k),
                            i.show()
                        )),
                        None => Err(self.unknown_why(k, facts)),
                    };
                    report.add_proof(entry(Obligation::Argument, e.span, text, verdict));
                }
                ExprKind::Call { callee, args } if callee.norm == "square_root" => {
                    let Some(arg) = args.first() else { continue };
                    let verdict = match never_negative(arg, &self.g.nonneg_floats) {
                        Some(why) => Ok(format!("`{}` is never below zero: {why}", show(arg))),
                        None => Err(format!(
                            "`{}` may be below zero: floats have no ranges yet (LN-623), so only a square, a sum, product or quotient of values never below zero, a constant at least zero, or a square root is known not to be",
                            show(arg)
                        )),
                    };
                    report.add_proof(entry(Obligation::Root, e.span, text, verdict));
                }
                ExprKind::Call { args, .. } => {
                    let Some(arg) = args.first() else { continue };
                    let verdict = self.negate_verdict(arg, facts, bits);
                    report.add_proof(entry(Obligation::Fits, e.span, text, verdict));
                }
                ExprKind::Convert { value, .. } => {
                    let verdict = match (self.convert_operand(e, value, facts), self.eval(e, facts))
                    {
                        (Some(v), Some(r)) => self.fits_verdict(r, &[(value, v)], facts, bits),
                        _ => Err(self.unknown_why(value, facts)),
                    };
                    report.add_proof(entry(Obligation::Fits, e.span, text, verdict));
                }
                ExprKind::Index { base, indices } => {
                    let array = Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Name(base.clone()),
                        span: base.span,
                    };
                    self.index_proofs(e, &array, indices, facts, report, &mut certain);
                }
                ExprKind::Element { base, indices } => {
                    self.index_proofs(e, base, indices, facts, report, &mut certain);
                }
                _ => {}
            }
        }
        *self.memo.borrow_mut() = None;
        certain
    }

    /// The bounds checks of `array[indices...]`, one for each index.
    /// (`from_first` shows a position from the anchor, so a message never
    /// asks whether counting starts at 0 or 1, R99.)
    fn index_proofs(
        &self,
        whole: &Expr,
        array: &Expr,
        indices: &[Expr],
        facts: &[Fact],
        report: &mut Report,
        certain: &mut Vec<Diagnostic>,
    ) {
        let dims = self.dim_ivs(array, facts);
        let name = show(array);
        let a = self.array_var(array);
        for (k, ix) in indices.iter().enumerate() {
            let size = dims.get(k).copied().unwrap_or(self.unknown_len());
            // The index against the array's length, known here (k = 0).
            let related = |i: Iv| {
                if k != 0 || (i.lo < 0 && self.rel_nonneg(ix, facts).is_none()) {
                    return None;
                }
                a.and_then(|a| self.sum_within(&[ix], a, -1, facts))
                    .or_else(|| self.rel_within(&[ix], array, -1, facts))
            };
            // Always outside a dimension whose length is known whatever
            // the program does (R100, LN-1487), as a view's is (L0726).
            if let Some(i) = self.eval(ix, facts) {
                let known = size.lo == size.hi && size.hi < i128::from(semantics::MAX);
                if known && i.bounded() && (i.lo >= size.lo || i.hi < 0) {
                    certain.push(
                        Diagnostic::error(
                            "L0726",
                            whole.span,
                            format!(
                                "the index `{}` is always outside `{name}`: it is {}, and {}",
                                show(ix),
                                from_first(i),
                                if size.lo == 0 {
                                    format!("`{name}` has no elements")
                                } else {
                                    format!("the last position is {}", from_first(Iv::point(size.lo - 1)))
                                }
                            ),
                        )
                        .with_help("index inside the array, from `first` to `last`, or declare the array large enough"),
                    );
                }
            }
            let verdict = match self.eval(ix, facts) {
                None => Err(self.unknown_why(ix, facts)),
                Some(i) if i.lo >= 0 && i.hi < size.lo => Ok(format!(
                    "the index is {}, inside 0 to {} of `{name}` (`lane ranges`)",
                    show_iv(i),
                    size.lo - 1
                )),
                Some(i) if related(i).is_some() => Ok(format!(
                    "the index is at least {} and below the length of `{name}`: {}",
                    i.lo.max(Big::ZERO),
                    related(i).unwrap_or_default()
                )),
                Some(i) if i.hi < 0 => Err(format!(
                    "the index `{}` is {}, always below 0",
                    show(ix),
                    i.show()
                )),
                Some(i) if size.lo == 0 && size.hi >= i128::from(semantics::MAX) => Err(format!(
                    "the size of `{name}` isn't known when compiling (an array parameter some call doesn't size, or a view), so the index `{}` ({}) can't be proved inside it",
                    show(ix),
                    i.show()
                )),
                Some(i) if !i.bounded() || !i.fits64() => Err(format!(
                    "the index `{}` may be {}: {}",
                    show(ix),
                    i.show(),
                    self.unknown_why(ix, facts)
                )),
                Some(i) => Err(format!(
                    "the index `{}` may be {}, but `{name}` may have only {} element(s) in that dimension",
                    show(ix),
                    i.show(),
                    size.lo
                )),
            };
            let (proof, why) = match verdict {
                Ok(p) => (Some(p), String::new()),
                Err(w) => (None, w),
            };
            report.add_proof(ProofEntry {
                span: ix.span,
                what: Obligation::Index,
                text: show(ix),
                proof,
                why,
                outer: Some(whole.span),
            });
        }
    }

    /// Whether a result of interval `r` fits `bits` bits (64, 128 or 256),
    /// computed from these operands.
    fn fits_verdict(
        &self,
        r: Iv,
        operands: &[(&Expr, Iv)],
        facts: &[Fact],
        bits: u32,
    ) -> Result<String, String> {
        let fits = r.fits(bits);
        if fits {
            return Ok(format!(
                "the result is {}, inside {bits} bits (`lane ranges`)",
                show_iv(r)
            ));
        }
        for (x, iv) in operands {
            if !iv.fits(bits) {
                return Err(format!(
                    "`{}` may be {}: {}",
                    show(x),
                    iv.show(),
                    self.unknown_why(x, facts)
                ));
            }
        }
        Err(format!(
            "the result may be {}, beyond {bits} bits: the operands' ranges are too wide ({})",
            r.show(),
            operands
                .iter()
                .map(|(x, iv)| format!("`{}` is {}", show(x), iv.show()))
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }

    /// Unary minus or `absolute_value` of `x`: only the most negative
    /// number of `bits` bits has no negation of as many.
    fn negate_verdict(&self, x: &Expr, facts: &[Fact], bits: u32) -> Result<String, String> {
        let least = -Big::pow2(bits - 1);
        match self.eval(x, facts) {
            Some(v) if v.lo > least => Ok(format!(
                "`{}` is {}: its negation fits {bits} bits",
                show(x),
                show_iv(v)
            )),
            Some(v) => Err(format!(
                "`{}` may be {}, including the most negative {bits}-bit number, which has no {bits}-bit negation",
                show(x),
                v.show()
            )),
            None => Err(self.unknown_why(x, facts)),
        }
    }

    /// Why a value has no useful bound: the first part of it whose range
    /// isn't known or is unbounded, in plain words.
    fn unknown_why(&self, e: &Expr, facts: &[Fact]) -> String {
        let bad = |x: &Expr| self.eval(x, facts).is_none_or(|iv| !iv.fits64());
        // Down to the operand at fault, in a loop (LN-758).
        let mut e = e;
        loop {
            let next = match &e.kind {
                ExprKind::Binary { lhs, rhs, .. } if bad(lhs) => lhs,
                ExprKind::Binary { rhs, .. } if bad(rhs) => rhs,
                ExprKind::Unary { operand, .. } => operand,
                _ => break,
            };
            e = next;
        }
        match &e.kind {
            ExprKind::Binary { .. } => {
                format!("`{}` has no range stage 0 can calculate", show(e))
            }
            ExprKind::Name(n) => match self.var_of(n).map(|v| &self.vars[v].kind) {
                Some(VarKind::Calc) => format!(
                    "`{}` has no calculated range (`lane ranges` says why)",
                    n.text
                ),
                Some(VarKind::Declared(None)) => {
                    format!("`{}` has no declared range", n.text)
                }
                Some(VarKind::Plain) | None => match self.eval(e, facts) {
                    None => format!("`{}` isn't a whole number with a range", n.text),
                    Some(_) => format!("`{}` has no range that fits 64 bits", n.text),
                },
                _ => format!("`{}` has no range that fits 64 bits", n.text),
            },
            ExprKind::Length { base, .. } => format!(
                "the length of `{}` isn't known when compiling (an array parameter some call doesn't size, or a view)",
                show(base)
            ),
            ExprKind::Restarts(n) => format!(
                "`{}.restarts()` has no pass bound (no `restarts() < N`, for-each, or counter bounds it)",
                n.text
            ),
            ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
                format!("the result of `{}` has no range that fits 64 bits", callee.text)
            }
            _ => match self.eval(e, facts) {
                None => format!("the range of `{}` isn't known", show(e)),
                Some(iv) => format!("`{}` may be {}", show(e), iv.show()),
            },
        }
    }

    fn decide(&mut self, plan: &mut Plan, report: &mut Report) {
        self.proving.set(true);
        self.ub_cache.borrow_mut().clear();
        let past = self.decide_views(report);
        self.diags.extend(past);
        let mut certain = self.decide_proofs(report);
        certain.extend(self.decide_conditions());
        // One for each place, however many paths reach it.
        certain.sort_by_key(|d| (d.span.file, d.span.line, d.span.col));
        certain.dedup_by_key(|d| (d.span.file, d.span.line, d.span.col));
        if !self.quiet {
            self.diags.extend(certain);
        }
        let before = report.contracts.len();
        self.decide_contracts(report);
        // A precondition not shown at its call is an error in every build
        // (LN-601, owner 2026-11-27): the caller guards the call, or states
        // what it needs in its own `-- requires`.
        if !self.quiet && !UNSHOWN_HERE.with(|a| a.get()) {
            for c in &report.contracts[before..] {
                if c.kind == ContractKind::Requires && c.proof.is_none() {
                    self.diags.push(
                        Diagnostic::error(
                            "L0909",
                            c.span,
                            format!(
                                "the precondition `{}` of `{}` isn't shown at this call: {}",
                                c.text, c.function, c.why
                            ),
                        )
                        .with_help("guard the call (`leave context_x if n > LIMIT;`), narrow the arguments' declared ranges, pass arrays of declared sizes, or write what the caller needs as its own `-- requires`, so the ranges or the decision procedure show it (LN-601)"),
                    );
                }
            }
        }
        self.decide_recursion(report);
        self.decide_loops(report);
        self.decide_invariants(report);
        self.proving.set(false);
        self.ub_cache.borrow_mut().clear();
        // Loop invariants inferred for running sums and counters (LN-549):
        // a variable with a declared range whose stores, by the closed
        // form `range ?` uses (each step times the passes it can run,
        // `closed_form`), all stay inside that range.
        let mut inferred: HashMap<usize, (Iv, Vec<String>)> = HashMap::new();
        let mut asked: HashMap<usize, String> = HashMap::new();
        for v in 0..self.vars.len() {
            let VarKind::Declared(Some(range)) = self.vars[v].kind else {
                continue;
            };
            if self.vars[v].is_param || self.vars[v].sites.is_empty() || self.vars[v].rank > 0 {
                continue;
            }
            match self.closed_form(v) {
                Ok((iv, notes)) if range.contains(iv) => {
                    inferred.insert(v, (iv, notes.into_iter().map(|(_, n)| n).collect()));
                }
                Ok((iv, _)) => {
                    asked.insert(v, format!(
                        "the stores into `{}` reach {} by the passes the loops around them can make; a loop invariant that bounds it (`-- invariant {} <= ...;` first in the loop's block) would prove it (LN-549)",
                        self.vars[v].name.text,
                        iv.show(),
                        self.vars[v].name.text
                    ));
                }
                Err((Why::UnboundedLoop, _, Some(c))) => {
                    asked.insert(v, format!(
                        "`{}` moves on every pass of `{}`, whose passes nothing bounds; a loop invariant (`-- invariant {} <= ...;` first in its block) or a bound on the loop would prove it (LN-549)",
                        self.vars[v].name.text,
                        self.ctxs[c].name.text,
                        self.vars[v].name.text
                    ));
                }
                Err(_) => {}
            }
        }
        for s in 0..self.sites.len() {
            let site = self.sites[s].clone();
            let range = match site.dest {
                Dest::Fixed(iv) => iv,
                Dest::Var(v) => match &self.vars[v].kind {
                    VarKind::Declared(iv) => *iv,
                    _ => continue,
                },
            };
            let Some(range) = range else { continue };
            // An array or collection stored whole with no interval has no
            // items (an empty one); a single value with none is checked.
            let j = if site.aggregate {
                self.eval(site.value, &site.facts)
            } else {
                self.store_iv(site.value, &site.facts)
            };
            let text = show(site.value);
            let mut rel_proof: Option<String> = None;
            let mut rel_note: Option<String> = None;
            if site.aggregate {
                if let Some(j) = j {
                    if !range.contains(j) && !self.quiet {
                        self.diags.push(
                            Diagnostic::error(
                                "L0725",
                                site.value.span,
                                format!(
                                    "`{text}` holds {}, but {} takes {}: a whole array or collection is stored as it is, so its range must lie inside the destination's",
                                    j.show(),
                                    site.what,
                                    range.show()
                                ),
                            )
                            .with_help("declare matching ranges, or copy it item by item, so each item is checked where it is stored"),
                        );
                    }
                }
                continue;
            }
            let kept = match j {
                None => false,
                Some(j) if range.contains(j) => false,
                Some(j) if j.meet(range).is_none() => {
                    if !self.quiet {
                        self.diags.push(
                            Diagnostic::error(
                                "L0724",
                                site.value.span,
                                format!(
                                    "`{text}` is always outside the range of {}: it is {}, and the range is {}",
                                    site.what,
                                    j.show(),
                                    range.show()
                                ),
                            )
                            .with_help("store a value in the range, or widen the range"),
                        );
                    }
                    continue;
                }
                Some(j) => match self.rel_store(site.value, &site.facts, j, range) {
                    Some(why) => {
                        rel_proof = Some(why);
                        false
                    }
                    None => match site.dest {
                        Dest::Var(v) if inferred.contains_key(&v) => {
                            let (iv, notes) = &inferred[&v];
                            rel_proof = Some(format!(
                                "every value `{}` takes is {}, an invariant inferred from its stores ({})",
                                self.vars[v].name.text,
                                show_iv(*iv),
                                if notes.is_empty() {
                                    "none steps it".to_string()
                                } else {
                                    notes.join("; ")
                                }
                            ));
                            false
                        }
                        _ => true,
                    },
                },
            };
            if kept {
                plan.at.insert(
                    site.value as *const Expr as usize,
                    (
                        clamp_huge(range.lo),
                        clamp_huge(range.hi),
                        site.what.clone(),
                    ),
                );
            } else {
                rel_note = rel_proof.clone();
                let proof = match (j, rel_proof) {
                    (_, Some(why)) => format!(
                        "`{text}` is inside {} of {}: {why}",
                        range.show(),
                        site.what
                    ),
                    (Some(j), None) => format!(
                        "`{text}` is {}, inside {} of {}",
                        show_iv(j),
                        range.show(),
                        site.what
                    ),
                    (None, None) => format!("`{text}` is only `null`"),
                };
                plan.proved.insert(
                    site.value as *const Expr as usize,
                    (
                        clamp_huge(range.lo),
                        clamp_huge(range.hi),
                        site.what.clone(),
                        proof,
                    ),
                );
            }
            report.checks.push(CheckEntry {
                span: site.value.span,
                value: text,
                dest: site.what.clone(),
                range,
                interval: j,
                kept,
                hint: match site.dest {
                    Dest::Var(v) if kept => asked.get(&v).cloned().unwrap_or_default(),
                    _ if !kept => rel_note.unwrap_or_default(),
                    _ => String::new(),
                },
            });
        }
    }

    fn section(&self) -> Section {
        let mut vars = Vec::new();
        for (v, var) in self.vars.iter().enumerate() {
            let how = match (&var.kind, var.is_param, var.is_const) {
                (VarKind::Plain, ..) | (VarKind::Item(..), ..) => continue,
                (VarKind::Declared(_), true, _) => How::Parameter,
                (VarKind::Declared(_), false, _) => How::Declared,
                (VarKind::Calc, _, true) => How::Constant,
                (VarKind::Calc, _, false) => How::Calculated,
            };
            let failed = self.failures.iter().any(|(w, _)| *w == v);
            let how = if failed { How::Failed } else { how };
            let range = match &var.kind {
                VarKind::Declared(iv) => *iv,
                _ if failed => None,
                _ => self.r[v],
            };
            let mut sources = Vec::new();
            if matches!(var.kind, VarKind::Calc) && !failed {
                for &s in &var.sites {
                    let site = &self.sites[s];
                    let shown = show(site.value);
                    let iv = self.site_iv(s);
                    match (self.notes.get(&s), iv) {
                        (Some(note), _) => sources.push(note.clone()),
                        (_, Some(j)) => sources.push(format!(
                            "`{shown}` (line {}): {}",
                            site.value.span.line,
                            j.show()
                        )),
                        (_, None) => {
                            sources.push(format!("`{shown}` (line {}): null", site.value.span.line))
                        }
                    }
                }
            }
            vars.push(VarEntry {
                name: var.name.text.clone(),
                span: var.name.span,
                how,
                range,
                sources,
            });
        }
        if let Some((true, iv, _, _)) = &self.result {
            vars.insert(
                0,
                VarEntry {
                    name: "result".into(),
                    span: self.span,
                    how: How::Result,
                    range: *iv,
                    sources: Vec::new(),
                },
            );
        }
        Section {
            title: self.title.clone(),
            span: self.span,
            vars,
        }
    }
}

/// `e` with each parameter named in `sub` replaced by its argument (`show`
/// puts an operation in parentheses).
fn substituted(e: &Expr, sub: &HashMap<String, &Expr>) -> Expr {
    let mut out = e.clone();
    fn walk(e: &mut Expr, sub: &HashMap<String, &Expr>) {
        match &mut e.kind {
            ExprKind::Name(n) => {
                if let Some(a) = sub.get(&n.norm) {
                    *e = (*a).clone();
                }
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                walk(lhs, sub);
                walk(rhs, sub);
            }
            ExprKind::Unary { operand, .. } => walk(operand, sub),
            ExprKind::Call { args, .. } => {
                for a in args {
                    walk(a, sub);
                }
            }
            _ => {}
        }
    }
    walk(&mut out, sub);
    out
}

/// A checked expression as written, for a proof: a chain of more than
/// four operands shows its last three (`… + x + y + z`), so the proofs of
/// an n-operand chain take n steps to write, not n² (LN-474).
fn shown(e: &Expr) -> String {
    let ExprKind::Binary { op, .. } = &e.kind else {
        return show(e);
    };
    // Down the chain's left side, at most four steps.
    let mut last = Vec::new();
    let mut at = e;
    while let ExprKind::Binary { op: o, lhs, rhs } = &at.kind {
        if o != op || last.len() == 4 {
            break;
        }
        last.push(rhs.as_ref());
        at = lhs;
    }
    if last.len() < 4 || !matches!(&at.kind, ExprKind::Binary { op: o, .. } if o == op) {
        return show(e);
    }
    let sym = op.symbol();
    let tail: Vec<String> = last[..3].iter().rev().map(|x| show(x)).collect();
    format!("… {sym} {}", tail.join(&format!(" {sym} ")))
}

/// An interval, or its one value.
fn show_iv(iv: Iv) -> String {
    if iv.lo == iv.hi {
        iv.lo.to_string()
    } else {
        iv.show()
    }
}

/// The widest bit pattern an expression mentions (for `to_count`).
fn bits_width(e: &Expr) -> u32 {
    let mut w = 0;
    fn visit(e: &Expr, w: &mut u32) {
        let from = |norm: &str| -> u32 {
            match names::unit(norm) {
                Some("bits8" | "byte") => 8,
                Some("bits16") => 16,
                Some("bits32") => 32,
                Some("bits64") => 64,
                _ => 0,
            }
        };
        match &e.kind {
            ExprKind::Name(n) => *w = (*w).max(from(&n.norm)),
            ExprKind::Index { base, .. } => *w = (*w).max(from(&base.norm)),
            ExprKind::Field { field, .. } => *w = (*w).max(from(&field.norm)),
            ExprKind::Call { callee, args } => {
                let k = match callee.norm.as_str() {
                    "to_bits8" | "to_byte" => 8,
                    "to_bits16" => 16,
                    "to_bits32" => 32,
                    "to_bits64" => 64,
                    _ => from(&callee.norm),
                };
                *w = (*w).max(k);
                if k == 0 {
                    for a in args {
                        visit(a, w);
                    }
                }
            }
            ExprKind::Unary { operand, .. } => visit(operand, w),
            ExprKind::Binary { .. } => {
                for o in e.operands() {
                    visit(o, w);
                }
            }
            _ => {}
        }
    }
    visit(e, &mut w);
    if w == 0 {
        64
    } else {
        w
    }
}

// ----- declarations: where ranges are required -----------------------------------

struct Validator<'a> {
    diags: Vec<Diagnostic>,
    consts: &'a HashMap<String, Huge>,
    local: Vec<HashMap<String, Huge>>,
}

impl Validator<'_> {
    fn const_of(&self, n: &str) -> Option<Huge> {
        self.local
            .iter()
            .rev()
            .find_map(|m| m.get(n).copied())
            .or_else(|| self.consts.get(n).copied())
    }

    /// The declared range, or `None` (with a diagnostic) if it is bad.
    fn bounds(&mut self, spec: &RangeSpec, file: &Option<String>) -> Option<Iv> {
        let RangeSpec::Bounds {
            low, high, span, ..
        } = spec
        else {
            return None;
        };
        let bad = |me: &mut Self, at: Span, msg: String, help: &str| {
            let mut d = Diagnostic::error("L0722", at, msg).with_help(help);
            d.file.clone_from(file);
            me.diags.push(d);
        };
        // A bound that divides says how it rounds unless it divides
        // evenly (R104).
        let mut divisions = Vec::new();
        crate::check::constant_divisions(low, &mut divisions);
        crate::check::constant_divisions(high, &mut divisions);
        for e in divisions {
            if let Some(mut d) = crate::check::unproved_division(e, &|n: &Name| {
                self.const_of(&n.norm).and_then(|v| v.to_i128())
            }) {
                d.file.clone_from(file);
                self.diags.push(d);
            }
        }
        let l = fold(low, &|n: &Name| self.const_of(&n.norm));
        let h = fold(high, &|n: &Name| self.const_of(&n.norm));
        let (Some(l), Some(h)) = (l, h) else {
            let at = if l.is_none() { low.span } else { high.span };
            bad(
                self,
                at,
                format!("a range bound must be known when compiling: `{}` isn't", show(if l.is_none() { low } else { high })),
                "write numbers, constants whose values are known when compiling, an array's or text's `.capacity()`, a constant text's `.used()`, and arithmetic on them: `range 0 .. GRID_SIZE__COUNT_I - 1__count_i`, `range 0 .. WAYPOINT__TEXT.capacity()` (LN-1532); a constant worked out while the program runs, from its input or a call, can't bound a range, so write the largest value it can reach",
            );
            return None;
        };
        if l > h {
            bad(
                self,
                *span,
                format!("this range is empty: {l} is above {h}"),
                "write the lower bound first: `range LOW .. HIGH`",
            );
            return None;
        }
        // Within the widest: `fold` gives none beyond (LN-1940).
        Some(Iv::new(big(l), big(h)))
    }

    fn err(
        &mut self,
        code: &'static str,
        span: Span,
        msg: String,
        help: String,
        file: &Option<String>,
    ) {
        let mut d = Diagnostic::error(code, span, msg).with_help(help);
        d.file.clone_from(file);
        self.diags.push(d);
    }

    /// A declared range where an explicit one is required (`what`: "a
    /// parameter", ...). Gives the range if it is good.
    fn required(
        &mut self,
        name: &Name,
        range: &Option<RangeSpec>,
        what: &str,
        example: &str,
        file: &Option<String>,
    ) -> Option<Iv> {
        let whole = holds_whole(&name.norm);
        match range {
            None if whole => {
                self.err(
                    "L0720",
                    name.span,
                    format!(
                        "`{}` is {}, so {what} declares its range",
                        name.text,
                        number_kind(&name.norm)
                    ),
                    format!("write `{example}` with the values it can hold (R22)"),
                    file,
                );
                None
            }
            None => None,
            Some(spec) if !whole => {
                self.not_whole(name, spec, file);
                None
            }
            Some(RangeSpec::Calculated { span }) => {
                self.err(
                    "L0721",
                    *span,
                    format!("`range ?` is only for local variables; {what} declares its range"),
                    format!("write `{example}`: ranges are declared at boundaries, and calculated in between (R98)"),
                    file,
                );
                None
            }
            // A fixed-point range may go beyond 64 bits too (LN-1573).
            Some(spec) => self.bounds(spec, file),
        }
    }

    fn not_whole(&mut self, name: &Name, spec: &RangeSpec, file: &Option<String>) {
        self.err(
            "L0721",
            spec.span(),
            format!("`{}` isn't a whole number, so it takes no range", name.text),
            "only whole numbers (`_i`, `_i_n`) declare a range; a bit pattern has its width, a float (`_f`) has none yet (LN-623), and flags, characters, text, choices, and records have none".into(),
            file,
        );
    }

    fn decl(&mut self, d: &Decl, module_level: bool) -> Option<Iv> {
        let whole = holds_whole(&d.name.norm);
        let none = &None;
        match (&d.range, d.is_const) {
            (Some(spec), _) if !whole => {
                self.not_whole(&d.name, spec, none);
                None
            }
            (Some(spec), true) => {
                self.err(
                    "L0721",
                    spec.span(),
                    format!(
                        "the constant `{}` needs no range: its value is its range",
                        d.name.text
                    ),
                    "remove the range".into(),
                    none,
                );
                None
            }
            (_, true) => None,
            _ if module_level => self.required(
                &d.name,
                &d.range,
                "a file-level variable",
                &format!("variable {} range LOW .. HIGH := ...;", d.name.text),
                none,
            ),
            (None, false) if whole => {
                self.err(
                    "L0720",
                    d.name.span,
                    format!(
                        "`{}` is {}, so it declares a range, or `range ?` for one the compiler calculates",
                        d.name.text,
                        number_kind(&d.name.norm)
                    ),
                    format!(
                        "write `variable {}{} range ? := ...;`, or `range LOW .. HIGH` (R22, R98)",
                        d.name.text,
                        if d.dims.is_empty() { "" } else { "[...]" }
                    ),
                    none,
                );
                None
            }
            (Some(spec @ RangeSpec::Bounds { .. }), false) => self.bounds(spec, none),
            _ => None,
        }
    }

    fn block(&mut self, b: &Block) {
        self.local.push(HashMap::new());
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Decl(d) => {
                    self.decl(d, false);
                    if d.is_const && d.dims.is_empty() {
                        if let Some(Init::Expr(e)) = &d.init {
                            if let Some(v) = fold(e, &|n: &Name| self.const_of(&n.norm)) {
                                self.local
                                    .last_mut()
                                    .expect("scope")
                                    .insert(d.name.norm.clone(), v);
                            }
                        }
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
                StmtKind::On { branches, .. } => {
                    for br in branches {
                        self.block(&br.body);
                    }
                }
                _ => {}
            }
        }
        self.local.pop();
    }
}

fn returns_aggregate(f: &Function, array_fns: &HashSet<String>) -> bool {
    if is_coll(&f.name.norm) {
        return true;
    }
    let mut arrays: HashMap<String, bool> = f
        .params
        .iter()
        .map(|p| {
            (
                p.name.norm.clone(),
                !p.dims.is_empty() || is_coll(&p.name.norm),
            )
        })
        .collect();
    fn visit(b: &Block, arrays: &mut HashMap<String, bool>, fns: &HashSet<String>) -> bool {
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Decl(d) => {
                    arrays.insert(
                        d.name.norm.clone(),
                        !d.dims.is_empty() || is_coll(&d.name.norm),
                    );
                }
                StmtKind::Return { value: Some(e), .. } => {
                    let agg = match &e.kind {
                        ExprKind::Name(n) => arrays.get(&n.norm).copied().unwrap_or(false),
                        ExprKind::Call { callee, .. } => fns.contains(&callee.norm),
                        ExprKind::View { .. } => true,
                        _ => false,
                    };
                    if agg {
                        return true;
                    }
                }
                StmtKind::Context { arms, default, .. } => {
                    for a in arms {
                        if visit(&a.body, arrays, fns) {
                            return true;
                        }
                    }
                    if let Some(d) = default {
                        if visit(d, arrays, fns) {
                            return true;
                        }
                    }
                }
                StmtKind::On { branches, .. } => {
                    for br in branches {
                        if visit(&br.body, arrays, fns) {
                            return true;
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }
    visit(&f.body, &mut arrays, array_fns)
}

/// Check the ranges of a whole program (recipe items included, imported
/// signatures read): required ranges, `range ?`, and which stores need a
/// run-time check. `quiet` holds back L0723-L0725 when the program has
/// other errors.
pub fn check(program: &Program, quiet: bool) -> (Vec<Diagnostic>, Report, Plan) {
    let mut diags = Vec::new();
    let mut report = Report::default();
    let mut plan = Plan::default();
    let mut g = Globals::default();
    let carried = imported_contracts(program);
    let imported: Vec<&Item> = carried.iter().collect();
    let all: Vec<&Item> = imported
        .iter()
        .copied()
        .chain(program.items.iter())
        .collect();
    let own = |item: &Item| program.items.iter().any(|i| std::ptr::eq(i, item));

    for item in &all {
        if let Item::Choice(c) = item {
            g.choices.insert(
                c.name.norm.clone(),
                c.members.iter().map(|m| m.norm.clone()).collect(),
            );
        }
        if let Item::TextType(t) = item {
            if let Some(size) = small(fold(&t.size, &|_: &Name| None)) {
                g.text_sizes.insert(t.name.norm.clone(), size);
            }
        }
    }
    // Constants first: range bounds and sizes may use them.
    for item in &all {
        if let Item::Decl(d) = item {
            if d.is_const && d.dims.is_empty() {
                if let Some(Init::Expr(e)) = &d.init {
                    if let Some(v) = fold(e, &|n: &Name| g.consts.get(&n.norm).copied()) {
                        g.consts.insert(d.name.norm.clone(), v);
                    }
                    if crate::floats::is_float_name(&d.name.norm)
                        && never_negative(e, &g.nonneg_floats).is_some()
                    {
                        g.nonneg_floats.insert(d.name.norm.clone());
                    }
                }
            }
        }
    }
    let mut v = Validator {
        diags: Vec::new(),
        consts: &g.consts,
        local: Vec::new(),
    };
    let mut records: HashMap<String, HashMap<String, FieldSig>> = HashMap::new();
    let mut fns: HashMap<String, FnSig> = HashMap::new();
    let mut gvars: HashMap<String, GVar> = HashMap::new();
    let mut array_fns: HashSet<String> = HashSet::new();
    loop {
        let before = array_fns.len();
        for item in &all {
            if let Item::Function(f) = item {
                if f.result.is_some() && returns_aggregate(f, &array_fns) {
                    array_fns.insert(f.name.norm.clone());
                }
            }
        }
        if array_fns.len() == before {
            break;
        }
    }
    for item in &all {
        let mine = own(item);
        let quiet_v = |v: &mut Validator, n: usize| {
            if !mine {
                v.diags.truncate(n);
            }
        };
        match item {
            Item::Record(r) => {
                let n = v.diags.len();
                let mut fields = HashMap::new();
                for f in &r.fields {
                    let iv = v.required(
                        &f.name,
                        &f.range,
                        "a record field",
                        &format!("{} range LOW .. HIGH;", f.name.text),
                        &r.file,
                    );
                    let dims: Vec<Option<i128>> = f
                        .dims
                        .iter()
                        .map(|d| small(fold(d, &|n: &Name| v.const_of(&n.norm))))
                        .collect();
                    // Text's length is its characters in use (LN-195).
                    let dims = if text_named(&f.name.norm, &g.text_sizes) {
                        vec![None; dims.len()]
                    } else {
                        dims
                    };
                    fields.insert(
                        f.name.norm.clone(),
                        FieldSig {
                            text: f.name.text.clone(),
                            whole: holds_whole(&f.name.norm),
                            iv,
                            dims,
                        },
                    );
                }
                quiet_v(&mut v, n);
                records.insert(r.name.norm.clone(), fields);
            }
            Item::Decl(d) => {
                let n = v.diags.len();
                let iv = v.decl(d, true);
                quiet_v(&mut v, n);
                gvars.insert(
                    d.name.norm.clone(),
                    GVar {
                        is_const: d.is_const,
                        whole: holds_whole(&d.name.norm),
                        iv,
                        dims: if text_named(&d.name.norm, &g.text_sizes) {
                            vec![None; d.dims.len()]
                        } else {
                            d.dims
                                .iter()
                                .map(|x| small(fold(x, &|n: &Name| v.const_of(&n.norm))))
                                .collect()
                        },
                        coll: is_coll(&d.name.norm),
                    },
                );
            }
            Item::Function(f) => {
                let n = v.diags.len();
                let mut params = Vec::new();
                for p in &f.params {
                    let iv = v.required(
                        &p.name,
                        &p.range,
                        "a parameter",
                        &format!(
                            "{}{} range LOW .. HIGH",
                            p.name.text,
                            if p.names.is_empty() {
                                "[]".repeat(p.dims.len())
                            } else {
                                p.names.iter().map(|n| format!("[{}:]", n.text)).collect()
                            }
                        ),
                        &None,
                    );
                    params.push(PSig {
                        text: p.name.text.clone(),
                        whole: holds_whole(&p.name.norm),
                        aggregate: !p.dims.is_empty() || is_coll(&p.name.norm),
                        rank: p.dims.len(),
                        iv,
                    });
                }
                let result = match &f.result {
                    Some(r) => v.required(
                        r,
                        &f.result_range,
                        "a function's result",
                        &format!("function {}(...) range LOW .. HIGH", f.name.text),
                        &None,
                    ),
                    None => {
                        if let Some(spec) = &f.result_range {
                            v.err(
                                "L0721",
                                spec.span(),
                                format!("the procedure `{}` has no result, so it takes no range", f.name.text),
                                "remove the range, or make it a function whose name carries the result's unit".into(),
                                &None,
                            );
                        }
                        None
                    }
                };
                if mine {
                    v.local.clear();
                    v.block(&f.body);
                }
                quiet_v(&mut v, n);
                fns.insert(
                    f.name.norm.clone(),
                    FnSig {
                        text: f.name.text.clone(),
                        params,
                        result_whole: f.result.as_ref().is_some_and(|r| holds_whole(&r.norm)),
                        result,
                        aggregate: array_fns.contains(&f.name.norm),
                    },
                );
            }
            _ => {}
        }
    }
    // A missing or bad range reads as unbounded, so calculating others
    // from it would only repeat that error.
    let quiet = quiet || !v.diags.is_empty();
    diags.append(&mut v.diags);
    g.records = records;
    // The lengths of array results known when compiling (`sizes.rs`,
    // R109; an imported function carries its module's).
    for item in &all {
        if let Item::Function(f) = item {
            let n = f
                .result_dims
                .as_ref()
                .and_then(|d| d.first())
                .and_then(|x| small(fold(x, &|n: &Name| g.consts.get(&n.norm).copied())));
            if let Some(n) = n {
                g.result_lens.insert(f.name.norm.clone(), n);
            }
        }
    }
    g.fns = fns;
    g.vars = gvars;
    g.cycles = crate::recursion::of_program(program);
    for item in &program.items {
        if let Item::Function(f) = item {
            if let (false, Some(_)) = (f.decreases.is_empty(), g.cycles.cycle_of(&f.name.norm)) {
                let params = f.params.iter().map(|p| p.name.norm.clone()).collect();
                g.measures.insert(
                    f.name.norm.clone(),
                    (f.name.text.clone(), params, f.decreases.clone()),
                );
            }
        }
    }
    for item in &all {
        if let Item::Function(f) = item {
            if !f.requires.is_empty() {
                let params = f.params.iter().map(|p| p.name.norm.clone()).collect();
                g.requires
                    .insert(f.name.norm.clone(), (params, f.requires.clone()));
            }
            if !f.ensures.is_empty() {
                let params = f.params.iter().map(|p| p.name.norm.clone()).collect();
                g.ensures.insert(
                    f.name.norm.clone(),
                    (
                        params,
                        f.result.as_ref().map(|r| r.norm.clone()),
                        f.ensures.clone(),
                    ),
                );
            }
        }
    }

    // Constants that don't fold: their value's interval, in order.
    let module_decls: Vec<&Decl> = all
        .iter()
        .filter_map(|i| match i {
            Item::Decl(d) => Some(d),
            _ => None,
        })
        .collect();
    for d in &module_decls {
        if !d.is_const || !holds_whole(&d.name.norm) || g.consts.contains_key(&d.name.norm) {
            continue;
        }
        let iv = {
            let fa = Fa::new(&g, &program.typed, String::new(), d.span, true);
            d.init.as_ref().and_then(|i| init_iv(&fa, i))
        };
        if let Some(gv) = g.vars.get_mut(&d.name.norm) {
            gv.iv = Some(iv.unwrap_or_else(Iv::full));
        }
    }

    // Module level: the stores into module-level variables.
    {
        let mut fa = Fa::new(
            &g,
            &program.typed,
            "module level".into(),
            Span::default(),
            quiet,
        );
        let mut facts = Vec::new();
        for item in &program.items {
            if let Item::Decl(d) = item {
                fa.decl(d, &mut facts, true);
            }
        }
        fa.decide(&mut plan, &mut report);
        diags.append(&mut fa.diags);
        let mut section = Section {
            title: "module level".into(),
            span: Span::default(),
            vars: Vec::new(),
        };
        for item in &program.items {
            if let Item::Decl(d) = item {
                if !holds_whole(&d.name.norm) {
                    continue;
                }
                let gv = g.vars.get(&d.name.norm);
                section.vars.push(VarEntry {
                    name: d.name.text.clone(),
                    span: d.name.span,
                    how: if d.is_const {
                        How::Constant
                    } else {
                        How::Declared
                    },
                    range: g
                        .consts
                        .get(&d.name.norm)
                        .map(|k| Iv::point(*k))
                        .or_else(|| gv.and_then(|x| x.iv)),
                    sources: Vec::new(),
                });
            }
        }
        if !section.vars.is_empty() {
            report.sections.push(section);
        }
    }
    for item in &program.items {
        if let Item::Record(r) = item {
            let vars: Vec<VarEntry> = r
                .fields
                .iter()
                .filter(|f| holds_whole(&f.name.norm))
                .map(|f| VarEntry {
                    name: f.name.text.clone(),
                    span: f.name.span,
                    how: How::Field,
                    range: g
                        .records
                        .get(&r.name.norm)
                        .and_then(|x| x.get(&f.name.norm))
                        .and_then(|x| x.iv),
                    sources: Vec::new(),
                })
                .collect();
            if !vars.is_empty() && r.file.is_some() {
                report.sections.push(Section {
                    title: format!("record {}", r.name.text),
                    span: r.span,
                    vars,
                });
            }
        }
    }
    g.public = program.public.clone();
    infer_param_lens(program, &mut g);
    let mut measure_ivs: HashMap<String, Vec<Option<Iv>>> = HashMap::new();
    for item in &program.items {
        let Item::Function(f) = item else { continue };
        let kind = if f.result.is_some() {
            "function"
        } else {
            "procedure"
        };
        let mut fa = Fa::new(
            &g,
            &program.typed,
            format!("{kind} {}", f.name.text),
            f.name.span,
            quiet,
        );
        fa.function(f);
        fa.solve();
        fa.speculate_wide();
        report.widen.append(&mut fa.widen);
        let before = report.unbounded.len();
        fa.decide(&mut plan, &mut report);
        if g.measures.contains_key(&f.name.norm) {
            measure_ivs.insert(f.name.norm.clone(), fa.measure_iv.clone());
        }
        // LN-548: a development build warns of a loop with no bound and no
        // measure; a proven build refuses it (L0955, `certify.rs`).
        if !quiet {
            for u in &report.unbounded[before..] {
                diags.push(
                    Diagnostic::warning(
                        "L0955",
                        u.span,
                        format!(
                            "`{}` isn't bounded by construction and has no `-- decreases` line",
                            u.name
                        ),
                    )
                    .with_help("write its measure first in its block, `-- decreases ...;`, a whole number at least 0 on each pass and smaller at each `restart` (LN-548); a proven build needs it"),
                );
            }
        }
        report.sections.push(fa.section());
        for (v, why) in &fa.failures {
            report
                .failures
                .push((fa.vars[*v].name.text.clone(), fa.vars[*v].name.span, *why));
        }
        diags.append(&mut fa.diags);
    }
    cycle_depths(program, &g, &measure_ivs, &mut report);
    let _ = Severity::Error;
    (diags, report, plan)
}

/// Each recursive cycle's stated depth against its measures (R5,
/// LN-065): every chain of recursive calls makes the measure smaller and
/// keeps it at least 0, so it holds at most as many calls below the first
/// as the largest value a measure starts at. The depth must be at least
/// that.
///
/// A list of measures compared in order (LN-773, LN-989): each call makes
/// the list smaller and keeps every item at least 0, so a chain of calls
/// is no longer than the number of lists below its start. When the first
/// item falls, a later one may start again anywhere in its range, so each
/// item is bounded by the largest value the ranges give it at the entry of
/// any routine of the cycle, `H1` to `Hk` (every call enters with its
/// parameters in range and its `-- requires` shown). Every list below
/// `(H1, ..., Hk)` is one of `(H1 + 1) * ... * (Hk + 1)` lists, the start
/// among them, so the chain holds at most `(H1 + 1) * ... * (Hk + 1) - 1`
/// calls below the first: for Ackermann's `(m, n)`, `m` up to 3 and `n` up
/// to 1000, 3 * 1001 + 1000 = 4,003. One measure is the same rule, `H1`.
/// SPARK proves a `Subprogram_Variant` list decreases and leaves the
/// stack to GNATstack, which needs a bound written by hand for recursion;
/// Dafny proves only termination.
fn cycle_depths(
    program: &Program,
    g: &Globals,
    measure_ivs: &HashMap<String, Vec<Option<Iv>>>,
    report: &mut Report,
) {
    let funcs: HashMap<&str, &Function> = program
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Function(f) => Some((f.name.norm.as_str(), f)),
            _ => None,
        })
        .collect();
    for members in &g.cycles.cycles {
        let Some((line, first)) = members.iter().find_map(|m| {
            let f = funcs.get(m.as_str())?;
            Some((f.recursion.as_ref()?, *f))
        }) else {
            continue;
        };
        let Some(depth) = small(fold(line, &|n: &Name| g.consts.get(&n.norm).copied())) else {
            continue;
        };
        let text_of = |m: &str| funcs.get(m).map_or(m.to_string(), |f| f.name.text.clone());
        // The largest value of each item of the cycle's measures at the
        // entry of any of its routines (LN-989): `H1` to `Hk`.
        let mut highest: Vec<i128> = Vec::new();
        let mut why = String::new();
        for m in members {
            let ivs = measure_ivs.get(m).cloned().unwrap_or_default();
            if ivs.is_empty() {
                continue;
            }
            if !highest.is_empty() && ivs.len() != highest.len() {
                highest.clear();
                why = format!(
                    "the routines of the cycle have lists of measures of different lengths (`{}` has {})",
                    text_of(m),
                    ivs.len()
                );
                break;
            }
            highest.resize(ivs.len(), 0);
            let mut bounded = true;
            for (k, iv) in ivs.iter().enumerate() {
                match iv {
                    Some(iv) if iv.hi < INF && iv.hi.to_i128().is_some() => {
                        highest[k] = highest[k].max(iv.hi.clamp_i128())
                    }
                    _ => {
                        bounded = false;
                        why = if ivs.len() == 1 {
                            format!(
                                "the measure of `{}` has no upper bound the ranges can show",
                                text_of(m)
                            )
                        } else {
                            format!(
                                "measure {} of `{}` has no upper bound the ranges can show",
                                k + 1,
                                text_of(m)
                            )
                        };
                    }
                }
            }
            if !bounded {
                highest.clear();
                break;
            }
        }
        // `(H1 + 1) * ... * (Hk + 1) - 1` lists lie below the largest
        // start; one measure gives `H1`.
        let largest = if highest.is_empty() {
            None
        } else {
            let count = highest
                .iter()
                .try_fold(1_i128, |n, h| n.checked_mul(h.max(&0) + 1));
            if count.is_none() {
                why = "the measures' ranges allow more lists than 2^127".into();
            }
            count.map(|n| n - 1)
        };
        let how = if highest.len() > 1 {
            let terms: Vec<String> = highest
                .iter()
                .map(|h| format!("{}", h.max(&0) + 1))
                .collect();
            format!(
                "the measures are at most ({}) at any call, so at most {} - 1 lists lie below the largest start",
                highest
                    .iter()
                    .map(|h| h.max(&0).to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
                terms.join(" * ")
            )
        } else {
            String::new()
        };
        let (proof, why) = match largest {
            Some(l) if l <= depth && highest.len() > 1 => (
                Some(format!(
                    "{how}: at most {l} calls run below the first, within {depth}"
                )),
                String::new(),
            ),
            Some(l) if l <= depth => (
                Some(format!(
                    "the measures start at most at {}, so at most {} calls run below the first, within {depth}",
                    l.max(0),
                    l.max(0)
                )),
                String::new(),
            ),
            Some(l) if highest.len() > 1 => (
                None,
                format!("{how}: a chain of {l} calls below the first fits them, more than {depth}"),
            ),
            Some(l) => (
                None,
                format!("a measure may start at {l}, so a chain of {l} calls below the first fits it, more than {depth}"),
            ),
            None => (None, why),
        };
        let names: Vec<&str> = members
            .iter()
            .map(|m| {
                funcs
                    .get(m.as_str())
                    .map_or(m.as_str(), |f| f.name.text.as_str())
            })
            .collect();
        report.contracts.push(ContractEntry {
            span: line.span,
            kind: ContractKind::Depth,
            function: first.name.text.clone(),
            text: format!("recursion <= {} ({})", shown(line), names.join(", ")),
            proof,
            why,
            certificate: None,
        });
    }
}

/// The sizes each array parameter can have, from every call of its
/// function: the hull of the sizes its arguments can have (R100). A
/// function a caller outside the program can call (a module's public
/// one) gets none, nor one with a call the analysis didn't see. Each round
/// uses the last round's sizes, starting from none, so every round's are
/// sound; three rounds pass sizes down three calls.
fn infer_param_lens(program: &Program, g: &mut Globals) {
    struct Count(HashMap<String, usize>, HashSet<String>);
    impl crate::walk::VisitMut for Count {
        fn expr(&mut self, e: &mut Expr) {
            crate::walk::walk_expr(self, e);
            // A function named as a value (`xs.each(f)`) is called where
            // the analysis doesn't see it.
            if let ExprKind::Name(n) = &e.kind {
                self.1.insert(n.norm.clone());
            }
            let callee = match &e.kind {
                ExprKind::Call { callee, .. } => callee,
                ExprKind::MethodCall { method, .. }
                    if crate::builtins::Method::find(&method.norm).is_none() =>
                {
                    method
                }
                _ => return,
            };
            *self.0.entry(callee.norm.clone()).or_default() += 1;
        }
    }
    let mut items = program.items.clone();
    let mut count = Count(HashMap::new(), HashSet::new());
    crate::walk::walk_items(&mut count, &mut items);
    let unknown = Iv::new(0, INF);
    for _ in 0..3 {
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut lens: HashMap<String, Vec<Vec<Option<Iv>>>> = HashMap::new();
        let mut rel_seen: HashMap<String, usize> = HashMap::new();
        let mut congs: HashMap<String, Vec<Option<congruence::Cong>>> = HashMap::new();
        let mut rels: HashMap<String, Option<Vec<(PTerm, PTerm, i128)>>> = HashMap::new();
        let mut collect = |fa: &Fa| {
            for (callee, args, facts) in &fa.rel_calls {
                *rel_seen.entry(callee.clone()).or_default() += 1;
                let Some(sig) = fa.g.fns.get(callee) else {
                    continue;
                };
                let slot = congs
                    .entry(callee.clone())
                    .or_insert_with(|| vec![None; sig.params.len()]);
                for (k, (p, a)) in sig.params.iter().zip(args).enumerate() {
                    if p.whole && p.rank == 0 {
                        let c = fa.cong_of(a);
                        slot[k] = Some(slot[k].map_or(c, |o| o.join(c)));
                    }
                }
                let found = fa.call_relations(sig, args, facts);
                let slot = rels.entry(callee.clone()).or_insert(Some(found.clone()));
                if let Some(have) = slot {
                    // Keep the relations every call passes, at their
                    // weakest.
                    let merged: Vec<(PTerm, PTerm, i128)> = have
                        .iter()
                        .filter_map(|&(x, y, c)| {
                            found
                                .iter()
                                .find(|(a, b, _)| *a == x && *b == y)
                                .map(|&(_, _, d)| (x, y, c.max(d)))
                        })
                        .collect();
                    *have = merged;
                }
            }
            for (callee, args, facts) in &fa.calls {
                *seen.entry(callee.clone()).or_default() += 1;
                let Some(sig) = fa.g.fns.get(callee) else {
                    continue;
                };
                let entry = lens
                    .entry(callee.clone())
                    .or_insert_with(|| sig.params.iter().map(|p| vec![None; p.rank]).collect());
                for (k, (p, a)) in sig.params.iter().zip(args).enumerate() {
                    if p.rank == 0 {
                        continue;
                    }
                    // Text's length: a literal's, or at most a capacity
                    // (LN-195).
                    let dims = if fa.table.ty(a).is_text() {
                        vec![fa.length(a, facts)]
                    } else {
                        fa.dim_ivs(a, facts)
                    };
                    for (j, slot) in entry[k].iter_mut().enumerate() {
                        let iv = dims.get(j).copied().unwrap_or(unknown);
                        *slot = Some(slot.map_or(iv, |o| o.hull(iv)));
                    }
                }
            }
        };
        {
            let mut fa = Fa::new(g, &program.typed, String::new(), Span::default(), true);
            let mut facts = Vec::new();
            for item in &program.items {
                if let Item::Decl(d) = item {
                    fa.decl(d, &mut facts, true);
                }
            }
            collect(&fa);
        }
        for item in &program.items {
            let Item::Function(f) = item else { continue };
            let mut fa = Fa::new(g, &program.typed, String::new(), f.span, true);
            fa.function(f);
            fa.solve();
            collect(&fa);
        }
        let mut out_congs = HashMap::new();
        for (callee, found) in congs {
            let public = g.public.as_ref().is_some_and(|p| p.contains(&callee));
            if public || count.1.contains(&callee) || rel_seen.get(&callee) != count.0.get(&callee)
            {
                continue;
            }
            out_congs.insert(callee, found);
        }
        let mut out_rels = HashMap::new();
        for (callee, found) in rels {
            let public = g.public.as_ref().is_some_and(|p| p.contains(&callee));
            if public || count.1.contains(&callee) || rel_seen.get(&callee) != count.0.get(&callee)
            {
                continue;
            }
            if let Some(found) = found.filter(|f| !f.is_empty()) {
                out_rels.insert(callee, found);
            }
        }
        let mut out = HashMap::new();
        for (callee, per) in lens {
            let public = g.public.as_ref().is_some_and(|p| p.contains(&callee));
            if public || seen.get(&callee) != count.0.get(&callee) {
                continue;
            }
            let per: Vec<Vec<Iv>> = per
                .into_iter()
                .map(|p| p.into_iter().map(|d| d.unwrap_or(unknown)).collect())
                .collect();
            out.insert(callee, per);
        }
        g.param_lens = out;
        g.param_rels = out_rels;
        g.param_congs = out_congs;
    }
}

/// L0723's message and help for a `range ?` local whose calculated range
/// is wider than it can hold: 64 bits, 128, or the widest (`bits`,
/// LN-1753, LN-1940).
fn too_wide(name: &str, calculated: Option<Iv>, bits: u32) -> (String, String) {
    let range = calculated.map_or("?".into(), |x| x.show());
    if bits >= semantics::MAX_BITS {
        (
            format!("the calculated range of `{name}`, {range}, is wider than {bits} bits, the widest a whole number is held in"),
            format!("declare a narrower range, `variable {name} range LOW .. HIGH := ...;`, checked where it is stored, or work it out in smaller steps; a whole number is held in 64, 128 or {bits} bits, the narrowest that holds its range (LN-1940)"),
        )
    } else if bits > 64 {
        (
            format!("the calculated range of `{name}`, {range}, is wider than {bits} bits"),
            format!("declare a narrower range, `variable {name} range LOW .. HIGH := ...;`, checked where it is stored, or work it out in smaller steps"),
        )
    } else {
        (
            format!("the calculated range of `{name}`, {range}, is wider than 64 bits"),
            format!("declare a narrower range: `variable {name} range LOW .. HIGH := ...;`"),
        )
    }
}

/// The interval of an initializer (the hull of a list's items).
fn init_iv(fa: &Fa, init: &Init) -> Option<Iv> {
    match init {
        Init::Expr(e) | Init::Fill { value: e, .. } => fa.eval(e, &[]),
        Init::List { items, .. } => items
            .iter()
            .filter_map(|i| init_iv(fa, i))
            .reduce(|a, b| a.hull(b)),
    }
}

/// Wrap every stored value that `plan` checks in `ExprKind::RangeCheck`.
/// Run on the program `check` saw, before anything else changes it.
///
/// `dens` gives, by the address of a value stored into a fixed-point
/// destination, the N of its delta 1/N (LN-108), so the check's message
/// shows decimals (`units::Report::fixed_stores`).
pub fn apply(program: &mut Program, plan: &Plan, dens: &HashMap<usize, u64>) {
    // `--keep-checks` puts the proved checks in too, kept, as if no proof
    // had been found; otherwise `--audit-checks` puts them in audited.
    let keep = keep_checks();
    let audit = audit() || keep;
    if plan.at.is_empty() && !(audit && !plan.proved.is_empty()) {
        return;
    }
    /// A proved range check: low, high, destination, and the proof.
    type Proved = (Huge, Huge, String, String);
    struct Wrap<'a> {
        at: &'a HashMap<usize, (Huge, Huge, String)>,
        proved: Option<&'a HashMap<usize, Proved>>,
        dens: &'a HashMap<usize, u64>,
        keep: bool,
    }
    impl crate::walk::VisitMut for Wrap<'_> {
        fn expr(&mut self, e: &mut Expr) {
            let addr = e as *const Expr as usize;
            crate::walk::walk_expr(self, e);
            let check = match (self.at.get(&addr), self.proved.and_then(|p| p.get(&addr))) {
                (Some((low, high, dest)), _) => Some((*low, *high, dest.clone(), None)),
                (None, Some((low, high, dest, _))) if self.keep => {
                    Some((*low, *high, dest.clone(), None))
                }
                (None, Some((low, high, dest, proof))) => {
                    Some((*low, *high, dest.clone(), Some(proof.clone())))
                }
                _ => None,
            };
            if let Some((low, high, dest, audit)) = check {
                let span = e.span;
                let value = std::mem::replace(
                    e,
                    Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Null,
                        span,
                    },
                );
                *e = Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::RangeCheck {
                        value: Box::new(value),
                        low,
                        high,
                        dest,
                        audit,
                        den: self.dens.get(&addr).copied().unwrap_or(0),
                    },
                    span,
                };
            }
        }
    }
    let mut w = Wrap {
        at: &plan.at,
        proved: audit.then_some(&plan.proved),
        dens,
        keep,
    };
    crate::walk::walk_items(&mut w, &mut program.items);
}

/// `lane ranges`: every whole number's range, declared or calculated (and
/// where each `?` came from), the width it implies, and every run-time
/// check, kept or omitted.
pub fn listing(report: &Report, file_of: &dyn Fn(Span) -> String) -> String {
    let mut out = String::new();
    let mut calculated = 0;
    let mut explicit = 0;
    for s in &report.sections {
        if s.vars.is_empty() || s.title.starts_with("record ") {
            continue;
        }
        if s.span.line == 0 {
            out.push_str(&format!("{}\n", s.title));
        } else {
            out.push_str(&format!(
                "{} ({}:{})\n",
                s.title,
                file_of(s.span),
                s.span.line
            ));
        }
        let width = s.vars.iter().map(|v| v.name.len()).max().unwrap_or(0);
        for v in &s.vars {
            let how = match v.how {
                How::Declared => {
                    explicit += 1;
                    "declared"
                }
                How::Calculated => {
                    calculated += 1;
                    "?"
                }
                How::Constant => "constant",
                How::Parameter => "parameter",
                How::Result => "result",
                How::Field => "field",
                How::Failed => "? failed",
            };
            let range = match v.range {
                Some(iv) => format!("{:<24} {}", iv.show(), iv.width()),
                None if v.how == How::Calculated => "null only".into(),
                None => "(no range)".into(),
            };
            out.push_str(&format!(
                "  {:<width$}  {:<10} {}   line {}\n",
                v.name, how, range, v.span.line
            ));
            for src in &v.sources {
                out.push_str(&format!("      from {src}\n"));
            }
        }
    }
    let kept = report.checks.iter().filter(|c| c.kept).count();
    let omitted = report.checks.len() - kept;
    out.push_str(&format!(
        "Locals: {explicit} declared, {calculated} calculated (`range ?`), {} not calculable.\n",
        report.failures.len()
    ));
    for (name, span, why) in &report.failures {
        out.push_str(&format!(
            "  not calculable  {}:{}  `{name}`: {}\n",
            file_of(*span),
            span.line,
            why.describe()
        ));
    }
    out.push_str(&format!(
        "Run-time range checks: {kept} kept, {omitted} omitted (proved in range, R100).\n"
    ));
    for c in &report.checks {
        let interval = c.interval.map_or("null".into(), |j| j.show());
        let note = if c.hint.is_empty() {
            String::new()
        } else {
            format!("; {}", c.hint)
        };
        out.push_str(&format!(
            "  {}  {}:{}:{}  `{}` into {} ({}): {}{note}\n",
            if c.kept { "kept   " } else { "omitted" },
            file_of(c.span),
            c.span.line,
            c.span.col,
            c.value,
            c.dest,
            c.range.show(),
            interval
        ));
    }
    // The checks native code makes on arithmetic, divisors, indices, and
    // views (R86, R100): each one left out with its proof, or kept with
    // why it couldn't be proved.
    let mut rows: Vec<(Span, bool, &str, String, &str)> = Vec::new();
    for p in report.proofs.iter().filter(|p| p.span.file == 0) {
        let (proved, why) = match &p.proof {
            Some(proof) => (true, proof.as_str()),
            None => (false, p.why.as_str()),
        };
        rows.push((p.span, proved, p.what.word(), format!("`{}`", p.text), why));
    }
    let mut seen = HashSet::new();
    for v in report.views.iter().filter(|v| v.span.file == 0) {
        if !seen.insert(v.span) {
            continue;
        }
        match report.view_whys.get(&v.span) {
            Some(why) => rows.push((v.span, false, "view", String::new(), why)),
            None => {
                let proof = v.start.as_deref().unwrap_or("");
                rows.push((v.span, true, "view", String::new(), proof));
            }
        }
    }
    rows.sort_by_key(|r| (r.0.line, r.0.col, r.2));
    let kept = rows.iter().filter(|r| !r.1).count();
    out.push_str(&format!(
        "Overflow, division, and bounds checks (native code): {kept} kept, {} omitted (proved, R100).
",
        rows.len() - kept
    ));
    for (span, proved, kind, text, why) in rows {
        let text = if text.is_empty() {
            String::new()
        } else {
            format!("{text}: ")
        };
        out.push_str(&format!(
            "  {}  {}:{}:{}  {kind}  {text}{why}
",
            if proved { "omitted" } else { "kept   " },
            file_of(span),
            span.line,
            span.col,
        ));
    }
    // Loops with no bound and no measure (LN-548, L0955).
    let unbounded: Vec<&UnboundedLoop> = report
        .unbounded
        .iter()
        .filter(|u| u.span.file == 0)
        .collect();
    if !unbounded.is_empty() {
        out.push_str(&format!(
            "Loops not bounded by construction with no `-- decreases` line (LN-548): {} (a development build warns, a proven build refuses them, L0955).\n",
            unbounded.len()
        ));
        for u in unbounded {
            out.push_str(&format!(
                "  no measure  {}:{}:{}  `{}`\n",
                file_of(u.span),
                u.span.line,
                u.span.col,
                u.name
            ));
        }
    }
    // Contracts (LN-206): each callee's `-- requires` at each call, and
    // each `-- ensures` at every `return`.
    let mut contracts: Vec<&ContractEntry> = report
        .contracts
        .iter()
        .filter(|c| c.span.file == 0)
        .collect();
    contracts.sort_by_key(|c| (c.span.line, c.span.col));
    if !contracts.is_empty() {
        let shown = contracts.iter().filter(|c| c.proof.is_some()).count();
        out.push_str(&format!(
            "Contracts (proof lines, LN-206): {shown} shown by the ranges, {} not (a development build checks them when it runs; a proven build refuses them, L0909, L0917).\n",
            contracts.len() - shown
        ));
        for c in contracts {
            let kind = match c.kind {
                ContractKind::Requires => "requires at this call",
                ContractKind::Ensures => "ensures",
                ContractKind::Invariant => "loop invariant",
                ContractKind::Predicate => "predicate",
                ContractKind::Measure => "recursion measure",
                ContractKind::Depth => "recursion depth",
                ContractKind::Decreases => "loop measure",
            };
            let why = c.proof.as_deref().unwrap_or(&c.why);
            out.push_str(&format!(
                "  {}  {}:{}:{}  {kind} of `{}`: {why}\n",
                if c.proof.is_some() {
                    "shown  "
                } else {
                    "unshown"
                },
                file_of(c.span),
                c.span.line,
                c.span.col,
                c.function,
            ));
        }
    }
    out
}

/// The program's whole-number constants that fold to a number (its own and
/// its imports'), by lowercased name.
pub fn constants(program: &Program) -> HashMap<String, Huge> {
    let mut consts: HashMap<String, Huge> = HashMap::new();
    for item in program
        .imported
        .iter()
        .map(|i| &i.item)
        .chain(&program.items)
    {
        if let Item::Decl(d) = item {
            if d.is_const && d.dims.is_empty() {
                if let Some(Init::Expr(e)) = &d.init {
                    if let Some(v) = fold(e, &|n: &Name| consts.get(&n.norm).copied()) {
                        consts.insert(d.name.norm.clone(), v);
                    }
                }
            }
        }
    }
    consts
}

/// `items` with every range bound of their functions' signatures folded
/// to a number, using the constants of `program` (a module), so an
/// importer knows the ranges without the module's constants.
pub fn fold_signatures(program: &Program, mut items: Vec<Item>) -> Vec<Item> {
    let consts = constants(program);
    let number = |e: &mut Expr| {
        if let Some(v) = fold(e, &|n: &Name| consts.get(&n.norm).copied()) {
            e.kind = ExprKind::Int(v.to_string().into());
        }
    };
    let fold_spec = |spec: &mut Option<RangeSpec>| {
        if let Some(RangeSpec::Bounds { low, high, .. }) = spec {
            number(low);
            number(high);
        }
    };
    // The module's constants in its contracts too, which the importer
    // may not import: `-- requires size <= KEYED_LIMIT` is read at each
    // call with the number in its place. A call of one of the module's
    // functions there carries that function's declared range, as a range
    // check that can't fail (the importer may not import the function).
    struct Consts<'c> {
        consts: &'c HashMap<String, Huge>,
        own: HashSet<String>,
        results: &'c HashMap<String, (Huge, Huge)>,
    }
    impl crate::walk::VisitMut for Consts<'_> {
        fn expr(&mut self, e: &mut Expr) {
            if let ExprKind::Name(n) = &e.kind {
                if !self.own.contains(&n.norm) {
                    if let Some(v) = self.consts.get(&n.norm) {
                        e.kind = ExprKind::Int(v.to_string().into());
                        return;
                    }
                }
            }
            crate::walk::walk_expr(self, e);
            if let ExprKind::Call { callee, .. } = &e.kind {
                if let Some(&(low, high)) = self.results.get(&callee.norm) {
                    let dest = format!("the result of `{}`", callee.text);
                    let value = Box::new(std::mem::replace(
                        e,
                        Expr {
                            kind: ExprKind::Null,
                            span: e.span,
                            id: crate::ast::NodeId::NONE,
                        },
                    ));
                    e.kind = ExprKind::RangeCheck {
                        value,
                        low,
                        high,
                        dest,
                        audit: None,
                        den: 0,
                    };
                }
            }
        }
    }
    let mut results: HashMap<String, (Huge, Huge)> = HashMap::new();
    for item in &program.items {
        if let Item::Function(f) = item {
            if let Some(RangeSpec::Bounds { low, high, .. }) = &f.result_range {
                let get = |x: &Expr| fold(x, &|n: &Name| consts.get(&n.norm).copied());
                if let (Some(lo), Some(hi)) = (get(low), get(high)) {
                    results.insert(f.name.norm.clone(), (lo, hi));
                }
            }
        }
    }
    for item in &mut items {
        if let Item::Function(f) = item {
            for p in &mut f.params {
                fold_spec(&mut p.range);
            }
            fold_spec(&mut f.result_range);
            let mut own: HashSet<String> = f.params.iter().map(|p| p.name.norm.clone()).collect();
            own.insert(f.name.norm.clone());
            let mut v = Consts {
                consts: &consts,
                own,
                results: &results,
            };
            for c in f.requires.iter_mut().chain(f.ensures.iter_mut()) {
                crate::walk::VisitMut::expr(&mut v, c);
            }
        }
    }
    // LN-862: the module's functions each one's contracts call, and that
    // their `-- ensures` call in turn, go with it, signature and
    // `-- ensures` only, folded the same way: the importer reads them at
    // those calls (`imported_contracts`), imported or not.
    let module_fns: HashMap<&str, &Function> = program
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Function(f) if !f.is_procedure => Some((f.name.norm.as_str(), f)),
            _ => None,
        })
        .collect();
    for item in &mut items {
        let Item::Function(f) = item else { continue };
        let mut todo: Vec<String> = Vec::new();
        for c in f.requires.iter().chain(f.ensures.iter()) {
            calls_in(c, &mut todo);
        }
        let mut seen: HashSet<String> = HashSet::new();
        seen.insert(f.name.norm.clone());
        let mut carried: Vec<Function> = Vec::new();
        while let Some(n) = todo.pop() {
            // R110: a count, never a time.
            if carried.len() >= 32 || !seen.insert(n.clone()) {
                continue;
            }
            let Some(h) = module_fns.get(n.as_str()) else {
                continue;
            };
            let mut h = (*h).clone();
            h.body = Block {
                stmts: Vec::new(),
                open: h.body.open,
                close: h.body.close,
                proofs: Vec::new(),
            };
            h.requires.clear();
            h.decreases.clear();
            h.recursion = None;
            h.derives.clear();
            h.contract_fns.clear();
            for p in &mut h.params {
                fold_spec(&mut p.range);
            }
            fold_spec(&mut h.result_range);
            let mut own: HashSet<String> = h.params.iter().map(|p| p.name.norm.clone()).collect();
            own.insert(h.name.norm.clone());
            let mut v = Consts {
                consts: &consts,
                own,
                results: &results,
            };
            for c in h.ensures.iter_mut() {
                crate::walk::VisitMut::expr(&mut v, c);
                calls_in(c, &mut todo);
            }
            carried.push(h);
        }
        carried.sort_by(|a, b| a.name.norm.cmp(&b.name.norm));
        f.contract_fns = carried;
    }
    items
}

/// The functions `e` calls, by name, in order.
fn calls_in(e: &Expr, out: &mut Vec<String>) {
    struct Calls<'o>(&'o mut Vec<String>);
    impl crate::walk::VisitMut for Calls<'_> {
        fn expr(&mut self, e: &mut Expr) {
            if let ExprKind::Call { callee, .. } = &e.kind {
                self.0.push(callee.norm.clone());
            }
            crate::walk::walk_expr(self, e);
        }
    }
    let mut copy = e.clone();
    crate::walk::VisitMut::expr(&mut Calls(out), &mut copy);
}

/// The imported items as the ranges read them (LN-862). An imported
/// function's contracts call its module's functions by the module's
/// names; each such call is renamed to the importer's function of the same
/// definition (the same span: imported, by whatever name), or, where the
/// importer has none, to a name of its own no program can write
/// (`file:line:col#name`), and that function's signature and `-- ensures`,
/// carried in `contract_fns`, are added as an item under it. So a callee's
/// `-- ensures` reaches its calls in a contract whether the importer
/// imports it or not, and a function of the importer's own that shares a
/// module function's name is never mistaken for it.
fn imported_contracts(program: &Program) -> Vec<Item> {
    let mut by_span: HashMap<crate::span::Span, String> = HashMap::new();
    for item in program
        .items
        .iter()
        .chain(program.imported.iter().map(|i| &i.item))
    {
        if let Item::Function(f) = item {
            by_span.insert(f.span, f.name.norm.clone());
        }
    }
    struct Rename<'m>(&'m HashMap<String, String>);
    impl crate::walk::VisitMut for Rename<'_> {
        fn expr(&mut self, e: &mut Expr) {
            if let ExprKind::Call { callee, .. } = &mut e.kind {
                if let Some(to) = self.0.get(&callee.norm) {
                    callee.norm = to.clone();
                }
            }
            crate::walk::walk_expr(self, e);
        }
    }
    let mut out: Vec<Item> = Vec::new();
    let mut added: HashSet<String> = HashSet::new();
    let mut extra: Vec<Item> = Vec::new();
    for imp in &program.imported {
        let mut item = imp.item.clone();
        if let Item::Function(f) = &mut item {
            if !f.contract_fns.is_empty() {
                let names: HashMap<String, String> = f
                    .contract_fns
                    .iter()
                    .map(|h| {
                        let to = by_span.get(&h.span).cloned().unwrap_or_else(|| {
                            // In front, so the name keeps its unit.
                            format!(
                                "{}:{}:{}#{}",
                                h.span.file, h.span.line, h.span.col, h.name.norm
                            )
                        });
                        (h.name.norm.clone(), to)
                    })
                    .collect();
                let mut rename = Rename(&names);
                for c in f.requires.iter_mut().chain(f.ensures.iter_mut()) {
                    crate::walk::VisitMut::expr(&mut rename, c);
                }
                for h in std::mem::take(&mut f.contract_fns) {
                    let to = &names[&h.name.norm];
                    if by_span.contains_key(&h.span) || !added.insert(to.clone()) {
                        continue;
                    }
                    let mut h = h;
                    for c in h.ensures.iter_mut() {
                        crate::walk::VisitMut::expr(&mut rename, c);
                    }
                    // The result keeps its written name inside its lines
                    // (R66); only calls of it are renamed.
                    let result = h.name.norm.clone();
                    h.name.norm = to.clone();
                    h.result = h.result.map(|mut r| {
                        r.norm = result;
                        r
                    });
                    extra.push(Item::Function(h));
                }
            }
        }
        out.push(item);
    }
    out.extend(extra);
    out
}

/// A whole-number expression as a sum (R5, LN-065: a recursion's measure
/// less its callee's): each term's coefficient, the term, and whether it
/// names a callee's parameters (read with the arguments put in), by the
/// term's text; and a constant.
#[derive(Default)]
struct Lin<'e> {
    terms: std::collections::BTreeMap<String, (i128, &'e Expr, bool)>,
    k: i128,
}

/// Whether a value named `norm` holds plain text (LN-195), `__text`,
/// nullable or not, whose size is its capacity. A named text type's value
/// has no size of its own (its length is unknown, `dims_of`), and an
/// array of them is an array.
fn text_named(norm: &str, _text_sizes: &HashMap<String, i128>) -> bool {
    let Some(unit) = crate::names::unit(norm) else {
        return false;
    };
    unit.strip_suffix("_n").unwrap_or(unit) == "text"
}

/// A position, or positions, from `first`: `first + 5`, `first - 1`, or
/// `first + 5 to first + 7`.
fn from_first(i: Iv) -> String {
    let one = |n: i128| match n {
        0 => "`first`".to_string(),
        n if n < 0 => format!("`first - {}`", -n),
        n => format!("`first + {n}`"),
    };
    let (lo, hi) = (i.lo.clamp_i128(), i.hi.clamp_i128());
    if lo == hi {
        one(lo)
    } else {
        format!("{} to {}", one(lo), one(hi))
    }
}
