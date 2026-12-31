//! The Linux x86-64 part of the runtime: raw system calls, no libc.
//! `runtime.rs` holds everything that doesn't depend on the operating
//! system and calls these through its `Os`.
//!
//! The routines keep the runtime's internal convention (arguments in rcx,
//! rdx, r8, r9; every register but rsp and rbp may change), so generated
//! code is the same for every target. A system call takes its number in
//! rax and its arguments in rdi, rsi, rdx, r10, r8, r9; it returns a
//! negative `errno` on failure and changes rcx and r11.

use super::pe::Image;
use super::runtime::{PATH_BUFFER, SCRATCH};
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Symbol, Width};

use Reg::*;
use Width::*;

pub const SYS_READ: i32 = 0;
pub const SYS_WRITE: i32 = 1;
pub const SYS_CLOSE: i32 = 3;
pub const SYS_READLINK: i32 = 89;
pub const SYS_EXIT_GROUP: i32 = 231;
pub const SYS_OPENAT: i32 = 257;

/// `openat`'s "relative to the current directory".
pub const AT_FDCWD: i32 = -100;
/// `O_RDONLY | O_CLOEXEC`.
pub const O_READ: i32 = 0x80000;
const EINTR: i32 = 4;
const ENAMETOOLONG: i32 = 36;

/// Emit the `syscall` instruction.
pub fn syscall(a: &mut Asm) {
    a.bytes(&[0x0f, 0x05]);
}

/// What the Linux runtime keeps: the process's arguments, as the kernel
/// left them on the initial stack.
pub struct Linux {
    /// The argument count, including the program's name.
    pub argc: Symbol,
    /// The address of the argument pointers (`argv`).
    pub argv: Symbol,
    /// In a library (R54), where every exit goes instead (`windows.rs`).
    pub exit_hook: Option<Label>,
}

impl Linux {
    pub fn new(img: &mut Image) -> Linux {
        Linux {
            argc: img.bss(8, 8),
            argv: img.bss(8, 8),
            exit_hook: None,
        }
    }

