//! Floats (R59, LN-620; `../../floats.rs`): binary64 as WebAssembly's
//! f64 and binary32 as f32.
//!
//! WebAssembly's float instructions are IEEE 754's, rounded to nearest
//! even, with subnormals kept, as the VM's: `f64.add` gives the bits
//! Rust's `+` gives, `f64.sqrt` the correctly rounded root that
//! `floats::square_root` works out in whole numbers. What a Lane float
//! adds is the checks: a result that would be infinite stops the program
//! (L1009), as a divisor of zero does (L1002) and a negative square root
//! (L1110). Each is tested where the VM tests it, so the message is the
//! same. The one NaN WebAssembly could make, `0 / 0`, is stopped first
//! as a division by zero, and no operation of finite operands makes
//! another, so a NaN is never a value here either (WebAssembly's NaN bit
//! patterns, which it leaves open, never arise).
//!
//! Rounding to a whole number (`x.round_toward_zero()` and the others,
//! R25) is `floats::to_whole` step by step: the range test, the part
//! toward zero (`i64.trunc_f64_s`, which can't trap once the range is
//! tested), and the fraction left over, exact, for the direction.

use super::encode::Val;
use super::gen::{unsupported, FnGen, G};
use crate::ast::{BinOp, Rounding};
use crate::types::Type;

/// The largest finite binary64 and binary32 values.
const MAX64: f64 = f64::MAX;
const MAX32: f32 = f32::MAX;

/// Is a type a float, and which width?
pub fn width(t: &Type) -> Option<Val> {
    match t {
        Type::Float => Some(Val::F64),
        Type::Float32 => Some(Val::F32),
        _ => None,
    }
}

impl FnGen<'_, '_> {
    /// Stop with L1009 if the float on the stack (of width `v`) is
    /// infinite, keeping it; `msg` is the VM's message.
    fn finite(&mut self, v: Val, msg: &str, at: u32) {
        let span = self.span(at);
        let x = self.temp(v, 900);
        self.code.local_tee(x);
        if v == Val::F64 {
            self.code.f64_abs();
            self.code.f64_const(MAX64);
            self.code.f64_gt();
        } else {
            self.code.f32_abs();
            self.code.f32_const(MAX32);
            self.code.f32_gt();
        }
        let d = crate::value::rt("L1009", span, msg.to_string());
        self.stop_if(&d, &[]);
        self.code.local_get(x);
    }

