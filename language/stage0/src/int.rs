//! Signed whole numbers of a fixed number of 64-bit words (LN-1940): the
//! values of whole numbers wider than 128 bits (`Huge`, as wide as the
//! widest a program may hold, `semantics::MAX_BITS`), the constants the
//! checker folds, and the bounds of the ranges' intervals
//! (`ranges::Big`, twice as wide, so a bound beyond every value still
//! fits). Two's complement, least significant word first, as the native
//! code holds them in memory.
//!
//! Every operation works on a fixed number of words, so it takes a
//! bounded number of steps and no allocation: a sum or a difference one
//! pass with a carry, a product the schoolbook's N x N words, a quotient
//! one shift and subtract per bit (or one pass of 64-bit divisions when
//! the divisor fits a word). The `checked_` forms say when a result
//! leaves the words; the operators (`+`, `-`, unary `-`) wrap, as the
//! ranges' bounds use them only well inside, and `*` panics beyond, as
//! an overflowing `i128` would.

use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Mul, Neg, Sub};

use crate::ast::Rounding;

/// The most words any `Int` has (a product is worked out in twice as
/// many, on the stack).
const MAX_WORDS: usize = 16;

/// A signed whole number of `N` 64-bit words, two's complement, least
/// significant word first.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Int<const N: usize>([u64; N]);

impl<const N: usize> Default for Int<N> {
    fn default() -> Self {
        Self::ZERO
    }
}

impl<const N: usize> Int<N> {
    /// How many bits it has.
    pub const BITS: u32 = 64 * N as u32;
    pub const ZERO: Self = Int([0; N]);
    pub const ONE: Self = Self::from_i128(1);
    /// `2^(BITS - 1) - 1`.
    pub const MAX: Self = {
        let mut w = [u64::MAX; N];
        w[N - 1] = u64::MAX >> 1;
        Int(w)
    };
    /// `-2^(BITS - 1)`.
    pub const MIN: Self = {
        let mut w = [0; N];
        w[N - 1] = 1 << 63;
        Int(w)
    };

    pub const fn from_i128(v: i128) -> Self {
        let fill = if v < 0 { u64::MAX } else { 0 };
        let mut w = [fill; N];
        w[0] = v as u64;
        w[1] = (v >> 64) as u64;
        Int(w)
    }

    /// `2^k`, for `k` below `BITS - 1`.
    pub const fn pow2(k: u32) -> Self {
        let mut w = [0; N];
        w[(k / 64) as usize] = 1 << (k % 64);
        Int(w)
    }

    /// The words, least significant first.
    pub fn words(&self) -> &[u64; N] {
        &self.0
    }

    pub fn from_words(w: [u64; N]) -> Self {
        Int(w)
    }

    pub fn is_negative(self) -> bool {
        self.0[N - 1] >> 63 == 1
    }

    pub fn is_zero(self) -> bool {
        self.0.iter().all(|&w| w == 0)
    }

    pub fn signum(self) -> Self {
        match self.cmp(&Self::ZERO) {
            Ordering::Less => -Self::ONE,
            Ordering::Equal => Self::ZERO,
            Ordering::Greater => Self::ONE,
        }
    }

    /// The word every word beyond the value holds: its sign.
    fn fill(self) -> u64 {
        if self.is_negative() {
            u64::MAX
        } else {
            0
        }
    }

    /// The value, if it is an `i128`.
    pub fn to_i128(self) -> Option<i128> {
        let v = (u128::from(self.0[0]) | (u128::from(self.0[1]) << 64)) as i128;
        let fill = if v < 0 { u64::MAX } else { 0 };
        self.0[2..].iter().all(|&w| w == fill).then_some(v)
    }

    /// The value, if it is an `i64`.
    pub fn to_i64(self) -> Option<i64> {
        self.to_i128().and_then(|v| i64::try_from(v).ok())
    }

    /// The value, clamped to the `i128`s.
    pub fn clamp_i128(self) -> i128 {
        match self.to_i128() {
            Some(v) => v,
            None if self.is_negative() => i128::MIN,
            None => i128::MAX,
        }
    }

