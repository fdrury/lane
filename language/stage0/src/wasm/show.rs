//! Showing numbers in holes: a float's exact decimal (`floats::show`), a
//! fixed-point value's (`fixed::show`), and a bakery format laid out
//! (`formats::apply`), as WebAssembly routines written by hand. Native
//! code's `format_runtime.rs` does the same steps in x86-64.
//!
//! Each number is first written as its *raw* digits into a scratch area
//! in static memory, with a small header: whether it is negative, how
//! many digits come before the point and after it, and whether there is
//! a point. The digits are kept without the point and with a spare `0`
//! in front, so a format rounds them in place, carrying into the spare
//! digit if it must (9.99 to two places is 10.00). `apply` then writes
//! the number as the format says: rounded by its method, zeros in front
//! to `digits`, grouped, signed, and padded to `width`. The routines are
//! added to a module only when a hole needs them.
//!
//! A float's exact decimal needs big numbers: its whole part (up to 309
//! digits) is divided by ten over 34 limbs of 32 bits, and its fraction
//! (up to 1074 digits) multiplied by ten over as many limbs as its bits
//! need, each step giving one digit, as `floats::show` does.

use super::encode::{Code, Module, Val};
use super::runtime::{Rt, HEX};

/// The header: negative (i32), whole digits (i32), fraction digits (i32),
/// a point (i32); then the spare digit, then the digits.
const NEG: u32 = 0;
const WHOLE: u32 = 4;
const FRACTION: u32 = 8;
const POINT: u32 = 12;
const SPARE: u32 = 16;
const DIGITS: u32 = 17;
/// Room for the longest raw text: a float's 1074 fraction digits and its
/// `0`, or 309 whole digits and 255 places.
const DIGITS_ROOM: u32 = 1104;
const LIMBS: u32 = DIGITS + DIGITS_ROOM;
/// 37 limbs: 34 for a float's whole part, and 3 spare for `place`.
const LIMBS_ROOM: u32 = 37 * 4;
/// `-` and `.`, for `plain`.
pub const SIGNS: u32 = LIMBS + LIMBS_ROOM;
/// The scratch area's size.
pub const SCRATCH: u32 = SIGNS + 8;

/// The routines, once added.
#[derive(Clone, Copy)]
pub struct Show {
    /// `float_raw(x: f64)`: a float's exact decimal.
    pub float_raw: u32,
    /// `whole_raw(n: i64, base: i32)`: a whole number's digits in a base.
    pub whole_raw: u32,
    /// `fixed_raw(k: i64, den: i64, places: i32)`: a fixed-point value's
    /// exact decimal (`fixed::show`).
    pub fixed_raw: u32,
    /// `wide_raw(lo: i64, hi: i64)`: a 128-bit whole number's decimal.
    pub wide_raw: u32,
    /// `apply(spec: i32)`: the raw digits laid out as the 16 bytes at
    /// `spec` say (`formats::Spec::bytes`), written to standard output.
    pub apply: u32,
    /// `plain(to_error: i32)`: the raw digits written as they are, with
    /// `-` and `.`, to standard output or standard error.
    pub plain: u32,
}

