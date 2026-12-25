//! What float arithmetic means (R59, R116; LN-025, LN-202): one
//! definition, used by every engine.
//!
//! A float (`_f`, R70) is an IEEE 754 binary64 number that is always
//! finite: there is no NaN and no infinity. Every operation rounds to the
//! nearest binary64 value, ties to even (the one rounding mode), with no
//! fused multiply-add and no flushing of tiny results to zero, so a
//! subnormal result stays subnormal. An operation that would give
//! infinity or NaN stops the program with the check failure a whole
//! number gives: a divisor of zero is L1002, a result too large for
//! binary64 is L1009. Natively the same operations are SSE2 scalar
//! instructions (`addsd`, `subsd`, `mulsd`, `divsd`), with the default
//! control word (nearest even, no flush to zero, no denormals-are-zero),
//! so both engines give the same bits.
//!
//! How others do it: C (Annex F) and Rust follow IEEE 754 and let NaN and
//! infinity flow through, so a division by zero is found only where the
//! value is used; MISRA C:2012 leaves floats in but asks for no equality
//! tests and for the argument of every function checked; Ada makes
//! `Float'Machine_Overflows` true on most compilers, so an overflow raises
//! `Constraint_Error`, and SPARK proves it can't happen; Fortran stops on
//! overflow and division by zero only with trapping turned on
//! (`-ffpe-trap`). Lane takes Ada's rule, checked at run time as whole
//! numbers are, on every engine: a NaN or an infinity is never a value.
//!
//! Conversions are written: `to_float(n)` makes a float of a whole number
//! (rounded to nearest even beyond 2^53), and a float becomes a whole
//! number only by one of the five rounding methods (R25, LN-202). A float
//! stored at another scale of its unit is multiplied by the binary64
//! nearest the exact factor (`ratio`, `convert`, LN-900).
//!
//! binary32 (LN-620): a unit's recipe may say `unit volts float 32;`, and
//! every float in that unit is then an IEEE 754 binary32 number, with the
//! same rules at 24 bits of precision: each operation rounds once to the
//! nearest binary32 value (`binary32`, `square_root32`), a result beyond
//! binary32's largest is L1009, a literal and `to_float(n)` round once,
//! straight to binary32 (`literal32`, `from_whole32`), never through
//! binary64, and a conversion's factor is the binary32 nearest it
//! (`ratio32`). The VM computes with Rust's `f32`, natively the SSE
//! single-precision instructions (`addss`, `sqrtss`, `cvtsi2ss`). The two
//! widths never meet in one operation (L0899); a store changes width only
//! as `Convert` says: to binary64 exactly, to binary32 by the rounding the
//! program writes (`.round_nearest_even()`, L0898). Every binary32 value
//! is a binary64 value too, so showing, comparing and rounding one to a
//! whole number widen it first, exactly.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::ast::{BinOp, Item, Rounding};
use crate::semantics::Fault;

/// A float's width (LN-620): IEEE 754 binary32 or binary64.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Width {
    B32,
    B64,
}

impl Width {
    /// `binary32`, `binary64`.
    pub fn text(self) -> &'static str {
        match self {
            Width::B32 => "binary32",
            Width::B64 => "binary64",
        }
    }
}

/// The units whose floats are binary32 (`unit volts float 32;`, LN-620),
/// as a program's recipes declare them. Every other unit's floats are
/// binary64.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Widths {
    single: HashSet<String>,
}

impl Widths {
    /// The widths a program's units declare.
    pub fn of(items: &[Item]) -> Widths {
        let single = items
            .iter()
            .filter_map(|i| match i {
                Item::Unit(u) if matches!(u.float_bits, Some((32, _))) => Some(u.name.norm.clone()),
                _ => None,
            })
            .collect();
        Widths { single }
    }

    /// The width of a float unit with its letter (`volts_f`, `volts_f_n`);
    /// `None` for a unit that isn't a float's.
    pub fn of_unit(&self, unit: &str) -> Option<Width> {
        let base = crate::names::number_unit(unit)?;
        if crate::names::letter(unit) != Some('f') {
            return None;
        }
        Some(if self.single.contains(base) {
            Width::B32
        } else {
            Width::B64
        })
    }

    /// The units whose floats are binary32, lowercased, in order (the IR
    /// text lists them, `ir/print.rs`).
    pub fn single_units(&self) -> Vec<&str> {
        let mut units: Vec<&str> = self.single.iter().map(String::as_str).collect();
        units.sort_unstable();
        units
    }

    /// The widths that make these units' floats binary32 (`ir/read.rs`).
    pub fn of_single_units(units: impl IntoIterator<Item = String>) -> Widths {
        Widths {
            single: units.into_iter().collect(),
        }
    }

    /// The width of a float name (`v__volts_f`); `None` for any other.
    pub fn of_name(&self, norm: &str) -> Option<Width> {
        self.of_unit(crate::names::unit(norm)?)
    }
}

/// A float literal's digits (`_` and the `f` already removed), with an
/// exponent if it has one (`6.022e+23`, LN-621): the binary64 value
/// nearest it, ties to even, from its exact decimal value (one rounding,
/// whatever the number of digits). `None` for a literal too large for
/// binary64, or one that isn't zero but is nearer zero than any float (it
/// would vanish).
pub fn literal(digits: &str) -> Option<f64> {
    let v: f64 = digits.replace('_', "").parse().ok()?;
    (v.is_finite() && (v != 0.0 || !nonzero_digits(digits))).then_some(v)
}

/// A float literal read at binary32 (LN-620): the binary32 value nearest
/// its exact decimal value, ties to even, rounded once (never through
/// binary64, whose rounding could land on a binary32 halfway point and
/// round again). `None` as for `literal`, at binary32's limits.
pub fn literal32(digits: &str) -> Option<f32> {
    let v: f32 = digits.replace('_', "").parse().ok()?;
    (v.is_finite() && (v != 0.0 || !nonzero_digits(digits))).then_some(v)
}

