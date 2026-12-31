//! The run-time support routines linked into every native Lane program.
//!
//! They are written with the encoder, like the generated code, and follow
//! the Windows x64 calling convention (arguments in rcx, rdx, r8, r9; 32
//! bytes of shadow space; rsp 16-byte aligned at each `call`) on every
//! target. Unlike that convention, they may change any register except rsp
//! and rbp: generated code keeps nothing in registers across a call.
//!
//! The few routines that talk to the operating system (writing, exiting,
//! reading a file, the entry point) are in `windows.rs` and `linux.rs`;
//! everything here is the same on every target.
//!
//! Standard output goes through a 64 KiB buffer, flushed at exit and
//! before an error message. Errors are written to standard error from a
//! failure record (see [`encode_record`]), then the process exits with 70
//! (`diag::exit::CHECK_FAILED`, as `lane run`).

use super::linux::Linux;
use super::pe::Image;
use super::target::Target;
use super::windows::Kernel32;
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Shift, Symbol, Width};

use Reg::*;
use Width::*;

/// Size of the standard output buffer.
const OUT_BUFFER: i32 = 0x1_0000;
/// Size of the buffer that holds the executable's path plus a file name.
pub(super) const PATH_BUFFER: i32 = 1024;
/// Chunk size for checking the part of a file that does not fit.
pub(super) const SCRATCH: i32 = 4096;

/// Limbs of 32 bits for a float's exact decimal (`fmt_f64`): a whole part
/// below 2^1024 (32 limbs and the two its top word may reach), and a
/// fraction of up to 1074 bits (34).
const FLOAT_LIMBS: i32 = 36;
/// Room for the digits of a float's whole part (309 at most).
const FLOAT_DIGITS: i32 = 320;
/// Room for a float shown whole (`floats::SHOWN_MAX`, 1077).
pub(super) const FLOAT_TEXT: i32 = 1088;

/// Stack used by the deepest runtime routine itself (its frames and saved
/// registers, not counting Windows).
pub const STACK_BYTES: u64 = 0x200;

/// Tags in a failure record.
const TAG_TEXT: u8 = 0;
const TAG_DECIMAL: u8 = 1;
const TAG_HEX: u8 = 2;
const TAG_DYNAMIC_TEXT: u8 = 3;
/// A position from `first` (LN-1482): `first`, `first + 4`, `first - 1`.
const TAG_POSITION: u8 = 4;
const TAG_END: u8 = 0xFF;

/// Encode a rendered diagnostic as a failure record. The text may hold
/// placeholders `\u{1}d0\u{1}` (argument 0 in decimal), `\u{1}x1\u{1}`
/// (argument 1 in hex), `\u{1}p0\u{1}` (argument 0 as a position from
/// `first`, LN-1482) and `\u{1}t0\u{1}` (text: pointer in argument 0,
/// length in argument 1). Arguments 0..2 arrive in rdx, r8, r9.
pub fn encode_record(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, part) in text.split('\u{1}').enumerate() {
        if i % 2 == 0 {
            if !part.is_empty() {
                out.push(TAG_TEXT);
                out.extend_from_slice(&(part.len() as u32).to_le_bytes());
                out.extend_from_slice(part.as_bytes());
            }
        } else {
            let (kind, k) = part.split_at(1);
            out.push(match kind {
                "d" => TAG_DECIMAL,
                "x" => TAG_HEX,
                "p" => TAG_POSITION,
                _ => TAG_DYNAMIC_TEXT,
            });
            out.push(k.parse::<u8>().expect("placeholder argument number"));
        }
    }
    out.push(TAG_END);
    out
}