    /// The same value in `M` words, if it fits them.
    pub fn resize<const M: usize>(self) -> Option<Int<M>> {
        let fill = self.fill();
        let mut w = [fill; M];
        let k = N.min(M);
        w[..k].copy_from_slice(&self.0[..k]);
        let out = Int(w);
        (out.is_negative() == self.is_negative() && self.0[k..].iter().all(|&x| x == fill))
            .then_some(out)
    }

    /// The same value in `M` words, which hold it (`M` at least `N`).
    pub fn widen<const M: usize>(self) -> Int<M> {
        self.resize()
            .expect("a wider whole number holds every narrower one")
    }

    /// How many bits it needs in two's complement, its sign included: 1
    /// for 0 and -1, 64 for every `i64` beyond 32 bits, ...
    pub fn min_width(self) -> u32 {
        let x = if self.is_negative() {
            self.0.map(|w| !w)
        } else {
            self.0
        };
        ulen(&x) + 1
    }

    /// Does it fit a signed whole number of `bits` bits?
    pub fn fits(self, bits: u32) -> bool {
        self.min_width() <= bits
    }

    /// The magnitude, unsigned (the smallest one's, `2^(BITS - 1)`, too).
    pub fn magnitude(self) -> [u64; N] {
        if self.is_negative() {
            (-self).0
        } else {
            self.0
        }
    }

    /// The number of significant bits of the magnitude.
    pub fn bits(self) -> u32 {
        ulen(&self.magnitude())
    }

    /// `±m`, if it fits.
    fn from_magnitude(m: [u64; N], negative: bool) -> Option<Self> {
        let v = Int(m);
        if !negative {
            return (!v.is_negative()).then_some(v);
        }
        let n = -v;
        (n.is_negative() || n.is_zero()).then_some(n)
    }

    pub fn abs(self) -> Self {
        if self.is_negative() {
            -self
        } else {
            self
        }
    }

    pub fn checked_add(self, o: Self) -> Option<Self> {
        let r = self + o;
        (self.is_negative() != o.is_negative() || r.is_negative() == self.is_negative())
            .then_some(r)
    }

    pub fn checked_sub(self, o: Self) -> Option<Self> {
        let r = self - o;
        (self.is_negative() == o.is_negative() || r.is_negative() == self.is_negative())
            .then_some(r)
    }

    pub fn checked_neg(self) -> Option<Self> {
        (self != Self::MIN).then(|| -self)
    }

    pub fn checked_abs(self) -> Option<Self> {
        (self != Self::MIN).then(|| self.abs())
    }

    /// The product, if it fits.
    pub fn checked_mul(self, o: Self) -> Option<Self> {
        let negative = self.is_negative() != o.is_negative();
        let p = mul_magnitudes(&self.magnitude(), &o.magnitude())?;
        if p.iter().all(|&w| w == 0) {
            return Some(Self::ZERO);
        }
        Self::from_magnitude(p, negative)
    }

    /// The product, or `None` if its magnitude would reach `2^limit`
    /// (`limit` below `BITS`).
    pub fn checked_mul_below(self, o: Self, limit: u32) -> Option<Self> {
        if self.is_zero() || o.is_zero() {
            return Some(Self::ZERO);
        }
        if self.bits() + o.bits() > limit + 1 {
            return None;
        }
        let p = self.checked_mul(o)?;
        (p.bits() < limit).then_some(p)
    }

    /// `p / d` rounded as `rounding` says, and the remainder of rounding
    /// toward zero (with `p`'s sign). `d` is not zero; only `MIN / -1`
    /// leaves the words, and wraps.
    fn quotient(p: Self, d: Self, rounding: Rounding) -> (Self, Self) {
        let (qm, rm) = divmod_magnitudes(&p.magnitude(), &d.magnitude());
        let negative = p.is_negative() != d.is_negative();
        let q = if negative { -Int(qm) } else { Int(qm) };
        let r = if p.is_negative() { -Int(rm) } else { Int(rm) };
        if rm.iter().all(|&w| w == 0) {
            return (q, r);
        }
        let away = match rounding {
            Rounding::Exact | Rounding::TowardZero => false,
            Rounding::AwayFromZero => true,
            Rounding::TowardNegative => negative,
            Rounding::TowardPositive => !negative,
            Rounding::NearestEven => {
                let (rm, dm) = (Int::<N>(rm), Int::<N>(d.magnitude()));
                // The remainder is below the divisor, so `dm - rm` is
                // exact even for the smallest number's magnitude.
                match cmp_magnitudes(&rm.0, &(dm - rm).0) {
                    Ordering::Less => false,
                    Ordering::Greater => true,
                    Ordering::Equal => qm[0] & 1 == 1,
                }
            }
        };
        if away {
            (q + if negative { -Self::ONE } else { Self::ONE }, r)
        } else {
            (q, r)
        }
    }