/// A float literal's exact decimal value (LN-624), as `show` writes a
/// float's: the exponent applied, no leading zeros before the point but
/// one, at least one digit after it, no trailing zeros. `6.022e+23` is
/// `602200000000000000000000.0`, `1.50e-2` is `0.015`.
pub fn exact_decimal(digits: &str) -> String {
    let digits = digits.replace('_', "");
    let (mantissa, exp) = match digits.split_once('e') {
        Some((m, e)) => (m.to_string(), e.parse::<i64>().unwrap_or(0)),
        None => (digits.clone(), 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((&mantissa, ""));
    // All the digits, and where the point is among them.
    let all: String = format!("{whole}{fraction}");
    let point = whole.len() as i64 + exp;
    let (int, frac) = if point <= 0 {
        (
            "0".to_string(),
            format!("{}{all}", "0".repeat((-point) as usize)),
        )
    } else if point as usize >= all.len() {
        (
            format!("{all}{}", "0".repeat(point as usize - all.len())),
            String::new(),
        )
    } else {
        (
            all[..point as usize].to_string(),
            all[point as usize..].to_string(),
        )
    };
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    let frac = frac.trim_end_matches('0');
    let frac = if frac.is_empty() { "0" } else { frac };
    format!("{int}.{frac}")
}

/// `lane floats <file>` (LN-624): every float literal of the program's
/// own file that isn't exact in binary, with the float it names (its
/// exact decimal value), in source order, for review, as `lane units`
/// lists conversions. Nothing is refused: each rounds once, to nearest
/// even, at the width of where it is (LN-620).
pub fn listing(program: &crate::ast::Program, file: &str) -> String {
    use crate::ast::ExprKind;
    let mut found: Vec<(crate::span::Span, crate::lexer::Num, bool)> = Vec::new();
    crate::typed::each_expr(program, &mut |e| {
        // Only literals as written: one the compiler wrote (a starting
        // value, R112) spans its whole declaration. A named one spans its
        // name too (LN-1144).
        let written = |digits: &crate::lexer::Num| {
            e.span.end_line == e.span.line
                && (e.span.end_col - e.span.col) as usize == digits.written(true).len()
        };
        if let ExprKind::Float { digits, single } = &e.kind {
            if e.span.file == 0 && written(digits) {
                found.push((e.span, digits.clone(), *single));
            }
        }
    });
    found.sort_by_key(|(s, ..)| (s.line, s.col));
    found.dedup_by_key(|(s, ..)| (s.line, s.col));
    let total = found.len();
    let mut out = String::new();
    let rounded: Vec<String> = found
        .iter()
        .filter_map(|(span, digits, single)| {
            let (named, width) = if *single {
                (literal32(digits).map(f64::from)?, "binary32")
            } else {
                (literal(digits)?, "binary64")
            };
            let exact = exact_decimal(digits);
            let names = show(named.abs());
            (exact != names).then(|| {
                format!(
                    "  {file}:{}:{}  `{}` ({width}) names {names}\n",
                    span.line,
                    span.col,
                    digits.written(true)
                )
            })
        })
        .collect();
    if rounded.is_empty() {
        out.push_str(&format!(
            "No float literal rounds: each of the {total} is exact in binary.\n"
        ));
    } else {
        out.push_str("Float literals that aren't exact in binary (LN-624), each naming the float nearest it, rounded once to nearest even at its width:\n");
        for r in &rounded {
            out.push_str(r);
        }
        out.push_str(&format!(
            "{} of {total} float literals round; the others are exact.\n",
            rounded.len()
        ));
    }
    out
}

/// Does a literal's decimal part (before any exponent) have a digit
/// other than 0?
fn nonzero_digits(digits: &str) -> bool {
    let mantissa = digits.split('e').next().unwrap_or(digits);
    mantissa.bytes().any(|b| (b'1'..=b'9').contains(&b))
}

/// Does a name hold floats (its unit ends in `_f`, or `_f_n` if nullable,
/// R70)?
pub fn is_float_name(norm: &str) -> bool {
    crate::names::unit(norm).is_some_and(|u| crate::names::letter(u) == Some('f'))
}

/// Is `e` a float, as written: a float literal, a name, element, field or
/// call whose name says `_f`, `to_float(...)`, or arithmetic on one? Names
/// give every value's type (R1), so this needs no table; the parser and
/// the unit checker use it to tell a float's rounding method (a
/// conversion to a whole number, LN-202) from a whole number's (a unit
/// conversion's direction, R25, or a division's, R104).
pub fn written_float(e: &crate::ast::Expr) -> bool {
    use crate::ast::{ExprKind, UnOp};
    match &e.kind {
        ExprKind::Float { .. } => true,
        ExprKind::Name(n) | ExprKind::Index { base: n, .. } => is_float_name(&n.norm),
        ExprKind::Field { field, .. } => is_float_name(&field.norm),
        ExprKind::Element { base, .. } | ExprKind::View { base, .. } => written_float(base),
        ExprKind::Call { callee, .. } => {
            matches!(
                callee.norm.as_str(),
                "to_float" | TO_FLOAT32 | FIXED_TO_FLOAT | FIXED_TO_FLOAT32
            ) || is_float_name(&callee.norm)
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => written_float(operand),
        ExprKind::Binary {
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_),
            ..
        } => e.operands().into_iter().any(written_float),
        ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
            written_float(value)
        }
        _ => false,
    }
}

/// A finite result, or an overflow.
fn finite(v: f64) -> Result<f64, Fault> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(Fault::Overflow)
    }
}

/// `a + b`, `a - b`, `a * b`, `a / b` on two floats, rounded to nearest
/// even. `None` for an operator that isn't float arithmetic.
pub fn binary(op: BinOp, a: f64, b: f64) -> Option<Result<f64, Fault>> {
    Some(match op {
        BinOp::Add => finite(a + b),
        BinOp::Sub => finite(a - b),
        BinOp::Mul => finite(a * b),
        BinOp::Div(_) if b == 0.0 => Err(Fault::DivideByZero),
        BinOp::Div(_) => finite(a / b),
        _ => return None,
    })
}