/// A placeholder for [`encode_record`]: `kind` is `d`, `x`, `p` or `t`.
/// `fmt_f64(rcx = a float's bits, rdx = destination) -> rax = one past
/// the last character`, a leaf: the float's exact value in decimal, as
/// `floats::show` gives it (the VM's), with no rounding at all. A float is
/// m * 2^e (m below 2^53). A whole number (e >= 0) is m shifted into
/// `limbs` (32 bits each) and divided by 10 until nothing is left, each
/// remainder a digit, from the last; then `.0`. Otherwise the whole part
/// is m >> -e (below 2^53), and the fraction m mod 2^-e is placed in `n`
/// limbs with its point above the top one, so that multiplying by 10
/// carries the next digit out of the top, until it is 0. Uses every
/// register but rsp and rbp.
fn emit_fmt_f64(a: &mut Asm, entry: Label, limbs: Symbol, digits: Symbol) {
    let end_digits = Mem::Symbol(digits, FLOAT_DIGITS);
    let (nonzero, positive, normal, have) =
        (a.new_label(), a.new_label(), a.new_label(), a.new_label());
    a.bind(entry);
    a.mov_rr(W64, Rdi, Rdx);
    a.mov_rr(W64, Rax, Rcx);
    // Zero, of either sign, is `0.0`.
    a.mov_rr(W64, R8, Rax);
    a.shift_ri(Shift::Shl, W64, R8, 1);
    a.jcc(Cond::Ne, nonzero);
    for (k, ch) in b"0.0".iter().enumerate() {
        a.mov_ri(W32, R11, *ch as i32);
        a.store8(Mem::Base(Rdi, k as i32), R11);
    }
    a.lea(Rax, Mem::Base(Rdi, 3));
    a.ret();
    a.bind(nonzero);
    a.test_rr(W64, Rax, Rax);
    a.jcc(Cond::Ns, positive);
    a.mov_ri(W32, R11, b'-' as i32);
    a.store8(Mem::Base(Rdi, 0), R11);
    a.alu_ri(Alu::Add, W64, Rdi, 1);
    a.bind(positive);
    // r8 = e, r9 = m.
    a.mov_rr(W64, R8, Rax);
    a.shift_ri(Shift::Shr, W64, R8, 52);
    a.alu_ri(Alu::And, W32, R8, 0x7FF);
    a.mov_ri64(R9, (1 << 52) - 1);
    a.alu_rr(Alu::And, W64, R9, Rax);
    a.test_rr(W32, R8, R8);
    a.jcc(Cond::Ne, normal);
    a.mov_ri(W64, R8, -1074);
    a.jmp(have);
    a.bind(normal);
    a.mov_ri64(R10, 1 << 52);
    a.alu_rr(Alu::Or, W64, R9, R10);
    a.alu_ri(Alu::Sub, W64, R8, 1075);
    a.bind(have);
    // Zero the limbs (rdi kept in rbx).
    a.mov_rr(W64, Rbx, Rdi);
    a.lea(Rdi, Mem::Symbol(limbs, 0));
    a.alu_rr(Alu::Xor, W32, Rax, Rax);
    a.mov_ri(W32, Rcx, FLOAT_LIMBS);
    a.rep_stos(4);
    a.mov_rr(W64, Rdi, Rbx);
    let fraction = a.new_label();
    a.test_rr(W64, R8, R8);
    a.jcc(Cond::S, fraction);

    // A whole number: m at bit e, in limbs e/32 .. e/32 + 2.
    let (whole_digit, divide, scan, no_high) =
        (a.new_label(), a.new_label(), a.new_label(), a.new_label());
    a.mov_rr(W64, R10, R8);
    a.shift_ri(Shift::Shr, W64, R10, 5);
    a.shift_ri(Shift::Shl, W64, R10, 2);
    a.lea(Rsi, Mem::Symbol(limbs, 0));
    a.alu_rr(Alu::Add, W64, R10, Rsi);
    a.mov_rr(W64, Rcx, R8);
    a.alu_ri(Alu::And, W32, Rcx, 31);
    a.mov_rr(W64, Rax, R9);
    a.shift_cl(Shift::Shl, W64, Rax);
    a.store(W32, Mem::Base(R10, 0), Rax);
    a.shift_ri(Shift::Shr, W64, Rax, 32);
    a.store(W32, Mem::Base(R10, 4), Rax);
    a.test_rr(W32, Rcx, Rcx);
    a.jcc(Cond::E, no_high);
    a.neg(W32, Rcx);
    a.alu_ri(Alu::Add, W32, Rcx, 64);
    a.mov_rr(W64, Rax, R9);
    a.shift_cl(Shift::Shr, W64, Rax);
    a.store(W32, Mem::Base(R10, 8), Rax);
    a.bind(no_high);
    a.lea(R11, end_digits);
    a.mov_ri(W32, R10, 10);
    a.bind(whole_digit);
    // Divide every limb by 10, from the top; the remainder is a digit.
    a.lea(R8, Mem::Base(Rsi, FLOAT_LIMBS * 4));
    a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
    a.bind(divide);
    a.alu_ri(Alu::Sub, W64, R8, 4);
    a.load(W32, Rax, Mem::Base(R8, 0));
    a.shift_ri(Shift::Shl, W64, Rdx, 32);
    a.alu_rr(Alu::Or, W64, Rax, Rdx);
    a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
    a.div(W64, R10);
    a.store(W32, Mem::Base(R8, 0), Rax);
    a.cmp_rr(W64, R8, Rsi);
    a.jcc(Cond::Ne, divide);
    a.alu_ri(Alu::Add, W32, Rdx, b'0' as i32);
    a.alu_ri(Alu::Sub, W64, R11, 1);
    a.store8(Mem::Base(R11, 0), Rdx);
    // Another digit while any limb is left.
    a.mov_rr(W64, R8, Rsi);
    a.lea(R9, Mem::Base(Rsi, FLOAT_LIMBS * 4));
    a.bind(scan);
    a.load(W32, Rax, Mem::Base(R8, 0));
    a.test_rr(W32, Rax, Rax);
    a.jcc(Cond::Ne, whole_digit);
    a.alu_ri(Alu::Add, W64, R8, 4);
    a.cmp_rr(W64, R8, R9);
    a.jcc(Cond::Ne, scan);
    copy_digits(a, end_digits);
    for (k, ch) in b".0".iter().enumerate() {
        a.mov_ri(W32, R11, *ch as i32);
        a.store8(Mem::Base(Rdi, k as i32), R11);
    }
    a.lea(Rax, Mem::Base(Rdi, 2));
    a.ret();

    // A fraction: r8 = k = -e; the whole part is m >> k, the rest m mod
    // 2^k (all of m when k is 64 or more).
    a.bind(fraction);
    let (big_k, whole_part, whole_loop, some_rest, frac_digit, multiply, fscan) = (
        a.new_label(),
        a.new_label(),
        a.new_label(),
        a.new_label(),
        a.new_label(),
        a.new_label(),
        a.new_label(),
    );
    a.neg(W64, R8);
    a.cmp_ri(W64, R8, 64);
    a.jcc(Cond::Ae, big_k);
    a.mov_rr(W64, Rcx, R8);
    a.mov_rr(W64, Rax, R9);
    a.shift_cl(Shift::Shr, W64, Rax);
    a.mov_ri(W32, Rdx, 1);
    a.shift_cl(Shift::Shl, W64, Rdx);
    a.alu_ri(Alu::Sub, W64, Rdx, 1);
    a.alu_rr(Alu::And, W64, R9, Rdx);
    a.jmp(whole_part);
    a.bind(big_k);
    a.alu_rr(Alu::Xor, W32, Rax, Rax);
    a.bind(whole_part);
    // The whole part's digits, from the last, then copied on.
    a.lea(R11, end_digits);
    a.mov_ri(W32, R10, 10);
    a.bind(whole_loop);
    a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
    a.div(W64, R10);
    a.alu_ri(Alu::Add, W32, Rdx, b'0' as i32);
    a.alu_ri(Alu::Sub, W64, R11, 1);
    a.store8(Mem::Base(R11, 0), Rdx);
    a.test_rr(W64, Rax, Rax);
    a.jcc(Cond::Ne, whole_loop);
    copy_digits(a, end_digits);
    a.mov_ri(W32, R11, b'.' as i32);
    a.store8(Mem::Base(Rdi, 0), R11);
    a.alu_ri(Alu::Add, W64, Rdi, 1);
    a.test_rr(W64, R9, R9);
    a.jcc(Cond::Ne, some_rest);
    a.mov_ri(W32, R11, b'0' as i32);
    a.store8(Mem::Base(Rdi, 0), R11);
    a.lea(Rax, Mem::Base(Rdi, 1));
    a.ret();
    a.bind(some_rest);
    // n = (k + 31) / 32 limbs; the rest goes at bit 32n - k (below 32).
    a.lea(Rsi, Mem::Symbol(limbs, 0));
    a.lea(R10, Mem::Base(R8, 31));
    a.shift_ri(Shift::Shr, W64, R10, 5);
    a.mov_rr(W64, Rcx, R10);
    a.shift_ri(Shift::Shl, W64, Rcx, 5);
    a.alu_rr(Alu::Sub, W64, Rcx, R8);
    a.shift_ri(Shift::Shl, W64, R10, 2);
    a.alu_rr(Alu::Add, W64, R10, Rsi);
    let placed = a.new_label();
    a.mov_rr(W64, Rax, R9);
    a.shift_cl(Shift::Shl, W64, Rax);
    a.store(W32, Mem::Base(Rsi, 0), Rax);
    a.shift_ri(Shift::Shr, W64, Rax, 32);
    a.store(W32, Mem::Base(Rsi, 4), Rax);
    a.test_rr(W32, Rcx, Rcx);
    a.jcc(Cond::E, placed);
    a.neg(W32, Rcx);
    a.alu_ri(Alu::Add, W32, Rcx, 64);
    a.mov_rr(W64, Rax, R9);
    a.shift_cl(Shift::Shr, W64, Rax);
    a.store(W32, Mem::Base(Rsi, 8), Rax);
    a.bind(placed);
    // While any of the n limbs is left: multiply by 10; the carry out of
    // the top is the next digit.
    a.bind(frac_digit);
    a.mov_rr(W64, R8, Rsi);
    a.bind(fscan);
    a.load(W32, Rax, Mem::Base(R8, 0));
    a.test_rr(W32, Rax, Rax);
    a.jcc(Cond::Ne, multiply);
    a.alu_ri(Alu::Add, W64, R8, 4);
    a.cmp_rr(W64, R8, R10);
    a.jcc(Cond::Ne, fscan);
    a.mov_rr(W64, Rax, Rdi);
    a.ret();
    let times = a.new_label();
    a.bind(multiply);
    a.mov_rr(W64, R8, Rsi);
    a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
    a.bind(times);
    a.load(W32, Rax, Mem::Base(R8, 0));
    a.imul_rri(W64, Rax, Rax, 10);
    a.alu_rr(Alu::Add, W64, Rax, Rdx);
    a.store(W32, Mem::Base(R8, 0), Rax);
    a.shift_ri(Shift::Shr, W64, Rax, 32);
    a.mov_rr(W64, Rdx, Rax);
    a.alu_ri(Alu::Add, W64, R8, 4);
    a.cmp_rr(W64, R8, R10);
    a.jcc(Cond::Ne, times);
    a.alu_ri(Alu::Add, W32, Rdx, b'0' as i32);
    a.store8(Mem::Base(Rdi, 0), Rdx);
    a.alu_ri(Alu::Add, W64, Rdi, 1);
    a.jmp(frac_digit);
}