    /// `p / d` rounded as `rounding` says (as `Rounding::divide` does for
    /// `i128`s). `d` is not zero; `MIN / -1` wraps.
    pub fn divide(p: Self, d: Self, rounding: Rounding) -> Self {
        Self::quotient(p, d, rounding).0
    }

    /// `p / d` rounded, if it fits (only `MIN / -1` doesn't). `d` is not
    /// zero.
    pub fn checked_divide(p: Self, d: Self, rounding: Rounding) -> Option<Self> {
        if p == Self::MIN && d == -Self::ONE {
            return None;
        }
        Some(Self::divide(p, d, rounding))
    }

    /// `p rem d`: the remainder of rounding toward zero, with `p`'s sign
    /// (`MIN rem -1` is 0). `d` is not zero.
    pub fn remainder(p: Self, d: Self) -> Self {
        Self::quotient(p, d, Rounding::TowardZero).1
    }

    /// `p mod d`: the remainder of rounding toward negative infinity, with
    /// `d`'s sign. `d` is not zero.
    pub fn modulo(p: Self, d: Self) -> Self {
        let r = Self::remainder(p, d);
        if !r.is_zero() && r.is_negative() != d.is_negative() {
            r + d
        } else {
            r
        }
    }

    /// The decimal digits of the value, with a `-` before a negative one.
    fn decimal(self) -> String {
        if let Some(v) = self.to_i128() {
            return v.to_string();
        }
        // Nineteen digits at a time, the most a word's division by a power
        // of ten gives.
        const CHUNK: u64 = 10_000_000_000_000_000_000;
        let mut m = self.magnitude();
        let mut chunks = Vec::new();
        while m.iter().any(|&w| w != 0) {
            let (q, r) = divmod_small(&m, CHUNK);
            chunks.push(r);
            m = q;
        }
        let mut s = String::new();
        if self.is_negative() {
            s.push('-');
        }
        let mut chunks = chunks.into_iter().rev();
        if let Some(first) = chunks.next() {
            s.push_str(&first.to_string());
        }
        for c in chunks {
            s.push_str(&format!("{c:019}"));
        }
        s
    }

    /// Text as a whole number: an optional sign, then decimal digits
    /// (with `_` between them allowed, as a literal has); `None` for no
    /// digits, anything else, or a value beyond the words.
    pub fn parse(text: &str) -> Option<Self> {
        let (negative, digits) = match text.as_bytes().first()? {
            b'-' => (true, &text[1..]),
            b'+' => (false, &text[1..]),
            _ => (false, text),
        };
        let m = Self::parse_magnitude(digits, 10)?;
        Self::from_magnitude(m, negative)
    }

    /// Digits in `radix` (2, 10 or 16), `_` between them allowed, as an
    /// unsigned magnitude, if it fits the words.
    fn parse_magnitude(digits: &str, radix: u32) -> Option<[u64; N]> {
        let mut m = [0u64; N];
        let mut any = false;
        for c in digits.chars() {
            if c == '_' {
                continue;
            }
            let d = c.to_digit(radix)?;
            any = true;
            let mut carry = u128::from(d);
            for w in m.iter_mut() {
                let t = u128::from(*w) * u128::from(radix) + carry;
                *w = t as u64;
                carry = t >> 64;
            }
            if carry != 0 {
                return None;
            }
        }
        any.then_some(m)
    }

