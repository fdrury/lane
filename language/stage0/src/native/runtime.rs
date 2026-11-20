//! The run-time support routines linked into every native Lane program.
//!
//! They are written with the encoder, like the generated code, and follow
//! the Windows x64 calling convention (arguments in rcx, rdx, r8, r9; 32
//! bytes of shadow space; rsp 16-byte aligned at each `call`). Unlike that
//! convention, they may change any register except rsp and rbp: generated
//! code keeps nothing in registers across a call.
//!
//! Standard output goes through a 64 KiB buffer, flushed at exit and
//! before an error message. Errors are written to standard error from a
//! failure record (see [`encode_record`]), then the process exits with 1.

use super::pe::Image;
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Shift, Symbol, Width};

use Reg::*;
use Width::*;

/// Size of the standard output buffer.
const OUT_BUFFER: i32 = 0x1_0000;
/// Size of the buffer that holds the executable's path plus a file name.
const PATH_BUFFER: i32 = 1024;
/// Chunk size for checking the part of a file that does not fit.
const SCRATCH: i32 = 4096;

/// Stack used by the deepest runtime routine itself (its frames and saved
/// registers, not counting Windows).
pub const STACK_BYTES: u64 = 0x200;

/// Tags in a failure record.
const TAG_TEXT: u8 = 0;
const TAG_DECIMAL: u8 = 1;
const TAG_HEX: u8 = 2;
const TAG_DYNAMIC_TEXT: u8 = 3;
const TAG_END: u8 = 0xFF;

/// Encode a rendered diagnostic as a failure record. The text may hold
/// placeholders `\u{1}d0\u{1}` (argument 0 in decimal), `\u{1}x1\u{1}`
/// (argument 1 in hex) and `\u{1}t0\u{1}` (text: pointer in argument 0,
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
                _ => TAG_DYNAMIC_TEXT,
            });
            out.push(k.parse::<u8>().expect("placeholder argument number"));
        }
    }
    out.push(TAG_END);
    out
}

/// A placeholder for [`encode_record`]: `kind` is `d`, `x` or `t`.
/// Jump to `yes` if the text at `text` (of length `len`) has a character
/// other than a space at position `pos` or after it, else to `no`: is
/// `pos` data, before the trailing spaces (R21)? Reads only from `pos`
/// on, so a check near the start of a long text is quick. Uses rax and
/// `pos`.
fn jump_if_data(a: &mut Asm, text: Reg, len: Reg, pos: Reg, yes: Label, no: Label) {
    let top = a.new_label();
    a.bind(top);
    a.cmp_rr(W64, pos, len);
    a.jcc(Cond::Ae, no);
    a.mov_rr(W64, Rax, text);
    a.alu_rr(Alu::Add, W64, Rax, pos);
    a.load_u8(Rax, Mem::Base(Rax, 0));
    a.cmp_ri(W32, Rax, b' ' as i32);
    a.jcc(Cond::Ne, yes);
    a.alu_ri(Alu::Add, W64, pos, 1);
    a.jmp(top);
}

pub fn placeholder(kind: char, arg: u8) -> String {
    format!("\u{1}{kind}{arg}\u{1}")
}

/// Labels of the runtime routines, for generated code to call.
pub struct Runtime {
    /// `out(rcx = pointer, rdx = length)`: append bytes to standard output.
    pub out: Label,
    /// `out_byte(rcx = byte)`.
    pub out_byte: Label,
    /// `out_i64(rcx = value)`: decimal.
    pub out_i64: Label,
    /// `out_hex(rcx = value, rdx = minimum digits)`: `0x` and hex digits.
    pub out_hex: Label,
    /// `out_text(rcx = pointer, rdx = length)`: text without its trailing
    /// spaces (padding is not data, R21).
    pub out_text: Label,
    /// `text_size(rcx = pointer, rdx = length) -> rax`: length up to the
    /// last non-space.
    pub text_size: Label,
    /// `fail(rcx = record, rdx, r8, r9 = arguments)`: never returns.
    pub fail: Label,
    /// `fail_bounds(rcx = record, rdx = index, r8 = length)`: reports
    /// `0..length-1` (0 for an empty array) and never returns.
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
    /// 1 (a number), 0 (no digits), or 2 (too large for 64 bits)`: an
    /// optional sign (`-` or `+`) and the digits that follow it.
    pub parse_integer: Label,
    flush: Label,
    write: Label,
    fmt_i64: Label,
    fmt_hex: Label,
    /// The line of the call being made, for "called from line N" in
    /// contract failures. Written before calling a function with contracts.
    pub call_line: Symbol,
    stdout: Symbol,
    stderr: Symbol,
    get_std_handle: Symbol,
    exit_process: Symbol,
}