/// Copy the digits from r11 to `end` on to rdi (advanced past them).
/// Uses rsi and rcx.
fn copy_digits(a: &mut Asm, end: Mem) {
    a.mov_rr(W64, Rsi, R11);
    a.lea(Rcx, end);
    a.alu_rr(Alu::Sub, W64, Rcx, Rsi);
    a.rep_movsb();
}

pub fn placeholder(kind: char, arg: u8) -> String {
    format!("\u{1}{kind}{arg}\u{1}")
}

/// What a library's runtime (R54) needs of its glue (`codegen/export.rs`):
/// where an exit goes, with the status in rcx (70 after a failure record
/// is written, 1 when standard output can't be written), and where `fail`
/// keeps the address of the record it reports.
pub struct LibraryHooks {
    pub exit: Label,
    pub record: Symbol,
}

/// Labels of the runtime routines, for generated code to call.
pub struct Runtime {
    /// `out(rcx = pointer, rdx = length)`: append bytes to standard output.
    pub out: Label,
    /// `out_byte(rcx = byte)`.
    pub out_byte: Label,
    /// `out_i64(rcx = value)`: decimal.
    pub out_i64: Label,
    /// `out_text(rcx = pointer, rdx = length)`: text without its trailing
    /// spaces (padding is not data, R21).
    pub out_text: Label,
    /// `text_size(rcx = pointer, rdx = length) -> rax`: length up to the
    /// last non-space.
    pub text_size: Label,
    /// `fail(rcx = record, rdx, r8, r9 = arguments)`: never returns.
    pub fail: Label,
    /// `fail_bounds(rcx = record, rdx = index, r8 = length, r9 = record
    /// for an empty array, r10 = record for an index before `first`)`:
    /// reports the index before `first`, the array empty, or the index
    /// past `last` (`length - 1` for the record), and never returns
    /// (LN-1482).
    pub fail_bounds: Label,
    /// `read_file(rcx = path, rdx = path length, r8 = destination,
    /// r9 = capacity) -> rax = file length, rdx = position of the first
    /// non-ASCII byte (-1: none)`; or rax = -1 and rdx = the Windows error
    /// code if the file can't be opened. Reads at most `capacity`
    /// bytes; the rest of the file is only checked for ASCII. Paths are
    /// relative to the executable's directory unless absolute.
    pub read_file: Label,
    /// `text_starts(rcx = text, rdx = length, r8 = prefix, r9 = length)
    /// -> rax = 1 if the text starts with the prefix, else 0`.
    pub text_starts: Label,
    /// `text_find(rcx = text, rdx = length, r8 = pattern, r9 = length)
    /// -> rax = the first position of the pattern, or -1`.
    pub text_find: Label,
    /// `text_find_last(rcx = text, rdx = length, r8 = pattern, r9 =
    /// length) -> rax = the last position of the pattern, or -1`.
    pub text_find_last: Label,
    /// `parse_integer(rcx = text, rdx = length) -> rax = value, rdx =
    /// 1 (a number) or 0 (no digits, or too large for 64 bits: null, as
    /// on the VM)`: an optional sign (`-` or `+`) and the digits that
    /// follow it.
    pub parse_integer: Label,
    pub(super) flush: Label,
    /// `write(rcx = handle, rdx = pointer, r8 = length)`, unbuffered.
    pub(super) write: Label,
    /// `fmt_i64(rcx = value, rdx = end of buffer) -> rax = first digit`.
    pub(super) fmt_i64: Label,
    /// `fmt_f64(rcx = a float's bits, rdx = destination) -> rax = one
    /// past the last character`: its exact decimal (`floats::show`).
    pub(super) fmt_f64: Label,
    /// `out_f64(rcx = a float's bits)`: `fmt_f64` to standard output.
    pub(super) out_f64: Label,
    /// Where a float or a fixed-point value is formatted before it is
    /// written (`FLOAT_TEXT` bytes).
    pub(super) float_text: Symbol,
    /// `fmt_fixed(rcx = stored whole number, rdx = destination, r8 = N of
    /// the delta 1/N, r10 = p places) -> rax = one past the
    /// last character`: a fixed-point value's exact decimal
    /// (`fixed::show`, LN-108). A leaf.
    pub(super) fmt_fixed: Label,
    fmt_hex: Label,
    /// The line of the call being made, for "called from line N" in
    /// contract failures. Written before calling a function with contracts.
    pub call_line: Symbol,
    stdout: Symbol,
    /// The standard error handle.
    pub(super) stderr: Symbol,
    /// The status the program exits with when it ends normally (0).
    pub(super) exit_status: Symbol,
    os: Os,
    /// `lane taste --native` (`codegen/cover.rs`): the routine that writes
    /// the coverage counters out, called before the process exits, and
    /// the cell `fail` keeps its record's address in. `None` in every
    /// other build, which is then the same code as without it.
    cov: Option<CovHook>,
}

