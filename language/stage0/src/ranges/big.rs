//! A 256-bit signed whole number for the bounds of the ranges' intervals
//! (LN-1403): a 128-bit value's bounds, and what arithmetic on them gives,
//! before a bound too large for any value saturates to `INF`. With whole
//! numbers of 128 bits, an interval's bound can't be an `i128`: a sum of
//! two of them, or a product, leaves it, and a saturated bound must stay
//! beyond every value a program can hold, as `2^100` stayed beyond every
//! 64-bit one. Two's complement in a pair of words, high word first, so the
//! derived order is the order of the numbers.
//!
//! Only what the ranges need is here: sums, differences, products and
//! quotients that saturate at `INF` (in `ranges.rs`), comparison, and
//! conversion to and from `i128`. Arithmetic on two `Big`s never panics
//! for values inside `INF`; nothing here is used on the values a program
//! computes, only on their bounds.

use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Mul, Neg, Sub};

use crate::ast::Rounding;

/// A 256-bit two's complement number: `hi * 2^128 + lo`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Big {
    hi: i128,
    lo: u128,
}

impl Big {
    pub const ZERO: Big = Big { hi: 0, lo: 0 };
    pub const ONE: Big = Big { hi: 0, lo: 1 };

    /// `2^k`, for `k` below 255.
    pub const fn pow2(k: u32) -> Big {
        if k < 128 {
            Big { hi: 0, lo: 1 << k }
        } else {
            Big {
                hi: 1 << (k - 128),
                lo: 0,
            }
        }
    }

    pub const fn from_i128(v: i128) -> Big {
        Big {
            hi: if v < 0 { -1 } else { 0 },
            lo: v as u128,
        }
    }

    /// The value, if it is an `i128`.
    pub fn to_i128(self) -> Option<i128> {
        match self.hi {
            0 if self.lo <= i128::MAX as u128 => Some(self.lo as i128),
            -1 if self.lo > i128::MAX as u128 => Some(self.lo as i128),
            _ => None,
        }
    }

    /// The value, if it is an `i64`.
    pub fn to_i64(self) -> Option<i64> {
        self.to_i128().and_then(|v| i64::try_from(v).ok())
    }

    /// The value, clamped to the `i128`s.
    pub fn clamp_i128(self) -> i128 {
        match self.to_i128() {
            Some(v) => v,
            None if self.hi < 0 => i128::MIN,
            None => i128::MAX,
        }
    }

    pub fn signum(self) -> Big {
        match self.cmp(&Big::ZERO) {
            Ordering::Less => -Big::ONE,
            Ordering::Equal => Big::ZERO,
            Ordering::Greater => Big::ONE,
        }
    }

    pub fn is_negative(self) -> bool {
        self.hi < 0
    }

    pub fn abs(self) -> Big {
        if self.is_negative() {
            -self
        } else {
            self
        }
    }

    /// The magnitude as four 64-bit words, least significant first.
    fn words(self) -> [u64; 4] {
        let m = self.abs();
        let hi = m.hi as u128;
        [
            m.lo as u64,
            (m.lo >> 64) as u64,
            hi as u64,
            (hi >> 64) as u64,
        ]
    }

    /// The number of significant bits of the magnitude.
    fn bits(self) -> u32 {
        let w = self.words();
        for k in (0..4).rev() {
            if w[k] != 0 {
                return 64 * k as u32 + (64 - w[k].leading_zeros());
            }
        }
        0
    }

    fn from_words(w: [u64; 4], negative: bool) -> Big {
        let m = Big {
            hi: (u128::from(w[2]) | (u128::from(w[3]) << 64)) as i128,
            lo: u128::from(w[0]) | (u128::from(w[1]) << 64),
        };
        if negative {
            -m
        } else {
            m
        }
    }

    /// The product, or `None` if its magnitude would reach `2^limit`
    /// (`limit` below 255).
    pub fn checked_mul_below(self, o: Big, limit: u32) -> Option<Big> {
        if self == Big::ZERO || o == Big::ZERO {
            return Some(Big::ZERO);
        }
        if self.bits() + o.bits() > limit + 1 {
            return None;
        }
        let (a, b) = (self.words(), o.words());
        let mut out = [0u64; 8];
        for i in 0..4 {
            let mut carry: u128 = 0;
            for j in 0..4 {
                let cur = u128::from(out[i + j]) + u128::from(a[i]) * u128::from(b[j]) + carry;
                out[i + j] = cur as u64;
                carry = cur >> 64;
            }
            out[i + 4] = carry as u64;
        }
        let p = Big::from_words([out[0], out[1], out[2], out[3]], false);
        if out[4..].iter().any(|w| *w != 0) || p.bits() >= limit {
            return None;
        }
        Some(if self.is_negative() != o.is_negative() {
            -p
        } else {
            p
        })
    }

    /// Magnitudes divided: (quotient, remainder), by shifting and
    /// subtracting, one bit at a time. `d` is not zero.
    fn divmod_magnitude(n: Big, d: Big) -> (Big, Big) {
        let (n, d) = (n.abs(), d.abs());
        let mut q = Big::ZERO;
        let mut r = Big::ZERO;
        for k in (0..n.bits()).rev() {
            r = r.shl1();
            if n.bit(k) {
                r = r + Big::ONE;
            }
            if r >= d {
                r = r - d;
                q = q + Big::pow2(k);
            }
        }
        (q, r)
    }

    fn shl1(self) -> Big {
        Big {
            hi: (self.hi << 1) | ((self.lo >> 127) as i128),
            lo: self.lo << 1,
        }
    }

    fn bit(self, k: u32) -> bool {
        if k < 128 {
            (self.lo >> k) & 1 == 1
        } else {
            ((self.hi as u128) >> (k - 128)) & 1 == 1
        }
    }

