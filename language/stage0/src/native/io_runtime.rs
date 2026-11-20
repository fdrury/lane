//! Runtime routines for the process built-ins (provisional, design notes
//! 13.10): arguments, standard input, files opened, created, or appended to
//! by name, writing to them and to standard error, and the current folder. `codegen/io.rs` calls them. They are emitted only when
//! a program uses one of these built-ins, so other programs (and their
//! imports) stay as they were.
//!
//! Every routine follows the runtime's convention (`runtime.rs`): arguments
//! in rcx, rdx, r8, r9; any register but rsp and rbp may change. A failure
//! comes back as rax = -1 and rdx = the position of a `File_Error` member
//! (`process::RECIPE`): not found, permission denied, a directory, not a
//! directory, other, no space left.

use super::linux::{syscall, AT_FDCWD, O_READ, SYS_CLOSE, SYS_OPENAT, SYS_READ, SYS_WRITE};
use super::pe::Image;
use super::runtime::Runtime;
use super::target::Target;
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Shift, Symbol, Width};
use crate::process::CHUNK;

use Reg::*;
use Width::*;

/// The longest path `open_file` takes, in bytes.
const PATH_MAX: i32 = 4096;

/// `File_Error` positions.
const NOT_FOUND: i32 = 0;
const PERMISSION_DENIED: i32 = 1;
const IS_A_DIRECTORY: i32 = 2;
const NOT_A_DIRECTORY: i32 = 3;
const OTHER: i32 = 4;
const NO_SPACE: i32 = 5;

/// Linux's `getcwd` system call.
const SYS_GETCWD: i32 = 79;
/// `O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC`, for `create_file`.
const O_CREATE: i32 = 0x80241;
/// `O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC`, for `append_file`.
const O_ADD: i32 = 0x80441;
/// The mode of a created file, less the umask: 0666, as GNU's tools.
const CREATE_MODE: i32 = 0o666;

/// Labels of the process routines, for generated code to call.
pub struct IoRuntime {
    /// `arg_count() -> rax`: the arguments after the program's name.
    pub arg_count: Label,
    /// `arg_copy(rcx = position, rdx = destination) -> rax = length`, or
    /// -1 if the argument is longer than a `Byte_Chunk`. The position is
    /// already checked.
    pub arg_copy: Label,
    /// `stdin() -> rax`: the standard input's file number or handle.
    pub stdin: Label,
    /// `open(rcx = path, rdx = length) -> rax = file`, or a failure.
    pub open: Label,
    /// `create(rcx = path, rdx = length) -> rax = file`: emptied, or
    /// created; or a failure.
    pub create: Label,
    /// `append(rcx = path, rdx = length) -> rax = file`: written at its
    /// end, created if missing; or a failure.
    pub append: Label,
    /// `write(rcx = file, rdx = pointer, r8 = length) -> rax = 0` once
    /// every byte is written, or a failure.
    pub write: Label,
    /// `folder(rcx = destination, rdx = capacity) -> rax = length`: the
    /// current folder's path (UTF-8 on Windows), or a failure.
    pub folder: Label,
    /// `read(rcx = file, rdx = destination, r8 = capacity) -> rax = bytes
    /// read (0 at the end)`, or a failure.
    pub read: Label,
    /// `close(rcx = file)`: standard input stays open.
    pub close: Label,
    /// `err_out(rcx = pointer, rdx = length)`: to standard error.
    pub err_out: Label,
    /// `err_i64(rcx = value)`: decimal, to standard error.
    pub err_i64: Label,
    /// Whether generated code called any of them.
    pub used: bool,
}

impl IoRuntime {
    /// The labels; bound by [`IoRuntime::emit`] if the program uses them.
    pub fn new(a: &mut Asm) -> IoRuntime {
        IoRuntime {
            arg_count: a.new_label(),
            arg_copy: a.new_label(),
            stdin: a.new_label(),
            open: a.new_label(),
            create: a.new_label(),
            append: a.new_label(),
            write: a.new_label(),
            folder: a.new_label(),
            read: a.new_label(),
            close: a.new_label(),
            err_out: a.new_label(),
            err_i64: a.new_label(),
            used: false,
        }
    }