    /// `write(rcx = file descriptor, rdx = pointer, r8 = length)`: write
    /// everything, resuming after partial writes and interruptions. If
    /// standard output can't be written (a closed pipe, when `SIGPIPE` is
    /// ignored, or a full disk), the program exits with status 1, as GNU
    /// tools do; other failures are ignored, as on Windows. With the
    /// default `SIGPIPE` action, writing to a closed pipe ends the program
    /// at once, as it ends `yes | head`.
    ///
    /// Like `WriteFile` under the Windows convention, it keeps rsi and rdi:
    /// `out` holds its source in rsi across a flush.
    pub fn emit_write(&self, a: &mut Asm, dump: Option<Label>) {
        let (top, done, failed) = (a.new_label(), a.new_label(), a.new_label());
        a.push(Rsi);
        a.push(Rdi);
        a.mov_rr(W64, Rdi, Rcx);
        a.mov_rr(W64, Rsi, Rdx);
        a.mov_rr(W64, Rdx, R8);
        a.bind(top);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::E, done);
        a.mov_ri(W32, Rax, SYS_WRITE);
        syscall(a);
        a.cmp_ri(W64, Rax, -EINTR);
        a.jcc(Cond::E, top);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, failed);
        a.alu_rr(Alu::Add, W64, Rsi, Rax);
        a.alu_rr(Alu::Sub, W64, Rdx, Rax);
        a.jmp(top);
        a.bind(failed);
        a.cmp_ri(W64, Rdi, 1);
        a.jcc(Cond::Ne, done);
        if let Some(dump) = dump {
            a.call(dump);
        }
        a.mov_ri(W32, Rcx, 1);
        self.emit_exit(a);
        a.bind(done);
        a.pop(Rdi);
        a.pop(Rsi);
        a.ret();
    }

    /// `dump()` for `lane taste --native` (`Runtime::emit_cov_dump`):
    /// `openat(AT_FDCWD, path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC,
    /// 0644)`, `write` until the block is written (or a write fails),
    /// and `close`.
    pub fn emit_cov_dump(&self, a: &mut Asm, path: Symbol, block: Symbol, size: u32) {
        let (top, close, done) = (a.new_label(), a.new_label(), a.new_label());
        a.push(Rbx);
        a.mov_ri(W32, Rdi, AT_FDCWD);
        a.lea(Rsi, Mem::Symbol(path, 0));
        a.mov_ri(W32, Rdx, 0x80241);
        a.mov_ri(W32, R10, 0o644);
        a.mov_ri(W32, Rax, SYS_OPENAT);
        syscall(a);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, done);
        a.mov_rr(W64, Rbx, Rax);
        a.lea(Rsi, Mem::Symbol(block, 0));
        a.mov_ri(W32, Rdx, size as i32);
        a.bind(top);
        a.test_rr(W64, Rdx, Rdx);
        a.jcc(Cond::E, close);
        a.mov_rr(W64, Rdi, Rbx);
        a.mov_ri(W32, Rax, SYS_WRITE);
        syscall(a);
        a.cmp_ri(W64, Rax, -EINTR);
        a.jcc(Cond::E, top);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Le, close);
        a.alu_rr(Alu::Add, W64, Rsi, Rax);
        a.alu_rr(Alu::Sub, W64, Rdx, Rax);
        a.jmp(top);
        a.bind(close);
        a.mov_rr(W64, Rdi, Rbx);
        a.mov_ri(W32, Rax, SYS_CLOSE);
        syscall(a);
        a.bind(done);
        a.pop(Rbx);
        a.ret();
    }

    /// Exit with the status in rcx; never returns.
    pub fn emit_exit(&self, a: &mut Asm) {
        if let Some(hook) = self.exit_hook {
            a.jmp(hook);
            return;
        }
        a.mov_rr(W32, Rdi, Rcx);
        a.mov_ri(W32, Rax, SYS_EXIT_GROUP);
        syscall(a);
        a.int3();
    }

    /// The start of the entry point. The kernel starts the program with
    /// rsp at the argument count, followed by the argument pointers; keep
    /// both, then move to the program's own stack (`stack_bytes` of zeroed
    /// data, so the depth computed from the call graph is always there),
    /// and set the standard output and error descriptors.
    pub fn emit_start(
        &self,
        a: &mut Asm,
        img: &mut Image,
        stack_bytes: u64,
        stdout: Symbol,
        stderr: Symbol,
    ) {
        let stack = img.bss(stack_bytes as u32, 16);
        a.load(W64, Rax, Mem::Base(Rsp, 0));
        a.store(W64, Mem::Symbol(self.argc, 0), Rax);
        a.lea(Rax, Mem::Base(Rsp, 8));
        a.store(W64, Mem::Symbol(self.argv, 0), Rax);
        a.lea(Rsp, Mem::Symbol(stack, stack_bytes as i32));
        // As if called: rsp stays 16-byte aligned at each `call`, with the
        // 32 bytes every routine may use above it.
        a.sub_rsp_imm32(0x20);
        a.store_imm(W64, Mem::Symbol(stdout, 0), 1);
        a.store_imm(W64, Mem::Symbol(stderr, 0), 2);
    }

    /// `read_file(rcx = path, rdx = path length, r8 = destination,
    /// r9 = capacity) -> rax = file length, rdx = position of the first
    /// non-ASCII byte (-1: none)`; or rax = -1 and rdx = the `errno` if the
    /// file can't be opened or read. Paths are relative to the
    /// executable's directory (from `/proc/self/exe`) unless absolute.
    /// Reads at most `capacity` bytes into the destination; the rest is
    /// read in chunks only to measure it and check it for ASCII.
    ///
    /// rbx = bytes read so far, r12 = destination, r13 = capacity,
    /// r14 = first non-ASCII position, r15 = the file descriptor.
    pub fn emit_read_file(&self, a: &mut Asm, path_buf: Symbol, scratch: Symbol) {
        let l = |a: &mut Asm| a.new_label();
        let (absolute, back, found, too_long, cannot_open, exit) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        let (fill, rest, scan_rest, rest_done, end, scan) = (l(a), l(a), l(a), l(a), l(a), l(a));
        let (scan_done, read_failed, close) = (l(a), l(a), l(a));
        for r in [Rbx, Rsi, Rdi, R12, R13, R14, R15] {
            a.push(r);
        }
        a.sub_rsp_imm32(0x20);
        a.mov_rr(W64, Rbx, Rcx); // path
        a.mov_rr(W64, R14, Rdx); // path length
        a.mov_rr(W64, R12, R8);
        a.mov_rr(W64, R13, R9);
        // r15 = where the path goes in path_buf: 0 for an absolute path,
        // otherwise after the executable's folder.
        a.alu_rr(Alu::Xor, W32, R15, R15);
        a.test_rr(W64, R14, R14);
        a.jcc(Cond::E, back);
        a.load_u8(Rax, Mem::Base(Rbx, 0));
        a.cmp_ri(W32, Rax, b'/' as i32);
        a.jcc(Cond::E, absolute);
        a.bind(back);
        // readlink("/proc/self/exe", path_buf, PATH_BUFFER).
        let proc_self = l(a);
        a.lea(Rdi, Mem::Label(proc_self));
        a.lea(Rsi, Mem::Symbol(path_buf, 0));
        a.mov_ri(W32, Rdx, PATH_BUFFER);
        a.mov_ri(W32, Rax, SYS_READLINK);
        syscall(a);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, cannot_open);
        a.cmp_ri(W64, Rax, PATH_BUFFER);
        a.jcc(Cond::Ae, too_long);
        a.mov_rr(W64, R15, Rax);
        let search = l(a);
        a.bind(search);
        a.test_rr(W64, R15, R15);
        a.jcc(Cond::E, found);
        a.lea(Rax, Mem::Symbol(path_buf, 0));
        a.alu_rr(Alu::Add, W64, Rax, R15);
        a.load_u8(Rcx, Mem::Base(Rax, -1));
        a.cmp_ri(W32, Rcx, b'/' as i32);
        a.jcc(Cond::E, found);
        a.alu_ri(Alu::Sub, W64, R15, 1);
        a.jmp(search);
        a.bind(absolute);
        a.bind(found);
        // path_buf[r15..] = path, then a NUL.
        a.mov_rr(W64, Rax, R15);
        a.alu_rr(Alu::Add, W64, Rax, R14);
        a.cmp_ri(W64, Rax, PATH_BUFFER - 1);
        a.jcc(Cond::A, too_long);
        a.lea(Rdi, Mem::Symbol(path_buf, 0));
        a.alu_rr(Alu::Add, W64, Rdi, R15);
        a.mov_rr(W64, Rsi, Rbx);
        a.mov_rr(W64, Rcx, R14);
        a.rep_movsb();
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.store8(Mem::Base(Rdi, 0), Rax);
        // openat(AT_FDCWD, path_buf, O_RDONLY | O_CLOEXEC, 0).
        a.mov_ri(W32, Rdi, AT_FDCWD);
        a.lea(Rsi, Mem::Symbol(path_buf, 0));
        a.mov_ri(W32, Rdx, O_READ);
        a.alu_rr(Alu::Xor, W32, R10, R10);
        a.mov_ri(W32, Rax, SYS_OPENAT);
        syscall(a);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, cannot_open);
        a.mov_rr(W64, R15, Rax);
        a.alu_rr(Alu::Xor, W32, Rbx, Rbx);
        a.mov_ri(W64, R14, -1);
        // Fill the destination, up to its capacity.
        a.bind(fill);
        a.cmp_rr(W64, Rbx, R13);
        a.jcc(Cond::Ae, rest);
        a.mov_rr(W64, Rdi, R15);
        a.mov_rr(W64, Rsi, R12);
        a.alu_rr(Alu::Add, W64, Rsi, Rbx);
        a.mov_rr(W64, Rdx, R13);
        a.alu_rr(Alu::Sub, W64, Rdx, Rbx);
        a.mov_ri(W32, Rax, SYS_READ);
        syscall(a);
        a.cmp_ri(W64, Rax, -EINTR);
        a.jcc(Cond::E, fill);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, read_failed);
        a.jcc(Cond::E, end);
        a.alu_rr(Alu::Add, W64, Rbx, Rax);
        a.jmp(fill);
        // The rest, in chunks, only to measure it and check it.
        a.bind(rest);
        a.mov_rr(W64, Rdi, R15);
        a.lea(Rsi, Mem::Symbol(scratch, 0));
        a.mov_ri(W32, Rdx, SCRATCH);
        a.mov_ri(W32, Rax, SYS_READ);
        syscall(a);
        a.cmp_ri(W64, Rax, -EINTR);
        a.jcc(Cond::E, rest);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, read_failed);
        a.jcc(Cond::E, end);
        // rcx = position in the chunk; the first non-ASCII byte found
        // (only while none is known) is at rbx + rcx.
        a.alu_rr(Alu::Xor, W32, Rcx, Rcx);
        a.bind(scan_rest);
        a.cmp_rr(W64, Rcx, Rax);
        a.jcc(Cond::Ae, rest_done);
        a.cmp_ri(W64, R14, -1);
        a.jcc(Cond::Ne, rest_done);
        a.lea(Rdx, Mem::Symbol(scratch, 0));
        a.alu_rr(Alu::Add, W64, Rdx, Rcx);
        a.load_u8(Rdx, Mem::Base(Rdx, 0));
        a.alu_ri(Alu::Add, W64, Rcx, 1);
        a.cmp_ri(W32, Rdx, 0x80);
        a.jcc(Cond::B, scan_rest);
        a.lea(R14, Mem::Base(Rbx, -1));
        a.alu_rr(Alu::Add, W64, R14, Rcx);
        a.bind(rest_done);
        a.alu_rr(Alu::Add, W64, Rbx, Rax);
        a.jmp(rest);
        // The end of the file: the destination comes before the rest, so a
        // non-ASCII byte there is the first one.
        a.bind(end);
        a.mov_rr(W64, R8, Rbx);
        a.cmp_rr(W64, R8, R13);
        a.jcc(Cond::Be, scan);
        a.mov_rr(W64, R8, R13);
        a.bind(scan);
        a.alu_rr(Alu::Xor, W32, Rcx, Rcx);
        let next = l(a);
        a.bind(next);
        a.cmp_rr(W64, Rcx, R8);
        a.jcc(Cond::Ae, scan_done);
        a.mov_rr(W64, Rdx, R12);
        a.alu_rr(Alu::Add, W64, Rdx, Rcx);
        a.load_u8(Rdx, Mem::Base(Rdx, 0));
        a.cmp_ri(W32, Rdx, 0x80);
        a.jcc(Cond::Ae, close);
        a.alu_ri(Alu::Add, W64, Rcx, 1);
        a.jmp(next);
        a.bind(scan_done);
        a.mov_rr(W64, Rcx, R14);
        a.bind(close);
        // rcx = the first non-ASCII position (or -1); keep it over close.
        a.mov_rr(W64, R14, Rcx);
        a.mov_rr(W64, Rdi, R15);
        a.mov_ri(W32, Rax, SYS_CLOSE);
        syscall(a);
        a.mov_rr(W64, Rax, Rbx);
        a.mov_rr(W64, Rdx, R14);
        a.jmp(exit);
        // Reading failed (a folder: EISDIR): close, then report the errno.
        a.bind(read_failed);
        a.mov_rr(W64, R14, Rax);
        a.mov_rr(W64, Rdi, R15);
        a.mov_ri(W32, Rax, SYS_CLOSE);
        syscall(a);
        a.mov_rr(W64, Rax, R14);
        a.jmp(cannot_open);
        a.bind(too_long);
        a.mov_ri(W64, Rax, -ENAMETOOLONG);
        a.bind(cannot_open);
        a.mov_rr(W64, Rdx, Rax);
        a.neg(W64, Rdx);
        a.mov_ri(W64, Rax, -1);
        a.bind(exit);
        a.add_rsp_imm32(0x20);
        for r in [R15, R14, R13, R12, Rdi, Rsi, Rbx] {
            a.pop(r);
        }
        a.ret();
        a.bind(proc_self);
        a.bytes(b"/proc/self/exe\0");
    }
}
