//! The Windows x64 part of the runtime: the routines that call kernel32.
//! `runtime.rs` holds everything that doesn't depend on the operating
//! system and calls these through [`super::runtime`]'s `Os`.
//!
//! Every call follows the Windows x64 convention (arguments in rcx, rdx,
//! r8, r9, then the stack; 32 bytes of shadow space; rsp 16-byte aligned
//! at each `call`).

use super::pe::Image;
use super::runtime::{PATH_BUFFER, SCRATCH};
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Symbol, Width};

use Reg::*;
use Width::*;

const STD_OUTPUT_HANDLE: i32 = -11;
const STD_ERROR_HANDLE: i32 = -12;

/// The kernel32 functions the runtime calls (import slots).
pub struct Kernel32 {
    get_std_handle: Symbol,
    write_file: Symbol,
    read_file: Symbol,
    create_file: Symbol,
    get_file_size: Symbol,
    close_handle: Symbol,
    module_name: Symbol,
    last_error: Symbol,
    exit_process: Symbol,
    /// In a library (R54), where every exit goes instead: the stop that
    /// returns to the C caller (`codegen/export.rs`), with the status in
    /// rcx. A library never ends the process.
    pub exit_hook: Option<Label>,
}

impl Kernel32 {
    pub fn import(img: &mut Image) -> Kernel32 {
        let k32 = "kernel32.dll";
        Kernel32 {
            get_std_handle: img.import(k32, "GetStdHandle"),
            write_file: img.import(k32, "WriteFile"),
            read_file: img.import(k32, "ReadFile"),
            create_file: img.import(k32, "CreateFileA"),
            get_file_size: img.import(k32, "GetFileSize"),
            close_handle: img.import(k32, "CloseHandle"),
            module_name: img.import(k32, "GetModuleFileNameA"),
            last_error: img.import(k32, "GetLastError"),
            exit_process: img.import(k32, "ExitProcess"),
            exit_hook: None,
        }
    }