/// The name a call of `to_float(n)` takes where the unit checker finds it
/// in a binary32 place (LN-620): `n` rounded once, straight to binary32.
/// A program can't write it (no name starts with `#`).
pub const TO_FLOAT32: &str = "#to_float32";

/// The names the unit checker gives `to_float(x)` of a fixed-point value
/// (LN-923), with the N of its delta as a second argument: `x`'s stored
/// whole number over N, rounded once to binary64 or binary32
/// (`fixed_to_float`). No program can write them.
pub const FIXED_TO_FLOAT: &str = "#fixed_to_float";
pub const FIXED_TO_FLOAT32: &str = "#fixed_to_float32";

/// The names the unit checker gives `to_fixed(y).round_x()` of a float
/// stored at a fixed-point destination (LN-923), one per rounding, with
/// the N of the destination's delta as a second argument (`to_fixed`).
pub const TO_FIXED: [&str; 5] = [
    "#to_fixed_toward_negative",
    "#to_fixed_toward_positive",
    "#to_fixed_toward_zero",
    "#to_fixed_away_from_zero",
    "#to_fixed_nearest_even",
];

/// The name of `to_fixed(y)` of a float rounded by `r` (LN-923).
pub fn to_fixed_name(r: Rounding) -> &'static str {
    match r {
        Rounding::TowardNegative => TO_FIXED[0],
        Rounding::TowardPositive => TO_FIXED[1],
        Rounding::TowardZero | Rounding::Exact => TO_FIXED[2],
        Rounding::AwayFromZero => TO_FIXED[3],
        Rounding::NearestEven => TO_FIXED[4],
    }
}

/// The rounding of a `to_fixed` name (`to_fixed_name`), if it is one.
pub fn to_fixed_rounding(name: &str) -> Option<Rounding> {
    let k = TO_FIXED.iter().position(|n| *n == name)?;
    Some(Rounding::METHODS[k])
}

/// `to_float(x)` of a fixed-point value (LN-923): its stored whole number
/// `k` over `den`, the N of its delta 1/N, rounded once from the exact
/// quotient to the nearest binary64, ties to even, as `ratio` rounds a
/// conversion's factor. Natively a run-time routine does the same steps
/// in whole-number instructions (`native/runtime.rs`, `fixed_to_float`).
/// A 128-bit stored number too (LN-1573): its quotient is below 2^127,
/// so the result is a normal float at either width.
pub fn fixed_to_float(k: i128, den: i64) -> f64 {
    if k == 0 {
        return 0.0;
    }
    let (negative, m, e) = nearest_quotient(k < 0, k.unsigned_abs(), den.unsigned_abs(), 53);
    let x = m as f64 * f64::from_bits(((e + 1023) as u64) << 52);
    if negative != (den < 0) {
        -x
    } else {
        x
    }
}

/// `fixed_to_float` in a binary32 place: rounded once, straight to the
/// nearest binary32 (LN-620).
pub fn fixed_to_float32(k: i128, den: i64) -> f32 {
    if k == 0 {
        return 0.0;
    }
    let (negative, m, e) = nearest_quotient(k < 0, k.unsigned_abs(), den.unsigned_abs(), 24);
    let x = m as f32 * f32::from_bits(((e + 127) as u32) << 23);
    if negative != (den < 0) {
        -x
    } else {
        x
    }
}

/// `to_fixed(y).round_x()` of a float stored at a delta 1/N (LN-923): the
/// stored whole number nearest `y * N` in the direction `rounding` says,
/// worked out exactly. A float is `m * 2^e` with `m` below 2^53, and N is
/// at most 10^18, below 2^60, so `m * N` is exact in 128 bits: shifted
/// left by `e` it is the whole value; shifted right, the bits shifted out
/// say which way it rounds (the first of them, the half, and whether any
/// other is set). A result beyond a whole number is L1009, as `y` rounded
/// to a whole number is; the destination's range is checked after
/// (L1020). Natively a run-time routine does the same steps
/// (`native/runtime.rs`, `float_to_fixed`).
pub fn to_fixed(y: f64, den: i64, rounding: Rounding) -> Result<i64, Fault> {
    let bits = y.to_bits();
    let negative = bits >> 63 == 1;
    let exponent = ((bits >> 52) & 0x7FF) as i32;
    let fraction = bits & ((1 << 52) - 1);
    let (m, e) = if exponent == 0 {
        (fraction, -1074)
    } else {
        (fraction | 1 << 52, exponent - 1075)
    };
    if m == 0 {
        return Ok(0);
    }
    let p = u128::from(m) * u128::from(den.unsigned_abs());
    // The magnitude, and the bits shifted out: the first of them (`half`)
    // and whether any after it is set (`rest`).
    let (magnitude, half, rest) = if e >= 0 {
        if e >= 64 || p.leading_zeros() < e as u32 + 64 {
            return Err(Fault::Overflow);
        }
        (p << e, false, false)
    } else {
        let s = (-e) as u32;
        if s > 120 {
            (0, false, true)
        } else {
            let half = (p >> (s - 1)) & 1 == 1;
            let rest = p & ((1u128 << (s - 1)) - 1) != 0;
            (p >> s, half, rest)
        }
    };
    let inexact = half || rest;
    let up = match rounding {
        Rounding::Exact | Rounding::TowardZero => false,
        Rounding::AwayFromZero => inexact,
        Rounding::TowardNegative => negative && inexact,
        Rounding::TowardPositive => !negative && inexact,
        Rounding::NearestEven => half && (rest || magnitude & 1 == 1),
    };
    let magnitude = magnitude + u128::from(up);
    let limit = 1u128 << 63;
    match (negative, magnitude) {
        (false, v) if v < limit => Ok(v as i64),
        (true, v) if v <= limit => Ok((v as i64).wrapping_neg()),
        _ => Err(Fault::Overflow),
    }
}

