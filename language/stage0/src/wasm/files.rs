//! `read_file` and `file_length` under WASI preview 1 (LN-2039).
//!
//! The module's preopened folder (descriptor 3, the folder the module is
//! run from by `tools/wasm/run_wasi.py`) stands for the program's own
//! folder, which `lane run` reads files from. The file's name is known
//! when compiling (a literal or a constant); a name made when running is
//! refused (L1320). The file is read in pieces by one routine,
//! `read_file(name, name length, room, room length) -> i64`, which checks
//! each byte is ASCII as it goes, so a file longer than its text still
//! gives the VM's count, and a file of any length can be measured:
//!
//! - 0 or more: the bytes read; past the room, later pieces are read over
//!   the start of it (the program then stops, as the VM does, with "text
//!   of N characters doesn't fit");
//! - -1 - e for WASI error `e` (opening or reading);
//! - -65537 - p when the byte at `p` isn't ASCII.
//!
//! Compared: Rust's and Zig's standard libraries on `wasm32-wasi` open
//! files the same way, through the preopened folder that holds the path
//! (`wasi-libc` searches every preopen; here there is one). Go's
//! `GOOS=wasip1` does too.

use super::arrays::Shape;
use super::encode::{Code, Val};
use super::gen::{unsupported, FnGen, G};
use crate::builtins::Id as B;
use crate::ir::Op;
use crate::value::Value;

/// The WASI functions files need, imported only by a program that reads
/// one: `path_open`, `fd_read`, `fd_close`.
#[derive(Clone, Copy)]
pub struct FileImports {
    pub path_open: u32,
    pub fd_read: u32,
    pub fd_close: u32,
}

impl FileImports {
    /// Import them, if the program reads a file (before any function is
    /// declared: imports come first).
    pub fn import(m: &mut super::encode::Module, ir: &crate::ir::Program) -> Option<FileImports> {
        let reads = ir.code.iter().any(|op| {
            matches!(
                op,
                Op::CallBuiltin(B::ReadFile, _) | Op::CallBuiltin(B::FileLength, _)
            )
        });
        if !reads {
            return None;
        }
        use Val::{I32, I64};
        const W: &str = "wasi_snapshot_preview1";
        let path_open = m.import(
            W,
            "path_open",
            &[I32, I32, I32, I32, I32, I64, I64, I32, I32],
            &[I32],
        );
        let fd_read = m.import(W, "fd_read", &[I32, I32, I32, I32], &[I32]);
        let fd_close = m.import(W, "fd_close", &[I32], &[I32]);
        Some(FileImports {
            path_open,
            fd_read,
            fd_close,
        })
    }
}

/// Where the not-ASCII results start.
const NOT_ASCII: i64 = 65537;
/// Bytes `file_length` reads at a time.
const PIECE: u32 = 4096;

/// WASI's error numbers for the failures a program usually meets, and
/// the words for them.
const ERRORS: &[(i64, &str)] = &[
    (44, "No such file or directory"),
    (2, "Permission denied"),
    (31, "Is a directory"),
    (54, "Not a directory"),
    (
        76,
        "Capabilities insufficient (outside the program's folder)",
    ),
    (37, "Too many levels of symbolic links"),
];