impl Runtime {
    /// Emit every runtime routine into `a`, and their data into `img`.
    pub fn emit(a: &mut Asm, img: &mut Image) -> Runtime {
        let k32 = "kernel32.dll";
        let get_std_handle = img.import(k32, "GetStdHandle");
        let write_file = img.import(k32, "WriteFile");
        let read_file = img.import(k32, "ReadFile");
        let create_file = img.import(k32, "CreateFileA");
        let get_file_size = img.import(k32, "GetFileSize");
        let close_handle = img.import(k32, "CloseHandle");
        let module_name = img.import(k32, "GetModuleFileNameA");
        let last_error = img.import(k32, "GetLastError");
        let exit_process = img.import(k32, "ExitProcess");

        let stdout = img.bss(8, 8);
        let stderr = img.bss(8, 8);
        let call_line = img.bss(8, 8);
        let out_len = img.bss(8, 8);
        let out_buf = img.bss(OUT_BUFFER as u32, 16);
        let path_buf = img.bss(PATH_BUFFER as u32, 16);
        let scratch = img.bss(SCRATCH as u32, 16);

        let rt = Runtime {
            out: a.new_label(),
            out_byte: a.new_label(),
            out_i64: a.new_label(),
            out_hex: a.new_label(),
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
            fmt_hex: a.new_label(),
            call_line,
            stdout,
            stderr,
            get_std_handle,
            exit_process,
        };

        // write(rcx = handle, rdx = pointer, r8 = length). Errors are
        // ignored, as `lane run` ignores them.
        a.bind(rt.write);
        a.sub_rsp_imm32(0x38);
        a.lea(R9, Mem::Base(Rsp, 0x28)); // lpNumberOfBytesWritten
        a.store_imm(W64, Mem::Base(Rsp, 0x20), 0); // lpOverlapped
        a.call_mem(Mem::Symbol(write_file, 0));
        a.add_rsp_imm32(0x38);
        a.ret();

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

        // out_hex(rcx = value, rdx = minimum digits). Buffer
        // [rsp+0x20, rsp+0x50): up to 16 digits after "0x".
        a.bind(rt.out_hex);
        a.sub_rsp_imm32(0x58);
        a.mov_rr(W64, R8, Rdx);
        a.lea(Rdx, Mem::Base(Rsp, 0x50));
        a.call(rt.fmt_hex);
        a.alu_ri(Alu::Sub, W64, Rax, 2);
        a.mov_ri(W32, R11, b'0' as i32);
        a.store8(Mem::Base(Rax, 0), R11);
        a.mov_ri(W32, R11, b'x' as i32);
        a.store8(Mem::Base(Rax, 1), R11);
        a.mov_rr(W64, Rcx, Rax);
        a.lea(Rdx, Mem::Base(Rsp, 0x50));
        a.alu_rr(Alu::Sub, W64, Rdx, Rax);
        a.call(rt.out);
        a.add_rsp_imm32(0x58);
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

        // out_text(rcx = pointer, rdx = length): trim, then continue in out.
        a.bind(rt.out_text);
        a.call(rt.text_size);
        a.mov_rr(W64, Rdx, Rax);
        a.jmp(rt.out);

        // fail_bounds(rcx = record, rdx = index, r8 = length).
        let empty = a.new_label();
        a.bind(rt.fail_bounds);
        a.test_rr(W64, R8, R8);
        a.jcc(Cond::E, empty);
        a.alu_ri(Alu::Sub, W64, R8, 1);
        a.bind(empty);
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
        a.bind(rt.fail);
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
        // Dynamic text: pointer in argument k, length in argument k + 1.
        a.load(W64, Rdx, Mem::Base(Rsi, 0));
        a.load(W64, R8, Mem::Base(Rsi, 8));
        a.load(W64, Rcx, Mem::Symbol(stderr, 0));
        a.call(rt.write);
        a.jmp(top);
        a.bind(end);
        a.mov_ri(W32, Rcx, 1);
        a.call_mem(Mem::Symbol(exit_process, 0));
        a.int3();

        // read_file(rcx = path, rdx = path length, r8 = destination,
        // r9 = capacity). Seven saved registers, then a 0x40 frame:
        // shadow space, three stack arguments for CreateFileA at
        // [rsp+0x20..0x38), and the bytes-read count at [rsp+0x38].
        let l = |a: &mut Asm| a.new_label();
        let (absolute, relative, separator, found, cannot_open, exit) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        let (read_more, read_done, read_short, scan, scan_done, rest) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        let (chunk_fits, rest_scan, rest_next, good, close, take_capacity) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        a.bind(rt.read_file);
        for r in [Rbx, Rsi, Rdi, R12, R13, R14, R15] {
            a.push(r);
        }
        a.sub_rsp_imm32(0x40);
        a.mov_rr(W64, Rsi, Rcx); // path
        a.mov_rr(W64, R14, Rdx); // path length
        a.mov_rr(W64, R12, R8); // destination
        a.mov_rr(W64, R13, R9); // capacity
                                // An absolute path (`C:...`, `\...`, `/...`) is used as it is.
        a.alu_rr(Alu::Xor, W32, Rbx, Rbx);
        a.cmp_ri(W64, R14, 2);
        a.jcc(Cond::B, relative);
        a.load_u8(Rax, Mem::Base(Rsi, 1));
        a.cmp_ri(W32, Rax, b':' as i32);
        a.jcc(Cond::E, absolute);
        a.bind(relative);
        a.test_rr(W64, R14, R14);
        a.jcc(Cond::E, separator);
        a.load_u8(Rax, Mem::Base(Rsi, 0));
        a.cmp_ri(W32, Rax, b'\\' as i32);
        a.jcc(Cond::E, absolute);
        a.cmp_ri(W32, Rax, b'/' as i32);
        a.jcc(Cond::E, absolute);
        // Otherwise it is relative to the executable's directory.
        a.bind(separator);
        a.alu_rr(Alu::Xor, W32, Rcx, Rcx);
        a.lea(Rdx, Mem::Symbol(path_buf, 0));
        a.mov_ri(W32, R8, PATH_BUFFER);
        a.call_mem(Mem::Symbol(module_name, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, cannot_open);
        a.cmp_ri(W32, Rax, PATH_BUFFER);
        a.jcc(Cond::Ae, cannot_open);
        a.mov_rr(W32, Rbx, Rax);
        let back = l(a);
        a.bind(back);
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::E, found);
        a.lea(Rax, Mem::Symbol(path_buf, 0));
        a.alu_rr(Alu::Add, W64, Rax, Rbx);
        a.load_u8(Rcx, Mem::Base(Rax, -1));
        a.cmp_ri(W32, Rcx, b'\\' as i32);
        a.jcc(Cond::E, found);
        a.cmp_ri(W32, Rcx, b'/' as i32);
        a.jcc(Cond::E, found);
        a.alu_ri(Alu::Sub, W64, Rbx, 1);
        a.jmp(back);
        a.bind(absolute);
        a.bind(found);
        // path_buf[rbx..] = path, then a NUL.
        a.mov_rr(W64, Rax, Rbx);
        a.alu_rr(Alu::Add, W64, Rax, R14);
        a.cmp_ri(W64, Rax, PATH_BUFFER - 1);
        a.jcc(Cond::A, cannot_open);
        a.lea(Rdi, Mem::Symbol(path_buf, 0));
        a.alu_rr(Alu::Add, W64, Rdi, Rbx);
        a.mov_rr(W64, Rcx, R14);
        a.rep_movsb();
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.store8(Mem::Base(Rdi, 0), Rax);
        // CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, NULL,
        // OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL).
        a.lea(Rcx, Mem::Symbol(path_buf, 0));
        a.mov_ri(W32, Rdx, 0x8000_0000_u32 as i32);
        a.mov_ri(W32, R8, 1);
        a.alu_rr(Alu::Xor, W32, R9, R9);
        a.store_imm(W64, Mem::Base(Rsp, 0x20), 3);
        a.store_imm(W64, Mem::Base(Rsp, 0x28), 0x80);
        a.store_imm(W64, Mem::Base(Rsp, 0x30), 0);
        a.call_mem(Mem::Symbol(create_file, 0));
        a.cmp_ri(W64, Rax, -1);
        a.jcc(Cond::E, cannot_open);
        a.mov_rr(W64, R15, Rax); // handle
        a.mov_rr(W64, Rcx, R15);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.call_mem(Mem::Symbol(get_file_size, 0));
        a.mov_rr(W32, Rbx, Rax); // file length
                                 // r14 = bytes to read into the destination: min(length, capacity).
        a.mov_rr(W64, R14, Rbx);
        a.cmp_rr(W64, R14, R13);
        a.jcc(Cond::Be, take_capacity);
        a.mov_rr(W64, R14, R13);
        a.bind(take_capacity);
        a.alu_rr(Alu::Xor, W32, Rsi, Rsi); // bytes read so far
        a.bind(read_more);
        a.cmp_rr(W64, Rsi, R14);
        a.jcc(Cond::Ae, read_done);
        a.mov_rr(W64, Rcx, R15);
        a.mov_rr(W64, Rdx, R12);
        a.alu_rr(Alu::Add, W64, Rdx, Rsi);
        a.mov_rr(W64, R8, R14);
        a.alu_rr(Alu::Sub, W64, R8, Rsi);
        a.lea(R9, Mem::Base(Rsp, 0x38));
        a.store_imm(W64, Mem::Base(Rsp, 0x38), 0);
        a.store_imm(W64, Mem::Base(Rsp, 0x20), 0);
        a.call_mem(Mem::Symbol(read_file, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, read_short);
        a.load(W64, Rax, Mem::Base(Rsp, 0x38));
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::E, read_short);
        a.alu_rr(Alu::Add, W64, Rsi, Rax);
        a.jmp(read_more);
        // The file ended early (or reading failed): use what was read.
        a.bind(read_short);
        a.mov_rr(W64, Rbx, Rsi);
        a.mov_rr(W64, R14, Rsi);
        a.bind(read_done);
        // rdi = position of the first byte >= 0x80.
        a.alu_rr(Alu::Xor, W32, Rdi, Rdi);
        a.bind(scan);
        a.cmp_rr(W64, Rdi, R14);
        a.jcc(Cond::Ae, scan_done);
        a.mov_rr(W64, Rax, R12);
        a.alu_rr(Alu::Add, W64, Rax, Rdi);
        a.load_u8(Rax, Mem::Base(Rax, 0));
        a.cmp_ri(W32, Rax, 0x80);
        a.jcc(Cond::Ae, close);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.jmp(scan);
        a.bind(scan_done);
        // The part beyond the capacity is read in chunks, only to check it.
        a.bind(rest);
        a.cmp_rr(W64, Rdi, Rbx);
        a.jcc(Cond::Ae, good);
        a.mov_rr(W64, R8, Rbx);
        a.alu_rr(Alu::Sub, W64, R8, Rdi);
        a.cmp_ri(W64, R8, SCRATCH);
        a.jcc(Cond::Be, chunk_fits);
        a.mov_ri(W32, R8, SCRATCH);
        a.bind(chunk_fits);
        a.mov_rr(W64, Rcx, R15);
        a.lea(Rdx, Mem::Symbol(scratch, 0));
        a.lea(R9, Mem::Base(Rsp, 0x38));
        a.store_imm(W64, Mem::Base(Rsp, 0x38), 0);
        a.store_imm(W64, Mem::Base(Rsp, 0x20), 0);
        a.call_mem(Mem::Symbol(read_file, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, good);
        a.load(W64, R13, Mem::Base(Rsp, 0x38));
        a.test_rr(W64, R13, R13);
        a.jcc(Cond::E, good);
        a.alu_rr(Alu::Xor, W32, Rsi, Rsi);
        a.bind(rest_scan);
        a.cmp_rr(W64, Rsi, R13);
        a.jcc(Cond::Ae, rest_next);
        a.lea(Rax, Mem::Symbol(scratch, 0));
        a.alu_rr(Alu::Add, W64, Rax, Rsi);
        a.load_u8(Rax, Mem::Base(Rax, 0));
        a.cmp_ri(W32, Rax, 0x80);
        a.jcc(Cond::Ae, close);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.jmp(rest_scan);
        a.bind(rest_next);
        a.jmp(rest);
        a.bind(good);
        a.mov_ri(W64, Rdi, -1);
        a.bind(close);
        a.mov_rr(W64, Rcx, R15);
        a.call_mem(Mem::Symbol(close_handle, 0));
        a.mov_rr(W64, Rax, Rbx);
        a.mov_rr(W64, Rdx, Rdi);
        a.jmp(exit);
        a.bind(cannot_open);
        a.call_mem(Mem::Symbol(last_error, 0));
        a.mov_rr(W32, Rdx, Rax);
        a.mov_ri(W64, Rax, -1);
        a.bind(exit);
        a.add_rsp_imm32(0x40);
        for r in [R15, R14, R13, R12, Rdi, Rsi, Rbx] {
            a.pop(r);
        }
        a.ret();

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
        a.test_rr(W64, R9, R9);
        a.jcc(Cond::E, yes);
        a.mov_rr(W64, R11, R9);
        a.alu_ri(Alu::Sub, W64, R11, 1);
        jump_if_data(a, R10, Rdx, R11, yes, no);
        a.bind(no);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.ret();
        a.bind(yes);
        a.mov_ri(W32, Rax, 1);
        a.bind(done);
        a.ret();

        // text_find(rcx = text, rdx = length, r8 = pattern, r9 = length):
        // try each position in turn; the first match is the answer if it
        // ends in data, and otherwise every later match ends in padding.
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
        a.test_rr(W64, R9, R9);
        a.jcc(Cond::E, found);
        a.mov_rr(W64, R10, R11);
        a.alu_rr(Alu::Add, W64, R10, R9);
        a.alu_ri(Alu::Sub, W64, R10, 1);
        jump_if_data(a, Rbx, Rdx, R10, found, not_found);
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
        // or `+` is a sign.
        let (plus, digits, top, end, positive, none, too_large) = (
            a.new_label(),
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
        a.jcc(Cond::O, too_large);
        a.alu_rr(Alu::Add, W64, Rax, R11);
        a.jcc(Cond::O, too_large);
        a.alu_ri(Alu::Add, W64, R9, 1);
        a.jmp(top);
        a.bind(end);
        a.cmp_rr(W64, R9, R10);
        a.jcc(Cond::E, none);
        a.test_rr(W64, R8, R8);
        a.jcc(Cond::E, positive);
        a.neg(W64, Rax);
        a.bind(positive);
        a.mov_ri(W32, Rdx, 1);
        a.ret();
        a.bind(none);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.ret();
        a.bind(too_large);
        a.mov_ri(W32, Rdx, 2);
        a.ret();

        rt
    }

    /// The process entry point: look up the console handles, initialize
    /// the module-level values, run the entry procedure, flush, and exit
    /// with 0. Returns the label to use as the image's entry point.
    pub fn emit_start(&self, a: &mut Asm, init: Label, entry: Label) -> Label {
        let start = a.new_label();
        a.bind(start);
        a.sub_rsp_imm32(0x28);
        a.mov_ri(W32, Rcx, -11); // STD_OUTPUT_HANDLE
        a.call_mem(Mem::Symbol(self.get_std_handle, 0));
        a.store(W64, Mem::Symbol(self.stdout, 0), Rax);
        a.mov_ri(W32, Rcx, -12); // STD_ERROR_HANDLE
        a.call_mem(Mem::Symbol(self.get_std_handle, 0));
        a.store(W64, Mem::Symbol(self.stderr, 0), Rax);
        a.call(init);
        // The entry procedure has no caller: "called from line 0", as in
        // `lane run`.
        a.store_imm(W64, Mem::Symbol(self.call_line, 0), 0);
        a.call(entry);
        a.call(self.flush);
        a.alu_rr(Alu::Xor, W32, Rcx, Rcx);
        a.call_mem(Mem::Symbol(self.exit_process, 0));
        a.int3();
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