    /// Emit the routines for `target` (only if used).
    pub fn emit(&self, a: &mut Asm, img: &mut Image, rt: &Runtime, target: Target) {
        if !self.used {
            return;
        }
        // err_out(rcx = pointer, rdx = length): continue in write.
        a.bind(self.err_out);
        a.mov_rr(W64, R8, Rdx);
        a.mov_rr(W64, Rdx, Rcx);
        a.load(W64, Rcx, Mem::Symbol(rt.stderr, 0));
        a.jmp(rt.write);

        // err_i64(rcx = value). Buffer [rsp+0x20, rsp+0x40).
        a.bind(self.err_i64);
        a.sub_rsp_imm32(0x48);
        a.lea(Rdx, Mem::Base(Rsp, 0x40));
        a.call(rt.fmt_i64);
        a.mov_rr(W64, Rcx, Rax);
        a.lea(Rdx, Mem::Base(Rsp, 0x40));
        a.alu_rr(Alu::Sub, W64, Rdx, Rax);
        a.call(self.err_out);
        a.add_rsp_imm32(0x48);
        a.ret();

        let path = img.bss(PATH_MAX as u32 + 1, 16);
        match target {
            Target::LinuxX64 => {
                let l = rt.linux().expect("the Linux runtime");
                self.emit_linux(a, l.argc, l.argv, path);
            }
            Target::WindowsX64 => self.emit_windows(a, img, path),
        }
    }

