//! The process built-ins (design notes 13.10): arguments, standard input
//! and output as bytes, files opened, created, or appended to by name and
//! written, and the current folder. The semantics are those of
//! `crate::process`, which the VM uses; the routines are in
//! `native/io_runtime.rs`. (The exit status is the main procedure's result,
//! `runtime.rs`.)
//!
//! `argument(k)` is a view of the argument's bytes: a pointer to a buffer
//! of its own call site, which it is copied into, and its length.
//! `open_file`, `create_file`, `append_file`, `read_chunk`, `write_file`,
//! and `current_folder` give an outcome of the language's recipe
//! (`Open_Result`, `Read_Result`, `Write_Result`, and `Folder_Result`,
//! lowered to records): it is zeroed, then filled in place, so its bytes
//! are canonical (a null payload is zero bytes).

use super::*;
use crate::process::{CHUNK, FOLDER};

/// The process built-ins used as statements.
pub(super) fn is_statement(norm: &str) -> bool {
    matches!(norm, "write_output" | "write_error" | "close_file")
}

impl<'p> Cg<'p> {
    /// The routines are emitted only for programs that call them.
    pub(super) fn io_routine(&mut self, pick: fn(&IoRuntime) -> Label) -> Label {
        self.io.used = true;
        pick(&self.io)
    }

    /// The language's record type `norm` (lowercased), laid out.
    pub(super) fn io_type(&mut self, norm: &str, span: Span) -> CR<Sc> {
        self.record_type(norm, span)?
            .ok_or_else(|| unsupported(span, format!("`{norm}` is not a record")))
    }

    /// The offset of field `norm` of record `sc`.
    fn io_field(&self, sc: Sc, norm: &str) -> i32 {
        self.fields(sc)
            .into_iter()
            .find(|f| f.norm == norm)
            .map(|f| f.offset as i32)
            .unwrap_or_else(|| panic!("the language's recipe declares `{norm}`"))
    }

    /// `argument_count()` and `standard_input()`: a whole number in rax.
    pub(super) fn io_scalar(&mut self, name: &str) -> Option<Val> {
        let routine = match name {
            "argument_count" => self.io_routine(|io| io.arg_count),
            "standard_input" => self.io_routine(|io| io.stdin),
            _ => return None,
        };
        self.a.call(routine);
        Some(Val::of(Sc::Int))
    }

    /// A process built-in as a statement.
    pub(super) fn io_statement(&mut self, name: &str, args: &[X], span: Span) -> CR<()> {
        let arg = args[0];
        match name {
            "write_output" | "write_error" => self.io_write(name == "write_error", arg),
            "close_file" => {
                let v = self.expr(arg)?;
                if v.sc != Sc::Int {
                    return Err(unsupported(self.sp(arg), "a file is a whole number"));
                }
                self.a.mov_rr(W64, Rcx, Rax);
                let close = self.io_routine(|io| io.close);
                self.a.call(close);
                Ok(())
            }
            _ => Err(unsupported(span, "not a process built-in")),
        }
    }