    /// `a op b` on two floats of one width.
    pub(super) fn float_binary(&mut self, op: BinOp, v: Val, at: u32) -> G<()> {
        let span = self.span(at);
        let f64s = v == Val::F64;
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                match (op, f64s) {
                    (BinOp::Add, true) => self.code.f64_add(),
                    (BinOp::Sub, true) => self.code.f64_sub(),
                    (BinOp::Mul, true) => self.code.f64_mul(),
                    (BinOp::Add, false) => self.code.f32_add(),
                    (BinOp::Sub, false) => self.code.f32_sub(),
                    _ => self.code.f32_mul(),
                }
                self.finite(v, "arithmetic overflow", at);
                Ok(())
            }
            BinOp::Div(_) => {
                let b = self.temp(v, 901);
                self.code.local_tee(b);
                if f64s {
                    self.code.f64_const(0.0);
                    self.code.f64_eq();
                } else {
                    self.code.f32_const(0.0);
                    self.code.f32_eq();
                }
                let d = crate::value::rt("L1002", span, "division by zero");
                self.stop_if(&d, &[]);
                self.code.local_get(b);
                if f64s {
                    self.code.f64_div();
                } else {
                    self.code.f32_div();
                }
                self.finite(v, "arithmetic overflow", at);
                Ok(())
            }
            _ => Err(unsupported(span, format!("`{}` of floats", op.symbol()))),
        }
    }

    /// `-x` of a float: exact, the sign flipped.
    pub(super) fn float_negate(&mut self, v: Val) {
        if v == Val::F64 {
            self.code.f64_neg();
        } else {
            self.code.f32_neg();
        }
    }

    /// `square_root(x)`: below zero is L1110; `-0.0` is its own root.
    pub(super) fn float_square_root(&mut self, v: Val, at: u32) {
        let span = self.span(at);
        let x = self.temp(v, 902);
        self.code.local_tee(x);
        if v == Val::F64 {
            self.code.f64_const(0.0);
            self.code.f64_lt();
        } else {
            self.code.f32_const(0.0);
            self.code.f32_lt();
        }
        let d = crate::value::rt("L1110", span, "square root of a number below zero");
        self.stop_if(&d, &[]);
        self.code.local_get(x);
        if v == Val::F64 {
            self.code.f64_sqrt();
        } else {
            self.code.f32_sqrt();
        }
    }

    /// `compare(a, b)` of two floats: 0 above, 1 equal, 2 below (the
    /// members of `compare_outcome`), as an i64.
    pub(super) fn float_compare(&mut self, v: Val) {
        let (a, b) = (self.temp(v, 903), self.temp(v, 904));
        self.code.local_set(b);
        self.code.local_set(a);
        // 1 + (a < b) - (a > b)
        self.code.i32_const(1);
        self.code.local_get(a);
        self.code.local_get(b);
        if v == Val::F64 {
            self.code.f64_lt();
        } else {
            self.code.f32_lt();
        }
        self.code.i32_add();
        self.code.local_get(a);
        self.code.local_get(b);
        if v == Val::F64 {
            self.code.f64_gt();
        } else {
            self.code.f32_gt();
        }
        self.code.i32_sub();
        self.code.i64_extend_i32_u();
    }

    /// A float rounded to a whole number as written (`floats::to_whole`).
    pub(super) fn float_to_whole(&mut self, v: Val, rounding: Rounding, at: u32) {
        let span = self.span(at);
        if v == Val::F32 {
            // Every binary32 value is a binary64 value (LN-620).
            self.code.f64_promote_f32();
        }
        let x = self.temp(Val::F64, 905);
        let f = self.temp(Val::F64, 906);
        let t = self.temp(Val::I64, 907);
        // Outside -2^63 <= x < 2^63: L1009.
        self.code.local_tee(x);
        self.code.f64_const(-9_223_372_036_854_775_808.0);
        self.code.f64_ge();
        self.code.local_get(x);
        self.code.f64_const(9_223_372_036_854_775_808.0);
        self.code.f64_lt();
        self.code.i32_and();
        self.code.i32_eqz();
        let d = crate::value::rt("L1009", span, "arithmetic overflow");
        self.stop_if(&d, &[]);
        self.code.local_get(x);
        self.code.i64_trunc_f64_s();
        self.code.local_tee(t);
        // The fraction left over, exact.
        self.code.f64_convert_i64_s();
        self.code.local_set(f);
        self.code.local_get(x);
        self.code.local_get(f);
        self.code.f64_sub();
        self.code.local_set(f);
        // Push (f cmp c) as an i64 0 or 1.
        let test = |g: &mut Self, c: f64, gt: bool| {
            g.code.local_get(f);
            g.code.f64_const(c);
            if gt {
                g.code.f64_gt();
            } else {
                g.code.f64_lt();
            }
            g.code.i64_extend_i32_u();
        };
        let equal_odd = |g: &mut Self, c: f64| {
            g.code.local_get(f);
            g.code.f64_const(c);
            g.code.f64_eq();
            g.code.i64_extend_i32_u();
            g.code.local_get(t);
            g.code.i64_const(1);
            g.code.i64_and();
            g.code.i64_and();
        };
        self.code.local_get(t);
        match rounding {
            Rounding::TowardZero | Rounding::Exact => {}
            Rounding::TowardNegative => {
                test(self, 0.0, false);
                self.code.i64_sub();
            }
            Rounding::TowardPositive => {
                test(self, 0.0, true);
                self.code.i64_add();
            }
            Rounding::AwayFromZero => {
                test(self, 0.0, true);
                self.code.i64_add();
                test(self, 0.0, false);
                self.code.i64_sub();
            }
            Rounding::NearestEven => {
                test(self, 0.5, true);
                self.code.i64_add();
                equal_odd(self, 0.5);
                self.code.i64_add();
                test(self, -0.5, false);
                self.code.i64_sub();
                equal_odd(self, -0.5);
                self.code.i64_sub();
            }
        }
    }

    /// `to_float(n)` of a whole number, rounded once to the width.
    pub(super) fn whole_to_float(&mut self, v: Val) {
        if v == Val::F64 {
            self.code.f64_convert_i64_s();
        } else {
            self.code.f32_convert_i64_s();
        }
    }

    /// A float stored at another scale of its unit, or another width
    /// (`operators::convert`): the width changed first (to binary32
    /// rounded to nearest even, L1009 beyond its largest), then times the
    /// factor's nearest float and plus the change of zero's, each checked.
    pub(super) fn float_convert(&mut self, from: Val, id: u32, at: u32) -> G<()> {
        use crate::floats::Width;
        let (num, add, den, _, ref src, ref dst, width) =
            self.ir().conversions[id as usize].clone();
        let msg = format!("arithmetic overflow converting {src} to {dst}");
        let to = match (from, width) {
            (Val::F64, Some(Width::B32)) => {
                self.code.f32_demote_f64();
                self.finite(Val::F32, &msg, at);
                Val::F32
            }
            (Val::F32, Some(Width::B64)) => {
                self.code.f64_promote_f32();
                Val::F64
            }
            (v, _) => v,
        };
        if num == den && add == 0 {
            return Ok(());
        }
        if to == Val::F64 {
            self.code.f64_const(crate::floats::ratio(num, den));
            self.code.f64_mul();
        } else {
            self.code.f32_const(crate::floats::ratio32(num, den));
            self.code.f32_mul();
        }
        self.finite(to, &msg, at);
        if add != 0 {
            if to == Val::F64 {
                self.code.f64_const(crate::floats::ratio(add, den));
                self.code.f64_add();
            } else {
                self.code.f32_const(crate::floats::ratio32(add, den));
                self.code.f32_add();
            }
            self.finite(to, &msg, at);
        }
        Ok(())
    }
}

