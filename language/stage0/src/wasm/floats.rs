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