    /// `write(rcx = handle, rdx = pointer, r8 = length)`. If standard
    /// output (the handle in `stdout`) can't be written, a closed pipe or
    /// a full disk, the program exits with status 1 and writes nothing,
    /// as `lane run` and a Linux executable do (LN-166, LN-361); a failed
    /// write to standard error is ignored: there is nowhere left to say so.
    pub fn emit_write(&self, a: &mut Asm, stdout: Symbol, dump: Option<Label>) {
        let done = a.new_label();
        a.sub_rsp_imm32(0x38);
        a.store(W64, Mem::Base(Rsp, 0x30), Rcx); // the handle
        a.lea(R9, Mem::Base(Rsp, 0x28)); // lpNumberOfBytesWritten
        a.store_imm(W64, Mem::Base(Rsp, 0x20), 0); // lpOverlapped
        a.call_mem(Mem::Symbol(self.write_file, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::Ne, done);
        a.load(W64, Rcx, Mem::Base(Rsp, 0x30));
        a.alu_rm(Alu::Cmp, W64, Rcx, Mem::Symbol(stdout, 0));
        a.jcc(Cond::Ne, done);
        if let Some(dump) = dump {
            a.call(dump);
        }
        a.mov_ri(W32, Rcx, 1);
        self.emit_exit(a);
        a.bind(done);
        a.add_rsp_imm32(0x38);
        a.ret();
    }

    /// `dump()` for `lane taste --native` (`Runtime::emit_cov_dump`):
    /// `CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS,
    /// FILE_ATTRIBUTE_NORMAL, NULL)`, one `WriteFile` of the block, and
    /// `CloseHandle`. Called with rsp 8 past a multiple of 16.
    pub fn emit_cov_dump(&self, a: &mut Asm, path: Symbol, block: Symbol, size: u32) {
        let done = a.new_label();
        a.push(Rbx);
        a.sub_rsp_imm32(0x40);
        a.lea(Rcx, Mem::Symbol(path, 0));
        a.mov_ri(W32, Rdx, 0x4000_0000);
        a.alu_rr(Alu::Xor, W32, R8, R8);
        a.alu_rr(Alu::Xor, W32, R9, R9);
        a.store_imm(W64, Mem::Base(Rsp, 0x20), 2);
        a.store_imm(W64, Mem::Base(Rsp, 0x28), 0x80);
        a.store_imm(W64, Mem::Base(Rsp, 0x30), 0);
        a.call_mem(Mem::Symbol(self.create_file, 0));
        a.cmp_ri(W64, Rax, -1);
        a.jcc(Cond::E, done);
        a.mov_rr(W64, Rbx, Rax);
        a.mov_rr(W64, Rcx, Rax);
        a.lea(Rdx, Mem::Symbol(block, 0));
        a.mov_ri(W32, R8, size as i32);
        a.lea(R9, Mem::Base(Rsp, 0x38));
        a.store_imm(W64, Mem::Base(Rsp, 0x20), 0);
        a.call_mem(Mem::Symbol(self.write_file, 0));
        a.mov_rr(W64, Rcx, Rbx);
        a.call_mem(Mem::Symbol(self.close_handle, 0));
        a.bind(done);
        a.add_rsp_imm32(0x40);
        a.pop(Rbx);
        a.ret();
    }

    /// Exit with the status in rcx; never returns.
    pub fn emit_exit(&self, a: &mut Asm) {
        if let Some(hook) = self.exit_hook {
            a.jmp(hook);
            return;
        }
        a.call_mem(Mem::Symbol(self.exit_process, 0));
        a.int3();
    }

    /// The start of the entry point: align the stack (the loader called
    /// us), then look up the console handles.
    pub fn emit_start(&self, a: &mut Asm, stdout: Symbol, stderr: Symbol) {
        a.sub_rsp_imm32(0x28);
        self.emit_handles(a, stdout, stderr);
    }

    /// Look up the console handles (rsp aligned, with shadow space).
    pub fn emit_handles(&self, a: &mut Asm, stdout: Symbol, stderr: Symbol) {
        a.mov_ri(W32, Rcx, STD_OUTPUT_HANDLE);
        a.call_mem(Mem::Symbol(self.get_std_handle, 0));
        a.store(W64, Mem::Symbol(stdout, 0), Rax);
        a.mov_ri(W32, Rcx, STD_ERROR_HANDLE);
        a.call_mem(Mem::Symbol(self.get_std_handle, 0));
        a.store(W64, Mem::Symbol(stderr, 0), Rax);
    }

    /// `read_file(rcx = path, rdx = path length, r8 = destination,
    /// r9 = capacity) -> rax = file length, rdx = position of the first
    /// non-ASCII byte (-1: none)`; or rax = -1 and rdx = the Windows error
    /// code if the file can't be opened. Paths are relative to the
    /// executable's directory unless absolute.
    ///
    /// Seven saved registers, then a 0x40 frame: shadow space, three stack
    /// arguments for CreateFileA at [rsp+0x20..0x38], and the bytes-read
    /// count at [rsp+0x38].
    pub fn emit_read_file(&self, a: &mut Asm, path_buf: Symbol, scratch: Symbol) {
        let l = |a: &mut Asm| a.new_label();
        let (absolute, relative, separator, found, cannot_open, exit) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        let (read_more, read_done, read_short, scan, scan_done, rest) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        let (chunk_fits, rest_scan, rest_next, good, close, take_capacity) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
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
        a.call_mem(Mem::Symbol(self.module_name, 0));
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
        a.call_mem(Mem::Symbol(self.create_file, 0));
        a.cmp_ri(W64, Rax, -1);
        a.jcc(Cond::E, cannot_open);
        a.mov_rr(W64, R15, Rax); // handle
        a.mov_rr(W64, Rcx, R15);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.call_mem(Mem::Symbol(self.get_file_size, 0));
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
        a.call_mem(Mem::Symbol(self.read_file, 0));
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
        a.call_mem(Mem::Symbol(self.read_file, 0));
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
        a.call_mem(Mem::Symbol(self.close_handle, 0));
        a.mov_rr(W64, Rax, Rbx);
        a.mov_rr(W64, Rdx, Rdi);
        a.jmp(exit);
        a.bind(cannot_open);
        a.call_mem(Mem::Symbol(self.last_error, 0));
        a.mov_rr(W32, Rdx, Rax);
        a.mov_ri(W64, Rax, -1);
        a.bind(exit);
        a.add_rsp_imm32(0x40);
        for r in [R15, R14, R13, R12, Rdi, Rsi, Rbx] {
            a.pop(r);
        }
        a.ret();
    }
}