    /// Copy the path (rcx = pointer, rdx = length) into `path` with a NUL
    /// after it; jump to `bad` if it is too long or holds a NUL byte.
    fn copy_path(a: &mut Asm, path: Symbol, bad: Label) {
        let (top, done) = (a.new_label(), a.new_label());
        a.cmp_ri(W64, Rdx, PATH_MAX);
        a.jcc(Cond::A, bad);
        a.lea(R8, Mem::Symbol(path, 0));
        a.alu_rr(Alu::Xor, W32, R9, R9);
        a.bind(top);
        a.cmp_rr(W64, R9, Rdx);
        a.jcc(Cond::Ae, done);
        a.mov_rr(W64, Rax, Rcx);
        a.alu_rr(Alu::Add, W64, Rax, R9);
        a.load_u8(Rax, Mem::Base(Rax, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, bad);
        a.mov_rr(W64, R10, R8);
        a.alu_rr(Alu::Add, W64, R10, R9);
        a.store8(Mem::Base(R10, 0), Rax);
        a.alu_ri(Alu::Add, W64, R9, 1);
        a.jmp(top);
        a.bind(done);
        a.alu_rr(Alu::Add, W64, R8, R9);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.store8(Mem::Base(R8, 0), Rax);
    }

    /// rdx = the `File_Error` position for the error code in rax (an
    /// `errno` on Linux, a Windows error code), then rax = -1, and return.
    /// `codes` maps each code to its position; the rest are OTHER.
    fn emit_error(a: &mut Asm, codes: &[(i32, i32)]) {
        let done = a.new_label();
        a.mov_ri(W32, Rdx, OTHER);
        for (code, position) in codes {
            let next = a.new_label();
            a.cmp_ri(W64, Rax, *code);
            a.jcc(Cond::Ne, next);
            a.mov_ri(W32, Rdx, *position);
            a.jmp(done);
            a.bind(next);
        }
        a.bind(done);
        a.mov_ri(W64, Rax, -1);
        a.ret();
    }

    fn emit_linux(&self, a: &mut Asm, argc: Symbol, argv: Symbol, path: Symbol) {
        // errno -> File_Error, as Rust's `std::io::ErrorKind` sorts them.
        const ERRNO: &[(i32, i32)] = &[
            (2, NOT_FOUND),          // ENOENT
            (1, PERMISSION_DENIED),  // EPERM
            (13, PERMISSION_DENIED), // EACCES
            (21, IS_A_DIRECTORY),    // EISDIR
            (20, NOT_A_DIRECTORY),   // ENOTDIR
            (28, NO_SPACE),          // ENOSPC
        ];
        const EINTR: i32 = 4;

        a.bind(self.arg_count);
        a.load(W64, Rax, Mem::Symbol(argc, 0));
        a.alu_ri(Alu::Sub, W64, Rax, 1);
        a.ret();

        // arg_copy: rsi = argv[position + 1], copied up to its NUL.
        let (top, done, long) = (a.new_label(), a.new_label(), a.new_label());
        a.bind(self.arg_copy);
        a.load(W64, Rax, Mem::Symbol(argv, 0));
        a.shift_ri(Shift::Shl, W64, Rcx, 3);
        a.alu_rr(Alu::Add, W64, Rax, Rcx);
        a.load(W64, Rsi, Mem::Base(Rax, 8));
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.bind(top);
        a.mov_rr(W64, R8, Rsi);
        a.alu_rr(Alu::Add, W64, R8, Rax);
        a.load_u8(R9, Mem::Base(R8, 0));
        a.test_rr(W32, R9, R9);
        a.jcc(Cond::E, done);
        a.cmp_ri(W64, Rax, CHUNK as i32);
        a.jcc(Cond::Ae, long);
        a.mov_rr(W64, R8, Rdx);
        a.alu_rr(Alu::Add, W64, R8, Rax);
        a.store8(Mem::Base(R8, 0), R9);
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.jmp(top);
        a.bind(long);
        a.mov_ri(W64, Rax, -1);
        a.bind(done);
        a.ret();

        a.bind(self.stdin);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.ret();

        // open, create, append: openat(AT_FDCWD, path, flags, 0666), the
        // flags in r11 (which copy_path keeps).
        let (bad, failed, opened) = (a.new_label(), a.new_label(), a.new_label());
        for (entry, flags) in [
            (self.open, O_READ),
            (self.create, O_CREATE),
            (self.append, O_ADD),
        ] {
            a.bind(entry);
            a.mov_ri(W32, R11, flags);
            a.jmp(opened);
        }
        a.bind(opened);
        Self::copy_path(a, path, bad);
        a.mov_ri(W32, Rdi, AT_FDCWD);
        a.lea(Rsi, Mem::Symbol(path, 0));
        a.mov_rr(W64, Rdx, R11);
        a.mov_ri(W32, R10, CREATE_MODE);
        a.mov_ri(W32, Rax, SYS_OPENAT);
        syscall(a);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, failed);
        a.ret();
        a.bind(bad);
        // Too long, or a NUL inside: no such file can be named.
        a.mov_ri(W32, Rax, -1);
        a.jmp(failed);
        a.bind(failed);
        a.neg(W64, Rax);
        Self::emit_error(a, ERRNO);

        // read(file, destination, capacity), again after an interruption.
        let (again, failed) = (a.new_label(), a.new_label());
        a.bind(self.read);
        a.mov_rr(W64, Rdi, Rcx);
        a.mov_rr(W64, Rsi, Rdx);
        a.mov_rr(W64, Rdx, R8);
        a.bind(again);
        a.mov_ri(W32, Rax, SYS_READ);
        syscall(a);
        a.cmp_ri(W64, Rax, -EINTR);
        a.jcc(Cond::E, again);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, failed);
        a.ret();
        a.bind(failed);
        a.neg(W64, Rax);
        Self::emit_error(a, ERRNO);