    /// Unsigned digits in `radix` (2, 10 or 16) as a non-negative value,
    /// if it fits.
    pub fn from_radix(digits: &str, radix: u32) -> Option<Self> {
        Self::from_magnitude(Self::parse_magnitude(digits, radix)?, false)
    }

    /// The nearest binary64 float, ties to even, rounded once (LN-1575).
    pub fn to_f64(self) -> f64 {
        let (top, shift) = self.top_word();
        let m = top as f64 * 2f64.powi(shift as i32);
        if self.is_negative() {
            -m
        } else {
            m
        }
    }

    /// The nearest binary32 float, ties to even, rounded once; infinite
    /// beyond binary32's largest.
    pub fn to_f32(self) -> f32 {
        let (top, shift) = self.top_word();
        let m = top as f32;
        // Scaled by `2^shift` in binary64, which is exact (the binary32
        // value has 24 bits), and then made binary32 again, exactly or
        // infinite.
        let m = (f64::from(m) * 2f64.powi(shift as i32)) as f32;
        if self.is_negative() {
            -m
        } else {
            m
        }
    }

    /// The magnitude as `top * 2^shift`: its 64 highest bits, the lowest
    /// of them set if any bit below them is (so rounding `top` to 53 or
    /// 24 bits rounds the whole magnitude, ties included, exactly once).
    fn top_word(self) -> (u64, u32) {
        let m = self.magnitude();
        let len = ulen(&m);
        if len <= 64 {
            return (m[0], 0);
        }
        let shift = len - 64;
        let (wi, bi) = ((shift / 64) as usize, shift % 64);
        let mut top = m[wi] >> bi;
        if bi > 0 && wi + 1 < N {
            top |= m[wi + 1] << (64 - bi);
        }
        let below = m[..wi].iter().any(|&w| w != 0) || (bi > 0 && m[wi] << (64 - bi) != 0);
        (top | u64::from(below), shift)
    }
}

/// The number of significant bits of an unsigned number in words.
fn ulen(m: &[u64]) -> u32 {
    for k in (0..m.len()).rev() {
        if m[k] != 0 {
            return 64 * k as u32 + (64 - m[k].leading_zeros());
        }
    }
    0
}

fn cmp_magnitudes(a: &[u64], b: &[u64]) -> Ordering {
    for k in (0..a.len()).rev() {
        match a[k].cmp(&b[k]) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    Ordering::Equal
}

/// The product of two unsigned numbers of `N` words, if it fits `N`.
fn mul_magnitudes<const N: usize>(a: &[u64; N], b: &[u64; N]) -> Option<[u64; N]> {
    assert!(N <= MAX_WORDS, "an Int of at most {MAX_WORDS} words");
    let mut out = [0u64; 2 * MAX_WORDS];
    for i in 0..N {
        if a[i] == 0 {
            continue;
        }
        let mut carry: u128 = 0;
        for j in 0..N {
            let cur = u128::from(out[i + j]) + u128::from(a[i]) * u128::from(b[j]) + carry;
            out[i + j] = cur as u64;
            carry = cur >> 64;
        }
        out[i + N] = carry as u64;
    }
    if out[N..2 * N].iter().any(|&w| w != 0) {
        return None;
    }
    let mut p = [0u64; N];
    p.copy_from_slice(&out[..N]);
    Some(p)
}

/// An unsigned number divided by one word: (quotient, remainder). `d` is
/// not zero.
fn divmod_small<const N: usize>(n: &[u64; N], d: u64) -> ([u64; N], u64) {
    let mut q = [0u64; N];
    let mut r: u128 = 0;
    for k in (0..N).rev() {
        let cur = (r << 64) | u128::from(n[k]);
        q[k] = (cur / u128::from(d)) as u64;
        r = cur % u128::from(d);
    }
    (q, r as u64)
}

/// Unsigned numbers divided: (quotient, remainder), by one 64-bit
/// division per word when the divisor fits a word, else by shifting and
/// subtracting, one bit at a time. `d` is not zero.
fn divmod_magnitudes<const N: usize>(n: &[u64; N], d: &[u64; N]) -> ([u64; N], [u64; N]) {
    if d[1..].iter().all(|&w| w == 0) {
        let (q, r) = divmod_small(n, d[0]);
        let mut rw = [0u64; N];
        rw[0] = r;
        return (q, rw);
    }
    let mut q = [0u64; N];
    let mut r = [0u64; N];
    for k in (0..ulen(n)).rev() {
        // r = 2r + bit k of n; it stays below 2d, so within the words.
        let mut carry = (n[(k / 64) as usize] >> (k % 64)) & 1;
        for w in r.iter_mut() {
            let next = *w >> 63;
            *w = (*w << 1) | carry;
            carry = next;
        }
        if carry == 1 || cmp_magnitudes(&r, d) != Ordering::Less {
            let mut borrow = 0u64;
            for (w, &dw) in r.iter_mut().zip(d) {
                let (v, b1) = w.overflowing_sub(dw);
                let (v, b2) = v.overflowing_sub(borrow);
                *w = v;
                borrow = u64::from(b1 || b2);
            }
            q[(k / 64) as usize] |= 1 << (k % 64);
        }
    }
    (q, r)
}

impl<const N: usize> Ord for Int<N> {
    fn cmp(&self, o: &Self) -> Ordering {
        match (self.is_negative(), o.is_negative()) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            // The same sign: as unsigned words.
            _ => cmp_magnitudes(&self.0, &o.0),
        }
    }
}

