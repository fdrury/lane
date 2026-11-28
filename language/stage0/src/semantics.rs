//! What whole-number arithmetic means: one definition, used by every
//! engine (LN-350).
//!
//! Every whole number, and every intermediate result of an operator, is a
//! 64-bit signed number. An operation whose exact result doesn't fit is an
//! overflow (L1009), the same coded run-time error on the VM and
//! natively, unless the ranges prove it can't happen
//! (design notes 5.2a), in which case native code leaves the check out.
//! Constant folding (`check::fold_constant`), the ranges (5.2a: "fits 64
//! bits"), and the unit conversions (R25) use the same functions, so the
//! engines and the checker can't drift apart.
//!
//! How others do it: Java and Go define 64-bit `long`/`int64` arithmetic
//! that wraps; Rust traps on overflow in debug builds and wraps in release
//! unless `overflow-checks` is on; Ada (and SPARK) raise
//! `Constraint_Error` when an intermediate leaves the base type's range,
//! and SPARK proves that it can't; C leaves signed overflow undefined.
//! Lane takes Ada's rule with a 64-bit base range on every engine, the
//! widest any intermediate may use (R86): ranges choose narrower storage,
//! never a wider intermediate. A unit conversion (`(x * num + add) / den`,
//! rounded once) is one operation: its product is exact in 128 bits inside
//! it, as native code computes it, and only its result must fit.

use crate::ast::{BinOp, Rounding};

/// The smallest whole number.
pub const MIN: i64 = i64::MIN;
/// The largest whole number.
pub const MAX: i64 = i64::MAX;

/// Why an operation has no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The exact result is outside `MIN..=MAX` (L1009).
    Overflow,
    /// A divisor of 0 (L1002).
    DivideByZero,
    /// The square root of a float below zero (L1110, LN-906).
    NegativeRoot,
}

impl Fault {
    /// The run-time error's code.
    pub fn code(self) -> &'static str {
        match self {
            Fault::Overflow => "L1009",
            Fault::DivideByZero => "L1002",
            Fault::NegativeRoot => "L1110",
        }
    }

    /// The run-time error's message, as every engine words it.
    pub fn message(self) -> &'static str {
        match self {
            Fault::Overflow => "arithmetic overflow",
            Fault::DivideByZero => "division by zero",
            Fault::NegativeRoot => "square root of a number below zero",
        }
    }
}

/// Does an exact value fit a whole number? (The ranges and the unit
/// checker compute exactly in 128 bits and ask this.)
pub fn fits(v: i128) -> bool {
    i64::try_from(v).is_ok()
}

/// An exact value as a whole number, or an overflow.
pub fn narrow(v: i128) -> Result<i64, Fault> {
    i64::try_from(v).map_err(|_| Fault::Overflow)
}

/// A literal's digits (`_` already removed by the lexer's text, or kept:
/// either is accepted) as a whole number. `9223372036854775808` has no
/// value alone; only its negation does (see `negative_literal`).
pub fn literal(digits: &str) -> Option<i64> {
    digits.replace('_', "").parse::<i64>().ok()
}

/// `-digits`, where `9223372036854775808` gives `MIN`.
pub fn negative_literal(digits: &str) -> Option<i64> {
    format!("-{}", digits.replace('_', "")).parse::<i64>().ok()
}

pub fn add(a: i64, b: i64) -> Result<i64, Fault> {
    a.checked_add(b).ok_or(Fault::Overflow)
}

pub fn subtract(a: i64, b: i64) -> Result<i64, Fault> {
    a.checked_sub(b).ok_or(Fault::Overflow)
}

pub fn multiply(a: i64, b: i64) -> Result<i64, Fault> {
    a.checked_mul(b).ok_or(Fault::Overflow)
}

/// `a / b`, rounded as written after it (R104; `Exact` means the checker
/// proved there is no remainder). Only `MIN / -1` overflows.
pub fn divide(a: i64, b: i64, rounding: Rounding) -> Result<i64, Fault> {
    if b == 0 {
        return Err(Fault::DivideByZero);
    }
    narrow(rounding.divide(i128::from(a), i128::from(b)))
}

/// `a rem b`: the remainder of rounding toward zero, with `a`'s sign
/// (R64). `MIN rem -1` is 0: the remainder always fits.
pub fn remainder(a: i64, b: i64) -> Result<i64, Fault> {
    if b == 0 {
        return Err(Fault::DivideByZero);
    }
    Ok(a.checked_rem(b).unwrap_or(0))
}

