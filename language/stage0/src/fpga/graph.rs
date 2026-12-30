//! The hardware graph: every value the circuit computes, as a node with
//! an operation and an exact interval (design notes 13.12).
//!
//! A node's interval gives its width: a value from `lo` to `hi` is held in
//! the fewest two's-complement bits that hold both, so `range 0 .. 120`
//! is 8 bits inside (7 and a sign bit, which synthesis removes) and 7 at
//! a port. Every operation's interval is worked out from its operands',
//! exactly for `+`, `-` and `*`, so no intermediate ever wraps: the
//! circuit computes the mathematical value, as Lane's arithmetic does
//! (5.3). Nodes are shared (the same operation on the same operands is
//! one node) and constants fold, so the Verilog has no repeated logic.

use std::collections::HashMap;

use crate::ast::Rounding;

/// A node's number in [`Graph::nodes`].
pub type N = u32;

/// What a node holds: a condition (one bit), or a whole number between
/// two bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Flag,
    Num(i128, i128),
}

impl Kind {
    /// The width of the node's wire: 1 for a flag; for a number, the
    /// fewest two's-complement bits that hold both bounds.
    pub fn width(self) -> u32 {
        match self {
            Kind::Flag => 1,
            Kind::Num(lo, hi) => signed_width(lo).max(signed_width(hi)),
        }
    }

    pub fn bounds(self) -> (i128, i128) {
        match self {
            Kind::Flag => (0, 1),
            Kind::Num(lo, hi) => (lo, hi),
        }
    }
}

/// The fewest two's-complement bits that hold `v` (at least 1).
pub fn signed_width(v: i128) -> u32 {
    if v >= 0 {
        129 - v.leading_zeros()
    } else {
        129 - (!v).leading_zeros()
    }
    .max(1)
}

/// The fewest bits that hold `v` unsigned (at least 1).
pub fn unsigned_width(v: i128) -> u32 {
    (128 - v.leading_zeros()).max(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    pub fn symbol(self) -> &'static str {
        match self {
            Cmp::Eq => "==",
            Cmp::Ne => "!=",
            Cmp::Lt => "<",
            Cmp::Le => "<=",
            Cmp::Gt => ">",
            Cmp::Ge => ">=",
        }
    }

    fn holds(self, a: i128, b: i128) -> bool {
        match self {
            Cmp::Eq => a == b,
            Cmp::Ne => a != b,
            Cmp::Lt => a < b,
            Cmp::Le => a <= b,
            Cmp::Gt => a > b,
            Cmp::Ge => a >= b,
        }
    }
}

/// A node's operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// A constant (a flag's is 0 or 1).
    Const(i128),
    /// An input port, by its position.
    Input(u32),
    /// A register's value at the start of the clock cycle, by its number.
    Reg(u32),
    /// Element `e` of array parameter `a`, as the module loaded it
    /// through the array's port: (a, e).
    InElem(u32, u32),
    /// The element block RAM `m` read in the last clock cycle: its read
    /// register.
    MemData(u32),
    Add(N, N),
    Sub(N, N),
    Mul(N, N),
    /// The quotient rounded toward zero (Verilog `/`); the divisor is
    /// never 0.
    Quot(N, N),
    /// The remainder with the dividend's sign (Verilog `%`); the divisor
    /// is never 0.
    Rem(N, N),
    /// An arithmetic shift right by a constant: the quotient by `2^k`
    /// rounded toward negative.
    Shr(N, u32),
    /// The low `k` bits, as a number from 0 to `2^k - 1`.
    Low(N, u32),
    Cmp(Cmp, N, N),
    And(N, N),
    Or(N, N),
    Xor(N, N),
    Not(N),
    /// `cond ? a : b`.
    Mux(N, N, N),
    /// The same value at the node's own interval, which is narrower than
    /// the operand's (a store into a declared range: the value is proved
    /// inside it, or a kept check raises `fault` when it isn't).
    Narrow(N),
    /// Bit patterns of `w` bits (R61), each a number from 0 to
    /// `2^w - 1`: per-bit and, or, xor and not.
    BitAnd(N, N),
    BitOr(N, N),
    BitXor(N, N),
    BitNot(N, u32),
    /// A shift left by a constant, keeping `w` bits: (operand, k, w).
    Shl(N, u32, u32),
    /// The low `w` bits of a number, as a bit pattern (wrapping
    /// arithmetic's result).
    Wrap(N, u32),
}