impl<const N: usize> PartialOrd for Int<N> {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl<const N: usize> Neg for Int<N> {
    type Output = Self;
    /// Wraps: `-MIN` is `MIN`.
    fn neg(self) -> Self {
        let mut w = [0u64; N];
        let mut carry = 1u64;
        for (o, &x) in w.iter_mut().zip(&self.0) {
            let (v, c) = (!x).overflowing_add(carry);
            *o = v;
            carry = u64::from(c);
        }
        Int(w)
    }
}

impl<const N: usize> Add for Int<N> {
    type Output = Self;
    /// Wraps.
    fn add(self, o: Self) -> Self {
        let mut w = [0u64; N];
        let mut carry = 0u64;
        for k in 0..N {
            let (v, c1) = self.0[k].overflowing_add(o.0[k]);
            let (v, c2) = v.overflowing_add(carry);
            w[k] = v;
            carry = u64::from(c1 || c2);
        }
        Int(w)
    }
}

impl<const N: usize> Sub for Int<N> {
    type Output = Self;
    /// Wraps.
    fn sub(self, o: Self) -> Self {
        self + (-o)
    }
}

impl<const N: usize> Mul for Int<N> {
    type Output = Self;
    /// Exact, for a product within the words; larger panics, as an
    /// overflowing `i128` would.
    fn mul(self, o: Self) -> Self {
        self.checked_mul(o).expect("a product within the words")
    }
}

impl<const N: usize> Add<i128> for Int<N> {
    type Output = Self;
    fn add(self, o: i128) -> Self {
        self + Self::from_i128(o)
    }
}

impl<const N: usize> Sub<i128> for Int<N> {
    type Output = Self;
    fn sub(self, o: i128) -> Self {
        self - Self::from_i128(o)
    }
}

impl<const N: usize> Mul<i128> for Int<N> {
    type Output = Self;
    fn mul(self, o: i128) -> Self {
        self * Self::from_i128(o)
    }
}

impl<const N: usize> PartialEq<i128> for Int<N> {
    fn eq(&self, o: &i128) -> bool {
        *self == Self::from_i128(*o)
    }
}

impl<const N: usize> PartialOrd<i128> for Int<N> {
    fn partial_cmp(&self, o: &i128) -> Option<Ordering> {
        Some(self.cmp(&Self::from_i128(*o)))
    }
}

macro_rules! from_small {
    ($($t:ty),*) => {$(
        impl<const N: usize> From<$t> for Int<N> {
            fn from(v: $t) -> Self {
                Self::from_i128(v as i128)
            }
        }
    )*};
}
from_small!(i128, i64, i32, u64, u32, usize, u8);

/// Out of the range of the type converted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfRange;

macro_rules! to_small {
    ($($t:ty),*) => {$(
        impl<const N: usize> TryFrom<Int<N>> for $t {
            type Error = OutOfRange;
            fn try_from(v: Int<N>) -> Result<$t, OutOfRange> {
                v.to_i128()
                    .and_then(|v| <$t>::try_from(v).ok())
                    .ok_or(OutOfRange)
            }
        }
    )*};
}
to_small!(i128, i64, i32, u64, u32, usize, u8);

impl<const N: usize> std::str::FromStr for Int<N> {
    type Err = OutOfRange;
    /// As `parse`: an optional sign and decimal digits.
    fn from_str(s: &str) -> Result<Self, OutOfRange> {
        Self::parse(s).ok_or(OutOfRange)
    }
}

impl<const N: usize> fmt::Display for Int<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.decimal())
    }
}

