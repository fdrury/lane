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
//! number only by one of the five rounding methods (R25, LN-202).

use std::fmt::Write as _;

use crate::ast::{BinOp, Rounding};
use crate::semantics::Fault;

/// A float literal's digits (`_` and the `f` already removed): the
/// binary64 value nearest it, ties to even. `None` for a literal too large
/// for binary64, or one that isn't zero but is nearer zero than any float
/// (it would vanish).
pub fn literal(digits: &str) -> Option<f64> {
    let v: f64 = digits.replace('_', "").parse().ok()?;
    let nonzero = digits.bytes().any(|b| (b'1'..=b'9').contains(&b));
    (v.is_finite() && (v != 0.0 || !nonzero)).then_some(v)
}

/// Does a name hold floats (its unit ends in `_f`, or `_nf` if nullable,
/// R70)?
pub fn is_float_name(norm: &str) -> bool {
    crate::names::unit(norm).is_some_and(|u| {
        (u.ends_with("_f") || u.ends_with("_nf")) && crate::names::number_unit(u).is_some()
    })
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
        ExprKind::Float(_) => true,
        ExprKind::Name(n) | ExprKind::Index { base: n, .. } => is_float_name(&n.norm),
        ExprKind::Field { field, .. } => is_float_name(&field.norm),
        ExprKind::Element { base, .. } | ExprKind::View { base, .. } => written_float(base),
        ExprKind::Call { callee, .. } => callee.norm == "to_float" || is_float_name(&callee.norm),
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => written_float(operand),
        ExprKind::Binary {
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_),
            lhs,
            rhs,
        } => written_float(lhs) || written_float(rhs),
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

/// `to_float(n)`: the float nearest a whole number, ties to even (exact
/// up to 2^53 in size).
pub fn from_whole(n: i64) -> f64 {
    n as f64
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
/// below: the members of `Compare_Outcome`, in order.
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
}