    /// `p / d` rounded as `rounding` says (as `Rounding::divide` does for
    /// `i128`s). `d` is not zero.
    pub fn divide(p: Big, d: Big, rounding: Rounding) -> Big {
        let (qm, rm) = Big::divmod_magnitude(p, d);
        let negative = p.is_negative() != d.is_negative();
        let q = if negative { -qm } else { qm };
        if rm == Big::ZERO {
            return q;
        }
        let s = if negative { -Big::ONE } else { Big::ONE };
        let away = match rounding {
            Rounding::Exact | Rounding::TowardZero => false,
            Rounding::AwayFromZero => true,
            Rounding::TowardNegative => negative,
            Rounding::TowardPositive => !negative,
            Rounding::NearestEven => match rm.cmp(&(d.abs() - rm)) {
                Ordering::Less => false,
                Ordering::Greater => true,
                Ordering::Equal => qm.bit(0),
            },
        };
        if away {
            q + s
        } else {
            q
        }
    }
}

impl From<i128> for Big {
    fn from(v: i128) -> Big {
        Big::from_i128(v)
    }
}

impl From<i64> for Big {
    fn from(v: i64) -> Big {
        Big::from_i128(i128::from(v))
    }
}

impl From<i32> for Big {
    fn from(v: i32) -> Big {
        Big::from_i128(i128::from(v))
    }
}

impl From<u64> for Big {
    fn from(v: u64) -> Big {
        Big::from_i128(i128::from(v))
    }
}

impl From<u32> for Big {
    fn from(v: u32) -> Big {
        Big::from_i128(i128::from(v))
    }
}

impl From<usize> for Big {
    fn from(v: usize) -> Big {
        Big::from_i128(v as i128)
    }
}

impl Mul for Big {
    type Output = Big;
    /// Exact, for a product within 255 bits (a sign times a bound);
    /// larger panics, as an overflowing `i128` would.
    fn mul(self, o: Big) -> Big {
        self.checked_mul_below(o, 254)
            .expect("a product of bounds within 254 bits")
    }
}

impl Neg for Big {
    type Output = Big;
    fn neg(self) -> Big {
        let lo = (!self.lo).wrapping_add(1);
        let hi = (!self.hi).wrapping_add(i128::from(lo == 0));
        Big { hi, lo }
    }
}

impl Add for Big {
    type Output = Big;
    fn add(self, o: Big) -> Big {
        let (lo, carry) = self.lo.overflowing_add(o.lo);
        let hi = self.hi.wrapping_add(o.hi).wrapping_add(i128::from(carry));
        Big { hi, lo }
    }
}

impl Sub for Big {
    type Output = Big;
    fn sub(self, o: Big) -> Big {
        self + (-o)
    }
}

impl Add<i128> for Big {
    type Output = Big;
    fn add(self, o: i128) -> Big {
        self + Big::from(o)
    }
}

impl Sub<i128> for Big {
    type Output = Big;
    fn sub(self, o: i128) -> Big {
        self - Big::from(o)
    }
}

impl Mul<i128> for Big {
    type Output = Big;
    /// Exact, for a product within 255 bits (a bound times a small
    /// constant); larger panics, as an overflowing `i128` would.
    fn mul(self, o: i128) -> Big {
        self.checked_mul_below(Big::from(o), 254)
            .expect("a product of bounds within 254 bits")
    }
}

impl PartialEq<i128> for Big {
    fn eq(&self, o: &i128) -> bool {
        *self == Big::from(*o)
    }
}

impl PartialOrd<i128> for Big {
    fn partial_cmp(&self, o: &i128) -> Option<Ordering> {
        Some(self.cmp(&Big::from(*o)))
    }
}

impl fmt::Display for Big {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(v) = self.to_i128() {
            return write!(f, "{v}");
        }
        let mut digits = Vec::new();
        let mut m = self.abs();
        let ten = Big::from(10i128);
        while m != Big::ZERO {
            let (q, r) = Big::divmod_magnitude(m, ten);
            digits.push(b'0' + r.lo as u8);
            m = q;
        }
        if self.is_negative() {
            digits.push(b'-');
        }
        digits.reverse();
        f.write_str(&String::from_utf8(digits).expect("digits"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_beyond_128_bits() {
        let max = Big::from(i128::MAX);
        let min = Big::from(i128::MIN);
        assert_eq!((max + Big::ONE).to_i128(), None);
        assert_eq!(max + Big::ONE - Big::ONE, max);
        assert_eq!((min - Big::ONE + Big::ONE).to_i128(), Some(i128::MIN));
        assert!(min < Big::ZERO && max > min && -min > max);
        assert_eq!(-(-min), min);
        assert_eq!(
            max.checked_mul_below(Big::from(2i128), 254)
                .map(|p| p > max),
            Some(true)
        );
        assert_eq!(max.checked_mul_below(max, 200), None);
        assert_eq!(
            Big::from(-6i128).checked_mul_below(Big::from(7i128), 200),
            Some(Big::from(-42i128))
        );
        assert_eq!(Big::pow2(200).to_string().len(), 61);
        assert_eq!(
            (max + Big::ONE).to_string(),
            "170141183460469231731687303715884105728"
        );
        for (p, d) in [
            (7i128, 2i128),
            (-7, 2),
            (7, -2),
            (-7, -2),
            (6, 4),
            (-6, 4),
            (5, 3),
        ] {
            for r in Rounding::METHODS {
                assert_eq!(
                    Big::divide(Big::from(p), Big::from(d), r),
                    Big::from(r.divide(p, d)),
                    "{p} / {d} {r:?}"
                );
            }
        }
        let q = Big::divide(max + max, Big::from(2i128), Rounding::TowardZero);
        assert_eq!(q, max);
    }
}
