//! The WebAssembly runtime: the few routines every module carries, written
//! as WebAssembly by hand (no C, no libc, as natively, R52), on WASI
//! preview 1's `fd_write` and `proc_exit`.
//!
//! Standard output is buffered in linear memory, as natively and as the
//! VM's `BufWriter`: 64 KiB, flushed when full, before a stop's report,
//! and at the end. Standard error is written straight away. A failed
//! write to standard output (a closed pipe) ends the program with exit
//! status 1 and nothing more, as on every engine (L1022, LN-361).
//!
//! Memory, fixed for every module:
//!
//! | Address | What |
//! |---------|------|
//! | 0 | the `iovec` of the current write (pointer, length), then the count written |
//! | 16..48 | the digits of a number being written, right-aligned at 48 |
//! | 56 | a character written to standard error |
//! | 64..80 | the words `first`, ` + `, ` - ` of a position |
//! | 80..96 | the hexadecimal digits `0123456789abcdef` |
//! | 1024.. | the output buffer, [`OUT_CAP`] bytes |
//! | [`STATIC_BASE`].. | the program's static memory: literals, messages, and every variable (`gen.rs`) |

use super::encode::{Code, Module, Val};

pub const IOV: i32 = 0;
pub const NWRITTEN: i32 = 8;
pub const DIGITS_END: i32 = 48;
pub const FIRST: i32 = 64;
pub const PLUS: i32 = 72;
pub const MINUS: i32 = 76;
pub const HEX: i32 = 80;
/// One byte written to standard error.
pub const BYTE: i32 = 56;
pub const OUT_BUF: i32 = 1024;
pub const OUT_CAP: i32 = 65536;
pub const STATIC_BASE: u32 = (OUT_BUF + OUT_CAP) as u32;

/// The exit status of a failed run-time check (`diag::exit::CHECK_FAILED`).
pub const CHECK_FAILED: i32 = crate::diag::exit::CHECK_FAILED as i32;

/// The routines and globals generated code uses (`fd_write` and
/// `out_len` are for code that writes files, still to come).
#[allow(dead_code)]
pub struct Rt {
    pub fd_write: u32,
    pub proc_exit: u32,
    /// `out(pointer, length)`: append to standard output.
    pub out: u32,
    /// `out_byte(byte)`.
    pub out_byte: u32,
    /// `out_i64(value)`: decimal.
    pub out_i64: u32,
    /// `out_hex(value, digits)`: lowercase hexadecimal, zero-padded.
    pub out_hex: u32,
    /// `flush()`.
    pub flush: u32,
    /// `err(pointer, length)`: write to standard error.
    pub err: u32,
    /// `err_i64(value)`.
    pub err_i64: u32,
    /// `err_pos(value)`: a position from `first` (`first + 3`).
    pub err_pos: u32,
    /// `mul_overflows(a, b) -> flag`.
    pub mul_overflows: u32,
    /// `divide(a, b, rounding) -> quotient`: rounded as `Rounding::divide`
    /// does; the caller has checked `b != 0` and `MIN / -1`.
    pub divide: u32,
    /// `exit(status)`: flush standard output and end the process.
    pub exit: u32,
    /// The number of bytes in the output buffer (an i32 global).
    pub out_len: u32,
    /// Where `out` and `out_byte` write (an i32 global): standard output
    /// when 0, else the text object at that address, appended to (text
    /// with holes kept as a value, `gen::holes`).
    pub sink: u32,
}