/// Declare and define the routines, with the scratch area at `base`
/// (8-aligned, `SCRATCH` bytes, zeroed).
pub fn emit(m: &mut Module, rt: &Rt, base: u32) -> Show {
    use Val::*;
    let b = base as i32;
    let d = b + DIGITS as i32;
    let limbs = b + LIMBS as i32;
    let rev = m.declare(&[I32, I32], &[], "show_reverse");
    let limbs_dec = m.declare(&[I32], &[I32], "show_limbs_decimal");
    let wide_raw = m.declare(&[I64, I64], &[], "show_wide_raw");
    let udec = m.declare(&[I64, I32], &[I32], "show_udec");
    let float_raw = m.declare(&[F64], &[], "show_float_raw");
    let whole_raw = m.declare(&[I64, I32], &[], "show_whole_raw");
    let fixed_raw = m.declare(&[I64, I64, I32], &[], "show_fixed_raw");
    let apply = m.declare(&[I32], &[], "show_apply");
    let plain = m.declare(&[I32], &[], "show_plain");

    // Header stores: push the address, the value, then `set(c, field)`.
    let set = |c: &mut Code, field: u32| c.i32_store(field);
    let get = |c: &mut Code, field: u32| {
        c.i32_const(b);
        c.i32_load(field);
    };

    // rev(p, n): reverse n bytes at p. Locals: 2 = i, 3 = j, 4 = t.
    let mut c = Code::default();
    c.i32_const(0);
    c.local_set(2);
    c.local_get(1);
    c.i32_const(1);
    c.i32_sub();
    c.local_set(3);
    c.block();
    c.loop_();
    c.local_get(2);
    c.local_get(3);
    c.i32_ge_s();
    c.br_if(1);
    // t = p[i]; p[i] = p[j]; p[j] = t
    c.local_get(0);
    c.local_get(2);
    c.i32_add();
    c.i32_load8_u(0);
    c.local_set(4);
    c.local_get(0);
    c.local_get(2);
    c.i32_add();
    c.local_get(0);
    c.local_get(3);
    c.i32_add();
    c.i32_load8_u(0);
    c.i32_store8(0);
    c.local_get(0);
    c.local_get(3);
    c.i32_add();
    c.local_get(4);
    c.i32_store8(0);
    c.local_get(2);
    c.i32_const(1);
    c.i32_add();
    c.local_set(2);
    c.local_get(3);
    c.i32_const(1);
    c.i32_sub();
    c.local_set(3);
    c.br(0);
    c.end();
    c.end();
    c.end();
    m.define(rev, vec![I32, I32, I32], c.bytes);

    // udec(v, p) -> n: v's decimal digits (v unsigned) at p, most
    // significant first. Locals: 2 = n.
    let mut c = Code::default();
    c.loop_();
    c.local_get(1);
    c.local_get(2);
    c.i32_add();
    c.local_get(0);
    c.i64_const(10);
    c.i64_rem_u();
    c.i64_const(i64::from(b'0'));
    c.i64_add();
    c.i64_store8(0);
    c.local_get(2);
    c.i32_const(1);
    c.i32_add();
    c.local_set(2);
    c.local_get(0);
    c.i64_const(10);
    c.i64_div_u();
    c.local_tee(0);
    c.i64_eqz();
    c.i32_eqz();
    c.br_if(0);
    c.end();
    c.local_get(1);
    c.local_get(2);
    c.call(rev);
    c.local_get(2);
    c.end();
    m.define(udec, vec![I32], c.bytes);

    // limbs_dec(count) -> n: the whole number in `count` limbs (least
    // significant first) as decimal digits at the digits' start, divided
    // by ten digit by digit. Locals: 1 = n, 2 = i, 3 = cur (i64),
    // 4 = carry (i64), 5 = any.
    let mut c = Code::default();
    c.loop_();
    {
        c.i64_const(0);
        c.local_set(4);
        c.i32_const(0);
        c.local_set(5);
        c.local_get(0);
        c.local_set(2);
        c.loop_();
        {
            c.local_get(2);
            c.i32_const(1);
            c.i32_sub();
            c.local_set(2);
            // cur = (carry << 32) | limb[i]
            c.local_get(4);
            c.i64_const(32);
            c.i64_shl();
            c.i32_const(limbs);
            c.local_get(2);
            c.i32_const(4);
            c.i32_mul();
            c.i32_add();
            c.i64_load32_u(0);
            c.i64_or();
            c.local_set(3);
            // limb[i] = cur / 10
            c.i32_const(limbs);
            c.local_get(2);
            c.i32_const(4);
            c.i32_mul();
            c.i32_add();
            c.local_get(3);
            c.i64_const(10);
            c.i64_div_u();
            c.i64_store32(0);
            // any |= cur >= 10
            c.local_get(5);
            c.local_get(3);
            c.i64_const(10);
            c.i64_ge_u();
            c.i32_or();
            c.local_set(5);
            c.local_get(3);
            c.i64_const(10);
            c.i64_rem_u();
            c.local_set(4);
            c.local_get(2);
            c.br_if(0);
        }
        c.end();
        c.i32_const(d);
        c.local_get(1);
        c.i32_add();
        c.local_get(4);
        c.i64_const(i64::from(b'0'));
        c.i64_add();
        c.i64_store8(0);
        c.local_get(1);
        c.i32_const(1);
        c.i32_add();
        c.local_set(1);
        c.local_get(5);
        c.br_if(0);
    }
    c.end();
    c.i32_const(d);
    c.local_get(1);
    c.call(rev);
    c.local_get(1);
    c.end();
    m.define(limbs_dec, vec![I32, I32, I64, I64, I32], c.bytes);

    // wide_raw(lo, hi): sign, then the magnitude's digits over 4 limbs.
    let mut c = Code::default();
    c.i32_const(b);
    c.local_get(1);
    c.i64_const(0);
    c.i64_lt_s();
    set(&mut c, NEG);
    c.i32_const(b);
    c.i32_const(0);
    set(&mut c, POINT);
    c.i32_const(b);
    c.i32_const(0);
    set(&mut c, FRACTION);
    c.local_get(1);
    c.i64_const(0);
    c.i64_lt_s();
    c.if_();
    {
        // 0 - (hi, lo): the borrow out of the low word.
        c.i64_const(0);
        c.local_get(1);
        c.i64_sub();
        c.local_get(0);
        c.i64_const(0);
        c.i64_ne();
        c.i64_extend_i32_u();
        c.i64_sub();
        c.local_set(1);
        c.i64_const(0);
        c.local_get(0);
        c.i64_sub();
        c.local_set(0);
    }
    c.end();
    c.i32_const(limbs);
    c.local_get(0);
    c.i64_store(0);
    c.i32_const(limbs);
    c.local_get(1);
    c.i64_store(8);
    c.i32_const(b);
    c.i32_const(4);
    c.call(limbs_dec);
    set(&mut c, WHOLE);
    c.end();
    m.define(wide_raw, vec![], c.bytes);

    // place(m, at) into limbs `first`, `first + 1`, `first + 2`: m (below
    // 2^53) shifted left by `at % 32`. Emitted inline: the stack is empty;
    // `lm` holds m, `la` holds at.
    let place = |c: &mut Code, lm: u32, la: u32| {
        // limb address: limbs + (at >> 5) * 4
        let addr = |c: &mut Code| {
            c.i32_const(limbs);
            c.local_get(la);
            c.i32_const(5);
            c.i32_shr_u();
            c.i32_const(4);
            c.i32_mul();
            c.i32_add();
        };
        // the low 64 bits: m << (at & 31)
        addr(c);
        c.local_get(lm);
        c.local_get(la);
        c.i32_const(31);
        c.i32_and();
        c.i64_extend_i32_u();
        c.i64_shl();
        c.i64_store(0);
        // the high bits: m >> (64 - (at & 31)), when the shift isn't 0
        addr(c);
        c.local_get(lm);
        c.i64_const(64);
        c.local_get(la);
        c.i32_const(31);
        c.i32_and();
        c.i64_extend_i32_u();
        c.i64_sub();
        c.i64_shr_u();
        c.i64_const(0);
        c.local_get(la);
        c.i32_const(31);
        c.i32_and();
        c.select();
        c.i64_store32(8);
    };

    // float_raw(x). Locals: 1 = bits, 2 = m (i64), 3 = e (i32), 4 = n,
    // 5 = i, 6 = cur (i64), 7 = carry (i64), 8 = limb count, 9 = any,
    // 10 = k, 11 = rest (i64), 12 = at.
    let mut c = Code::default();
    c.local_get(0);
    c.i64_reinterpret_f64();
    c.local_tee(1);
    c.i64_const(52);
    c.i64_shr_u();
    c.i64_const(0x7ff);
    c.i64_and();
    c.i32_wrap_i64();
    c.local_tee(3);
    c.i32_eqz();
    c.if_();
    {
        c.local_get(1);
        c.i64_const((1 << 52) - 1);
        c.i64_and();
        c.local_set(2);
        c.i32_const(-1074);
        c.local_set(3);
    }
    c.else_();
    {
        c.local_get(1);
        c.i64_const((1 << 52) - 1);
        c.i64_and();
        c.i64_const(1 << 52);
        c.i64_or();
        c.local_set(2);
        c.local_get(3);
        c.i32_const(1075);
        c.i32_sub();
        c.local_set(3);
    }
    c.end();
    c.i32_const(b);
    c.i32_const(1);
    set(&mut c, POINT);
    // Zero: `0.0`, whatever its sign.
    c.local_get(2);
    c.i64_eqz();
    c.if_();
    {
        c.i32_const(b);
        c.i32_const(0);
        set(&mut c, NEG);
        c.i32_const(d);
        c.i32_const(i32::from(b'0'));
        c.i32_store8(0);
        c.i32_const(d);
        c.i32_const(i32::from(b'0'));
        c.i32_store8(1);
        c.i32_const(b);
        c.i32_const(1);
        set(&mut c, WHOLE);
        c.i32_const(b);
        c.i32_const(1);
        set(&mut c, FRACTION);
        c.return_();
    }
    c.end();
    c.i32_const(b);
    c.local_get(1);
    c.i64_const(0);
    c.i64_lt_s();
    set(&mut c, NEG);
    c.local_get(3);
    c.i32_const(0);
    c.i32_ge_s();
    c.if_();
    {
        // A whole number: m * 2^e over 34 limbs, divided by ten digit by
        // digit (least significant first).
        c.i32_const(limbs);
        c.i32_const(0);
        c.i32_const(LIMBS_ROOM as i32);
        c.memory_fill();
        c.local_get(3);
        c.local_set(12);
        place(&mut c, 2, 12);
        c.i32_const(34);
        c.call(limbs_dec);
        c.local_set(4);
        c.i32_const(b);
        c.local_get(4);
        set(&mut c, WHOLE);
        c.i32_const(d);
        c.local_get(4);
        c.i32_add();
        c.i32_const(i32::from(b'0'));
        c.i32_store8(0);
        c.i32_const(b);
        c.i32_const(1);
        set(&mut c, FRACTION);
        c.return_();
    }
    c.end();
    // k = -e: the whole part is m >> k (0 from 64 on).
    c.i32_const(0);
    c.local_get(3);
    c.i32_sub();
    c.local_set(10);
    c.local_get(2);
    c.local_get(10);
    c.i64_extend_i32_u();
    c.i64_shr_u();
    c.i64_const(0);
    c.local_get(10);
    c.i32_const(64);
    c.i32_lt_u();
    c.select();
    c.i32_const(d);
    c.call(udec);
    c.local_set(4);
    c.i32_const(b);
    c.local_get(4);
    set(&mut c, WHOLE);
    // rest = m mod 2^k (m itself from 64 on)
    c.local_get(2);
    c.local_get(2);
    c.i64_const(1);
    c.local_get(10);
    c.i64_extend_i32_u();
    c.i64_shl();
    c.i64_const(1);
    c.i64_sub();
    c.i64_and();
    c.local_get(10);
    c.i32_const(64);
    c.i32_ge_u();
    c.select();
    c.local_tee(11);
    c.i64_eqz();
    c.if_();
    {
        c.i32_const(d);
        c.local_get(4);
        c.i32_add();
        c.i32_const(i32::from(b'0'));
        c.i32_store8(0);
        c.i32_const(b);
        c.i32_const(1);
        set(&mut c, FRACTION);
        c.return_();
    }
    c.end();
    // n = ceil(k / 32) limbs, the point above the top one: rest placed at
    // bit n * 32 - k.
    c.local_get(10);
    c.i32_const(31);
    c.i32_add();
    c.i32_const(5);
    c.i32_shr_u();
    c.local_set(8);
    c.i32_const(limbs);
    c.i32_const(0);
    c.i32_const(LIMBS_ROOM as i32);
    c.memory_fill();
    c.local_get(8);
    c.i32_const(32);
    c.i32_mul();
    c.local_get(10);
    c.i32_sub();
    c.local_set(12);
    place(&mut c, 11, 12);
    // Each digit is what multiplying by ten carries out of the top.
    c.i32_const(0);
    c.local_set(10);
    c.loop_();
    {
        c.i64_const(0);
        c.local_set(7);
        c.i32_const(0);
        c.local_set(9);
        c.i32_const(0);
        c.local_set(5);
        c.loop_();
        {
            c.i32_const(limbs);
            c.local_get(5);
            c.i32_const(4);
            c.i32_mul();
            c.i32_add();
            c.i64_load32_u(0);
            c.i64_const(10);
            c.i64_mul();
            c.local_get(7);
            c.i64_add();
            c.local_set(6);
            c.i32_const(limbs);
            c.local_get(5);
            c.i32_const(4);
            c.i32_mul();
            c.i32_add();
            c.local_get(6);
            c.i64_store32(0);
            c.local_get(9);
            c.local_get(6);
            c.i64_const(0xffff_ffff);
            c.i64_and();
            c.i64_eqz();
            c.i32_eqz();
            c.i32_or();
            c.local_set(9);
            c.local_get(6);
            c.i64_const(32);
            c.i64_shr_u();
            c.local_set(7);
            c.local_get(5);
            c.i32_const(1);
            c.i32_add();
            c.local_tee(5);
            c.local_get(8);
            c.i32_lt_u();
            c.br_if(0);
        }
        c.end();
        c.i32_const(d);
        c.local_get(4);
        c.i32_add();
        c.local_get(10);
        c.i32_add();
        c.local_get(7);
        c.i64_const(i64::from(b'0'));
        c.i64_add();
        c.i64_store8(0);
        c.local_get(10);
        c.i32_const(1);
        c.i32_add();
        c.local_set(10);
        c.local_get(9);
        c.br_if(0);
    }
    c.end();
    c.i32_const(b);
    c.local_get(10);
    set(&mut c, FRACTION);
    c.end();
    m.define(
        float_raw,
        vec![I64, I64, I32, I32, I32, I64, I64, I32, I32, I32, I64, I32],
        c.bytes,
    );

    // whole_raw(n, base): sign, then |n|'s digits (lower-case hex), no
    // point. Locals: 2 = magnitude (i64), 3 = count.
    let mut c = Code::default();
    c.i32_const(b);
    c.local_get(0);
    c.i64_const(0);
    c.i64_lt_s();
    set(&mut c, NEG);
    c.i32_const(b);
    c.i32_const(0);
    set(&mut c, POINT);
    c.i32_const(b);
    c.i32_const(0);
    set(&mut c, FRACTION);
    c.i64_const(0);
    c.local_get(0);
    c.i64_sub();
    c.local_get(0);
    c.local_get(0);
    c.i64_const(0);
    c.i64_lt_s();
    c.select();
    c.local_set(2);
    c.loop_();
    c.i32_const(d);
    c.local_get(3);
    c.i32_add();
    c.local_get(2);
    c.local_get(1);
    c.i64_extend_i32_u();
    c.i64_rem_u();
    c.i32_wrap_i64();
    c.i32_const(HEX);
    c.i32_add();
    c.i32_load8_u(0);
    c.i32_store8(0);
    c.local_get(3);
    c.i32_const(1);
    c.i32_add();
    c.local_set(3);
    c.local_get(2);
    c.local_get(1);
    c.i64_extend_i32_u();
    c.i64_div_u();
    c.local_tee(2);
    c.i64_eqz();
    c.i32_eqz();
    c.br_if(0);
    c.end();
    c.i32_const(d);
    c.local_get(3);
    c.call(rev);
    c.i32_const(b);
    c.local_get(3);
    set(&mut c, WHOLE);
    c.end();
    m.define(whole_raw, vec![I64, I32], c.bytes);

    // fixed_raw(k, den, places): sign, |k| / den, then `places` digits of
    // the remainder (den is at most u64::MAX / 10, so rest * 10 fits).
    // Locals: 3 = magnitude (i64), 4 = count, 5 = i.
    let mut c = Code::default();
    c.i32_const(b);
    c.local_get(0);
    c.i64_const(0);
    c.i64_lt_s();
    set(&mut c, NEG);
    c.i32_const(b);
    c.local_get(2);
    c.i32_const(0);
    c.i32_gt_s();
    set(&mut c, POINT);
    c.i32_const(b);
    c.local_get(2);
    set(&mut c, FRACTION);
    c.i64_const(0);
    c.local_get(0);
    c.i64_sub();
    c.local_get(0);
    c.local_get(0);
    c.i64_const(0);
    c.i64_lt_s();
    c.select();
    c.local_tee(3);
    c.local_get(1);
    c.i64_div_u();
    c.i32_const(d);
    c.call(udec);
    c.local_set(4);
    c.i32_const(b);
    c.local_get(4);
    set(&mut c, WHOLE);
    c.local_get(3);
    c.local_get(1);
    c.i64_rem_u();
    c.local_set(3);
    c.block();
    c.loop_();
    c.local_get(5);
    c.local_get(2);
    c.i32_ge_s();
    c.br_if(1);
    c.local_get(3);
    c.i64_const(10);
    c.i64_mul();
    c.local_set(3);
    c.i32_const(d);
    c.local_get(4);
    c.i32_add();
    c.local_get(5);
    c.i32_add();
    c.local_get(3);
    c.local_get(1);
    c.i64_div_u();
    c.i64_const(i64::from(b'0'));
    c.i64_add();
    c.i64_store8(0);
    c.local_get(3);
    c.local_get(1);
    c.i64_rem_u();
    c.local_set(3);
    c.local_get(5);
    c.i32_const(1);
    c.i32_add();
    c.local_set(5);
    c.br(0);
    c.end();
    c.end();
    c.end();
    m.define(fixed_raw, vec![I64, I32, I32], c.bytes);

    // plain(to_error): `-`, the whole digits, and `.` and the fraction's,
    // each piece (pointer, length) written by `out` or `err`.
    let mut c = Code::default();
    // (A block can't take values from outside it: the piece goes through
    // locals 1 and 2.)
    let piece = |c: &mut Code| {
        c.local_set(2);
        c.local_set(1);
        c.local_get(0);
        c.if_();
        c.local_get(1);
        c.local_get(2);
        c.call(rt.err);
        c.else_();
        c.local_get(1);
        c.local_get(2);
        c.call(rt.out);
        c.end();
    };
    get(&mut c, NEG);
    c.if_();
    c.i32_const(b + SIGNS as i32);
    c.i32_const(1);
    piece(&mut c);
    c.end();
    c.i32_const(d);
    get(&mut c, WHOLE);
    piece(&mut c);
    get(&mut c, POINT);
    c.if_();
    c.i32_const(b + SIGNS as i32 + 1);
    c.i32_const(1);
    piece(&mut c);
    c.i32_const(d);
    get(&mut c, WHOLE);
    c.i32_add();
    get(&mut c, FRACTION);
    piece(&mut c);
    c.end();
    c.end();
    m.define(plain, vec![I32, I32], c.bytes);

    // apply(spec): `formats::apply` on the raw digits. Locals:
    const NEGL: u32 = 1;
    const WL: u32 = 2;
    const FL: u32 = 3;
    const PT: u32 = 4;
    const PLACES: u32 = 5;
    const NF: u32 = 6;
    const KTOT: u32 = 7;
    const SP: u32 = 8;
    const I: u32 = 9;
    const UP: u32 = 10;
    const NEXT: u32 = 11;
    const REST: u32 = 12;
    const ODD: u32 = 13;
    const NW: u32 = 14;
    const FILL: u32 = 15;
    const SHOWN: u32 = 16;
    const GROUP: u32 = 17;
    const BLEN: u32 = 18;
    const PAD: u32 = 19;
    const FG: u32 = 20;
    const CH: u32 = 21;
    const RND: u32 = 22;
    const SIGN: u32 = 23;
    let mut c = Code::default();
    let spec = |c: &mut Code, off: u32| {
        c.local_get(0);
        c.i32_load8_u(off);
    };
    let spec16 = |c: &mut Code, off: u32| {
        c.local_get(0);
        c.i32_load16_u(off);
    };
    // pad(n spaces), n in local PAD.
    let pad = |c: &mut Code| {
        c.block();
        c.loop_();
        c.local_get(PAD);
        c.i32_eqz();
        c.br_if(1);
        c.i32_const(i32::from(b' '));
        c.call(rt.out_byte);
        c.local_get(PAD);
        c.i32_const(1);
        c.i32_sub();
        c.local_set(PAD);
        c.br(0);
        c.end();
        c.end();
    };
    // PAD = width > BLEN ? width - BLEN : 0
    let pad_len = |c: &mut Code| {
        spec16(c, 8);
        c.local_get(BLEN);
        c.i32_sub();
        c.i32_const(0);
        spec16(c, 8);
        c.local_get(BLEN);
        c.i32_gt_u();
        c.select();
        c.local_set(PAD);
    };
    get(&mut c, NEG);
    c.local_set(NEGL);
    get(&mut c, WHOLE);
    c.local_set(WL);
    get(&mut c, FRACTION);
    c.local_set(FL);
    get(&mut c, POINT);
    c.local_set(PT);
    // Text: copied as it is, then padded.
    spec(&mut c, 0);
    c.if_();
    {
        c.local_get(WL);
        c.local_set(BLEN);
        pad_len(&mut c);
        spec(&mut c, 5);
        c.i32_eqz();
        c.if_();
        pad(&mut c);
        c.end();
        c.i32_const(d);
        c.local_get(WL);
        c.call(rt.out);
        pad(&mut c);
        c.return_();
    }
    c.end();
    c.i32_const(b + SPARE as i32);
    c.i32_const(i32::from(b'0'));
    c.i32_store8(0);
    spec(&mut c, 1);
    c.local_tee(PLACES);
    c.i32_const(0xff);
    c.i32_eq();
    c.if_();
    {
        c.local_get(FL);
        c.local_set(NF);
    }
    c.else_();
    {
        // Zeros after the fraction's digits, to `places`.
        c.local_get(FL);
        c.local_set(I);
        c.block();
        c.loop_();
        c.local_get(I);
        c.local_get(PLACES);
        c.i32_ge_s();
        c.br_if(1);
        c.i32_const(d);
        c.local_get(WL);
        c.i32_add();
        c.local_get(I);
        c.i32_add();
        c.i32_const(i32::from(b'0'));
        c.i32_store8(0);
        c.local_get(I);
        c.i32_const(1);
        c.i32_add();
        c.local_set(I);
        c.br(0);
        c.end();
        c.end();
        c.local_get(FL);
        c.local_get(PLACES);
        c.i32_gt_s();
        c.if_();
        {
            // next = the first digit cut
            c.i32_const(d);
            c.local_get(WL);
            c.i32_add();
            c.local_get(PLACES);
            c.i32_add();
            c.i32_load8_u(0);
            c.i32_const(i32::from(b'0'));
            c.i32_sub();
            c.local_set(NEXT);
            // rest = any digit after it not 0
            c.i32_const(0);
            c.local_set(REST);
            c.local_get(PLACES);
            c.i32_const(1);
            c.i32_add();
            c.local_set(I);
            c.block();
            c.loop_();
            c.local_get(I);
            c.local_get(FL);
            c.i32_ge_s();
            c.br_if(1);
            c.local_get(REST);
            c.i32_const(d);
            c.local_get(WL);
            c.i32_add();
            c.local_get(I);
            c.i32_add();
            c.i32_load8_u(0);
            c.i32_const(i32::from(b'0'));
            c.i32_ne();
            c.i32_or();
            c.local_set(REST);
            c.local_get(I);
            c.i32_const(1);
            c.i32_add();
            c.local_set(I);
            c.br(0);
            c.end();
            c.end();
            // odd = the last kept digit is odd (the spare `0` if none is)
            c.i32_const(d - 1);
            c.local_get(WL);
            c.i32_add();
            c.local_get(PLACES);
            c.i32_add();
            c.i32_load8_u(0);
            c.i32_const(1);
            c.i32_and();
            c.local_set(ODD);
            // beyond = next > 0 or rest (kept in UP for now)
            c.local_get(NEXT);
            c.i32_const(0);
            c.i32_gt_s();
            c.local_get(REST);
            c.i32_or();
            c.local_set(UP);
            spec(&mut c, 2);
            c.local_set(RND);
            c.local_get(RND);
            c.i32_eqz();
            c.if_();
            c.local_get(NEGL);
            c.local_get(UP);
            c.i32_and();
            c.local_set(UP);
            c.end();
            c.local_get(RND);
            c.i32_const(1);
            c.i32_eq();
            c.if_();
            c.local_get(NEGL);
            c.i32_eqz();
            c.local_get(UP);
            c.i32_and();
            c.local_set(UP);
            c.end();
            c.local_get(RND);
            c.i32_const(2);
            c.i32_eq();
            c.if_();
            c.i32_const(0);
            c.local_set(UP);
            c.end();
            c.local_get(RND);
            c.i32_const(4);
            c.i32_ge_u();
            c.if_();
            // next > 5 or (next == 5 and (rest or odd))
            c.local_get(NEXT);
            c.i32_const(5);
            c.i32_gt_s();
            c.local_get(NEXT);
            c.i32_const(5);
            c.i32_eq();
            c.local_get(REST);
            c.local_get(ODD);
            c.i32_or();
            c.i32_and();
            c.i32_or();
            c.local_set(UP);
            c.end();
            c.local_get(UP);
            c.if_();
            {
                // Carry from the last kept digit, into the spare if need be.
                c.i32_const(d);
                c.local_get(WL);
                c.i32_add();
                c.local_get(PLACES);
                c.i32_add();
                c.local_set(I);
                c.block();
                c.loop_();
                c.local_get(I);
                c.i32_const(1);
                c.i32_sub();
                c.local_tee(I);
                c.i32_load8_u(0);
                c.local_tee(CH);
                c.i32_const(i32::from(b'9'));
                c.i32_eq();
                c.if_();
                c.local_get(I);
                c.i32_const(i32::from(b'0'));
                c.i32_store8(0);
                c.br(1);
                c.end();
                c.local_get(I);
                c.local_get(CH);
                c.i32_const(1);
                c.i32_add();
                c.i32_store8(0);
                c.end();
                c.end();
            }
            c.end();
        }
        c.end();
        c.local_get(PLACES);
        c.local_set(NF);
        c.local_get(PLACES);
        c.i32_const(0);
        c.i32_gt_s();
        c.local_set(PT);
    }
    c.end();
    // Where the digits start: the spare, if a carry reached it.
    c.i32_const(b + SPARE as i32);
    c.i32_load8_u(0);
    c.i32_const(i32::from(b'1'));
    c.i32_eq();
    c.local_tee(CH);
    c.if_val(I32);
    c.i32_const(d - 1);
    c.else_();
    c.i32_const(d);
    c.end();
    c.local_set(SP);
    c.local_get(WL);
    c.local_get(NF);
    c.i32_add();
    c.local_get(CH);
    c.i32_add();
    c.local_set(KTOT);
    c.local_get(KTOT);
    c.local_get(NF);
    c.i32_sub();
    c.local_set(NW);
    // All zeros: no `-`.
    c.i32_const(0);
    c.local_set(I);
    c.i32_const(1);
    c.local_set(CH);
    c.block();
    c.loop_();
    c.local_get(I);
    c.local_get(KTOT);
    c.i32_ge_s();
    c.br_if(1);
    c.local_get(CH);
    c.local_get(SP);
    c.local_get(I);
    c.i32_add();
    c.i32_load8_u(0);
    c.i32_const(i32::from(b'0'));
    c.i32_eq();
    c.i32_and();
    c.local_set(CH);
    c.local_get(I);
    c.i32_const(1);
    c.i32_add();
    c.local_set(I);
    c.br(0);
    c.end();
    c.end();
    c.local_get(CH);
    c.if_();
    c.i32_const(0);
    c.local_set(NEGL);
    c.end();
    // fill = digits > nw ? digits - nw : 0
    spec16(&mut c, 6);
    c.local_get(NW);
    c.i32_sub();
    c.i32_const(0);
    spec16(&mut c, 6);
    c.local_get(NW);
    c.i32_gt_u();
    c.select();
    c.local_tee(FILL);
    c.local_get(NW);
    c.i32_add();
    c.local_set(SHOWN);
    // group only from five digits
    spec(&mut c, 3);
    c.i32_const(0);
    c.local_get(SHOWN);
    c.i32_const(4);
    c.i32_gt_u();
    c.select();
    c.local_set(GROUP);
    // fraction grouped by threes when more than four
    spec(&mut c, 11);
    c.i32_const(0);
    c.i32_ne();
    c.local_get(NF);
    c.i32_const(4);
    c.i32_gt_s();
    c.i32_and();
    c.local_set(FG);
    spec(&mut c, 4);
    c.local_set(SIGN);
    // the length: sign, whole digits and their separators, and the point,
    // the places and theirs
    c.local_get(NEGL);
    c.local_get(SIGN);
    c.i32_or();
    c.local_get(SHOWN);
    c.i32_add();
    c.local_get(GROUP);
    c.if_val(I32);
    c.local_get(SHOWN);
    c.i32_const(1);
    c.i32_sub();
    c.local_get(GROUP);
    c.i32_div_u();
    c.else_();
    c.i32_const(0);
    c.end();
    c.i32_add();
    c.local_get(PT);
    c.if_val(I32);
    c.local_get(NF);
    c.i32_const(1);
    c.i32_add();
    c.local_get(FG);
    c.if_val(I32);
    c.local_get(NF);
    c.i32_const(1);
    c.i32_sub();
    c.i32_const(3);
    c.i32_div_u();
    c.else_();
    c.i32_const(0);
    c.end();
    c.i32_add();
    c.else_();
    c.i32_const(0);
    c.end();
    c.i32_add();
    c.local_set(BLEN);
    pad_len(&mut c);
    spec(&mut c, 5);
    c.i32_eqz();
    c.if_();
    pad(&mut c);
    c.end();
    c.local_get(NEGL);
    c.if_();
    c.i32_const(i32::from(b'-'));
    c.call(rt.out_byte);
    c.else_();
    c.local_get(SIGN);
    c.if_();
    c.i32_const(i32::from(b'+'));
    c.call(rt.out_byte);
    c.end();
    c.end();
    // The whole digits, zeros first, separated from the right.
    c.i32_const(0);
    c.local_set(I);
    c.block();
    c.loop_();
    {
        c.local_get(I);
        c.local_get(SHOWN);
        c.i32_ge_u();
        c.br_if(1);
        c.local_get(GROUP);
        c.if_();
        c.local_get(I);
        c.if_();
        c.local_get(SHOWN);
        c.local_get(I);
        c.i32_sub();
        c.local_get(GROUP);
        c.i32_rem_u();
        c.i32_eqz();
        c.if_();
        spec(&mut c, 10);
        c.call(rt.out_byte);
        c.end();
        c.end();
        c.end();
        c.local_get(I);
        c.local_get(FILL);
        c.i32_lt_u();
        c.if_val(I32);
        c.i32_const(i32::from(b'0'));
        c.else_();
        c.local_get(SP);
        c.local_get(I);
        c.i32_add();
        c.local_get(FILL);
        c.i32_sub();
        c.i32_load8_u(0);
        c.end();
        c.call(rt.out_byte);
        c.local_get(I);
        c.i32_const(1);
        c.i32_add();
        c.local_set(I);
        c.br(0);
    }
    c.end();
    c.end();
    c.local_get(PT);
    c.if_();
    {
        c.i32_const(i32::from(b'.'));
        c.call(rt.out_byte);
        c.i32_const(0);
        c.local_set(I);
        c.block();
        c.loop_();
        c.local_get(I);
        c.local_get(NF);
        c.i32_ge_u();
        c.br_if(1);
        c.local_get(FG);
        c.if_();
        c.local_get(I);
        c.if_();
        c.local_get(I);
        c.i32_const(3);
        c.i32_rem_u();
        c.i32_eqz();
        c.if_();
        spec(&mut c, 10);
        c.call(rt.out_byte);
        c.end();
        c.end();
        c.end();
        c.local_get(SP);
        c.local_get(NW);
        c.i32_add();
        c.local_get(I);
        c.i32_add();
        c.i32_load8_u(0);
        c.call(rt.out_byte);
        c.local_get(I);
        c.i32_const(1);
        c.i32_add();
        c.local_set(I);
        c.br(0);
        c.end();
        c.end();
    }
    c.end();
    pad(&mut c);
    c.end();
    m.define(apply, vec![I32; 23], c.bytes);

    Show {
        float_raw,
        whole_raw,
        fixed_raw,
        wide_raw,
        apply,
        plain,
    }
}