    /// `write_output(value)` or `write_error(value)`: bytes or text (every
    /// item, as it is), a character or a byte, or a number in decimal.
    fn io_write(&mut self, error: bool, arg: X) -> CR<()> {
        if let Op::Holes(_) = self.op(arg) {
            return self.holes_write(error, arg);
        }
        if self.shape(arg)? == Shape::Array {
            let (p, n) = self.bytes_arg(arg)?;
            self.a.load(W64, Rcx, p.mem(0));
            self.a.load(W64, Rdx, n.mem(0));
            let routine = if error {
                self.io_routine(|io| io.err_out)
            } else {
                self.rt.out
            };
            self.a.call(routine);
            return Ok(());
        }
        let v = self.expr(arg)?;
        match v.sc {
            Sc::Int => {
                self.a.mov_rr(W64, Rcx, Rax);
                let routine = if error {
                    self.io_routine(|io| io.err_i64)
                } else {
                    self.rt.out_i64
                };
                self.a.call(routine);
            }
            // Its exact decimal (`floats::show`), as in a hole.
            Sc::Float | Sc::Float32 if error => {
                let text = self.rt.float_text;
                self.a.mov_rr(W64, Rcx, Rax);
                self.a.lea(Rdx, Mem::Symbol(text, 0));
                self.a.call(self.rt.fmt_f64);
                self.a.lea(Rcx, Mem::Symbol(text, 0));
                self.a.mov_rr(W64, Rdx, Rax);
                self.a.alu_rr(Alu::Sub, W64, Rdx, Rcx);
                let err_out = self.io_routine(|io| io.err_out);
                self.a.call(err_out);
            }
            Sc::Float | Sc::Float32 => {
                self.a.mov_rr(W64, Rcx, Rax);
                self.a.call(self.rt.out_f64);
            }
            Sc::Char | Sc::Bits(0) | Sc::Bits(8) => {
                if error {
                    let byte = self.temp();
                    self.a.store(W64, byte.mem(0), Rax);
                    self.a.lea(Rcx, byte.mem(0));
                    self.a.mov_ri(W32, Rdx, 1);
                    let err_out = self.io_routine(|io| io.err_out);
                    self.a.call(err_out);
                } else {
                    self.a.mov_rr(W64, Rcx, Rax);
                    self.a.call(self.rt.out_byte);
                }
            }
            other => {
                return Err(unsupported(
                    self.sp(arg),
                    format!(
                        "`write_output` takes bytes, text, a character, or a number, not {}",
                        other.describe()
                    ),
                ))
            }
        }
        Ok(())
    }

    /// Bytes or text as (slot holding its address, slot holding its
    /// length): every item of a one-dimensional `bits8` or character array
    /// or view (padding too), or a single character or byte.
    pub(super) fn bytes_arg(&mut self, e: X) -> CR<(Loc, Loc)> {
        if let Op::Holes(id) = *self.op(e) {
            // Taken exactly, as the parts filled it (LN-253).
            let (r, used) = self.holes_value(e, id)?;
            let p = self.temp();
            self.addr_of(Rcx, r.base);
            self.a.store(W64, p.mem(0), Rcx);
            return Ok((p, used));
        }
        let (p, n) = (self.temp(), self.temp());
        if self.shape(e)? == Shape::Array {
            let r = self.arr(e)?;
            if !matches!(r.elem, Sc::Char | Sc::Bits(8)) || r.dims.len() != 1 {
                return Err(unsupported(
                    self.sp(e),
                    "bytes (`bits8`) or text are needed here",
                ));
            }
            self.needs_rows(&r, self.sp(e), "writing")?;
            self.addr_of(Rcx, r.base);
            self.a.store(W64, p.mem(0), Rcx);
            self.dim(Rdx, r.dims[0]);
            self.a.store(W64, n.mem(0), Rdx);
        } else {
            let v = self.expr(e)?;
            if !matches!(v.sc, Sc::Char | Sc::Bits(0) | Sc::Bits(8)) {
                return Err(unsupported(
                    self.sp(e),
                    "bytes (`bits8`) or text are needed here",
                ));
            }
            let byte = self.temp();
            self.a.store(W64, byte.mem(0), Rax);
            self.a.lea(Rax, byte.mem(0));
            self.a.store(W64, p.mem(0), Rax);
            self.a.store_imm(W64, n.mem(0), 1);
        }
        Ok((p, n))
    }