impl Rt {
    /// Declare and define the routines; `fd_write` and `proc_exit` are
    /// already imported.
    pub fn emit(m: &mut Module, fd_write: u32, proc_exit: u32) -> Rt {
        use Val::*;
        let out_len = m.global(I32, 0);
        let sink = m.global(I32, 0);
        // Append (pointer, length in local `len`) to the text at `sink`:
        // its capacity was worked out to hold every character, so more
        // never comes (a trap if it did, never a wrong text).
        let to_sink = |c: &mut Code, len: &dyn Fn(&mut Code), bytes: &dyn Fn(&mut Code)| {
            c.global_get(sink);
            c.if_();
            c.global_get(sink);
            c.i32_load(0);
            len(c);
            c.i32_add();
            c.global_get(sink);
            c.i32_load(4);
            c.i32_gt_u();
            c.if_();
            c.unreachable();
            c.end();
            bytes(c);
            c.global_get(sink);
            c.global_get(sink);
            c.i32_load(0);
            len(c);
            c.i32_add();
            c.i32_store(0);
            c.return_();
            c.end();
        };
        let write_all = m.declare(&[I32, I32, I32], &[], "rt_write_all");
        let flush = m.declare(&[], &[], "rt_flush");
        let out = m.declare(&[I32, I32], &[], "rt_out");
        let out_byte = m.declare(&[I32], &[], "rt_out_byte");
        let digits = m.declare(&[I64], &[I32], "rt_digits");
        let out_i64 = m.declare(&[I64], &[], "rt_out_i64");
        let out_hex = m.declare(&[I64, I32], &[], "rt_out_hex");
        let err = m.declare(&[I32, I32], &[], "rt_err");
        let err_i64 = m.declare(&[I64], &[], "rt_err_i64");
        let err_pos = m.declare(&[I64], &[], "rt_err_pos");
        let mul_overflows = m.declare(&[I64, I64], &[I32], "rt_mul_overflows");
        let divide = m.declare(&[I64, I64, I32], &[I64], "rt_divide");
        let exit = m.declare(&[I32], &[], "rt_exit");

        let mut data = Vec::new();
        data.extend_from_slice(b"first\0\0\0 + \0 - \0");
        m.data(FIRST as u32, data);
        m.data(HEX as u32, b"0123456789abcdef".to_vec());

        // write_all(fd, ptr, len): fd_write until every byte is written;
        // a failure ends the program with status 1 (LN-361).
        let mut c = Code::default();
        c.block();
        c.loop_();
        c.local_get(2);
        c.i32_eqz();
        c.br_if(1);
        c.i32_const(IOV);
        c.local_get(1);
        c.i32_store(0);
        c.i32_const(IOV);
        c.local_get(2);
        c.i32_store(4);
        c.local_get(0);
        c.i32_const(IOV);
        c.i32_const(1);
        c.i32_const(NWRITTEN);
        c.call(fd_write);
        c.if_();
        c.i32_const(1);
        c.call(proc_exit);
        c.end();
        c.local_get(1);
        c.i32_const(NWRITTEN);
        c.i32_load(0);
        c.i32_add();
        c.local_set(1);
        c.local_get(2);
        c.i32_const(NWRITTEN);
        c.i32_load(0);
        c.i32_sub();
        c.local_set(2);
        c.br(0);
        c.end();
        c.end();
        c.end();
        m.define(write_all, vec![], c.bytes);

        // flush()
        let mut c = Code::default();
        c.global_get(out_len);
        c.if_();
        c.i32_const(1);
        c.i32_const(OUT_BUF);
        c.global_get(out_len);
        c.call(write_all);
        c.i32_const(0);
        c.global_set(out_len);
        c.end();
        c.end();
        m.define(flush, vec![], c.bytes);

        // out(ptr, len)
        let mut c = Code::default();
        to_sink(&mut c, &|c| c.local_get(1), &|c| {
            c.global_get(sink);
            c.i32_const(8);
            c.i32_add();
            c.global_get(sink);
            c.i32_load(0);
            c.i32_add();
            c.local_get(0);
            c.local_get(1);
            c.memory_copy();
        });
        c.global_get(out_len);
        c.local_get(1);
        c.i32_add();
        c.i32_const(OUT_CAP);
        c.i32_gt_u();
        c.if_();
        c.call(flush);
        c.local_get(1);
        c.i32_const(OUT_CAP);
        c.i32_gt_u();
        c.if_();
        c.i32_const(1);
        c.local_get(0);
        c.local_get(1);
        c.call(write_all);
        c.return_();
        c.end();
        c.end();
        c.global_get(out_len);
        c.i32_const(OUT_BUF);
        c.i32_add();
        c.local_get(0);
        c.local_get(1);
        c.memory_copy();
        c.global_get(out_len);
        c.local_get(1);
        c.i32_add();
        c.global_set(out_len);
        c.end();
        m.define(out, vec![], c.bytes);

        // out_byte(b)
        let mut c = Code::default();
        to_sink(&mut c, &|c| c.i32_const(1), &|c| {
            c.global_get(sink);
            c.i32_const(8);
            c.i32_add();
            c.global_get(sink);
            c.i32_load(0);
            c.i32_add();
            c.local_get(0);
            c.i32_store8(0);
        });
        c.global_get(out_len);
        c.i32_const(OUT_CAP);
        c.i32_ge_u();
        c.if_();
        c.call(flush);
        c.end();
        c.global_get(out_len);
        c.i32_const(OUT_BUF);
        c.i32_add();
        c.local_get(0);
        c.i32_store8(0);
        c.global_get(out_len);
        c.i32_const(1);
        c.i32_add();
        c.global_set(out_len);
        c.end();
        m.define(out_byte, vec![], c.bytes);

        // digits(v) -> start: the decimal digits of v, ending at
        // DIGITS_END. They come from a non-positive copy, so the smallest
        // number needs no special case (remainders are -9..=0).
        // Locals: 1 = x (i64), 2 = p (i32).
        let mut c = Code::default();
        c.local_get(0);
        c.i64_const(0);
        c.local_get(0);
        c.i64_sub();
        c.local_get(0);
        c.i64_const(0);
        c.i64_lt_s();
        c.select();
        c.local_set(1);
        c.i32_const(DIGITS_END);
        c.local_set(2);
        c.loop_();
        c.local_get(2);
        c.i32_const(1);
        c.i32_sub();
        c.local_tee(2);
        c.i64_const(b'0' as i64);
        c.local_get(1);
        c.i64_const(10);
        c.i64_rem_s();
        c.i64_sub();
        c.i64_store8(0);
        c.local_get(1);
        c.i64_const(10);
        c.i64_div_s();
        c.local_tee(1);
        c.i64_eqz();
        c.i32_eqz();
        c.br_if(0);
        c.end();
        c.local_get(0);
        c.i64_const(0);
        c.i64_lt_s();
        c.if_();
        c.local_get(2);
        c.i32_const(1);
        c.i32_sub();
        c.local_tee(2);
        c.i32_const(b'-' as i32);
        c.i32_store8(0);
        c.end();
        c.local_get(2);
        c.end();
        m.define(digits, vec![I64, I32], c.bytes);

        // out_i64(v)
        let mut c = Code::default();
        c.local_get(0);
        c.call(digits);
        c.local_tee(1);
        c.i32_const(DIGITS_END);
        c.local_get(1);
        c.i32_sub();
        c.call(out);
        c.end();
        m.define(out_i64, vec![I32], c.bytes);

        // out_hex(v, n): n digits, most significant first.
        let mut c = Code::default();
        c.block();
        c.loop_();
        c.local_get(1);
        c.i32_eqz();
        c.br_if(1);
        c.local_get(1);
        c.i32_const(1);
        c.i32_sub();
        c.local_set(1);
        c.local_get(0);
        c.local_get(1);
        c.i32_const(4);
        c.i32_mul();
        c.i64_extend_i32_u();
        c.i64_shr_u();
        c.i64_const(15);
        c.i64_and();
        c.i32_wrap_i64();
        c.i32_const(HEX);
        c.i32_add();
        c.i32_load8_u(0);
        c.call(out_byte);
        c.br(0);
        c.end();
        c.end();
        c.end();
        m.define(out_hex, vec![], c.bytes);

        // err(ptr, len)
        let mut c = Code::default();
        c.i32_const(2);
        c.local_get(0);
        c.local_get(1);
        c.call(write_all);
        c.end();
        m.define(err, vec![], c.bytes);

        // err_i64(v)
        let mut c = Code::default();
        c.local_get(0);
        c.call(digits);
        c.local_tee(1);
        c.i32_const(DIGITS_END);
        c.local_get(1);
        c.i32_sub();
        c.call(err);
        c.end();
        m.define(err_i64, vec![I32], c.bytes);

        // err_pos(v): `first`, `first + v`, or `first - |v|`
        // (`value::from_first`).
        let mut c = Code::default();
        c.i32_const(FIRST);
        c.i32_const(5);
        c.call(err);
        c.local_get(0);
        c.i64_eqz();
        c.if_();
        c.return_();
        c.end();
        c.local_get(0);
        c.i64_const(0);
        c.i64_lt_s();
        c.if_();
        c.i32_const(MINUS);
        c.i32_const(3);
        c.call(err);
        // The digits of v without their sign.
        c.local_get(0);
        c.call(digits);
        c.i32_const(1);
        c.i32_add();
        c.local_tee(1);
        c.i32_const(DIGITS_END);
        c.local_get(1);
        c.i32_sub();
        c.call(err);
        c.else_();
        c.i32_const(PLUS);
        c.i32_const(3);
        c.call(err);
        c.local_get(0);
        c.call(err_i64);
        c.end();
        c.end();
        m.define(err_pos, vec![I32], c.bytes);

        // mul_overflows(a, b): whether a * b leaves 64 bits.
        let mut c = Code::default();
        c.local_get(0);
        c.i64_eqz();
        c.if_();
        c.i32_const(0);
        c.return_();
        c.end();
        c.local_get(0);
        c.i64_const(-1);
        c.i64_eq();
        c.if_();
        c.local_get(1);
        c.i64_const(i64::MIN);
        c.i64_eq();
        c.return_();
        c.end();
        // a is neither 0 nor -1, so the division can't trap.
        c.local_get(0);
        c.local_get(1);
        c.i64_mul();
        c.local_get(0);
        c.i64_div_s();
        c.local_get(1);
        c.i64_ne();
        c.end();
        m.define(mul_overflows, vec![], c.bytes);

        // divide(p, d, rounding) -> q (`Rounding::divide`), with rounding
        // 0 toward zero (or exact), 1 away from zero, 2 toward negative,
        // 3 toward positive, 4 nearest even. Locals: 3 = q, 4 = r, 5 = s.
        let mut c = Code::default();
        c.local_get(0);
        c.local_get(1);
        c.i64_div_s();
        c.local_set(3);
        c.local_get(0);
        c.local_get(1);
        c.i64_rem_s();
        c.local_tee(4);
        c.i64_eqz();
        c.if_();
        c.local_get(3);
        c.return_();
        c.end();
        // s: the exact quotient's sign, 1 or -1.
        c.i64_const(1);
        c.i64_const(-1);
        c.local_get(4);
        c.i64_const(0);
        c.i64_lt_s();
        c.local_get(1);
        c.i64_const(0);
        c.i64_lt_s();
        c.i32_eq();
        c.select();
        c.local_set(5);
        // Away from zero.
        c.local_get(2);
        c.i32_const(1);
        c.i32_eq();
        c.if_();
        c.local_get(3);
        c.local_get(5);
        c.i64_add();
        c.return_();
        c.end();
        // Toward negative: down when the quotient is negative.
        c.local_get(2);
        c.i32_const(2);
        c.i32_eq();
        c.if_();
        c.local_get(3);
        c.local_get(5);
        c.i64_const(0);
        c.i64_lt_s();
        c.i64_extend_i32_u();
        c.i64_sub();
        c.return_();
        c.end();
        // Toward positive: up when it is positive.
        c.local_get(2);
        c.i32_const(3);
        c.i32_eq();
        c.if_();
        c.local_get(3);
        c.local_get(5);
        c.i64_const(0);
        c.i64_gt_s();
        c.i64_extend_i32_u();
        c.i64_add();
        c.return_();
        c.end();
        // Nearest even: |r| against |d| - |r| (r and d are made
        // non-negative in place; neither is MIN here, since |r| < |d|
        // and d = MIN gives r = p unless p is MIN, a remainder of 0).
        c.local_get(2);
        c.i32_const(4);
        c.i32_eq();
        c.if_();
        // r := |r|
        c.local_get(4);
        c.i64_const(0);
        c.local_get(4);
        c.i64_sub();
        c.local_get(4);
        c.i64_const(0);
        c.i64_ge_s();
        c.select();
        c.local_set(4);
        // d := |d| - |r|, computed as unsigned: |d| fits 64 bits unsigned.
        c.local_get(1);
        c.i64_const(0);
        c.local_get(1);
        c.i64_sub();
        c.local_get(1);
        c.i64_const(0);
        c.i64_ge_s();
        c.select();
        c.local_get(4);
        c.i64_sub();
        c.local_set(1);
        // away: r > d, or r == d and q odd.
        c.local_get(4);
        c.local_get(1);
        c.i64_gt_u();
        c.local_get(4);
        c.local_get(1);
        c.i64_eq();
        c.local_get(3);
        c.i64_const(2);
        c.i64_rem_s();
        c.i64_eqz();
        c.i32_eqz();
        c.i32_and();
        c.i32_or();
        c.if_();
        c.local_get(3);
        c.local_get(5);
        c.i64_add();
        c.return_();
        c.end();
        c.end();
        c.local_get(3);
        c.end();
        m.define(divide, vec![I64, I64, I64], c.bytes);

        // exit(status)
        let mut c = Code::default();
        c.call(flush);
        c.local_get(0);
        c.call(proc_exit);
        c.unreachable();
        c.end();
        m.define(exit, vec![], c.bytes);

        Rt {
            fd_write,
            proc_exit,
            out,
            out_byte,
            out_i64,
            out_hex,
            flush,
            err,
            err_i64,
            err_pos,
            mul_overflows,
            divide,
            exit,
            out_len,
            sink,
        }
    }
}

/// The number `divide` takes for a rounding.
pub fn rounding_code(r: crate::ast::Rounding) -> i32 {
    use crate::ast::Rounding::*;
    match r {
        Exact | TowardZero => 0,
        AwayFromZero => 1,
        TowardNegative => 2,
        TowardPositive => 3,
        NearestEven => 4,
    }
}