#[derive(Clone, Debug)]
pub struct Node {
    pub op: Op,
    pub kind: Kind,
}

/// Every node of one circuit.
#[derive(Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    memo: HashMap<(Op, Kind), N>,
    /// An interval went beyond 128 bits: the design is refused (L1204).
    pub too_wide: bool,
}

fn sat_add(a: i128, b: i128, wide: &mut bool) -> i128 {
    a.checked_add(b).unwrap_or_else(|| {
        *wide = true;
        if a > 0 {
            i128::MAX
        } else {
            i128::MIN
        }
    })
}

fn sat_mul(a: i128, b: i128, wide: &mut bool) -> i128 {
    a.checked_mul(b).unwrap_or_else(|| {
        *wide = true;
        if (a < 0) == (b < 0) {
            i128::MAX
        } else {
            i128::MIN
        }
    })
}

impl Graph {
    pub fn new() -> Graph {
        Graph::default()
    }

    pub fn kind(&self, n: N) -> Kind {
        self.nodes[n as usize].kind
    }

    pub fn op(&self, n: N) -> Op {
        self.nodes[n as usize].op
    }

    /// The node's constant, if it is one.
    pub fn konst(&self, n: N) -> Option<i128> {
        match self.op(n) {
            Op::Const(v) => Some(v),
            _ => None,
        }
    }

    pub fn bounds(&self, n: N) -> (i128, i128) {
        self.kind(n).bounds()
    }

    fn make(&mut self, op: Op, kind: Kind) -> N {
        let kind = match kind {
            Kind::Num(lo, hi) if lo == hi => {
                if !matches!(op, Op::Const(_)) {
                    return self.num(lo);
                }
                kind
            }
            k => k,
        };
        if let Some(n) = self.memo.get(&(op, kind)) {
            return *n;
        }
        let n = self.nodes.len() as N;
        self.nodes.push(Node { op, kind });
        self.memo.insert((op, kind), n);
        n
    }

    /// A node as it is, with no folding: for rebuilding a node with new
    /// operands at its own interval (`pipeline.rs`).
    pub fn remake(&mut self, op: Op, kind: Kind) -> N {
        self.make(op, kind)
    }

    pub fn num(&mut self, v: i128) -> N {
        self.make(Op::Const(v), Kind::Num(v, v))
    }

    pub fn flag(&mut self, b: bool) -> N {
        self.make(Op::Const(i128::from(b)), Kind::Flag)
    }

    pub fn input(&mut self, port: u32, kind: Kind) -> N {
        self.make(Op::Input(port), kind)
    }

    pub fn in_elem(&mut self, port: u32, elem: u32, kind: Kind) -> N {
        self.make(Op::InElem(port, elem), kind)
    }

    pub fn mem_data(&mut self, m: u32, kind: Kind) -> N {
        self.make(Op::MemData(m), kind)
    }

    pub fn reg(&mut self, reg: u32, kind: Kind) -> N {
        self.make(Op::Reg(reg), kind)
    }