/// `|num / den|` rounded to `p` bits, ties to even, as `(negative, m,
/// e)`: the value is `m * 2^e` with `m` below `2^p`. `num` is not 0.
fn nearest_ratio(num: i64, den: i64, p: i32) -> (bool, u128, i32) {
    nearest_quotient(
        (num < 0) != (den < 0),
        u128::from(num.unsigned_abs()),
        den.unsigned_abs(),
        p,
    )
}

/// `nearest_ratio` of the magnitudes `n` (below 2^128) and `d` (not 0),
/// the sign given.
fn nearest_quotient(negative: bool, n: u128, d: u64, p: i32) -> (bool, u128, i32) {
    let d = u128::from(d);
    let bits = |m: u128| 128 - m.leading_zeros() as i32;
    // The quotient as `m * 2^e`, with at least p + 2 bits in `m` (a guard
    // bit and one more) and `rest` not 0 if anything is left over.
    let (mut m, mut rest, mut e) = (n / d, n % d, 0_i32);
    while bits(m) < p + 2 {
        rest *= 2;
        m = m * 2 + u128::from(rest >= d);
        if rest >= d {
            rest -= d;
        }
        e -= 1;
    }
    let shift = bits(m) - p;
    let dropped = m & ((1 << shift) - 1);
    let half = 1 << (shift - 1);
    m >>= shift;
    e += shift;
    if dropped > half || (dropped == half && (rest != 0 || m & 1 == 1)) {
        m += 1;
        if bits(m) > p {
            m >>= 1;
            e += 1;
        }
    }
    (negative, m, e)
}

/// The binary64 value nearest `num / den`, ties to even: one rounding of
/// the exact quotient, so a unit conversion's factor (`1/100`, `381/1_250`)
/// is the same constant on every engine and every host. `den` is not 0.
pub fn ratio(num: i64, den: i64) -> f64 {
    if num == 0 {
        return 0.0;
    }
    let (negative, m, e) = nearest_ratio(num, den, 53);
    // `m < 2^53` is exact, and so is the power of two (a factor of i64s
    // lies between 2^-126 and 2^127, far inside binary64's normal range).
    let x = m as f64 * f64::from_bits(((e + 1023) as u64) << 52);
    if negative {
        -x
    } else {
        x
    }
}

/// `ratio` at binary32 (LN-620): the binary32 value nearest `num / den`,
/// rounded once from the exact quotient (not through binary64).
pub fn ratio32(num: i64, den: i64) -> f32 {
    if num == 0 {
        return 0.0;
    }
    let (negative, m, e) = nearest_ratio(num, den, 24);
    // `m < 2^24` is exact; a quotient of i64s lies between 2^-63 and
    // 2^63, so `2^e` (e from -87 up) is a normal binary32.
    let x = m as f32 * f32::from_bits(((e + 127) as u32) << 23);
    if negative {
        -x
    } else {
        x
    }
}

/// A float stored at another scale of its unit (R25, LN-900): the value
/// times the factor `num / den` (one binary64 constant, `ratio`), then
/// plus a reading's change of zero `add / den` (another), each operation
/// rounded to nearest even. An infinite result is L1009.
pub fn convert(x: f64, num: i64, add: i64, den: i64) -> Result<f64, Fault> {
    // A change of width alone (LN-620) multiplies by nothing.
    if num == den && add == 0 {
        return Ok(x);
    }
    let v = finite(x * ratio(num, den))?;
    if add == 0 {
        Ok(v)
    } else {
        finite(v + ratio(add, den))
    }
}

/// `a op b` on two binary32 floats (LN-620), rounded once to the nearest
/// binary32, ties to even, as `binary` is at binary64; a result beyond
/// binary32's largest is L1009.
pub fn binary32(op: BinOp, a: f32, b: f32) -> Option<Result<f32, Fault>> {
    Some(match op {
        BinOp::Add => finite32(a + b),
        BinOp::Sub => finite32(a - b),
        BinOp::Mul => finite32(a * b),
        BinOp::Div(_) if b == 0.0 => Err(Fault::DivideByZero),
        BinOp::Div(_) => finite32(a / b),
        _ => return None,
    })
}

/// A finite binary32 result, or an overflow.
fn finite32(v: f32) -> Result<f32, Fault> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(Fault::Overflow)
    }
}

/// A binary64 value stored where binary32 is wanted (LN-620): the nearest
/// binary32, ties to even, the rounding the program wrote
/// (`.round_nearest_even()`, L0898); one beyond binary32's largest is
/// L1009. (Natively `cvtsd2ss`.)
pub fn narrow(x: f64) -> Result<f32, Fault> {
    finite32(x as f32)
}

/// `convert` at binary32 (LN-620): times the binary32 nearest the factor,
/// then plus the one nearest a reading's change of zero, each rounded to
/// nearest even at binary32.
pub fn convert32(x: f32, num: i64, add: i64, den: i64) -> Result<f32, Fault> {
    if num == den && add == 0 {
        return Ok(x);
    }
    let v = finite32(x * ratio32(num, den))?;
    if add == 0 {
        Ok(v)
    } else {
        finite32(v + ratio32(add, den))
    }
}

/// `to_float(n)` in a binary32 place (LN-620): the binary32 value nearest
/// `n`, ties to even, rounded once (exact up to 2^24 in size).
pub fn from_whole32(n: i64) -> f32 {
    n as f32
}

/// `square_root(x)` of a binary32 float (LN-620): the binary32 nearest the
/// exact root, worked out in whole numbers as `square_root` is, with a
/// root of 24 bits (natively `sqrtss`).
pub fn square_root32(x: f32) -> Result<f32, Fault> {
    if x == 0.0 {
        return Ok(x);
    }
    if x < 0.0 {
        return Err(Fault::NegativeRoot);
    }
    let bits = x.to_bits();
    let (field, fraction) = ((bits >> 23) as i32, bits & ((1 << 23) - 1));
    let (mut m, mut e) = if field == 0 {
        (u128::from(fraction), -149)
    } else {
        (u128::from(fraction | 1 << 23), field - 150)
    };
    if e % 2 != 0 {
        m <<= 1;
        e -= 1;
    }
    let length = 128 - m.leading_zeros() as i32;
    let s = (48 - length) & !1;
    let n = m << s;
    let mut q = integer_root(n);
    if n - q * q > q {
        q += 1;
    }
    // `q` is at most 2^24, exact, and the power of two is a normal
    // binary32 (a root lies between 2^-75 and 2^64).
    Ok(q as f32 * f32::from_bits((((e - s) / 2 + 127) as u32) << 23))
}