/// What the runtime calls for coverage (`Runtime::emit_covered`).
#[derive(Clone, Copy)]
pub struct CovHook {
    /// `dump()`: write the counters out; keeps nothing.
    pub dump: Label,
    /// Where `fail` stores the address of its failure record.
    pub record: Mem,
}

/// The operating system's part of the runtime.
enum Os {
    Windows(Kernel32),
    Linux(Linux),
}

impl Os {
    /// `write(rcx = handle, rdx = pointer, r8 = length)`. A failed write
    /// to standard output (`stdout` holds its handle on Windows; on Linux
    /// it is descriptor 1) exits with status 1 (LN-361).
    /// `dump`: the coverage counters' routine (`CovHook`), called before
    /// that exit.
    fn emit_write(&self, a: &mut Asm, stdout: Symbol, dump: Option<Label>) {
        match self {
            Os::Windows(k) => k.emit_write(a, stdout, dump),
            Os::Linux(l) => l.emit_write(a, dump),
        }
    }

    /// Exit with the status in rcx; never returns.
    fn emit_exit(&self, a: &mut Asm) {
        match self {
            Os::Windows(k) => k.emit_exit(a),
            Os::Linux(l) => l.emit_exit(a),
        }
    }
}

impl Runtime {
    /// On Linux, where the argument count and the argument pointers are
    /// kept (`linux.rs`).
    pub(super) fn linux(&self) -> Option<&Linux> {
        match &self.os {
            Os::Linux(l) => Some(l),
            Os::Windows(_) => None,
        }
    }

    /// Emit every runtime routine into `a`, and their data into `img`.
    /// For a library C calls (R54), when `library` is given, every exit
    /// jumps to its stop instead of ending the process, and `fail` keeps
    /// its failure record's address there, for the stop's code.
    pub fn emit_with(
        a: &mut Asm,
        img: &mut Image,
        target: Target,
        library: Option<&LibraryHooks>,
    ) -> Runtime {
        Runtime::emit_full(a, img, target, library, None)
    }

    /// `emit_with` for a program, with the coverage hook of `lane taste
    /// --native` when one is given: `fail` keeps its record's address, and
    /// `fail` and the end of the entry point call `dump` before the
    /// process exits.
    pub fn emit_covered(
        a: &mut Asm,
        img: &mut Image,
        target: Target,
        cov: Option<CovHook>,
    ) -> Runtime {
        Runtime::emit_full(a, img, target, None, cov)
    }

    /// `emit_with` and `emit_covered` together.
    fn emit_full(
        a: &mut Asm,
        img: &mut Image,
        target: Target,
        library: Option<&LibraryHooks>,
        cov: Option<CovHook>,
    ) -> Runtime {
        let hook = library.map(|l| l.exit);
        let os = match target {
            Target::WindowsX64 => {
                let mut k = Kernel32::import(img);
                k.exit_hook = hook;
                Os::Windows(k)
            }
            Target::LinuxX64 => {
                let mut l = Linux::new(img);
                l.exit_hook = hook;
                Os::Linux(l)
            }
        };

        let stdout = img.bss(8, 8);
        let stderr = img.bss(8, 8);
        let call_line = img.bss(8, 8);
        let out_len = img.bss(8, 8);
        let out_buf = img.bss(OUT_BUFFER as u32, 16);
        let path_buf = img.bss(PATH_BUFFER as u32, 16);
        let scratch = img.bss(SCRATCH as u32, 16);
        let exit_status = img.bss(8, 8);
        let float_limbs = img.bss(FLOAT_LIMBS as u32 * 4, 16);
        let float_digits = img.bss(FLOAT_DIGITS as u32, 16);
        let float_text = img.bss(FLOAT_TEXT as u32, 16);

        let rt = Runtime {
            out: a.new_label(),
            out_byte: a.new_label(),
            out_i64: a.new_label(),
            out_text: a.new_label(),
            text_size: a.new_label(),
            fail: a.new_label(),
            fail_bounds: a.new_label(),
            read_file: a.new_label(),
            text_starts: a.new_label(),
            text_find: a.new_label(),
            text_find_last: a.new_label(),
            parse_integer: a.new_label(),
            flush: a.new_label(),
            write: a.new_label(),
            fmt_i64: a.new_label(),
            fmt_f64: a.new_label(),
            fmt_fixed: a.new_label(),
            out_f64: a.new_label(),
            float_text,
            fmt_hex: a.new_label(),
            call_line,
            stdout,
            stderr,
            exit_status,
            os,
            cov,
        };

        // write(rcx = handle, rdx = pointer, r8 = length).
        a.bind(rt.write);
        rt.os.emit_write(a, stdout, rt.cov.map(|h| h.dump));

        // flush(): write the buffered standard output.
        let done = a.new_label();
        a.bind(rt.flush);
        a.sub_rsp_imm32(0x28);
        a.load(W64, R8, Mem::Symbol(out_len, 0));
        a.test_rr(W64, R8, R8);
        a.jcc(Cond::E, done);
        a.load(W64, Rcx, Mem::Symbol(stdout, 0));
        a.lea(Rdx, Mem::Symbol(out_buf, 0));
        a.call(rt.write);
        a.store_imm(W64, Mem::Symbol(out_len, 0), 0);
        a.bind(done);
        a.add_rsp_imm32(0x28);
        a.ret();

        // out(rcx = pointer, rdx = length): copy into the buffer in pieces,
        // flushing whenever it is full.
        let (top, has_space, take_space, done) =
            (a.new_label(), a.new_label(), a.new_label(), a.new_label());
        a.bind(rt.out);
        a.push(Rsi);
        a.push(Rdi);
        a.push(Rbx);
        a.sub_rsp_imm32(0x20);
        a.mov_rr(W64, Rsi, Rcx);
        a.mov_rr(W64, Rbx, Rdx);
        a.bind(top);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::E, done);
        a.load(W64, Rax, Mem::Symbol(out_len, 0));
        a.cmp_ri(W64, Rax, OUT_BUFFER);
        a.jcc(Cond::B, has_space);
        a.call(rt.flush);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.bind(has_space);
        a.mov_ri(W64, Rcx, OUT_BUFFER);
        a.alu_rr(Alu::Sub, W64, Rcx, Rax); // free space
        a.cmp_rr(W64, Rcx, Rbx);
        a.jcc(Cond::Be, take_space);
        a.mov_rr(W64, Rcx, Rbx); // everything that is left fits
        a.bind(take_space);
        a.lea(Rdi, Mem::Symbol(out_buf, 0));
        a.alu_rr(Alu::Add, W64, Rdi, Rax);
        a.alu_rr(Alu::Add, W64, Rax, Rcx);
        a.store(W64, Mem::Symbol(out_len, 0), Rax);
        a.alu_rr(Alu::Sub, W64, Rbx, Rcx);
        a.rep_movsb();
        a.jmp(top);
        a.bind(done);
        a.add_rsp_imm32(0x20);
        a.pop(Rbx);
        a.pop(Rdi);
        a.pop(Rsi);
        a.ret();

