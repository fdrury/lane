//! The bounds of the ranges' intervals (LN-1403, LN-1940): a signed whole
//! number of 576 bits, twice the widest a program may hold
//! (`semantics::MAX_BITS`) and a word, so the arithmetic on two bounds of
//! 256-bit values, their product included, is exact until it passes `INF`
//! (`ranges.rs`), where a bound
//! saturates, and a saturated bound stays beyond every value a program
//! can hold, as `2^100` stayed beyond every 64-bit one. Nothing here is
//! used on the values a program computes, only on their bounds; the
//! arithmetic is `int::Int`'s.

/// A 576-bit two's complement number.
pub type Big = crate::int::Int<{ 2 * crate::semantics::MAX_WORDS + 1 }>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Rounding;

    #[test]
    fn arithmetic_beyond_256_bits() {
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
        // The bounds of two 256-bit values multiplied are exact.
        let h = Big::pow2(254);
        assert_eq!(h.checked_mul_below(h, 511), Some(Big::pow2(508)));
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

impl From<crate::semantics::Huge> for Big {
    fn from(v: crate::semantics::Huge) -> Big {
        v.widen()
    }
}