impl super::gen::Gen<'_> {
    /// The `read_file` routine, made when first needed, with its scratch
    /// area (an iovec, the count read, the descriptor opened) and the
    /// piece `file_length` reads into.
    pub fn read_file_rt(&mut self, imports: FileImports) -> (u32, u32) {
        if let Some(r) = self.read_file {
            return r;
        }
        use Val::{I32, I64};
        self.statics.align(8);
        let scratch = self.statics.addr();
        let len = self.statics.image.len();
        self.statics.image.resize(len + 16 + PIECE as usize, 0);
        let piece = scratch + 16;
        let f = self.m.declare(&[I32, I32, I32, I32], &[I64], "read_file");
        // Params: 0 name, 1 name length, 2 room, 3 room length (at least
        // 1). Locals: 4 descriptor, 5 total (i64), 6 got, 7 at, 8 i,
        // 9 error.
        let mut c = Code::default();
        let fail = |c: &mut Code, close: bool| {
            // -1 - error, the descriptor closed first when open.
            if close {
                c.local_get(4);
                c.call(imports.fd_close);
                c.drop();
            }
            c.i64_const(-1);
            c.local_get(9);
            c.i64_extend_i32_u();
            c.i64_sub();
            c.return_();
        };
        c.i32_const(3);
        c.i32_const(1); // follow symbolic links
        c.local_get(0);
        c.local_get(1);
        c.i32_const(0); // open an existing file
        c.i64_const(2); // the right to read
        c.i64_const(0);
        c.i32_const(0);
        c.i32_const((scratch + 12) as i32);
        c.call(imports.path_open);
        c.local_tee(9);
        c.if_();
        fail(&mut c, false);
        c.end();
        c.i32_const((scratch + 12) as i32);
        c.i32_load(0);
        c.local_set(4);
        c.block();
        c.loop_();
        // Read to the end of the room, then over its start.
        c.local_get(2);
        c.local_get(5);
        c.i32_wrap_i64();
        c.i32_add();
        c.local_get(2);
        c.local_get(5);
        c.local_get(3);
        c.i64_extend_i32_u();
        c.i64_lt_u();
        c.select();
        c.local_set(7);
        c.i32_const(scratch as i32);
        c.local_get(7);
        c.i32_store(0);
        c.i32_const(scratch as i32);
        c.local_get(2);
        c.local_get(3);
        c.i32_add();
        c.local_get(7);
        c.i32_sub();
        c.i32_store(4);
        c.local_get(4);
        c.i32_const(scratch as i32);
        c.i32_const(1);
        c.i32_const((scratch + 8) as i32);
        c.call(imports.fd_read);
        c.local_tee(9);
        c.if_();
        fail(&mut c, true);
        c.end();
        c.i32_const((scratch + 8) as i32);
        c.i32_load(0);
        c.local_tee(6);
        c.i32_eqz();
        c.br_if(1);
        // Each byte read must be ASCII.
        c.i32_const(0);
        c.local_set(8);
        c.block();
        c.loop_();
        c.local_get(8);
        c.local_get(6);
        c.i32_ge_u();
        c.br_if(1);
        c.local_get(7);
        c.local_get(8);
        c.i32_add();
        c.i32_load8_u(0);
        c.i32_const(0x80);
        c.i32_ge_u();
        c.if_();
        c.local_get(4);
        c.call(imports.fd_close);
        c.drop();
        c.i64_const(-NOT_ASCII);
        c.local_get(5);
        c.i64_sub();
        c.local_get(8);
        c.i64_extend_i32_u();
        c.i64_sub();
        c.return_();
        c.end();
        c.local_get(8);
        c.i32_const(1);
        c.i32_add();
        c.local_set(8);
        c.br(0);
        c.end();
        c.end();
        c.local_get(5);
        c.local_get(6);
        c.i64_extend_i32_u();
        c.i64_add();
        c.local_set(5);
        c.br(0);
        c.end();
        c.end();
        c.local_get(4);
        c.call(imports.fd_close);
        c.drop();
        c.local_get(5);
        c.end();
        self.m
            .define(f, vec![I32, I64, I32, I32, I32, I32], c.bytes);
        self.read_file = Some((f, piece));
        (f, piece)
    }
}