/// `a mod b`: the remainder of rounding toward negative infinity, with
/// `b`'s sign (R64). It always fits.
pub fn modulo(a: i64, b: i64) -> Result<i64, Fault> {
    let r = remainder(a, b)?;
    Ok(if r != 0 && ((r < 0) != (b < 0)) {
        r + b
    } else {
        r
    })
}

/// `-a`: only `MIN` has no negation.
pub fn negate(a: i64) -> Result<i64, Fault> {
    a.checked_neg().ok_or(Fault::Overflow)
}

/// `absolute_value(a)`: only `MIN` has none.
pub fn absolute(a: i64) -> Result<i64, Fault> {
    a.checked_abs().ok_or(Fault::Overflow)
}

/// `to_count(pattern)`: a bit pattern's value as a whole number; a 64-bit
/// pattern with its top bit set doesn't fit.
pub fn from_bits(value: u64) -> Result<i64, Fault> {
    i64::try_from(value).map_err(|_| Fault::Overflow)
}

/// A whole-number operator (`+ - * / rem mod`) on two whole numbers.
/// `None` for an operator that isn't arithmetic.
pub fn binary(op: BinOp, a: i64, b: i64) -> Option<Result<i64, Fault>> {
    Some(match op {
        BinOp::Add => add(a, b),
        BinOp::Sub => subtract(a, b),
        BinOp::Mul => multiply(a, b),
        BinOp::Div(rounding) => divide(a, b, rounding),
        BinOp::Rem => remainder(a, b),
        BinOp::Mod => modulo(a, b),
        _ => return None,
    })
}

/// A unit conversion (R25, R101): `(x * num + add) / den`, exact inside
/// (in 128 bits: the product of two 64-bit numbers is below 2^126 in
/// size), rounded once as written; only the result must fit. `den` is
/// positive.
pub fn convert(x: i64, num: i64, add: i64, den: i64, rounding: Rounding) -> Result<i64, Fault> {
    if den == 0 {
        return Err(Fault::DivideByZero);
    }
    let p = i128::from(x) * i128::from(num) + i128::from(add);
    narrow(rounding.divide(p, i128::from(den)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_intermediate_fits_64_bits() {
        assert_eq!(add(MAX, 1), Err(Fault::Overflow));
        assert_eq!(subtract(MIN, 1), Err(Fault::Overflow));
        assert_eq!(multiply(MIN, -1), Err(Fault::Overflow));
        assert_eq!(multiply(1 << 32, 1 << 31), Err(Fault::Overflow));
        assert_eq!(multiply(1 << 31, 1 << 31), Ok(1 << 62));
        assert_eq!(divide(MIN, -1, Rounding::TowardZero), Err(Fault::Overflow));
        assert_eq!(divide(MIN, 1, Rounding::Exact), Ok(MIN));
        assert_eq!(divide(1, 0, Rounding::Exact), Err(Fault::DivideByZero));
        assert_eq!(remainder(MIN, -1), Ok(0));
        assert_eq!(modulo(MIN, -1), Ok(0));
        assert_eq!(remainder(-7, 3), Ok(-1));
        assert_eq!(modulo(-7, 3), Ok(2));
        assert_eq!(modulo(7, -3), Ok(-2));
        assert_eq!(remainder(1, 0), Err(Fault::DivideByZero));
        assert_eq!(negate(MIN), Err(Fault::Overflow));
        assert_eq!(negate(MAX), Ok(MIN + 1));
        assert_eq!(absolute(MIN), Err(Fault::Overflow));
        assert_eq!(negative_literal("9_223_372_036_854_775_808"), Some(MIN));
        assert_eq!(literal("9223372036854775808"), None);
    }

    #[test]
    fn a_conversion_is_one_operation() {
        // The product leaves 64 bits, the rounded result doesn't.
        assert_eq!(convert(MAX, 1000, 0, 1000, Rounding::Exact), Ok(MAX));
        assert_eq!(convert(MAX, 2, 0, 1, Rounding::Exact), Err(Fault::Overflow));
        assert_eq!(convert(-5, 1, 0, 2, Rounding::TowardNegative), Ok(-3));
        assert_eq!(convert(5, 1, 0, 2, Rounding::NearestEven), Ok(2));
    }
}