impl<const N: usize> fmt::Debug for Int<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.decimal())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type I256 = Int<4>;

    fn n(s: &str) -> I256 {
        I256::parse(s).expect(s)
    }

    #[test]
    fn limits_text_and_widths() {
        // 2^255 - 1 and -2^255, as Python prints them.
        let max = "57896044618658097711785492504343953926634992332820282019728792003956564819967";
        let min = "-57896044618658097711785492504343953926634992332820282019728792003956564819968";
        assert_eq!(I256::MAX.to_string(), max);
        assert_eq!(I256::MIN.to_string(), min);
        assert_eq!(n(max), I256::MAX);
        assert_eq!(n(min), I256::MIN);
        assert_eq!(I256::parse(&format!("{max}0")), None);
        assert_eq!(
            I256::parse(
                "57896044618658097711785492504343953926634992332820282019728792003956564819968"
            ),
            None
        );
        assert_eq!(I256::parse(""), None);
        assert_eq!(I256::parse("-"), None);
        assert_eq!(I256::parse("1x"), None);
        assert_eq!(n("+1_000"), I256::from(1000i64));
        assert_eq!(I256::pow2(200).to_string().len(), 61);
        assert_eq!(I256::MAX.min_width(), 256);
        assert_eq!(I256::MIN.min_width(), 256);
        assert_eq!(I256::from(i64::MAX).min_width(), 64);
        assert_eq!(I256::from(i64::MIN).min_width(), 64);
        assert_eq!((I256::from(i64::MAX) + I256::ONE).min_width(), 65);
        assert!(I256::from(i128::MIN).fits(128) && !(I256::from(i128::MIN) - I256::ONE).fits(128));
        assert_eq!(I256::from(i128::MIN).to_i128(), Some(i128::MIN));
        assert_eq!((I256::from(i128::MAX) + I256::ONE).to_i128(), None);
        assert_eq!(
            I256::from_radix(
                "FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF",
                16
            ),
            None
        );
        assert_eq!(
            I256::from_radix(
                "7FFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF_FFFF",
                16
            ),
            Some(I256::MAX)
        );
        assert_eq!(I256::from_radix("1010", 2), Some(I256::from(10i64)));
        let r: Option<Int<2>> = I256::MAX.resize();
        assert_eq!(r, None);
        let r: Option<Int<2>> = I256::from(-5i64).resize();
        assert_eq!(r, Some(Int::<2>::from(-5i64)));
        let w: Int<8> = I256::MIN.widen();
        assert_eq!(w.to_string(), min);
    }

    #[test]
    fn arithmetic_and_its_overflow() {
        let p = n("18446744073709551616"); // 2^64
                                           // (2^64)^3 = 2^192, and (2^127)^2 = 2^254, as Python gives them.
        assert_eq!(
            (p * p * p).to_string(),
            "6277101735386680763835789423207666416102355444464034512896"
        );
        let h = I256::pow2(127);
        assert_eq!(
            (h * h).to_string(),
            "28948022309329048855892746252171976963317496166410141009864396001978282409984"
        );
        assert_eq!(I256::pow2(128).checked_mul(I256::pow2(127)), None);
        assert_eq!(I256::MAX.checked_add(I256::ONE), None);
        assert_eq!(I256::MIN.checked_sub(I256::ONE), None);
        assert_eq!(I256::MIN.checked_neg(), None);
        assert_eq!(I256::MIN.checked_abs(), None);
        assert_eq!(I256::MIN.checked_mul(-I256::ONE), None);
        assert_eq!(I256::MIN.checked_mul(I256::ONE), Some(I256::MIN));
        assert_eq!(
            (-I256::pow2(254)).checked_mul(I256::from(2i64)),
            Some(I256::MIN)
        );
        assert_eq!(I256::pow2(254).checked_mul(I256::from(2i64)), None);
        assert_eq!(
            I256::checked_divide(I256::MIN, -I256::ONE, Rounding::TowardZero),
            None
        );
        assert_eq!(I256::remainder(I256::MIN, -I256::ONE), I256::ZERO);
        // 50! as Python gives it.
        let mut f = I256::ONE;
        for k in 1..=50i64 {
            f = f.checked_mul(I256::from(k)).expect("50! fits");
        }
        assert_eq!(
            f.to_string(),
            "30414093201713378043612608166064768844377641568960512000000000000"
        );
        // 57! fits 256 bits (255 bits and a sign); 58! doesn't.
        for k in 51..=57i64 {
            f = f.checked_mul(I256::from(k)).expect("57! fits");
        }
        assert_eq!(f.min_width(), 256);
        assert_eq!(f.checked_mul(I256::from(58i64)), None);
        // Division by a multi-word divisor, every rounding, against i128.
        for (a, b) in [
            (7i128, 2i128),
            (-7, 2),
            (7, -2),
            (-7, -2),
            (6, 4),
            (-6, 4),
            (5, 3),
        ] {
            for r in Rounding::METHODS {
                let k = I256::pow2(150);
                assert_eq!(
                    I256::divide(I256::from(a) * k, I256::from(b) * k, r),
                    I256::from(r.divide(a, b)),
                    "{a} / {b} {r:?}"
                );
                assert_eq!(
                    I256::divide(I256::from(a), I256::from(b), r),
                    I256::from(r.divide(a, b))
                );
            }
            assert_eq!(
                I256::remainder(I256::from(a), I256::from(b)),
                I256::from(a % b)
            );
            let m = if a % b != 0 && ((a % b) < 0) != (b < 0) {
                a % b + b
            } else {
                a % b
            };
            assert_eq!(I256::modulo(I256::from(a), I256::from(b)), I256::from(m));
        }
        let x = n("123456789012345678901234567890123456789012345678901234567890");
        let y = n("987654321098765432109876543210");
        let q = I256::divide(x, y, Rounding::TowardZero);
        let r = I256::remainder(x, y);
        assert_eq!(q * y + r, x);
        assert_eq!(q.to_string(), "124999998860937500014238281249");
        assert!(r >= I256::ZERO && r < y);
    }

    #[test]
    fn floats_round_once_to_nearest_even() {
        assert_eq!(I256::pow2(200).to_f64(), 2f64.powi(200));
        assert_eq!((-I256::pow2(200)).to_f64(), -(2f64.powi(200)));
        assert_eq!(I256::MAX.to_f64(), 2f64.powi(255));
        // 2^60 + 2^7 + 1: the tie broken by the bit below it.
        let t = I256::pow2(160) + I256::pow2(107) + I256::ONE;
        assert_eq!(t.to_f64(), 2f64.powi(160) + 2f64.powi(108));
        let t = I256::pow2(160) + I256::pow2(107);
        assert_eq!(t.to_f64(), 2f64.powi(160));
        for v in [
            0i128,
            1,
            -1,
            12345,
            i128::from(i64::MAX),
            i128::MAX,
            i128::MIN,
        ] {
            assert_eq!(I256::from(v).to_f64(), v as f64);
            assert_eq!(I256::from(v).to_f32(), v as f32);
        }
        assert!(I256::pow2(200).to_f32().is_infinite());
    }

    #[test]
    fn ordering() {
        let mut v = vec![
            I256::MAX,
            I256::ZERO,
            I256::MIN,
            -I256::ONE,
            I256::pow2(200),
            -I256::pow2(130),
        ];
        v.sort();
        assert_eq!(
            v,
            vec![
                I256::MIN,
                -I256::pow2(130),
                -I256::ONE,
                I256::ZERO,
                I256::pow2(200),
                I256::MAX
            ]
        );
    }
}