impl FnGen<'_, '_> {
    /// `read_file(name)` (text as long as the file, LN-195) or
    /// `file_length(name)`, with the VM's checks: the file is read, and
    /// all ASCII.
    pub(super) fn read_file(&mut self, b: B, at: u32) -> G<()> {
        let span = self.span(at);
        let Some(imports) = self.g.file_imports else {
            unreachable!("imported for a program that reads a file")
        };
        let o = self.operand(at, 0);
        let name = match &self.ir().code[o as usize] {
            Op::Const(k) => match &self.ir().consts[*k as usize] {
                v @ Value::Array(_) => v.display(),
                _ => return Err(unsupported(span, "this file name")),
            },
            _ => return Err(unsupported(span, "a file name made when running")),
        };
        // The text it is read into: the place it is stored in, which
        // holds as many characters as it can.
        let cap = if matches!(b, B::ReadFile) {
            let c = self
                .consumer
                .get(&at)
                .copied()
                .ok_or_else(|| unsupported(span, "`read_file` here"))?;
            let slot = match &self.ir().code[c as usize] {
                Op::Declare(s, _) | Op::Store(s) => *s,
                _ => return Err(unsupported(span, "`read_file` here")),
            };
            match self.slot_shape(slot) {
                Some(Shape::Text(Some(cap))) => Some(cap),
                _ => {
                    return Err(unsupported(
                        span,
                        "`read_file` into anything but text of a known capacity",
                    ))
                }
            }
        } else {
            None
        };
        self.no_objects_here(at, "`read_file`")?;
        self.code.drop();
        let (f, piece) = self.g.read_file_rt(imports);
        let at_name = self.g.statics.bytes(name.as_bytes());
        let buf = match cap {
            Some(cap) => Some(self.static_object(&Shape::Text(Some(cap.max(1))), span)?),
            None => None,
        };
        self.code.i32_const(at_name as i32);
        self.code.i32_const(name.len() as i32);
        match buf {
            Some(buf) => {
                self.code.i32_const(buf as i32 + 8);
                self.code.i32_const(cap.unwrap_or(0).max(1) as i32);
            }
            None => {
                self.code.i32_const(piece as i32);
                self.code.i32_const(PIECE as i32);
            }
        }
        self.code.call(f);
        let r = self.temp(Val::I64, 245);
        let e = self.temp(Val::I64, 246);
        self.code.local_set(r);
        // A WASI error: its words where they are known.
        self.code.local_get(r);
        self.code.i64_const(0);
        self.code.i64_lt_s();
        self.code.local_get(r);
        self.code.i64_const(-NOT_ASCII);
        self.code.i64_gt_s();
        self.code.i32_and();
        self.code.if_();
        self.code.i64_const(-1);
        self.code.local_get(r);
        self.code.i64_sub();
        self.code.local_set(e);
        let shown = name.trim_end_matches(' ').to_string();
        for (code, words) in ERRORS {
            let msg = crate::value::rt(
                "L1008",
                span,
                format!("cannot read `{shown}`: {words} (WASI error {code})"),
            );
            self.code.local_get(e);
            self.code.i64_const(*code);
            self.code.i64_eq();
            self.stop_if(&msg, &[]);
        }
        let msg = crate::value::rt(
            "L1008",
            span,
            format!("cannot read `{shown}`: WASI error \u{1}d0\u{1}"),
        );
        self.stop(&msg, &[e]);
        self.code.end();
        // A byte that isn't ASCII.
        self.code.local_get(r);
        self.code.i64_const(-NOT_ASCII);
        self.code.i64_le_s();
        self.code.if_();
        self.code.i64_const(-NOT_ASCII);
        self.code.local_get(r);
        self.code.i64_sub();
        self.code.local_set(e);
        let msg = crate::value::rt(
            "L1008",
            span,
            format!("`{name}` is not ASCII (byte \u{1}d0\u{1})"),
        );
        self.stop(&msg, &[e]);
        self.code.end();
        match buf {
            Some(buf) => {
                // The text: every byte read, its capacity the place's.
                self.code.i32_const(buf as i32);
                self.code.local_get(r);
                self.code.i64_store32(0);
                self.code.i32_const(buf as i32);
                self.code.i64_const(i64::from(cap.unwrap_or(0)));
                self.code.i64_store32(4);
                self.code.i32_const(buf as i32);
            }
            None => self.code.local_get(r),
        }
        Ok(())
    }
}