/// `square_root(x)` (LN-906): the binary64 value nearest the exact square
/// root, as IEEE 754 requires of its square root operation (natively one
/// `sqrtsd`). Worked out here in whole numbers, so the VM's answer is the
/// standard's and no host's library: `x = m * 2^e` with `e` even, the
/// root of `m * 2^s` (`s` even, so the root has 53 bits) is `q` with a
/// remainder, and `q` rounds up when the remainder is more than `q`, since
/// `(q + 1/2)^2 = q^2 + q + 1/4`; a root is never halfway. `-0.0` is its
/// own root, as IEEE 754 says; below zero is L1110.
pub fn square_root(x: f64) -> Result<f64, Fault> {
    if x == 0.0 {
        return Ok(x);
    }
    if x < 0.0 {
        return Err(Fault::NegativeRoot);
    }
    let bits = x.to_bits();
    let (field, fraction) = ((bits >> 52) as i32, bits & ((1 << 52) - 1));
    let (mut m, mut e) = if field == 0 {
        (u128::from(fraction), -1074)
    } else {
        (u128::from(fraction | 1 << 52), field - 1075)
    };
    if e % 2 != 0 {
        m <<= 1;
        e -= 1;
    }
    let length = 128 - m.leading_zeros() as i32;
    let s = (106 - length) & !1;
    let n = m << s;
    let mut q = integer_root(n);
    if n - q * q > q {
        q += 1;
    }
    // `q` is at most 2^53, exact, and the power of two is a normal
    // binary64 (a root lies between 2^-537 and 2^512).
    Ok(q as f64 * f64::from_bits((((e - s) / 2 + 1023) as u64) << 52))
}

/// The whole square root of `n`, rounded down (Newton's method from above).
fn integer_root(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let (mut x, mut y) = (n, n / 2 + 1);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// `to_float(n)`: the float nearest a whole number, ties to even (exact
/// up to 2^53 in size).
pub fn from_whole(n: i64) -> f64 {
    n as f64
}

/// `to_float(n)` of a 128-bit whole number (LN-1575): the float nearest
/// it, ties to even, rounded once (Rust's `as` from `i128` rounds so;
/// natively `wide_runtime`'s `float`). Every one is finite: 2^127 is
/// below binary64's largest, and binary32's.
pub fn from_wide(n: i128) -> f64 {
    n as f64
}

/// `from_wide` in a binary32 place (LN-620): rounded once, straight to
/// binary32, not through binary64.
pub fn from_wide32(n: i128) -> f32 {
    n as f32
}

/// 2^63, the first float too large for a whole number.
const TWO_TO_63: f64 = 9_223_372_036_854_775_808.0;

/// `x.round_toward_zero()` and the other four methods (R25): a float as a
/// whole number, rounded as written. Natively: a range test, `cvttsd2si`
/// for the part toward zero, and the fraction left over (exact) for the
/// direction, as here.
pub fn to_whole(x: f64, rounding: Rounding) -> Result<i64, Fault> {
    // Every float at or above 2^63 in size is a whole number, so none
    // rounds back into range.
    if !(-TWO_TO_63..TWO_TO_63).contains(&x) {
        return Err(Fault::Overflow);
    }
    let t = x.trunc() as i64;
    // Exact: below 2^52 in size `t` is exact as a float, and the
    // difference is `x`'s fractional bits; above, it is 0.
    let f = x - t as f64;
    Ok(match rounding {
        Rounding::TowardZero | Rounding::Exact => t,
        Rounding::TowardNegative => t - i64::from(f < 0.0),
        Rounding::TowardPositive => t + i64::from(f > 0.0),
        Rounding::AwayFromZero => t + i64::from(f > 0.0) - i64::from(f < 0.0),
        Rounding::NearestEven => {
            let odd = t & 1;
            if f > 0.5 {
                t + 1
            } else if f == 0.5 {
                t + odd
            } else if f < -0.5 {
                t - 1
            } else if f == -0.5 {
                t - odd
            } else {
                t
            }
        }
    })
}

/// `compare(a, b)` with no declared error band (R20, R12 not yet built):
/// 0 when `a` is above `b`, 1 when they overlap (are equal), 2 when it is
/// below: the members of `compare_outcome`, in order.
pub fn compare(a: f64, b: f64) -> u32 {
    if a > b {
        0
    } else if a < b {
        2
    } else {
        1
    }
}

/// The longest text `show` gives: a sign, `0.`, and 1074 fraction digits
/// (the smallest subnormal); a whole part has at most 309 digits.
pub const SHOWN_MAX: usize = 1077;

/// A float shown in a hole (LN-253) with no format: its exact value in
/// decimal, which every binary64 value has, with at least one digit after
/// the point and no trailing zeros: `0.5`, `-2.25`, `3.0`,
/// `0.1000000000000000055511151231257827021181583404541015625`. Nothing
/// is rounded, so no rounding needs naming (R25); a rounded display waits
/// for bakery formats (LN-196, LN-237). Zero is `0.0`, whatever its sign.
pub fn show(x: f64) -> String {
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1 << 52) - 1);
    let (m, e) = if exp == 0 {
        (frac, -1074)
    } else {
        (frac | (1 << 52), exp - 1075)
    };
    if m == 0 {
        return "0.0".to_string();
    }
    let mut out = String::new();
    if bits >> 63 == 1 {
        out.push('-');
    }
    if e >= 0 {
        // A whole number: m × 2^e, in limbs of 32 bits.
        let mut limbs = vec![0u32; 34];
        place(&mut limbs, m, e as u32);
        let mut digits = Vec::new();
        while limbs.iter().any(|&l| l != 0) {
            let mut rem = 0u64;
            for l in limbs.iter_mut().rev() {
                let cur = (rem << 32) | u64::from(*l);
                *l = (cur / 10) as u32;
                rem = cur % 10;
            }
            digits.push(b'0' + rem as u8);
        }
        digits.reverse();
        out.push_str(std::str::from_utf8(&digits).expect("digits"));
        out.push_str(".0");
        return out;
    }
    let k = (-e) as u32;
    let whole = if k < 64 { m >> k } else { 0 };
    let _ = write!(out, "{whole}.");
    // The fraction, m mod 2^k over 2^k, as a fixed-point number of `n`
    // limbs with its point above the top limb: each digit is what
    // multiplying by 10 carries out of the top.
    let rest = if k < 64 { m & ((1u64 << k) - 1) } else { m };
    if rest == 0 {
        out.push('0');
        return out;
    }
    let n = k.div_ceil(32) as usize;
    let mut limbs = vec![0u32; n + 1];
    place(&mut limbs, rest, n as u32 * 32 - k);
    limbs.truncate(n);
    while limbs.iter().any(|&l| l != 0) {
        let mut carry = 0u64;
        for l in limbs.iter_mut() {
            let cur = u64::from(*l) * 10 + carry;
            *l = cur as u32;
            carry = cur >> 32;
        }
        out.push((b'0' + carry as u8) as char);
    }
    out
}