    pub fn add(&mut self, a: N, b: N) -> N {
        let ((alo, ahi), (blo, bhi)) = (self.bounds(a), self.bounds(b));
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            let mut w = false;
            let v = sat_add(x, y, &mut w);
            self.too_wide |= w;
            return self.num(v);
        }
        if self.konst(b) == Some(0) {
            return a;
        }
        if self.konst(a) == Some(0) {
            return b;
        }
        let mut w = false;
        let kind = Kind::Num(sat_add(alo, blo, &mut w), sat_add(ahi, bhi, &mut w));
        self.too_wide |= w;
        self.make(Op::Add(a, b), kind)
    }

    pub fn sub(&mut self, a: N, b: N) -> N {
        let ((alo, ahi), (blo, bhi)) = (self.bounds(a), self.bounds(b));
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            let mut w = false;
            let v = sat_add(x, y.checked_neg().unwrap_or(i128::MAX), &mut w);
            self.too_wide |= w;
            return self.num(v);
        }
        if self.konst(b) == Some(0) {
            return a;
        }
        let mut w = false;
        let kind = Kind::Num(
            sat_add(alo, bhi.checked_neg().unwrap_or(i128::MAX), &mut w),
            sat_add(ahi, blo.checked_neg().unwrap_or(i128::MAX), &mut w),
        );
        self.too_wide |= w;
        self.make(Op::Sub(a, b), kind)
    }

    pub fn mul(&mut self, a: N, b: N) -> N {
        let ((alo, ahi), (blo, bhi)) = (self.bounds(a), self.bounds(b));
        let mut w = false;
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            let v = sat_mul(x, y, &mut w);
            self.too_wide |= w;
            return self.num(v);
        }
        for (k, other) in [(self.konst(a), b), (self.konst(b), a)] {
            match k {
                Some(0) => return self.num(0),
                Some(1) => return other,
                _ => {}
            }
        }
        let corners = [
            sat_mul(alo, blo, &mut w),
            sat_mul(alo, bhi, &mut w),
            sat_mul(ahi, blo, &mut w),
            sat_mul(ahi, bhi, &mut w),
        ];
        self.too_wide |= w;
        let kind = Kind::Num(
            *corners.iter().min().unwrap(),
            *corners.iter().max().unwrap(),
        );
        self.make(Op::Mul(a, b), kind)
    }

    pub fn neg(&mut self, a: N) -> N {
        let zero = self.num(0);
        self.sub(zero, a)
    }

    /// The divisor as the circuit divides by it: never 0 (where it can
    /// be 0, 1 is used instead, and a kept check raises `fault`).
    pub fn nonzero(&mut self, b: N) -> N {
        let (lo, hi) = self.bounds(b);
        if lo > 0 || hi < 0 {
            return b;
        }
        let zero = self.num(0);
        let one = self.num(1);
        let is_zero = self.cmp(Cmp::Eq, b, zero);
        self.mux(is_zero, one, b)
    }

    /// `|q| <= max|a| / min|b|`, with `b` never 0.
    fn quotient_bound(&self, a: N, b: N) -> i128 {
        let (alo, ahi) = self.bounds(a);
        let (blo, bhi) = self.bounds(b);
        let amax = alo.unsigned_abs().max(ahi.unsigned_abs());
        let bmin = if blo > 0 {
            blo.unsigned_abs()
        } else if bhi < 0 {
            bhi.unsigned_abs()
        } else {
            1
        };
        i128::try_from(amax / bmin).unwrap_or(i128::MAX)
    }

    /// The quotient rounded toward zero; `b` is never 0.
    fn quot(&mut self, a: N, b: N) -> N {
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            if y != 0 {
                return self.num(x.checked_div(y).unwrap_or(i128::MAX));
            }
        }
        if self.konst(b) == Some(1) {
            return a;
        }
        let m = self.quotient_bound(a, b);
        let (alo, _) = self.bounds(a);
        let (blo, _) = self.bounds(b);
        let lo = if alo >= 0 && blo > 0 { 0 } else { -m };
        let mut w = false;
        let hi = sat_add(m, 0, &mut w);
        self.make(Op::Quot(a, b), Kind::Num(lo, hi))
    }

    /// The remainder with the dividend's sign; `b` is never 0.
    fn rem_raw(&mut self, a: N, b: N) -> N {
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            if y != 0 {
                return self.num(x.checked_rem(y).unwrap_or(0));
            }
        }
        let (alo, ahi) = self.bounds(a);
        let (blo, bhi) = self.bounds(b);
        let bmax = blo.unsigned_abs().max(bhi.unsigned_abs()).saturating_sub(1);
        let amax = alo.unsigned_abs().max(ahi.unsigned_abs());
        let m = i128::try_from(bmax.min(amax)).unwrap_or(i128::MAX);
        let lo = if alo >= 0 { 0 } else { -m };
        let hi = if ahi <= 0 { 0 } else { m };
        self.make(Op::Rem(a, b), Kind::Num(lo, hi))
    }

    /// `a rem b`: the sign of `a` (R64); `b` is never 0.
    pub fn rem(&mut self, a: N, b: N) -> N {
        if let (None, Some(d)) = (self.konst(a), self.konst(b)) {
            let d = d.abs();
            if d == 1 {
                return self.num(0);
            }
            if let Some((_, r)) = self.floor_div_const(a, d) {
                // The floor's remainder is 0 to d - 1; `rem` takes `a`'s sign.
                let zero = self.num(0);
                let neg = self.cmp(Cmp::Lt, a, zero);
                let nz = self.cmp(Cmp::Ne, r, zero);
                let fix = self.and(neg, nz);
                let dn = self.num(d);
                let less = self.sub(r, dn);
                return self.mux(fix, less, r);
            }
        }
        self.rem_raw(a, b)
    }

    /// `a mod b`: the sign of `b` (R64); `b` is never 0.
    pub fn modulo(&mut self, a: N, b: N) -> N {
        if let (None, Some(d)) = (self.konst(a), self.konst(b)) {
            if d.abs() == 1 {
                return self.num(0);
            }
            if d > 0 {
                if let Some((_, r)) = self.floor_div_const(a, d) {
                    return r;
                }
            } else {
                let na = self.neg(a);
                if let Some((_, r)) = self.floor_div_const(na, -d) {
                    return self.neg(r);
                }
            }
        }
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            if y != 0 {
                let r = x.checked_rem(y).unwrap_or(0);
                let m = if r != 0 && ((r < 0) != (y < 0)) {
                    r + y
                } else {
                    r
                };
                return self.num(m);
            }
        }
        let r = self.rem_raw(a, b);
        self.mod_fix(r, b)
    }

    /// `mod` from the remainder `r` (with the dividend's sign) and the
    /// divisor `b`, never 0: the sign of `b` (R64).
    pub fn mod_fix(&mut self, r: N, b: N) -> N {
        let zero = self.num(0);
        let r_neg = self.cmp(Cmp::Lt, r, zero);
        let b_neg = self.cmp(Cmp::Lt, b, zero);
        let differ = self.xor(r_neg, b_neg);
        let nz = self.cmp(Cmp::Ne, r, zero);
        let fix = self.and(nz, differ);
        let plus = self.add(r, b);
        let m = self.mux(fix, plus, r);
        // `mod` has the divisor's sign and is smaller than it.
        let (blo, bhi) = self.bounds(b);
        let bmax = blo.unsigned_abs().max(bhi.unsigned_abs()).saturating_sub(1);
        let bmax = i128::try_from(bmax).unwrap_or(i128::MAX);
        let lo = if blo > 0 { 0 } else { -bmax };
        let hi = if bhi < 0 { 0 } else { bmax };
        self.narrow(m, Kind::Num(lo, hi))
    }

    /// `(a / b)` rounded as written (R104); `b` is never 0.
    pub fn div(&mut self, a: N, b: N, rounding: Rounding) -> N {
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            if y != 0 {
                return self.num(rounding.divide(x, y));
            }
        }
        match self.konst(b) {
            Some(1) => return a,
            Some(d) if d > 1 => {
                if let Some(q) = self.div_const(a, d, rounding) {
                    return q;
                }
            }
            Some(d) if d < -1 => {
                // `a / d` is `-a / -d`, exactly, so the rounding is the same.
                let na = self.neg(a);
                if let Some(q) = self.div_const(na, -d, rounding) {
                    return q;
                }
            }
            _ => {}
        }
        let q = self.quot(a, b);
        let r = self.rem_raw(a, b);
        self.round_quotient(q, r, b, rounding)
    }

    /// The quotient rounded as written from the quotient toward zero `q`,
    /// the remainder `r` (with the dividend's sign) and the divisor `b`,
    /// never 0.
    pub fn round_quotient(&mut self, q: N, r: N, b: N, rounding: Rounding) -> N {
        let zero = self.num(0);
        let one = self.num(1);
        let nz = self.cmp(Cmp::Ne, r, zero);
        // The exact quotient's sign: the remainder has the dividend's.
        let r_neg = self.cmp(Cmp::Lt, r, zero);
        let b_neg = self.cmp(Cmp::Lt, b, zero);
        let differ = self.xor(r_neg, b_neg);
        let positive = self.not(differ);
        let up = self.add(q, one);
        let down = self.sub(q, one);
        let away = self.mux(positive, up, down);
        match rounding {
            Rounding::Exact | Rounding::TowardZero => q,
            Rounding::AwayFromZero => self.mux(nz, away, q),
            Rounding::TowardNegative => {
                let c = self.and(nz, differ);
                self.mux(c, down, q)
            }
            Rounding::TowardPositive => {
                let c = self.and(nz, positive);
                self.mux(c, up, q)
            }
            Rounding::NearestEven => {
                let ra = self.abs(r);
                let ba = self.abs(b);
                let two = self.num(2);
                let twice = self.mul(ra, two);
                let above = self.cmp(Cmp::Gt, twice, ba);
                let tie = self.cmp(Cmp::Eq, twice, ba);
                let low = self.low(q, 1);
                let odd = self.cmp(Cmp::Ne, low, zero);
                let tie_odd = self.and(tie, odd);
                let go = self.or(above, tie_odd);
                self.mux(go, away, q)
            }
        }
    }

    /// `floor(a / d)` and `a - floor(a / d) * d` (0 to `d - 1`) for a
    /// constant `d > 1`, with no divider: a shift when `d` is a power of
    /// two, otherwise a multiply by `m = ceil(2^s / d)` and a shift by
    /// `s`, exact for every `a` in its interval once `2^s > X * d` (`X`
    /// the largest dividend after a shift to 0 or above), as compilers
    /// divide by a constant (Granlund and Montgomery, 1994). `None`
    /// where the constants would pass 128 bits.
    fn floor_div_const(&mut self, a: N, d: i128) -> Option<(N, N)> {
        if d.count_ones() == 1 {
            let k = d.trailing_zeros();
            return Some((self.shr(a, k), self.low(a, k)));
        }
        let (lo, hi) = self.bounds(a);
        // Shift the dividend to 0 or above: floor(a / d) = floor((a + kd) / d) - k.
        let k = if lo < 0 {
            (lo.checked_neg()? + d - 1) / d
        } else {
            0
        };
        let kd = k.checked_mul(d)?;
        let top = hi.checked_add(kd)?;
        let s = unsigned_width(top.checked_mul(d)?) + 1;
        if s > 125 {
            return None;
        }
        let m = ((1i128 << s) + d - 1) / d;
        // The product's largest value must fit too.
        top.checked_mul(m)?;
        let kdn = self.num(kd);
        let shifted = self.add(a, kdn);
        let mn = self.num(m);
        let product = self.mul(shifted, mn);
        let q0 = self.shr(product, s);
        let q0 = self.narrow(q0, Kind::Num(0, top / d));
        let kn = self.num(k);
        let floor = self.sub(q0, kn);
        let dn = self.num(d);
        let back = self.mul(floor, dn);
        let r = self.sub(a, back);
        let r = self.narrow(r, Kind::Num(0, d - 1));
        Some((floor, r))
    }

    /// Division by a constant `d > 1`: the floor and its remainder, then
    /// one step as the rounding says.
    fn div_const(&mut self, a: N, d: i128, rounding: Rounding) -> Option<N> {
        let (floor, r) = self.floor_div_const(a, d)?;
        let zero = self.num(0);
        let one = self.num(1);
        let nz = self.cmp(Cmp::Ne, r, zero);
        let up = self.add(floor, one);
        Some(match rounding {
            Rounding::TowardNegative => floor,
            Rounding::TowardPositive => self.mux(nz, up, floor),
            Rounding::Exact | Rounding::TowardZero => {
                let neg = self.cmp(Cmp::Lt, a, zero);
                let c = self.and(neg, nz);
                self.mux(c, up, floor)
            }
            Rounding::AwayFromZero => {
                let pos = self.cmp(Cmp::Ge, a, zero);
                let c = self.and(pos, nz);
                self.mux(c, up, floor)
            }
            Rounding::NearestEven => {
                // Above half, or a tie with an odd floor.
                let two = self.num(2);
                let twice = self.mul(r, two);
                let dn = self.num(d);
                let above = self.cmp(Cmp::Gt, twice, dn);
                let tie = self.cmp(Cmp::Eq, twice, dn);
                let parity = self.low(floor, 1);
                let odd = self.cmp(Cmp::Ne, parity, zero);
                let tie_odd = self.and(tie, odd);
                let c = self.or(above, tie_odd);
                self.mux(c, up, floor)
            }
        })
    }

    pub fn shr(&mut self, a: N, k: u32) -> N {
        if k == 0 {
            return a;
        }
        if let Some(x) = self.konst(a) {
            return self.num(x >> k.min(127));
        }
        let (lo, hi) = self.bounds(a);
        self.make(Op::Shr(a, k), Kind::Num(lo >> k.min(127), hi >> k.min(127)))
    }

    pub fn low(&mut self, a: N, k: u32) -> N {
        if let Some(x) = self.konst(a) {
            return self.num(x & ((1i128 << k) - 1));
        }
        let (lo, hi) = self.bounds(a);
        if lo >= 0 && hi < (1i128 << k) {
            return a;
        }
        self.make(Op::Low(a, k), Kind::Num(0, (1i128 << k) - 1))
    }

    pub fn abs(&mut self, a: N) -> N {
        let (lo, hi) = self.bounds(a);
        if lo >= 0 {
            return a;
        }
        let zero = self.num(0);
        let neg = self.cmp(Cmp::Lt, a, zero);
        let minus = self.neg(a);
        let m = self.mux(neg, minus, a);
        let top = lo.unsigned_abs().max(hi.unsigned_abs());
        let top = i128::try_from(top).unwrap_or(i128::MAX);
        let bottom = if hi < 0 { -hi } else { 0 };
        self.narrow(m, Kind::Num(bottom, top))
    }

    pub fn min(&mut self, a: N, b: N) -> N {
        let lt = self.cmp(Cmp::Le, a, b);
        self.mux(lt, a, b)
    }

    pub fn max(&mut self, a: N, b: N) -> N {
        let ge = self.cmp(Cmp::Ge, a, b);
        self.mux(ge, a, b)
    }

    pub fn cmp(&mut self, c: Cmp, a: N, b: N) -> N {
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            return self.flag(c.holds(x, y));
        }
        // Decided by the intervals alone.
        let ((alo, ahi), (blo, bhi)) = (self.bounds(a), self.bounds(b));
        let decided = match c {
            Cmp::Lt if ahi < blo => Some(true),
            Cmp::Lt if alo >= bhi => Some(false),
            Cmp::Le if ahi <= blo => Some(true),
            Cmp::Le if alo > bhi => Some(false),
            Cmp::Gt if alo > bhi => Some(true),
            Cmp::Gt if ahi <= blo => Some(false),
            Cmp::Ge if alo >= bhi => Some(true),
            Cmp::Ge if ahi < blo => Some(false),
            Cmp::Eq | Cmp::Ne if ahi < blo || bhi < alo => Some(c == Cmp::Ne),
            _ => None,
        };
        if let Some(d) = decided {
            return self.flag(d);
        }
        if a == b {
            return self.flag(matches!(c, Cmp::Eq | Cmp::Le | Cmp::Ge));
        }
        self.make(Op::Cmp(c, a, b), Kind::Flag)
    }

    pub fn and(&mut self, a: N, b: N) -> N {
        match (self.konst(a), self.konst(b)) {
            (Some(0), _) | (_, Some(0)) => self.flag(false),
            (Some(_), _) => b,
            (_, Some(_)) => a,
            _ if a == b => a,
            _ => self.make(Op::And(a.min(b), a.max(b)), Kind::Flag),
        }
    }

    pub fn or(&mut self, a: N, b: N) -> N {
        match (self.konst(a), self.konst(b)) {
            (Some(1), _) | (_, Some(1)) => self.flag(true),
            (Some(_), _) => b,
            (_, Some(_)) => a,
            _ if a == b => a,
            _ => self.make(Op::Or(a.min(b), a.max(b)), Kind::Flag),
        }
    }

    pub fn xor(&mut self, a: N, b: N) -> N {
        match (self.konst(a), self.konst(b)) {
            (Some(x), Some(y)) => self.flag((x != 0) != (y != 0)),
            (Some(0), _) => b,
            (_, Some(0)) => a,
            (Some(_), _) => self.not(b),
            (_, Some(_)) => self.not(a),
            _ if a == b => self.flag(false),
            _ => self.make(Op::Xor(a.min(b), a.max(b)), Kind::Flag),
        }
    }

    pub fn not(&mut self, a: N) -> N {
        if let Some(x) = self.konst(a) {
            return self.flag(x == 0);
        }
        if let Op::Not(inner) = self.op(a) {
            return inner;
        }
        self.make(Op::Not(a), Kind::Flag)
    }

    pub fn mux(&mut self, c: N, a: N, b: N) -> N {
        match self.konst(c) {
            Some(0) => return b,
            Some(_) => return a,
            None => {}
        }
        if a == b {
            return a;
        }
        let kind = match (self.kind(a), self.kind(b)) {
            (Kind::Flag, Kind::Flag) => {
                // Conditions combine without a multiplexer.
                match (self.konst(a), self.konst(b)) {
                    (Some(1), Some(0)) => return c,
                    (Some(0), Some(1)) => return self.not(c),
                    (Some(1), _) => return self.or(c, b),
                    (Some(0), _) => {
                        let nc = self.not(c);
                        return self.and(nc, b);
                    }
                    (_, Some(0)) => return self.and(c, a),
                    (_, Some(1)) => {
                        let nc = self.not(c);
                        return self.or(nc, a);
                    }
                    _ => Kind::Flag,
                }
            }
            (ka, kb) => {
                let ((alo, ahi), (blo, bhi)) = (ka.bounds(), kb.bounds());
                Kind::Num(alo.min(blo), ahi.max(bhi))
            }
        };
        if let Op::Not(nc) = self.op(c) {
            return self.make(Op::Mux(nc, b, a), kind);
        }
        self.make(Op::Mux(c, a, b), kind)
    }

    /// The value at a narrower interval (the bounds are intersected, so
    /// a wider one changes nothing).
    pub fn narrow(&mut self, a: N, to: Kind) -> N {
        let (lo, hi) = self.bounds(a);
        let Kind::Num(tlo, thi) = to else {
            return a;
        };
        if lo >= tlo && hi <= thi {
            return a;
        }
        if let Some(x) = self.konst(a) {
            // A constant outside: the kept check has already raised
            // `fault`; any value of the range will do.
            return self.num(x.clamp(tlo, thi));
        }
        let (nlo, nhi) = (lo.max(tlo), hi.min(thi));
        let (nlo, nhi) = if nlo > nhi { (tlo, thi) } else { (nlo, nhi) };
        self.make(Op::Narrow(a), Kind::Num(nlo, nhi))
    }

    /// The low `w` bits of a number, as a bit pattern from 0 to `2^w - 1`.
    pub fn wrap(&mut self, a: N, w: u32) -> N {
        let top = (1i128 << w) - 1;
        if let Some(x) = self.konst(a) {
            return self.num(x & top);
        }
        let (lo, hi) = self.bounds(a);
        if lo >= 0 && hi <= top {
            return a;
        }
        self.make(Op::Wrap(a, w), Kind::Num(0, top))
    }

    pub fn bit_and(&mut self, a: N, b: N) -> N {
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            return self.num(x & y);
        }
        let hi = self.bounds(a).1.min(self.bounds(b).1);
        let top = (1i128 << unsigned_width(hi)) - 1;
        self.make(Op::BitAnd(a.min(b), a.max(b)), Kind::Num(0, top))
    }

    pub fn bit_or(&mut self, a: N, b: N) -> N {
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            return self.num(x | y);
        }
        let hi = self.bounds(a).1.max(self.bounds(b).1);
        let top = (1i128 << unsigned_width(hi)) - 1;
        self.make(Op::BitOr(a.min(b), a.max(b)), Kind::Num(0, top))
    }

    pub fn bit_xor(&mut self, a: N, b: N) -> N {
        if let (Some(x), Some(y)) = (self.konst(a), self.konst(b)) {
            return self.num(x ^ y);
        }
        let hi = self.bounds(a).1.max(self.bounds(b).1);
        let top = (1i128 << unsigned_width(hi)) - 1;
        self.make(Op::BitXor(a.min(b), a.max(b)), Kind::Num(0, top))
    }

    pub fn bit_not(&mut self, a: N, w: u32) -> N {
        let top = (1i128 << w) - 1;
        if let Some(x) = self.konst(a) {
            return self.num(!x & top);
        }
        self.make(Op::BitNot(a, w), Kind::Num(0, top))
    }

    /// A shift left by a constant, keeping `w` bits.
    pub fn shl(&mut self, a: N, k: u32, w: u32) -> N {
        let top = (1i128 << w) - 1;
        if k >= w {
            return self.num(0);
        }
        if let Some(x) = self.konst(a) {
            return self.num((x << k) & top);
        }
        if k == 0 {
            return a;
        }
        self.make(Op::Shl(a, k, w), Kind::Num(0, top))
    }
}

