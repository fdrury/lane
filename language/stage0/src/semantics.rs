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

/// Whole numbers whose range goes beyond 64 bits (LN-1403): held in 128
/// bits, with the same operators and the same faults, every intermediate
/// fitting 128 bits. A 64-bit value meeting a 128-bit one is widened
/// first, which is exact.
pub mod wide {
    use super::Fault;
    use crate::ast::{BinOp, Rounding};

    /// A literal's digits as a 128-bit whole number.
    pub fn literal(digits: &str) -> Option<i128> {
        digits.replace('_', "").parse::<i128>().ok()
    }

    /// `-digits`, where `2^127` gives `MIN`.
    pub fn negative_literal(digits: &str) -> Option<i128> {
        format!("-{}", digits.replace('_', "")).parse::<i128>().ok()
    }

    /// `a / b`, rounded as written (R104). Only `MIN / -1` overflows.
    pub fn divide(a: i128, b: i128, rounding: Rounding) -> Result<i128, Fault> {
        if b == 0 {
            return Err(Fault::DivideByZero);
        }
        let q = a.checked_div(b).ok_or(Fault::Overflow)?;
        let r = a.checked_rem(b).ok_or(Fault::Overflow)?;
        if r == 0 {
            return Ok(q);
        }
        // The exact quotient's sign; the remainder has the dividend's.
        let negative = (r < 0) != (b < 0);
        let away = match rounding {
            Rounding::Exact | Rounding::TowardZero => false,
            Rounding::AwayFromZero => true,
            Rounding::TowardNegative => negative,
            Rounding::TowardPositive => !negative,
            Rounding::NearestEven => {
                let (r, d) = (r.unsigned_abs(), b.unsigned_abs());
                match r.cmp(&(d - r)) {
                    std::cmp::Ordering::Less => false,
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Equal => q % 2 != 0,
                }
            }
        };
        if !away {
            return Ok(q);
        }
        let s = if negative { -1 } else { 1 };
        q.checked_add(s).ok_or(Fault::Overflow)
    }

    /// `a rem b` (R64): `MIN rem -1` is 0.
    pub fn remainder(a: i128, b: i128) -> Result<i128, Fault> {
        if b == 0 {
            return Err(Fault::DivideByZero);
        }
        Ok(a.checked_rem(b).unwrap_or(0))
    }

    /// `a mod b` (R64): with `b`'s sign.
    pub fn modulo(a: i128, b: i128) -> Result<i128, Fault> {
        let r = remainder(a, b)?;
        Ok(if r != 0 && ((r < 0) != (b < 0)) {
            r + b
        } else {
            r
        })
    }

    pub fn negate(a: i128) -> Result<i128, Fault> {
        a.checked_neg().ok_or(Fault::Overflow)
    }

    pub fn absolute(a: i128) -> Result<i128, Fault> {
        a.checked_abs().ok_or(Fault::Overflow)
    }

    /// A whole-number operator on two 128-bit whole numbers. `None` for an
    /// operator that isn't arithmetic.
    pub fn binary(op: BinOp, a: i128, b: i128) -> Option<Result<i128, Fault>> {
        Some(match op {
            BinOp::Add => a.checked_add(b).ok_or(Fault::Overflow),
            BinOp::Sub => a.checked_sub(b).ok_or(Fault::Overflow),
            BinOp::Mul => a.checked_mul(b).ok_or(Fault::Overflow),
            BinOp::Div(rounding) => divide(a, b, rounding),
            BinOp::Rem => remainder(a, b),
            BinOp::Mod => modulo(a, b),
            _ => return None,
        })
    }