/// Put `m` (below 2^53) into zeroed limbs at bit `at`.
fn place(limbs: &mut [u32], m: u64, at: u32) {
    let wide = u128::from(m) << (at % 32);
    let first = (at / 32) as usize;
    for i in 0..3 {
        if let Some(l) = limbs.get_mut(first + i) {
            *l = (wide >> (32 * i)) as u32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exact decimal value, from Rust's own exact formatting.
    fn reference(x: f64) -> String {
        let s = format!("{:.1100}", x.abs());
        let s = s.trim_end_matches('0');
        let s = if s.ends_with('.') {
            format!("{s}0")
        } else {
            s.to_string()
        };
        if x < 0.0 && s != "0.0" {
            format!("-{s}")
        } else {
            s
        }
    }

    #[test]
    fn show_is_the_exact_value() {
        let mut xs = vec![
            0.0,
            -0.0,
            0.5,
            -2.25,
            3.0,
            0.1,
            1.0 / 3.0,
            f64::MAX,
            -f64::MAX,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            f64::from_bits(0x000f_ffff_ffff_ffff),
            9_007_199_254_740_993.0,
            1e300,
            1e-300,
            123_456.789,
        ];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        for _ in 0..2000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let x = f64::from_bits(seed);
            if x.is_finite() {
                xs.push(x);
            }
        }
        for x in xs {
            assert_eq!(show(x), reference(x), "{:#x}", x.to_bits());
            assert!(show(x).len() <= SHOWN_MAX);
        }
        assert_eq!(show(f64::from_bits(1)).len(), SHOWN_MAX - 1);
        assert_eq!(show(-f64::from_bits(1)).len(), SHOWN_MAX);
    }

    #[test]
    fn rounding_to_whole_numbers() {
        use Rounding::*;
        let cases: [(f64, [i64; 5]); 9] = [
            (2.5, [2, 3, 2, 3, 2]),
            (-2.5, [-3, -2, -2, -3, -2]),
            (3.5, [3, 4, 3, 4, 4]),
            (-3.5, [-4, -3, -3, -4, -4]),
            (1.75, [1, 2, 1, 2, 2]),
            (-1.25, [-2, -1, -1, -2, -1]),
            (7.0, [7, 7, 7, 7, 7]),
            (-0.0, [0, 0, 0, 0, 0]),
            (0.4, [0, 1, 0, 1, 0]),
        ];
        for (x, want) in cases {
            for (r, w) in Rounding::METHODS.iter().zip(want) {
                assert_eq!(to_whole(x, *r), Ok(w), "{x} {r:?}");
            }
        }
        assert_eq!(to_whole(-TWO_TO_63, TowardZero), Ok(i64::MIN));
        assert_eq!(to_whole(TWO_TO_63, TowardZero), Err(Fault::Overflow));
        assert_eq!(
            to_whole(9_223_372_036_854_774_784.0, NearestEven),
            Ok(9_223_372_036_854_774_784)
        );
        assert_eq!(to_whole(f64::MAX, TowardNegative), Err(Fault::Overflow));
    }

    #[test]
    fn arithmetic_never_gives_infinity_or_nan() {
        let div = BinOp::Div(Rounding::Exact);
        assert_eq!(binary(div, 1.0, 0.0), Some(Err(Fault::DivideByZero)));
        assert_eq!(binary(div, 0.0, -0.0), Some(Err(Fault::DivideByZero)));
        assert_eq!(
            binary(BinOp::Mul, f64::MAX, 2.0),
            Some(Err(Fault::Overflow))
        );
        assert_eq!(
            binary(BinOp::Add, f64::MAX, f64::MAX),
            Some(Err(Fault::Overflow))
        );
        assert_eq!(binary(div, f64::MAX, 0.5), Some(Err(Fault::Overflow)));
        // Gradual underflow: no flush to zero.
        let tiny = f64::MIN_POSITIVE;
        assert_eq!(binary(div, tiny, 4.0), Some(Ok(f64::from_bits(1 << 50))));
        assert_eq!(
            binary(BinOp::Add, 0.1, 0.2),
            Some(Ok(0.300_000_000_000_000_04))
        );
        assert_eq!(binary(BinOp::Rem, 1.0, 2.0), None);
    }

    #[test]
    fn literals_round_to_nearest_even() {
        assert_eq!(literal("0.5"), Some(0.5));
        assert_eq!(literal("0.1"), Some(0.1));
        assert_eq!(literal("9007199254740993.0"), Some(9_007_199_254_740_992.0));
        assert_eq!(literal("0.0"), Some(0.0));
        let huge = format!("1{}.0", "0".repeat(309));
        assert_eq!(literal(&huge), None);
        let vanishing = format!("0.{}1", "0".repeat(400));
        assert_eq!(literal(&vanishing), None);
    }

    /// `square_root` is IEEE 754's correctly rounded root: the host's
    /// `sqrt` (the hardware's, correctly rounded) on random bit patterns
    /// of every exponent, subnormals and the ends included, and exact
    /// squares give their roots.
    #[test]
    fn square_root_is_correctly_rounded() {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut check = |x: f64| {
            assert_eq!(
                square_root(x).map(f64::to_bits),
                Ok(x.sqrt().to_bits()),
                "{x:e}"
            )
        };
        for _ in 0..200_000 {
            let x = f64::from_bits(next() >> 1);
            if x.is_finite() {
                check(x);
            }
        }
        for b in [1_u64, 2, 3, (1 << 52) - 1, 1 << 52, 0x7FEF_FFFF_FFFF_FFFF] {
            check(f64::from_bits(b));
        }
        for k in 1..=100_000_u64 {
            let k = k as f64;
            assert_eq!(square_root(k * k), Ok(k));
        }
        assert_eq!(square_root(2.0), Ok(std::f64::consts::SQRT_2));
        assert_eq!(
            square_root(-0.0).map(f64::to_bits),
            Ok((-0.0_f64).to_bits())
        );
        assert_eq!(square_root(-1e-300), Err(Fault::NegativeRoot));
    }

    /// A conversion factor is the binary64 nearest the exact fraction:
    /// against IEEE division where both parts are exact (below 2^53), and
    /// against the correctly rounded parse of the exact decimal for parts
    /// up to 2^63 over a power of ten.
    #[test]
    fn a_ratio_is_rounded_once_to_nearest_even() {
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..20_000 {
            let n = (next() >> 11) as i64;
            let d = ((next() >> (11 + next() % 50)) as i64).max(1);
            assert_eq!(ratio(n, d), n as f64 / d as f64, "{n}/{d}");
            assert_eq!(ratio(-n, d), -(n as f64 / d as f64), "-{n}/{d}");
        }
        for _ in 0..20_000 {
            let n = (next() >> 1) as i64;
            let k = (next() % 19) as usize;
            let digits = format!("{n:0>20}");
            let decimal = format!("{}.{}", &digits[..20 - k], &digits[20 - k..]);
            let want: f64 = decimal.parse().unwrap();
            assert_eq!(ratio(n, 10_i64.pow(k as u32)), want, "{decimal}");
        }
        assert_eq!(ratio(1, 100), 0.01);
        assert_eq!(ratio(381, 1250), 0.3048);
        assert_eq!(ratio(i64::MAX, 1), 9_223_372_036_854_775_808.0);
        assert_eq!(ratio(1, i64::MAX), 1.0 / 9_223_372_036_854_775_808.0);
        assert_eq!(convert(2.0, 1, 0, 100), Ok(0.02));
        assert_eq!(convert(1.0, 9, 160, 5), Ok(1.8 + 32.0));
        assert_eq!(convert(f64::MAX, 2, 0, 1), Err(Fault::Overflow));
    }

    /// binary32 (LN-620): the root against the hardware's `sqrtss` (Rust's
    /// `f32::sqrt`), the factor against the correctly rounded parse of its
    /// exact decimal, and the operations, literals and narrowing at
    /// binary32's limits.
    #[test]
    fn binary32_is_rounded_once_at_24_bits() {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..200_000 {
            let x = f32::from_bits((next() >> 33) as u32);
            if x.is_finite() {
                assert_eq!(
                    square_root32(x).map(f32::to_bits),
                    Ok(x.sqrt().to_bits()),
                    "{x:e}"
                );
            }
        }
        for b in [1_u32, 2, 3, (1 << 23) - 1, 1 << 23, 0x7F7F_FFFF] {
            let x = f32::from_bits(b);
            assert_eq!(square_root32(x).map(f32::to_bits), Ok(x.sqrt().to_bits()));
        }
        assert_eq!(square_root32(-1.0e-30), Err(Fault::NegativeRoot));
        for _ in 0..20_000 {
            let n = (next() >> 1) as i64;
            let k = (next() % 19) as usize;
            let digits = format!("{n:0>20}");
            let decimal = format!("{}.{}", &digits[..20 - k], &digits[20 - k..]);
            let want: f32 = decimal.parse().unwrap();
            assert_eq!(ratio32(n, 10_i64.pow(k as u32)), want, "{decimal}");
        }
        assert_eq!(ratio32(381, 1250), 0.3048_f32);
        assert_eq!(ratio32(-1, 3), -1.0_f32 / 3.0);
        // Through binary64, 1 + 2^-24 + 2^-60 would round to a binary32
        // halfway point and then to 1.
        let third = (1_i64 << 60) + (1 << 36) + 1;
        assert_eq!(ratio32(third, 1 << 60), 1.0 + f32::EPSILON);
        assert_eq!(literal32("1.0000000596046447754"), Some(1.0 + f32::EPSILON));
        assert_eq!(literal32("0.1"), Some(0.1_f32));
        assert_eq!(literal32("3.5e+38"), None);
        assert_eq!(literal32("1.0e-46"), None);
        assert_eq!(literal32("0.0e+5"), Some(0.0));
        assert_eq!(
            from_whole32((1 << 53) + (1 << 29) + 1),
            9_007_200_328_482_816.0
        );
        assert_eq!(
            binary32(BinOp::Mul, f32::MAX, 2.0),
            Some(Err(Fault::Overflow))
        );
        assert_eq!(
            binary32(BinOp::Div(Rounding::Exact), 1.0, -0.0),
            Some(Err(Fault::DivideByZero))
        );
        assert_eq!(binary32(BinOp::Add, 0.1, 0.2), Some(Ok(0.1_f32 + 0.2_f32)));
        assert_eq!(narrow(1.0e39), Err(Fault::Overflow));
        assert_eq!(narrow(0.1), Ok(0.1_f32));
        assert_eq!(convert32(2.0, 1, 0, 100), Ok(0.02_f32));
        assert_eq!(convert32(f32::MAX, 2, 0, 1), Err(Fault::Overflow));
    }

    /// `y * n` rounded by `r`, from `y`'s exact decimal (`show`) times `n`
    /// in decimal digits: a reference for `to_fixed` that shares none of
    /// its steps (LN-923).
    fn to_fixed_by_decimals(y: f64, n: u64, r: Rounding) -> Option<i64> {
        let shown = show(y);
        let negative = shown.starts_with('-');
        let digits = shown.trim_start_matches('-');
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let mut all: Vec<u32> = whole
            .chars()
            .chain(fraction.chars())
            .map(|c| c.to_digit(10).unwrap())
            .collect();
        // Times n, from the last digit.
        let mut carry: u128 = 0;
        for d in all.iter_mut().rev() {
            let v = u128::from(*d) * u128::from(n) + carry;
            *d = (v % 10) as u32;
            carry = v / 10;
        }
        while carry > 0 {
            all.insert(0, (carry % 10) as u32);
            carry /= 10;
        }
        let (int, frac) = all.split_at(all.len() - fraction.len());
        let mut magnitude: u128 = 0;
        for d in int {
            magnitude = magnitude.checked_mul(10)?.checked_add(u128::from(*d))?;
        }
        let first = frac.first().copied().unwrap_or(0);
        let others = frac.iter().skip(1).any(|d| *d != 0);
        let inexact = first != 0 || others;
        let up = match r {
            Rounding::Exact | Rounding::TowardZero => false,
            Rounding::AwayFromZero => inexact,
            Rounding::TowardNegative => negative && inexact,
            Rounding::TowardPositive => !negative && inexact,
            Rounding::NearestEven => first > 5 || (first == 5 && (others || magnitude % 2 == 1)),
        };
        let magnitude = magnitude + u128::from(up);
        if negative {
            (magnitude <= 1 << 63).then(|| (magnitude as i64).wrapping_neg())
        } else {
            i64::try_from(magnitude).ok()
        }
    }

    /// LN-923: a float made fixed point is `y * N` rounded once, exactly,
    /// by each method, at deltas binary and decimal, small and as fine as
    /// 10^-18; past a whole number it overflows.
    #[test]
    fn a_float_to_fixed_point_is_rounded_once_exactly() {
        let dens: [u64; 10] = [
            2,
            10,
            100,
            256,
            1000,
            1024 * 3125,
            1 << 59,
            298_023_223_876_953_125,
            1_000_000_000_000_000,
            MAX_DEN_FOR_TESTS,
        ];
        let mut values: Vec<f64> = vec![
            0.0,
            -0.0,
            0.1,
            -0.1,
            2.345,
            -2.345,
            12.345,
            0.005,
            -0.005,
            0.015,
            0.125,
            -0.375,
            1.0,
            -1.0,
            9_007_199_254_740_992.0,
            9_007_199_254_740_993.0,
            1.0e18,
            -1.0e18,
            9.2e18,
            9.3e18,
            -9.223_372_036_854_775_808e18,
            f64::MAX,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            -f64::from_bits(1),
            5.0e-19,
            -5.0e-19,
            1.5e-18,
        ];
        // Ties at each delta's half step, and pseudo-random bit patterns.
        for den in dens {
            values.push(0.5 / den as f64);
            values.push(-1.5 / den as f64);
            values.push(2.5 / den as f64);
        }
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        for _ in 0..400 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let y = f64::from_bits(seed);
            if y.is_finite() {
                values.push(y);
            }
            // Values near the steps that matter, too.
            values.push((seed % 2_000_000) as f64 / 1024.0 - 1000.0);
        }
        for y in values {
            for den in dens {
                for r in Rounding::METHODS {
                    let want = to_fixed_by_decimals(y, den, r).ok_or(Fault::Overflow);
                    assert_eq!(to_fixed(y, den as i64, r), want, "{y:e} at 1/{den}, {r:?}");
                }
            }
        }
    }

    /// The finest delta, 10^-18 (`fixed::MAX_DEN`).
    const MAX_DEN_FOR_TESTS: u64 = crate::fixed::MAX_DEN;

    /// LN-923: fixed point made a float is the stored whole number over N,
    /// rounded once from the exact quotient (as `ratio`), at binary64 and
    /// binary32, including steps beyond 2^53 where a float of each side
    /// would round twice.
    #[test]
    fn fixed_point_to_a_float_is_rounded_once() {
        // 2^53 + 1 steps at delta 1/2: 2^52 + 0.5, a tie, to even.
        assert_eq!(fixed_to_float((1 << 53) + 1, 2), 4_503_599_627_370_496.0);
        assert_eq!(fixed_to_float((1 << 53) + 3, 2), 4_503_599_627_370_498.0);
        // 1234 steps at delta 0.01 is the float nearest 12.34.
        assert_eq!(fixed_to_float(1234, 100), 12.34);
        assert_eq!(fixed_to_float(-1234, 100), -12.34);
        assert_eq!(fixed_to_float(0, 100).to_bits(), 0);
        assert_eq!(
            fixed_to_float(i128::from(i64::MIN), 2),
            -4_611_686_018_427_387_904.0
        );
        // 2^63 - 1 steps of 10^-18: the float nearest 9.223372036854775807.
        let k = i64::MAX;
        let n = 1_000_000_000_000_000_000_i64;
        assert_eq!(fixed_to_float(i128::from(k), n), 9.223_372_036_854_775_807);
        assert_eq!(fixed_to_float32(1234, 100), 12.34_f32);
        assert_eq!(fixed_to_float32(1, 3), 1.0_f32 / 3.0);
        for k in [1_i64, 7, 1234, -99_999, 1 << 40, i64::MAX, i64::MIN + 1] {
            for n in [2_i64, 10, 100, 256, 1000, 1 << 59, n] {
                assert_eq!(fixed_to_float(i128::from(k), n), ratio(k, n));
                assert_eq!(fixed_to_float32(i128::from(k), n), ratio32(k, n));
            }
        }
    }
}