        // write(file, pointer, length): all of it, resuming after partial
        // writes and interruptions.
        let (top, done, failed) = (a.new_label(), a.new_label(), a.new_label());
        a.bind(self.write);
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
        a.bind(done);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.ret();
        a.bind(failed);
        a.neg(W64, Rax);
        Self::emit_error(a, ERRNO);

        // folder(destination, capacity): getcwd gives the length with the
        // NUL after it.
        let failed = a.new_label();
        a.bind(self.folder);
        a.mov_rr(W64, Rdi, Rcx);
        a.mov_rr(W64, Rsi, Rdx);
        a.mov_ri(W32, Rax, SYS_GETCWD);
        syscall(a);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::S, failed);
        a.alu_ri(Alu::Sub, W64, Rax, 1);
        a.ret();
        a.bind(failed);
        a.neg(W64, Rax);
        Self::emit_error(a, ERRNO);

        let keep = a.new_label();
        a.bind(self.close);
        a.test_rr(W64, Rcx, Rcx);
        a.jcc(Cond::E, keep);
        a.mov_rr(W64, Rdi, Rcx);
        a.mov_ri(W32, Rax, SYS_CLOSE);
        syscall(a);
        a.bind(keep);
        a.ret();
    }

    fn emit_windows(&self, a: &mut Asm, img: &mut Image, path: Symbol) {
        // Windows error codes -> File_Error, as Rust sorts them.
        const CODES: &[(i32, i32)] = &[
            (2, NOT_FOUND),         // ERROR_FILE_NOT_FOUND
            (3, NOT_FOUND),         // ERROR_PATH_NOT_FOUND
            (5, PERMISSION_DENIED), // ERROR_ACCESS_DENIED
            (267, NOT_A_DIRECTORY), // ERROR_DIRECTORY
            (112, NO_SPACE),        // ERROR_DISK_FULL
            (39, NO_SPACE),         // ERROR_HANDLE_DISK_FULL
        ];
        const ERROR_HANDLE_EOF: i32 = 38;
        const ERROR_BROKEN_PIPE: i32 = 109;
        const CP_UTF8: i32 = 65001;
        let k32 = "kernel32.dll";
        let get_std_handle = img.import(k32, "GetStdHandle");
        let create_file = img.import(k32, "CreateFileA");
        let read_file = img.import(k32, "ReadFile");
        let close_handle = img.import(k32, "CloseHandle");
        let last_error = img.import(k32, "GetLastError");
        let command_line = img.import(k32, "GetCommandLineW");
        let to_utf8 = img.import(k32, "WideCharToMultiByte");
        let to_argv = img.import("shell32.dll", "CommandLineToArgvW");
        let write_file = img.import(k32, "WriteFile");
        let current_directory = img.import(k32, "GetCurrentDirectoryW");
        // The argument list, split once: its count (with the program's
        // name) and its pointers.
        let argc = img.bss(8, 8);
        let argv = img.bss(8, 8);

        // split(): fill argc and argv the first time. Frame 0x28.
        let (split, done) = (a.new_label(), a.new_label());
        a.bind(split);
        a.load(W64, Rax, Mem::Symbol(argv, 0));
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, done);
        a.sub_rsp_imm32(0x28);
        a.call_mem(Mem::Symbol(command_line, 0));
        a.mov_rr(W64, Rcx, Rax);
        a.lea(Rdx, Mem::Symbol(argc, 0));
        a.call_mem(Mem::Symbol(to_argv, 0));
        a.store(W64, Mem::Symbol(argv, 0), Rax);
        a.add_rsp_imm32(0x28);
        a.bind(done);
        a.ret();

        a.bind(self.arg_count);
        a.sub_rsp_imm32(0x28);
        a.call(split);
        a.load(W32, Rax, Mem::Symbol(argc, 0));
        a.alu_ri(Alu::Sub, W64, Rax, 1);
        a.add_rsp_imm32(0x28);
        a.ret();

        // arg_copy(rcx = position, rdx = destination): the argument in
        // UTF-8. Saved: rbx = the UTF-16 text, rsi = its length, rdi = the
        // destination. Frame 0x48: shadow space and four stack arguments.
        let (count, counted, empty, long, exit) = (
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
        );
        a.bind(self.arg_copy);
        a.push(Rbx);
        a.push(Rsi);
        a.push(Rdi);
        a.sub_rsp_imm32(0x40);
        a.mov_rr(W64, Rdi, Rdx);
        a.mov_rr(W64, Rbx, Rcx);
        a.call(split);
        a.load(W64, Rax, Mem::Symbol(argv, 0));
        a.shift_ri(Shift::Shl, W64, Rbx, 3);
        a.alu_rr(Alu::Add, W64, Rax, Rbx);
        a.load(W64, Rbx, Mem::Base(Rax, 8));
        a.alu_rr(Alu::Xor, W32, Rsi, Rsi);
        a.bind(count);
        a.mov_rr(W64, Rax, Rsi);
        a.alu_rr(Alu::Add, W64, Rax, Rsi);
        a.alu_rr(Alu::Add, W64, Rax, Rbx);
        a.load_u16(Rax, Mem::Base(Rax, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, counted);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.jmp(count);
        a.bind(counted);
        a.test_rr(W64, Rsi, Rsi);
        a.jcc(Cond::E, empty);
        // The size in UTF-8 first: WideCharToMultiByte(CP_UTF8, 0, text,
        // length, NULL, 0, NULL, NULL).
        for (with_destination, size) in [(false, 0), (true, CHUNK as i32)] {
            a.mov_ri(W32, Rcx, CP_UTF8);
            a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
            a.mov_rr(W64, R8, Rbx);
            a.mov_rr(W64, R9, Rsi);
            if with_destination {
                a.store(W64, Mem::Base(Rsp, 0x20), Rdi);
            } else {
                a.store_imm(W64, Mem::Base(Rsp, 0x20), 0);
            }
            a.store_imm(W64, Mem::Base(Rsp, 0x28), size);
            a.store_imm(W64, Mem::Base(Rsp, 0x30), 0);
            a.store_imm(W64, Mem::Base(Rsp, 0x38), 0);
            a.call_mem(Mem::Symbol(to_utf8, 0));
            if !with_destination {
                a.cmp_ri(W64, Rax, CHUNK as i32);
                a.jcc(Cond::A, long);
            }
        }
        a.jmp(exit);
        a.bind(empty);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.jmp(exit);
        a.bind(long);
        a.mov_ri(W64, Rax, -1);
        a.bind(exit);
        a.add_rsp_imm32(0x40);
        a.pop(Rdi);
        a.pop(Rsi);
        a.pop(Rbx);
        a.ret();

        a.bind(self.stdin);
        a.sub_rsp_imm32(0x28);
        a.mov_ri(W32, Rcx, -10); // STD_INPUT_HANDLE
        a.call_mem(Mem::Symbol(get_std_handle, 0));
        a.add_rsp_imm32(0x28);
        a.ret();

        // open, create, append: CreateFileA(path, access, FILE_SHARE_READ
        // | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, disposition,
        // FILE_ATTRIBUTE_NORMAL, NULL), as Rust's `OpenOptions` opens: to
        // read, GENERIC_READ and OPEN_EXISTING; to create, GENERIC_WRITE
        // and CREATE_ALWAYS; to append, FILE_GENERIC_WRITE without
        // FILE_WRITE_DATA (so every write goes to the end) and OPEN_ALWAYS.
        // The access goes in r11 (which copy_path keeps), the disposition
        // in its stack slot.
        let (bad, failed, opened) = (a.new_label(), a.new_label(), a.new_label());
        for (entry, access, disposition) in [
            (self.open, 0x8000_0000_u32 as i32, 3),
            (self.create, 0x4000_0000, 2),
            (self.append, 0x0012_0114, 4),
        ] {
            a.bind(entry);
            a.sub_rsp_imm32(0x38);
            a.mov_ri(W32, R11, access);
            a.store_imm(W64, Mem::Base(Rsp, 0x20), disposition);
            a.jmp(opened);
        }
        a.bind(opened);
        Self::copy_path(a, path, bad);
        a.lea(Rcx, Mem::Symbol(path, 0));
        a.mov_rr(W64, Rdx, R11);
        a.mov_ri(W32, R8, 7);
        a.alu_rr(Alu::Xor, W32, R9, R9);
        a.store_imm(W64, Mem::Base(Rsp, 0x28), 0x80);
        a.store_imm(W64, Mem::Base(Rsp, 0x30), 0);
        a.call_mem(Mem::Symbol(create_file, 0));
        a.cmp_ri(W64, Rax, -1);
        a.jcc(Cond::E, failed);
        a.add_rsp_imm32(0x38);
        a.ret();
        a.bind(bad);
        a.add_rsp_imm32(0x38);
        a.mov_ri(W32, Rax, -1);
        Self::emit_error(a, CODES);
        a.bind(failed);
        a.call_mem(Mem::Symbol(last_error, 0));
        a.add_rsp_imm32(0x38);
        Self::emit_error(a, CODES);

        // read: ReadFile(file, destination, capacity, &read, NULL). The end
        // of a pipe and of a file count as the end, as Rust counts them.
        let (failed, end) = (a.new_label(), a.new_label());
        a.bind(self.read);
        a.sub_rsp_imm32(0x38);
        a.lea(R9, Mem::Base(Rsp, 0x28));
        a.store_imm(W64, Mem::Base(Rsp, 0x28), 0);
        a.store_imm(W64, Mem::Base(Rsp, 0x20), 0);
        a.call_mem(Mem::Symbol(read_file, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, failed);
        a.load(W32, Rax, Mem::Base(Rsp, 0x28));
        a.add_rsp_imm32(0x38);
        a.ret();
        a.bind(failed);
        a.call_mem(Mem::Symbol(last_error, 0));
        a.add_rsp_imm32(0x38);
        a.cmp_ri(W32, Rax, ERROR_BROKEN_PIPE);
        a.jcc(Cond::E, end);
        a.cmp_ri(W32, Rax, ERROR_HANDLE_EOF);
        a.jcc(Cond::E, end);
        a.mov_rr(W32, Rax, Rax);
        Self::emit_error(a, CODES);
        a.bind(end);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.ret();

        // write(file, pointer, length): WriteFile until every byte is
        // written. Saved: rbx = the handle, rsi = the pointer, rdi = the
        // bytes left. Frame 0x30: shadow space, a stack argument, and the
        // count written.
        let (top, done, failed) = (a.new_label(), a.new_label(), a.new_label());
        a.bind(self.write);
        a.push(Rbx);
        a.push(Rsi);
        a.push(Rdi);
        a.sub_rsp_imm32(0x30);
        a.mov_rr(W64, Rbx, Rcx);
        a.mov_rr(W64, Rsi, Rdx);
        a.mov_rr(W64, Rdi, R8);
        a.bind(top);
        a.test_rr(W64, Rdi, Rdi);
        a.jcc(Cond::E, done);
        a.mov_rr(W64, Rcx, Rbx);
        a.mov_rr(W64, Rdx, Rsi);
        a.mov_rr(W32, R8, Rdi);
        a.lea(R9, Mem::Base(Rsp, 0x28));
        a.store_imm(W64, Mem::Base(Rsp, 0x28), 0);
        a.store_imm(W64, Mem::Base(Rsp, 0x20), 0);
        a.call_mem(Mem::Symbol(write_file, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, failed);
        a.load(W32, Rax, Mem::Base(Rsp, 0x28));
        a.alu_rr(Alu::Add, W64, Rsi, Rax);
        a.alu_rr(Alu::Sub, W64, Rdi, Rax);
        a.jmp(top);
        a.bind(done);
        a.add_rsp_imm32(0x30);
        a.pop(Rdi);
        a.pop(Rsi);
        a.pop(Rbx);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.ret();
        a.bind(failed);
        a.call_mem(Mem::Symbol(last_error, 0));
        a.add_rsp_imm32(0x30);
        a.pop(Rdi);
        a.pop(Rsi);
        a.pop(Rbx);
        a.mov_rr(W32, Rax, Rax);
        Self::emit_error(a, CODES);

        // folder(destination, capacity): GetCurrentDirectoryW into `wide`
        // (32768 UTF-16 units, the longest path Windows has), then
        // WideCharToMultiByte(CP_UTF8, 0, wide, length, destination,
        // capacity, NULL, NULL): UTF-8, as the arguments are. Saved: rbx =
        // the capacity, rsi = the UTF-16 length, rdi = the destination.
        // Frame 0x40: shadow space and four stack arguments.
        const WIDE: i32 = 32768;
        let wide = img.bss(2 * WIDE as u32, 16);
        let (failed, errored, exit) = (a.new_label(), a.new_label(), a.new_label());
        a.bind(self.folder);
        a.push(Rbx);
        a.push(Rsi);
        a.push(Rdi);
        a.sub_rsp_imm32(0x40);
        a.mov_rr(W64, Rdi, Rcx);
        a.mov_rr(W64, Rbx, Rdx);
        a.mov_ri(W32, Rcx, WIDE);
        a.lea(Rdx, Mem::Symbol(wide, 0));
        a.call_mem(Mem::Symbol(current_directory, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, failed);
        // Too long for the buffer: no error code matches, so OTHER.
        a.mov_rr(W32, Rsi, Rax);
        a.mov_ri(W32, Rax, -1);
        a.cmp_ri(W64, Rsi, WIDE);
        a.jcc(Cond::Ae, errored);
        a.mov_ri(W32, Rcx, CP_UTF8);
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.lea(R8, Mem::Symbol(wide, 0));
        a.mov_rr(W64, R9, Rsi);
        a.store(W64, Mem::Base(Rsp, 0x20), Rdi);
        a.store(W64, Mem::Base(Rsp, 0x28), Rbx);
        a.store_imm(W64, Mem::Base(Rsp, 0x30), 0);
        a.store_imm(W64, Mem::Base(Rsp, 0x38), 0);
        a.call_mem(Mem::Symbol(to_utf8, 0));
        a.test_rr(W32, Rax, Rax);
        a.jcc(Cond::E, failed);
        a.mov_rr(W32, Rax, Rax);
        a.jmp(exit);
        a.bind(failed);
        a.call_mem(Mem::Symbol(last_error, 0));
        a.mov_rr(W32, Rax, Rax);
        a.bind(errored);
        a.add_rsp_imm32(0x40);
        a.pop(Rdi);
        a.pop(Rsi);
        a.pop(Rbx);
        Self::emit_error(a, CODES);
        a.bind(exit);
        a.add_rsp_imm32(0x40);
        a.pop(Rdi);
        a.pop(Rsi);
        a.pop(Rbx);
        a.ret();

        // close: CloseHandle, unless it is standard input.
        let keep = a.new_label();
        a.bind(self.close);
        a.push(Rbx);
        a.sub_rsp_imm32(0x20);
        a.mov_rr(W64, Rbx, Rcx);
        a.mov_ri(W32, Rcx, -10);
        a.call_mem(Mem::Symbol(get_std_handle, 0));
        a.cmp_rr(W64, Rax, Rbx);
        a.jcc(Cond::E, keep);
        a.mov_rr(W64, Rcx, Rbx);
        a.call_mem(Mem::Symbol(close_handle, 0));
        a.bind(keep);
        a.add_rsp_imm32(0x20);
        a.pop(Rbx);
        a.ret();
    }
}