impl super::gen::Gen<'_> {
    /// `floats::fixed_to_float` (or `fixed_to_float32`, `narrow`) of a
    /// 64-bit stored number `k` and the N of its delta: a routine
    /// `(k, n) -> float`, added when first needed. It is
    /// `nearest_quotient` step by step: the quotient of the magnitudes,
    /// doubled with the remainder's next bit until it has two bits more
    /// than the width's, then rounded once to nearest even, the
    /// remainder breaking a tie. 64 bits are enough: the remainder is
    /// below N, so twice it fits, and the quotient never passes 2^63.
    pub fn fixed_to_float(&mut self, narrow: bool) -> u32 {
        if let Some(f) = self.fixed_float[usize::from(narrow)] {
            return f;
        }
        use Val::{F32, F64, I32, I64};
        let (out, p, bias, frac) = if narrow {
            (F32, 24, 127, 23)
        } else {
            (F64, 53, 1023, 52)
        };
        let f = self.m.declare(
            &[I64, I64],
            &[out],
            if narrow {
                "fixed_to_float32"
            } else {
                "fixed_to_float"
            },
        );
        // Locals: 0 = k, 1 = n, 2 = negative (i32), 3 = magnitude of k,
        // 4 = magnitude of n, 5 = m, 6 = rest, 7 = e, 8 = shift,
        // 9 = dropped, 10 = half, 11 = the float's magnitude.
        let mut c = super::encode::Code::default();
        let bits = |c: &mut super::encode::Code| {
            c.local_get(5);
            c.i64_clz();
            c.i64_const(64);
            c.i64_sub();
            c.i64_const(-1);
            c.i64_mul();
        };
        c.local_get(0);
        c.i64_eqz();
        c.if_();
        if narrow {
            c.f32_const(0.0);
        } else {
            c.f64_const(0.0);
        }
        c.return_();
        c.end();
        c.local_get(0);
        c.i64_const(0);
        c.i64_lt_s();
        c.local_get(1);
        c.i64_const(0);
        c.i64_lt_s();
        c.i32_ne();
        c.local_set(2);
        for (from, to) in [(0, 3), (1, 4)] {
            c.i64_const(0);
            c.local_get(from);
            c.i64_sub();
            c.local_get(from);
            c.local_get(from);
            c.i64_const(0);
            c.i64_lt_s();
            c.select();
            c.local_set(to);
        }
        c.local_get(3);
        c.local_get(4);
        c.i64_div_u();
        c.local_set(5);
        c.local_get(3);
        c.local_get(4);
        c.i64_rem_u();
        c.local_set(6);
        // while bits(m) < p + 2: one more bit of the quotient.
        c.block();
        c.loop_();
        bits(&mut c);
        c.i64_const(p + 2);
        c.i64_ge_s();
        c.br_if(1);
        c.local_get(6);
        c.i64_const(1);
        c.i64_shl();
        c.local_set(6);
        c.local_get(5);
        c.i64_const(1);
        c.i64_shl();
        c.local_get(6);
        c.local_get(4);
        c.i64_ge_u();
        c.i64_extend_i32_u();
        c.i64_or();
        c.local_set(5);
        c.local_get(6);
        c.local_get(4);
        c.i64_ge_u();
        c.if_();
        c.local_get(6);
        c.local_get(4);
        c.i64_sub();
        c.local_set(6);
        c.end();
        c.local_get(7);
        c.i64_const(1);
        c.i64_sub();
        c.local_set(7);
        c.br(0);
        c.end();
        c.end();
        // shift = bits(m) - p; dropped, half; m >>= shift; e += shift.
        bits(&mut c);
        c.i64_const(p);
        c.i64_sub();
        c.local_set(8);
        c.local_get(5);
        c.i64_const(1);
        c.local_get(8);
        c.i64_shl();
        c.i64_const(1);
        c.i64_sub();
        c.i64_and();
        c.local_set(9);
        c.i64_const(1);
        c.local_get(8);
        c.i64_const(1);
        c.i64_sub();
        c.i64_shl();
        c.local_set(10);
        c.local_get(5);
        c.local_get(8);
        c.i64_shr_u();
        c.local_set(5);
        c.local_get(7);
        c.local_get(8);
        c.i64_add();
        c.local_set(7);
        // Round up past half, or at half with anything left over or m odd.
        c.local_get(9);
        c.local_get(10);
        c.i64_gt_u();
        c.local_get(9);
        c.local_get(10);
        c.i64_eq();
        c.local_get(6);
        c.i64_const(0);
        c.i64_ne();
        c.local_get(5);
        c.i64_const(1);
        c.i64_and();
        c.i32_wrap_i64();
        c.i32_or();
        c.i32_and();
        c.i32_or();
        c.if_();
        c.local_get(5);
        c.i64_const(1);
        c.i64_add();
        c.local_set(5);
        bits(&mut c);
        c.i64_const(p);
        c.i64_gt_s();
        c.if_();
        c.local_get(5);
        c.i64_const(1);
        c.i64_shr_u();
        c.local_set(5);
        c.local_get(7);
        c.i64_const(1);
        c.i64_add();
        c.local_set(7);
        c.end();
        c.end();
        // m * 2^e, both exact; then the sign.
        c.local_get(5);
        if narrow {
            c.f32_convert_i64_u();
            c.local_get(7);
            c.i64_const(bias);
            c.i64_add();
            c.i64_const(frac);
            c.i64_shl();
            c.i32_wrap_i64();
            c.f32_reinterpret_i32();
            c.f32_mul();
            c.local_set(11);
            c.local_get(11);
            c.f32_neg();
            c.local_get(11);
            c.local_get(2);
            c.select();
        } else {
            c.f64_convert_i64_u();
            c.local_get(7);
            c.i64_const(bias);
            c.i64_add();
            c.i64_const(frac);
            c.i64_shl();
            c.f64_reinterpret_i64();
            c.f64_mul();
            c.local_set(11);
            c.local_get(11);
            c.f64_neg();
            c.local_get(11);
            c.local_get(2);
            c.select();
        }
        c.end();
        let locals = vec![I32, I64, I64, I64, I64, I64, I64, I64, I64, out];
        self.m.define(f, locals, c.bytes);
        self.fixed_float[usize::from(narrow)] = Some(f);
        f
    }
}