#[cfg(test)]
impl Graph {
    /// The node's value for these inputs, as the Verilog computes it
    /// (each node truncated to its own width).
    pub fn eval(&self, n: N, inputs: &[i128]) -> i128 {
        let v = |m: N| self.eval(m, inputs);
        let node = &self.nodes[n as usize];
        let raw = match node.op {
            Op::Const(c) => c,
            Op::Input(k) => inputs[k as usize],
            Op::Reg(_) | Op::InElem(..) | Op::MemData(_) => {
                panic!("a register has no value here")
            }
            Op::Add(a, b) => v(a) + v(b),
            Op::Sub(a, b) => v(a) - v(b),
            Op::Mul(a, b) => v(a) * v(b),
            Op::Quot(a, b) => v(a) / v(b),
            Op::Rem(a, b) => v(a) % v(b),
            Op::Shr(a, k) => v(a) >> k,
            Op::Low(a, k) => v(a) & ((1 << k) - 1),
            Op::Cmp(c, a, b) => i128::from(c.holds(v(a), v(b))),
            Op::And(a, b) => v(a) & v(b),
            Op::Or(a, b) => v(a) | v(b),
            Op::Xor(a, b) => v(a) ^ v(b),
            Op::Not(a) => 1 - v(a),
            Op::Mux(c, a, b) => {
                if v(c) != 0 {
                    v(a)
                } else {
                    v(b)
                }
            }
            Op::Narrow(a) => v(a),
            Op::BitAnd(a, b) => v(a) & v(b),
            Op::BitOr(a, b) => v(a) | v(b),
            Op::BitXor(a, b) => v(a) ^ v(b),
            Op::BitNot(a, w) => !v(a) & ((1 << w) - 1),
            Op::Shl(a, k, w) => (v(a) << k) & ((1 << w) - 1),
            Op::Wrap(a, w) => v(a) & ((1 << w) - 1),
        };
        // Truncate to the node's width, as its wire does.
        let w = node.kind.width();
        if node.kind == Kind::Flag || w >= 127 {
            return raw;
        }
        let m = raw & ((1i128 << w) - 1);
        if m >> (w - 1) & 1 == 1 {
            m - (1 << w)
        } else {
            m
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_division_needs_no_divider_and_is_exact() {
        for d in [3i128, 7, 10, 100, 1000, -3, -10, 4, 16, -8] {
            for (lo, hi) in [(0i128, 2000i128), (-1500, 1500), (-99_999, 3)] {
                let mut g = Graph::new();
                let a = g.input(0, Kind::Num(lo, hi));
                let b = g.num(d);
                let rounds = [
                    Rounding::TowardNegative,
                    Rounding::TowardPositive,
                    Rounding::TowardZero,
                    Rounding::AwayFromZero,
                    Rounding::NearestEven,
                ];
                let qs: Vec<N> = rounds.iter().map(|r| g.div(a, b, *r)).collect();
                let rem = g.rem(a, b);
                let md = g.modulo(a, b);
                assert!(
                    !g.nodes
                        .iter()
                        .any(|n| matches!(n.op, Op::Quot(..) | Op::Rem(..))),
                    "a divider for {d}"
                );
                for x in (lo..=hi).step_by(7).chain([lo, hi, 0.max(lo)]) {
                    for (r, q) in rounds.iter().zip(&qs) {
                        assert_eq!(g.eval(*q, &[x]), r.divide(x, d), "{x} / {d} {r:?}");
                    }
                    assert_eq!(g.eval(rem, &[x]), x % d, "{x} rem {d}");
                    let m = x % d;
                    let want = if m != 0 && ((m < 0) != (d < 0)) {
                        m + d
                    } else {
                        m
                    };
                    assert_eq!(g.eval(md, &[x]), want, "{x} mod {d}");
                }
            }
        }
    }

    #[test]
    fn widths_hold_both_bounds() {
        assert_eq!(Kind::Num(0, 120).width(), 8);
        assert_eq!(Kind::Num(-1, 0).width(), 1);
        assert_eq!(Kind::Num(-128, 127).width(), 8);
        assert_eq!(Kind::Num(-129, 0).width(), 9);
        assert_eq!(Kind::Num(0, 0).width(), 1);
        assert_eq!(unsigned_width(120), 7);
        assert_eq!(unsigned_width(0), 1);
    }

    #[test]
    fn intervals_are_exact_and_constants_fold() {
        let mut g = Graph::new();
        let a = g.input(0, Kind::Num(0, 99));
        let b = g.input(1, Kind::Num(1, 99));
        let p = g.mul(a, b);
        assert_eq!(g.bounds(p), (0, 9801));
        let d = g.sub(a, b);
        assert_eq!(g.bounds(d), (-99, 98));
        let two = g.num(2);
        let three = g.num(3);
        let six = g.mul(two, three);
        assert_eq!(g.konst(six), Some(6));
        // Decided by the intervals: `a` is never above 99.
        let big = g.num(100);
        let lt = g.cmp(Cmp::Lt, a, big);
        assert_eq!(g.konst(lt), Some(1));
        // The same operation twice is one node.
        assert_eq!(g.mul(a, b), p);
    }

    #[test]
    fn constant_division_rounds_as_written() {
        let mut g = Graph::new();
        for (x, y, r, want) in [
            (-7, 2, Rounding::TowardNegative, -4),
            (-7, 2, Rounding::TowardZero, -3),
            (-5, 2, Rounding::NearestEven, -2),
            (7, -2, Rounding::AwayFromZero, -4),
        ] {
            let (a, b) = (g.num(x), g.num(y));
            let q = g.div(a, b, r);
            assert_eq!(g.konst(q), Some(want));
        }
    }
}