        // out_byte(rcx = byte).
        let has_space = a.new_label();
        a.bind(rt.out_byte);
        a.sub_rsp_imm32(0x28);
        a.load(W64, Rax, Mem::Symbol(out_len, 0));
        a.cmp_ri(W64, Rax, OUT_BUFFER);
        a.jcc(Cond::B, has_space);
        a.store(W64, Mem::Base(Rsp, 0x20), Rcx);
        a.call(rt.flush);
        a.load(W64, Rcx, Mem::Base(Rsp, 0x20));
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.bind(has_space);
        a.lea(Rdx, Mem::Symbol(out_buf, 0));
        a.alu_rr(Alu::Add, W64, Rdx, Rax);
        a.store8(Mem::Base(Rdx, 0), Rcx);
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.store(W64, Mem::Symbol(out_len, 0), Rax);
        a.add_rsp_imm32(0x28);
        a.ret();

        // fmt_i64(rcx = value, rdx = end of buffer) -> rax = first digit.
        // A leaf. Digits come from a non-positive copy of the value, so
        // i64::MIN needs no special case (remainders are -9..=0).
        let (not_positive, digit, unsigned) = (a.new_label(), a.new_label(), a.new_label());
        a.bind(rt.fmt_i64);
        a.mov_rr(W64, R8, Rdx);
        a.mov_rr(W64, R9, Rcx);
        a.mov_rr(W64, Rax, Rcx);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Le, not_positive);
        a.neg(W64, Rax);
        a.bind(not_positive);
        a.mov_ri(W32, R10, 10);
        a.bind(digit);
        a.cqo();
        a.idiv(W64, R10);
        a.mov_ri(W32, R11, b'0' as i32);
        a.alu_rr(Alu::Sub, W64, R11, Rdx);
        a.alu_ri(Alu::Sub, W64, R8, 1);
        a.store8(Mem::Base(R8, 0), R11);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, digit);
        a.test_rr(W64, R9, R9);
        a.jcc(Cond::Ns, unsigned);
        a.alu_ri(Alu::Sub, W64, R8, 1);
        a.mov_ri(W32, R11, b'-' as i32);
        a.store8(Mem::Base(R8, 0), R11);
        a.bind(unsigned);
        a.mov_rr(W64, Rax, R8);
        a.ret();

        // fmt_hex(rcx = value, rdx = end of buffer, r8 = minimum digits)
        // -> rax = first digit. A leaf.
        let (digit, decimal) = (a.new_label(), a.new_label());
        a.bind(rt.fmt_hex);
        a.mov_rr(W64, R9, Rdx);
        a.alu_rr(Alu::Xor, W32, R10, R10);
        a.bind(digit);
        a.mov_rr(W64, R11, Rcx);
        a.alu_ri(Alu::And, W32, R11, 15);
        a.cmp_ri(W64, R11, 10);
        a.jcc(Cond::B, decimal);
        a.alu_ri(Alu::Add, W64, R11, (b'a' - b'0' - 10) as i32);
        a.bind(decimal);
        a.alu_ri(Alu::Add, W64, R11, b'0' as i32);
        a.alu_ri(Alu::Sub, W64, R9, 1);
        a.store8(Mem::Base(R9, 0), R11);
        a.alu_ri(Alu::Add, W64, R10, 1);
        a.shift_ri(Shift::Shr, W64, Rcx, 4);
        a.test_rr(W64, Rcx, Rcx);
        a.jcc(Cond::Ne, digit);
        a.cmp_rr(W64, R10, R8);
        a.jcc(Cond::B, digit);
        a.mov_rr(W64, Rax, R9);
        a.ret();

        // out_i64(rcx = value). Buffer [rsp+0x20, rsp+0x40).
        a.bind(rt.out_i64);
        a.sub_rsp_imm32(0x48);
        a.lea(Rdx, Mem::Base(Rsp, 0x40));
        a.call(rt.fmt_i64);
        a.mov_rr(W64, Rcx, Rax);
        a.lea(Rdx, Mem::Base(Rsp, 0x40));
        a.alu_rr(Alu::Sub, W64, Rdx, Rax);
        a.call(rt.out);
        a.add_rsp_imm32(0x48);
        a.ret();

        emit_fmt_f64(a, rt.fmt_f64, float_limbs, float_digits);

        // fmt_fixed(rcx = stored whole number, rdx = destination, r8 = N,
        // r10 = p) -> rax = one past the last character (LN-108). A leaf,
        // as `fixed::show`: a sign, the whole part of the magnitude
        // (unsigned, so i64::MIN needs no special case), then a point and p
        // places, each the remainder times 10 divided by N (below 10^19,
        // so it fits 64 bits, and the quotient is one digit).
        let (positive, count, whole, fraction, done) = (
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
        );
        a.bind(rt.fmt_fixed);
        a.mov_rr(W64, R11, Rdx);
        a.mov_rr(W64, Rax, Rcx);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ns, positive);
        a.mov_ri(W32, Rcx, b'-' as i32);
        a.store8(Mem::Base(R11, 0), Rcx);
        a.alu_ri(Alu::Add, W64, R11, 1);
        a.neg(W64, Rax);
        a.bind(positive);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.div(W64, R8);
        a.push(Rdx);
        a.push(R8);
        // The whole part's digits: count them, then write them backwards.
        a.mov_ri(W32, Rcx, 10);
        a.mov_rr(W64, R9, Rax);
        a.alu_rr(Alu::Xor, W32, R8, R8);
        a.bind(count);
        a.alu_ri(Alu::Add, W64, R8, 1);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.div(W64, Rcx);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, count);
        a.alu_rr(Alu::Add, W64, R11, R8);
        a.mov_rr(W64, Rax, R9);
        a.mov_rr(W64, R8, R11);
        a.bind(whole);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.div(W64, Rcx);
        a.alu_ri(Alu::Add, W32, Rdx, b'0' as i32);
        a.alu_ri(Alu::Sub, W64, R8, 1);
        a.store8(Mem::Base(R8, 0), Rdx);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, whole);
        a.pop(R8);
        a.pop(R9);
        a.test_rr(W64, R10, R10);
        a.jcc(Cond::E, done);
        a.mov_ri(W32, Rdx, b'.' as i32);
        a.store8(Mem::Base(R11, 0), Rdx);
        a.alu_ri(Alu::Add, W64, R11, 1);
        a.bind(fraction);
        a.mov_rr(W64, Rax, R9);
        a.imul_wide(W64, Rcx);
        a.div(W64, R8);
        a.mov_rr(W64, R9, Rdx);
        a.alu_ri(Alu::Add, W32, Rax, b'0' as i32);
        a.store8(Mem::Base(R11, 0), Rax);
        a.alu_ri(Alu::Add, W64, R11, 1);
        a.alu_ri(Alu::Sub, W64, R10, 1);
        a.jcc(Cond::Ne, fraction);
        a.bind(done);
        a.mov_rr(W64, Rax, R11);
        a.ret();

        // out_f64(rcx = a float's bits).
        a.bind(rt.out_f64);
        a.sub_rsp_imm32(0x28);
        a.lea(Rdx, Mem::Symbol(float_text, 0));
        a.call(rt.fmt_f64);
        a.lea(Rcx, Mem::Symbol(float_text, 0));
        a.mov_rr(W64, Rdx, Rax);
        a.alu_rr(Alu::Sub, W64, Rdx, Rcx);
        a.call(rt.out);
        a.add_rsp_imm32(0x28);
        a.ret();

        // text_size(rcx = pointer, rdx = length) -> rax. A leaf that keeps rcx.
        let (top, done) = (a.new_label(), a.new_label());
        a.bind(rt.text_size);
        a.bind(top);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::E, done);
        a.mov_rr(W64, R8, Rcx);
        a.alu_rr(Alu::Add, W64, R8, Rdx);
        a.load_u8(Rax, Mem::Base(R8, -1));
        a.cmp_ri(W32, Rax, b' ' as i32);
        a.jcc(Cond::Ne, done);
        a.alu_ri(Alu::Sub, W64, Rdx, 1);
        a.jmp(top);
        a.bind(done);
        a.mov_rr(W64, Rax, Rdx);
        a.ret();

        // out_text(rcx = pointer, rdx = length): text's characters in use,
        // all of them (LN-195).
        a.bind(rt.out_text);
        a.jmp(rt.out);

        // fail_bounds(rcx = record, rdx = index, r8 = length, r9 = the
        // record for an empty array, r10 = the record for an index before
        // `first`), in the VM's order (`value::outside`).
        let (not_empty, not_negative) = (a.new_label(), a.new_label());
        a.bind(rt.fail_bounds);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::Ns, not_negative);
        a.mov_rr(W64, Rcx, R10);
        a.jmp(rt.fail);
        a.bind(not_negative);
        a.test_rr(W64, R8, R8);
        a.jcc(Cond::Ne, not_empty);
        a.mov_rr(W64, Rcx, R9);
        a.jmp(rt.fail);
        a.bind(not_empty);
        a.alu_ri(Alu::Sub, W64, R8, 1);
        a.jmp(rt.fail);

        // fail(rcx = record, rdx, r8, r9 = arguments). Frame: shadow space,
        // the arguments at [rsp+0x20..0x38), a number buffer [rsp+0x40, rsp+0x80).
        let (top, not_text, not_decimal, not_hex, write_number, end) = (
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
        );
        let (not_position, offset, signed) = (a.new_label(), a.new_label(), a.new_label());
        a.bind(rt.fail);
        if let Some(h) = rt.cov {
            a.store(W64, h.record, Rcx);
        }
        if let Some(l) = library {
            a.store(W64, Mem::Symbol(l.record, 0), Rcx);
        }
        a.push(Rbx);
        a.push(Rsi);
        a.sub_rsp_imm32(0x88);
        a.store(W64, Mem::Base(Rsp, 0x20), Rdx);
        a.store(W64, Mem::Base(Rsp, 0x28), R8);
        a.store(W64, Mem::Base(Rsp, 0x30), R9);
        a.mov_rr(W64, Rbx, Rcx);
        a.call(rt.flush);
        a.bind(top);
        a.load_u8(Rax, Mem::Base(Rbx, 0));
        a.alu_ri(Alu::Add, W64, Rbx, 1);
        a.cmp_ri(W32, Rax, TAG_TEXT as i32);
        a.jcc(Cond::Ne, not_text);
        a.load(W32, R8, Mem::Base(Rbx, 0));
        a.lea(Rdx, Mem::Base(Rbx, 4));
        a.alu_ri(Alu::Add, W64, Rbx, 4);
        a.alu_rr(Alu::Add, W64, Rbx, R8);
        a.load(W64, Rcx, Mem::Symbol(stderr, 0));
        a.call(rt.write);
        a.jmp(top);
        a.bind(not_text);
        a.cmp_ri(W32, Rax, TAG_END as i32);
        a.jcc(Cond::E, end);
        // The argument's address: rsi = rsp + 0x20 + 8 * k.
        a.load_u8(Rcx, Mem::Base(Rbx, 0));
        a.alu_ri(Alu::Add, W64, Rbx, 1);
        a.shift_ri(Shift::Shl, W64, Rcx, 3);
        a.lea(Rsi, Mem::Base(Rsp, 0x20));
        a.alu_rr(Alu::Add, W64, Rsi, Rcx);
        a.cmp_ri(W32, Rax, TAG_DECIMAL as i32);
        a.jcc(Cond::Ne, not_decimal);
        a.load(W64, Rcx, Mem::Base(Rsi, 0));
        a.lea(Rdx, Mem::Base(Rsp, 0x80));
        a.call(rt.fmt_i64);
        a.jmp(write_number);
        a.bind(not_decimal);
        a.cmp_ri(W32, Rax, TAG_HEX as i32);
        a.jcc(Cond::Ne, not_hex);
        a.load(W64, Rcx, Mem::Base(Rsi, 0));
        a.lea(Rdx, Mem::Base(Rsp, 0x80));
        a.mov_ri(W32, R8, 1);
        a.call(rt.fmt_hex);
        a.bind(write_number);
        a.mov_rr(W64, Rdx, Rax);
        a.lea(R8, Mem::Base(Rsp, 0x80));
        a.alu_rr(Alu::Sub, W64, R8, Rax);
        a.load(W64, Rcx, Mem::Symbol(stderr, 0));
        a.call(rt.write);
        a.jmp(top);
        a.bind(not_hex);
        a.cmp_ri(W32, Rax, TAG_POSITION as i32);
        a.jcc(Cond::Ne, not_position);
        // A position from `first` (LN-1482): `first`, then ` + n` or
        // ` - n`, built in the number buffer: the words at its start, the
        // digits (fmt_i64's) at its end, written in two pieces.
        for (k, ch) in b"first".iter().enumerate() {
            a.mov_ri(W32, R11, *ch as i32);
            a.store8(Mem::Base(Rsp, 0x40 + k as i32), R11);
        }
        a.load(W64, Rcx, Mem::Base(Rsi, 0));
        a.test_rr(W64, Rcx, Rcx);
        a.jcc(Cond::Ne, offset);
        a.lea(Rdx, Mem::Base(Rsp, 0x40));
        a.mov_ri(W32, R8, 5);
        a.load(W64, Rcx, Mem::Symbol(stderr, 0));
        a.call(rt.write);
        a.jmp(top);
        a.bind(offset);
        a.mov_ri(W32, R11, b'+' as i32);
        a.jcc(Cond::Ns, signed);
        a.mov_ri(W32, R11, b'-' as i32);
        a.neg(W64, Rcx);
        a.bind(signed);
        a.store8(Mem::Base(Rsp, 0x46), R11);
        a.mov_ri(W32, R11, b' ' as i32);
        a.store8(Mem::Base(Rsp, 0x45), R11);
        a.store8(Mem::Base(Rsp, 0x47), R11);
        a.lea(Rdx, Mem::Base(Rsp, 0x80));
        a.call(rt.fmt_i64);
        a.store(W64, Mem::Base(Rsp, 0x38), Rax);
        a.lea(Rdx, Mem::Base(Rsp, 0x40));
        a.mov_ri(W32, R8, 8);
        a.load(W64, Rcx, Mem::Symbol(stderr, 0));
        a.call(rt.write);
        a.load(W64, Rax, Mem::Base(Rsp, 0x38));
        a.jmp(write_number);
        a.bind(not_position);
        // Dynamic text: pointer in argument k, length in argument k + 1.
        a.load(W64, Rdx, Mem::Base(Rsi, 0));
        a.load(W64, R8, Mem::Base(Rsi, 8));
        a.load(W64, Rcx, Mem::Symbol(stderr, 0));
        a.call(rt.write);
        a.jmp(top);
        a.bind(end);
        if let Some(h) = rt.cov {
            a.call(h.dump);
        }
        a.mov_ri(W32, Rcx, i32::from(crate::diag::exit::CHECK_FAILED));
        rt.os.emit_exit(a);

        // read_file(rcx = path, rdx = path length, r8 = destination,
        // r9 = capacity).
        a.bind(rt.read_file);
        match &rt.os {
            Os::Windows(k) => k.emit_read_file(a, path_buf, scratch),
            Os::Linux(l) => l.emit_read_file(a, path_buf, scratch),
        }

        // The text helpers (10.6). A pattern arrives without trailing
        // spaces, and so does the text of `find_last`. The text of
        // `starts_with` and `find` arrives whole (a view to the end of a
        // long text is read only as far as the match), so a match counts
        // only if its last character is data, before the padding (R21).

        // text_starts(rcx = text, rdx = length, r8 = prefix, r9 = length).
        let (done, no, yes) = (a.new_label(), a.new_label(), a.new_label());
        a.bind(rt.text_starts);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.cmp_rr(W64, R9, Rdx);
        a.jcc(Cond::A, done);
        a.mov_rr(W64, Rsi, R8);
        a.mov_rr(W64, Rdi, Rcx);
        a.mov_rr(W64, R10, Rcx);
        a.mov_rr(W64, Rcx, R9);
        a.cmp_rr(W32, Rax, Rax);
        a.repe_cmpsb();
        a.jcc(Cond::Ne, done);
        a.jmp(yes);
        a.bind(no);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.ret();
        a.bind(yes);
        a.mov_ri(W32, Rax, 1);
        a.bind(done);
        a.ret();

        // text_find(rcx = text, rdx = length, r8 = pattern, r9 = length):
        // try each position in turn; the first match is the answer. Every
        // character in use is data, trailing spaces too (LN-195).
        let (top, found, not_found) = (a.new_label(), a.new_label(), a.new_label());
        let matched = a.new_label();
        a.bind(rt.text_find);
        a.mov_rr(W64, Rbx, Rcx);
        a.mov_rr(W64, R10, Rdx);
        a.alu_rr(Alu::Sub, W64, R10, R9); // the last position to try
        a.jcc(Cond::B, not_found);
        a.alu_rr(Alu::Xor, W32, R11, R11);
        a.bind(top);
        a.cmp_rr(W64, R11, R10);
        a.jcc(Cond::A, not_found);
        a.mov_rr(W64, Rsi, Rbx);
        a.alu_rr(Alu::Add, W64, Rsi, R11);
        a.mov_rr(W64, Rdi, R8);
        a.mov_rr(W64, Rcx, R9);
        a.cmp_rr(W32, Rax, Rax);
        a.repe_cmpsb();
        a.jcc(Cond::E, matched);
        a.alu_ri(Alu::Add, W64, R11, 1);
        a.jmp(top);
        a.bind(matched);
        a.bind(found);
        a.mov_rr(W64, Rax, R11);
        a.ret();
        a.bind(not_found);
        a.mov_ri(W64, Rax, -1);
        a.ret();

        // text_find_last(rcx = text, rdx = length, r8 = pattern, r9 =
        // length): try each position in turn, from the last one back.
        let (top, found, not_found) = (a.new_label(), a.new_label(), a.new_label());
        a.bind(rt.text_find_last);
        a.mov_rr(W64, R11, Rdx);
        a.alu_rr(Alu::Sub, W64, R11, R9); // the last position to try
        a.jcc(Cond::B, not_found);
        a.bind(top);
        a.mov_rr(W64, Rsi, Rcx);
        a.alu_rr(Alu::Add, W64, Rsi, R11);
        a.mov_rr(W64, Rdi, R8);
        a.mov_rr(W64, R10, Rcx);
        a.mov_rr(W64, Rcx, R9);
        a.cmp_rr(W32, Rax, Rax);
        a.repe_cmpsb();
        a.mov_rr(W64, Rcx, R10);
        a.jcc(Cond::E, found);
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::E, not_found);
        a.alu_ri(Alu::Sub, W64, R11, 1);
        a.jmp(top);
        a.bind(found);
        a.mov_rr(W64, Rax, R11);
        a.ret();
        a.bind(not_found);
        a.mov_ri(W64, Rax, -1);
        a.ret();

        // parse_integer(rcx = text, rdx = length): r8 = 1 if negative,
        // r9 = position, r10 = the first digit's position. A leading `-`
        // or `+` is a sign. The value is built negative, so the most
        // negative number fits; past 64 bits it is null.
        let (plus, digits, top, end, negative, none) = (
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
        );
        a.bind(rt.parse_integer);
        a.alu_rr(Alu::Xor, W32, R8, R8);
        a.alu_rr(Alu::Xor, W32, R9, R9);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::E, none);
        a.load_u8(Rax, Mem::Base(Rcx, 0));
        a.cmp_ri(W32, Rax, b'-' as i32);
        a.jcc(Cond::Ne, plus);
        a.mov_ri(W32, R8, 1);
        a.mov_ri(W32, R9, 1);
        a.jmp(digits);
        a.bind(plus);
        a.cmp_ri(W32, Rax, b'+' as i32);
        a.jcc(Cond::Ne, digits);
        a.mov_ri(W32, R9, 1);
        a.bind(digits);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.mov_rr(W64, R10, R9);
        a.bind(top);
        a.cmp_rr(W64, R9, Rdx);
        a.jcc(Cond::Ae, end);
        a.mov_rr(W64, R11, Rcx);
        a.alu_rr(Alu::Add, W64, R11, R9);
        a.load_u8(R11, Mem::Base(R11, 0));
        a.alu_ri(Alu::Sub, W32, R11, b'0' as i32);
        a.cmp_ri(W32, R11, 9);
        a.jcc(Cond::A, end);
        a.imul_rri(W64, Rax, Rax, 10);
        a.jcc(Cond::O, none);
        a.alu_rr(Alu::Sub, W64, Rax, R11);
        a.jcc(Cond::O, none);
        a.alu_ri(Alu::Add, W64, R9, 1);
        a.jmp(top);
        a.bind(end);
        a.cmp_rr(W64, R9, R10);
        a.jcc(Cond::E, none);
        a.test_rr(W64, R8, R8);
        a.jcc(Cond::Ne, negative);
        // Positive: 2^63 itself doesn't fit (`neg` overflows).
        a.neg(W64, Rax);
        a.jcc(Cond::O, none);
        a.bind(negative);
        a.mov_ri(W32, Rdx, 1);
        a.ret();
        a.bind(none);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.ret();

        rt
    }

    /// `dump()` for `lane taste --native` (`codegen/cover.rs`): write the
    /// `size` bytes at `block` to the file named by the NUL-terminated
    /// path at `path`, replacing it. Nothing is reported if it can't be
    /// written: `lane taste` finds no counts and says so.
    pub fn emit_cov_dump(&self, a: &mut Asm, label: Label, path: Symbol, block: Symbol, size: u32) {
        a.bind(label);
        match &self.os {
            Os::Windows(k) => k.emit_cov_dump(a, path, block, size),
            Os::Linux(l) => l.emit_cov_dump(a, path, block, size),
        }
    }

    /// Name every routine's entry for the listing (`listing.rs`).
    pub fn name_labels(&self, a: &mut Asm) {
        for (label, name) in [
            (self.write, "write"),
            (self.flush, "flush"),
            (self.out, "out"),
            (self.out_byte, "out_byte"),
            (self.fmt_i64, "fmt_i64"),
            (self.fmt_f64, "fmt_f64"),
            (self.fmt_fixed, "fmt_fixed"),
            (self.out_f64, "out_f64"),
            (self.out_i64, "out_i64"),
            (self.fmt_hex, "fmt_hex"),
            (self.out_text, "out_text"),
            (self.text_size, "text_size"),
            (self.fail, "fail"),
            (self.fail_bounds, "fail_bounds"),
            (self.read_file, "read_file"),
            (self.text_starts, "text_starts"),
            (self.text_find, "text_find"),
            (self.text_find_last, "text_find_last"),
            (self.parse_integer, "parse_integer"),
        ] {
            a.name_label(label, name);
        }
    }

    /// A library's part of the entry point (R54): look up the standard
    /// handles. Called with rsp 16-byte aligned and 32 bytes of shadow
    /// space above it, as any runtime routine is.
    pub fn emit_library_handles(&self, a: &mut Asm) {
        match &self.os {
            Os::Windows(k) => k.emit_handles(a, self.stdout, self.stderr),
            Os::Linux(_) => {
                a.store_imm(W64, Mem::Symbol(self.stdout, 0), 1);
                a.store_imm(W64, Mem::Symbol(self.stderr, 0), 2);
            }
        }
    }

    /// The process entry point: set up the standard handles (and, on
    /// Linux, the program's own stack of `stack_bytes`), initialize the
    /// module-level values, run the entry procedure, flush, and exit with
    /// the exit status (0 unless the program set it). Returns the label to
    /// use as the image's entry point.
    pub fn emit_start(
        &self,
        a: &mut Asm,
        img: &mut Image,
        init: Label,
        entry: Label,
        exit_codes: Option<&[u8]>,
        stack_bytes: u64,
    ) -> Label {
        let start = a.new_label();
        a.bind(start);
        match &self.os {
            Os::Windows(k) => k.emit_start(a, self.stdout, self.stderr),
            Os::Linux(l) => l.emit_start(a, img, stack_bytes, self.stdout, self.stderr),
        }
        a.call(init);
        // The entry procedure has no caller: "called from line 0", as in
        // `lane run`.
        a.store_imm(W64, Mem::Symbol(self.call_line, 0), 0);
        a.call(entry);
        // A main procedure that gives a result gives a member of its status choice
        // in rax, its position; the exit code is that member's entry in a
        // table of the encoding's codes (R37, R122, `start.rs`).
        if let Some(codes) = exit_codes {
            let table = img.data(codes, 1);
            a.lea(Rdx, Mem::Symbol(table, 0));
            a.alu_rr(Alu::Add, W64, Rdx, Rax);
            a.load_u8(Rax, Mem::Base(Rdx, 0));
            a.store(W64, Mem::Symbol(self.exit_status, 0), Rax);
        }
        if let Some(h) = self.cov {
            a.call(h.dump);
        }
        a.call(self.flush);
        a.load(W64, Rcx, Mem::Symbol(self.exit_status, 0));
        self.os.emit_exit(a);
        start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_split_text_and_arguments() {
        let text = format!("index {} of {}\n", placeholder('d', 0), placeholder('t', 1));
        let r = encode_record(&text);
        let mut want = vec![TAG_TEXT, 6, 0, 0, 0];
        want.extend_from_slice(b"index ");
        want.extend_from_slice(&[TAG_DECIMAL, 0, TAG_TEXT, 4, 0, 0, 0]);
        want.extend_from_slice(b" of ");
        want.extend_from_slice(&[TAG_DYNAMIC_TEXT, 1, TAG_TEXT, 1, 0, 0, 0, b'\n', TAG_END]);
        assert_eq!(r, want);
    }
}