    /// A unit conversion of a 128-bit value: `(x * num + add) / den`,
    /// exact inside, as a 64-bit one's is (LN-1574): the product and the
    /// sum are worked out in 256 bits (192 suffice: a 128-bit value times
    /// a 64-bit factor is below 2^190 in size), and only the result,
    /// rounded once as written, must fit 128 bits. Natively the routine
    /// `convert` of `wide_runtime.rs` does the same, with `mul` and `div`.
    /// `den` is positive.
    pub fn convert(
        x: i128,
        num: i64,
        add: i64,
        den: i64,
        rounding: Rounding,
    ) -> Result<i128, Fault> {
        if den <= 0 {
            return Err(Fault::DivideByZero);
        }
        // The product's sign and magnitude, `hi * 2^64 + lo`.
        let negative = (x < 0) != (num < 0) && x != 0 && num != 0;
        let (m, n) = (x.unsigned_abs(), u128::from(num.unsigned_abs()));
        let low = (m & u128::from(u64::MAX)) * n;
        let mut lo = low as u64;
        let mut hi = (m >> 64) * n + (low >> 64);
        let mut negative = negative;
        // Plus `add`: the same sign adds magnitudes, the other subtracts
        // the smaller from the larger.
        let a = add.unsigned_abs();
        if (add != 0 && (add < 0) == negative) || (hi == 0 && lo == 0) {
            negative = add < 0 || (add == 0 && negative);
            let (l, carry) = lo.overflowing_add(a);
            lo = l;
            hi += u128::from(carry);
        } else if add != 0 {
            if hi > 0 || lo >= a {
                let (l, borrow) = lo.overflowing_sub(a);
                lo = l;
                hi -= u128::from(borrow);
            } else {
                lo = a - lo;
                negative = !negative;
            }
        }
        // Divided by `den`: the high part, then its remainder beside the
        // low word, which is below 2^127.
        let d = den.unsigned_abs();
        let (q_hi, r_hi) = (hi / u128::from(d), hi % u128::from(d));
        let rest = (r_hi << 64) | u128::from(lo);
        let (q_lo, r) = (rest / u128::from(d), (rest % u128::from(d)) as u64);
        if q_hi >> 64 != 0 {
            return Err(Fault::Overflow);
        }
        let q = (q_hi << 64) | q_lo;
        let away = r != 0
            && match rounding {
                Rounding::Exact | Rounding::TowardZero => false,
                Rounding::AwayFromZero => true,
                Rounding::TowardNegative => negative,
                Rounding::TowardPositive => !negative,
                Rounding::NearestEven => match r.cmp(&(d - r)) {
                    std::cmp::Ordering::Less => false,
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Equal => q % 2 != 0,
                },
            };
        let q = q.checked_add(u128::from(away)).ok_or(Fault::Overflow)?;
        if negative {
            0i128.checked_sub_unsigned(q).ok_or(Fault::Overflow)
        } else {
            i128::try_from(q).map_err(|_| Fault::Overflow)
        }
    }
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

    /// LN-1574: a 128-bit conversion is exact inside, in 256 bits, and only
    /// its result must fit 128 bits; the expected values are Python's,
    /// with exact fractions.
    #[test]
    fn a_128_bit_conversion_is_exact_inside() {
        let m = i128::MAX;
        let cases: [(i128, i64, i64, i64, Rounding, Result<i128, Fault>); 12] = [
            (
                m,
                1000,
                0,
                1024,
                Rounding::TowardZero,
                Ok(166153499473114484112975882535043071999),
            ),
            (
                i128::MIN,
                3,
                5,
                7,
                Rounding::NearestEven,
                Ok(-72917650054486813599294558735378902454),
            ),
            (m, 2, 0, 1, Rounding::TowardZero, Err(Fault::Overflow)),
            (i128::MIN, 1, 0, 1, Rounding::TowardZero, Ok(i128::MIN)),
            (
                i128::MIN,
                -1,
                0,
                1,
                Rounding::TowardZero,
                Err(Fault::Overflow),
            ),
            (
                m,
                9_000_000_000_000_000_000,
                -123,
                9_000_000_000_000_000_001,
                Rounding::NearestEven,
                Ok(170141183460469231712782727775831968870),
            ),
            (
                -(m - 4),
                1_000_000_007,
                999,
                1_000_000_009,
                Rounding::TowardNegative,
                Ok(-170141183120186867873290114978084196932),
            ),
            (
                12345678901234567890123456789,
                5,
                -9,
                9,
                Rounding::TowardPositive,
                Ok(6858710500685871050068587104),
            ),
            (
                -12345678901234567890123456789,
                5,
                9,
                9,
                Rounding::AwayFromZero,
                Ok(-6858710500685871050068587104),
            ),
            (0, 7, -3, 2, Rounding::NearestEven, Ok(-2)),
            (1, 1, -3, 2, Rounding::NearestEven, Ok(-1)),
            (-1, 1, 1, 2, Rounding::AwayFromZero, Ok(0)),
        ];
        for (x, num, add, den, rounding, want) in cases {
            assert_eq!(
                wide::convert(x, num, add, den, rounding),
                want,
                "{x} * {num} + {add} / {den}"
            );
        }
        // Where the product fits 128 bits, as `divide` gives it.
        for x in [-1_000_000_007i128, -3, 0, 5, 1 << 100, -(1 << 90) + 17] {
            for (num, add, den) in [(3i64, -7i64, 10i64), (1, 0, 1_024), (-9, 4, 5)] {
                for rounding in [
                    Rounding::TowardZero,
                    Rounding::TowardNegative,
                    Rounding::TowardPositive,
                    Rounding::AwayFromZero,
                    Rounding::NearestEven,
                ] {
                    let p = x * i128::from(num) + i128::from(add);
                    assert_eq!(
                        wide::convert(x, num, add, den, rounding),
                        wide::divide(p, i128::from(den), rounding),
                        "{x} * {num} + {add} / {den} {rounding:?}"
                    );
                }
            }
        }
    }
}