    /// `open_file(path)` (or `create_file`, `append_file`),
    /// `read_chunk(file)`, `write_file(file, bytes)`, or `current_folder()`,
    /// built in `dest` (or a temporary).
    pub(super) fn io_obj_call(
        &mut self,
        norm: &str,
        args: &[X],
        span: Span,
        dest: Option<ABase>,
    ) -> CR<Called> {
        let ty = crate::builtins::typed_result(norm).expect("a typed built-in");
        let sc = self.io_type(ty, span)?;
        // The arguments first, in order, as the VM evaluates them.
        let t = self.temp();
        let path = if matches!(norm, "open_file" | "create_file" | "append_file") {
            Some(self.bytes_arg(args[0])?)
        } else if norm == "current_folder" {
            None
        } else {
            let v = self.expr(args[0])?;
            if v.sc != Sc::Int {
                return Err(unsupported(
                    self.sp(args[0]),
                    "a whole number is needed here",
                ));
            }
            self.a.store(W64, t.mem(0), Rax);
            None
        };
        let bytes = if norm == "write_file" {
            Some(self.bytes_arg(args[1])?)
        } else {
            None
        };
        let dst = match dest {
            Some(d) => d,
            None => ABase::At(self.temp_obj(sc, span)?),
        };
        match norm {
            "open_file" | "create_file" | "append_file" => {
                let (p, n) = path.expect("a path");
                self.zero(dst, sc.size() as u64);
                self.a.load(W64, Rcx, p.mem(0));
                self.a.load(W64, Rdx, n.mem(0));
                let open = match norm {
                    "open_file" => self.io_routine(|io| io.open),
                    "create_file" => self.io_routine(|io| io.create),
                    _ => self.io_routine(|io| io.append),
                };
                self.a.call(open);
                let file = self.io_field(sc, "file__count_i");
                let error = self.io_field(sc, "open_error__file_error");
                self.io_opened(dst, file, error);
            }
            "write_file" => {
                let (p, n) = bytes.expect("the bytes");
                let error = self.io_field(sc, "write_error__file_error");
                self.zero(dst, sc.size() as u64);
                self.a.load(W64, Rcx, t.mem(0));
                self.a.load(W64, Rdx, p.mem(0));
                self.a.load(W64, R8, n.mem(0));
                let write = self.io_routine(|io| io.write);
                self.a.call(write);
                // WRITTEN (0, already zero), or FAILED (1) with its error.
                self.io_failed(dst, error);
            }
            "current_folder" => {
                let bytes = self.io_field(sc, "folder__byte");
                let size = self.io_field(sc, "folder_size__count_i");
                let error = self.io_field(sc, "folder_error__file_error");
                self.zero(dst, sc.size() as u64);
                self.addr_of(Rcx, dst);
                self.a.alu_ri(Alu::Add, W64, Rcx, bytes);
                self.a.mov_ri(W32, Rdx, FOLDER as i32);
                let folder = self.io_routine(|io| io.folder);
                self.a.call(folder);
                // FOUND (0) with the size, or FAILED (1) with its error.
                let failed = self.a.new_label();
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::S, failed);
                self.addr_of(Rcx, dst);
                self.a.store(W64, Mem::Base(Rcx, size), Rax);
                self.a.bind(failed);
                self.io_failed(dst, error);
            }
            _ => {
                let bytes = self.io_field(sc, "data__byte");
                let size = self.io_field(sc, "size__count_i");
                let error = self.io_field(sc, "read_error__file_error");
                self.zero(dst, sc.size() as u64);
                self.a.load(W64, Rcx, t.mem(0));
                self.addr_of(Rdx, dst);
                self.a.alu_ri(Alu::Add, W64, Rdx, bytes);
                self.a.mov_ri(W32, R8, CHUNK as i32);
                let read = self.io_routine(|io| io.read);
                self.a.call(read);
                // DATA (0) with the size; at the end (0 bytes), ENDED (1);
                // FAILED (2) with its error.
                let (failed, ended, done) =
                    (self.a.new_label(), self.a.new_label(), self.a.new_label());
                self.a.test_rr(W64, Rax, Rax);
                self.a.jcc(Cond::S, failed);
                self.a.jcc(Cond::E, ended);
                self.addr_of(Rcx, dst);
                self.a.store(W64, Mem::Base(Rcx, size), Rax);
                self.a.jmp(done);
                self.a.bind(ended);
                self.addr_of(Rcx, dst);
                self.a.store_imm(W32, Mem::Base(Rcx, 0), 1);
                self.a.jmp(done);
                self.a.bind(failed);
                self.addr_of(Rcx, dst);
                self.a.store_imm(W32, Mem::Base(Rcx, 0), 2);
                self.a.store(W32, Mem::Base(Rcx, error), Rdx);
                self.a.bind(done);
            }
        }
        Ok(Called::Obj(ObjRef { base: dst, sc }))
    }

    /// After a routine: if it failed (rax negative), member 1 (FAILED) with
    /// the error in rdx (a choice, 4 bytes) at offset `error`, and then on
    /// to after this; otherwise nothing changes.
    fn io_failed(&mut self, dst: ABase, error: i32) {
        let done = self.a.new_label();
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::Ns, done);
        self.addr_of(Rcx, dst);
        self.a.store_imm(W32, Mem::Base(Rcx, 0), 1);
        self.a.store(W32, Mem::Base(Rcx, error), Rdx);
        self.a.bind(done);
    }

    /// After `open`: OPENED (member 0) with the file in rax at offset
    /// `file`, or FAILED (member 1) with the error in rdx (a choice, 4
    /// bytes) at offset `error`.
    fn io_opened(&mut self, dst: ABase, file: i32, error: i32) {
        let (failed, done) = (self.a.new_label(), self.a.new_label());
        self.a.test_rr(W64, Rax, Rax);
        self.a.jcc(Cond::S, failed);
        self.addr_of(Rcx, dst);
        self.a.store(W64, Mem::Base(Rcx, file), Rax);
        self.a.jmp(done);
        self.a.bind(failed);
        self.addr_of(Rcx, dst);
        self.a.store_imm(W32, Mem::Base(Rcx, 0), 1);
        self.a.store(W32, Mem::Base(Rcx, error), Rdx);
        self.a.bind(done);
    }

    /// `argument(k)`: a view of the argument's bytes, copied into a buffer
    /// of this call site's own (static memory: no recursion, R5, and a view
    /// is read where it is written, so the buffer's last view is no longer
    /// read when the call site runs again).
    pub(super) fn io_argument(&mut self, args: &[X], x: X) -> CR<ArrRef> {
        let span = self.sp(x);
        if self.f.cycle.is_some() {
            // A recursive call from inside the routine could fill this
            // call site's one buffer while a view of it is still read.
            return Err(unsupported(
                span,
                "`argument` in a recursive routine isn't compiled natively yet: its buffer is one per call site (LN-777)",
            ));
        }
        let v = self.expr(args[0])?;
        if v.sc != Sc::Int {
            return Err(unsupported(
                self.sp(args[0]),
                "a whole number is needed here",
            ));
        }
        let t = self.temp();
        self.a.store(W64, t.mem(0), Rax);
        let buffer = self.img.bss(CHUNK as u32, 16);
        let length = self.temp();
        // The position must name an argument (the VM's message).
        let msg = format!(
            "argument {} doesn't exist: the program has {} argument(s)",
            ph('d', 0),
            ph('d', 1)
        );
        let d = Diagnostic::error("L1001", span, msg)
            .with_help("argument positions count from 0; check `argument_count()` first");
        let fail = self.rt.fail;
        if !self.proved_at(x, CheckKind::Index, "L1001 argument") {
            // r8 holds the count when the stub is reached.
            let missing = self.stub(&d, fail, vec![Pre::Load(Rdx, t)]);
            let count = self.io_routine(|io| io.arg_count);
            self.a.call(count);
            self.a.mov_rr(W64, R8, Rax);
            self.a.load(W64, Rax, t.mem(0));
            self.a.test_rr(W64, Rax, Rax);
            self.a.jcc(Cond::S, missing);
            self.a.cmp_rr(W64, Rax, R8);
            self.a.jcc(Cond::Ge, missing);
        }
        self.a.load(W64, Rcx, t.mem(0));
        self.a.lea(Rdx, Mem::Symbol(buffer, 0));
        let copy = self.io_routine(|io| io.arg_copy);
        self.a.call(copy);
        let msg = format!("argument {} is longer than 65_536 bytes", ph('d', 0));
        let long = self.fail_stub("L1011", span, &msg, vec![Pre::Load(Rdx, t)]);
        self.a.cmp_ri(W64, Rax, -1);
        self.a.jcc(Cond::E, long);
        self.a.store(W64, length.mem(0), Rax);
        Ok(ArrRef {
            base: ABase::At(Loc::Sym(buffer, 0)),
            elem: Sc::Bits(8),
            dims: vec![DimV::At(length)],
            steps: None,
            text: None,
        })
    }
}
