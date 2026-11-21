//! Text literals with holes (LN-253): `"Flew {distance__kilometres_i} km"`.
//! The semantics are `crate::collections::holes_text`, which the VM and the
//! tree-walker share: a whole number in decimal, a character as it is, and
//! text without its padding (R21).
//!
//! Written by `write_output` or `write_error`, each part is written in
//! turn, so nothing is built. Used as a value, the text is built in fresh
//! storage of the literal's longest length (`cap`, worked out when
//! compiling), filled with spaces first, so it is padded as text is.

use super::*;

impl<'p> Cg<'p> {
    /// `write_output(...)` or `write_error(...)` of a literal with holes:
    /// every part, exactly.
    pub(super) fn holes_write(&mut self, error: bool, parts: &'p [HolePart]) -> CR<()> {
        for part in parts {
            match part {
                HolePart::Text(t) => {
                    let sym = self.string(t.as_bytes());
                    self.a.lea(Rcx, Mem::Symbol(sym, 0));
                    self.imm(Rdx, t.len() as i64);
                    self.holes_out(error);
                }
                HolePart::Value(h) if self.hole_is_text(h)? => {
                    let (p, n) = self.hole_text(h)?;
                    self.a.load(W64, Rcx, p.mem(0));
                    self.a.load(W64, Rdx, n.mem(0));
                    // Text without its padding (R21).
                    if error {
                        self.a.call(self.rt.text_size);
                        self.a.mov_rr(W64, Rdx, Rax);
                        self.holes_out(true);
                    } else {
                        self.a.call(self.rt.out_text);
                    }
                }
                HolePart::Value(h) => {
                    let v = self.expr(h)?;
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
                        Sc::Char => {
                            let byte = self.temp();
                            self.a.store(W64, byte.mem(0), Rax);
                            self.a.lea(Rcx, byte.mem(0));
                            self.a.mov_ri(W32, Rdx, 1);
                            self.holes_out(error);
                        }
                        other => {
                            return Err(unsupported(
                                h.span,
                                format!(
                                    "a hole shows a whole number, a character, or text, not {}",
                                    other.describe()
                                ),
                            ))
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether a hole holds text: an array of characters, or a named text
    /// kept as one value (a field, an item, or a nullable one known
    /// present, whose characters start at offset 0).
    fn hole_is_text(&mut self, h: &'p Expr) -> CR<bool> {
        Ok(match self.shape(h)? {
            Shape::Array => true,
            Shape::Obj(s) => self.text_len(s).is_some(),
            _ => false,
        })
    }

    /// A text hole as (slot holding its address, slot holding its length).
    fn hole_text(&mut self, h: &'p Expr) -> CR<(Loc, Loc)> {
        if let Shape::Obj(s) = self.shape(h)? {
            let n = self.text_len(s).expect("checked by hole_is_text");
            let o = self.obj(h)?;
            let (p, len) = (self.temp(), self.temp());
            self.addr_of(Rcx, o.base);
            self.a.store(W64, p.mem(0), Rcx);
            self.a.store_imm(W64, len.mem(0), n as i32);
            return Ok((p, len));
        }
        let r = self.arr(h)?;
        if r.dims.len() != 1 || r.elem != Sc::Char {
            return Err(unsupported(h.span, "a hole shows text, not another array"));
        }
        if r.steps.is_none() {
            let (p, len) = (self.temp(), self.temp());
            self.addr_of(Rcx, r.base);
            self.a.store(W64, p.mem(0), Rcx);
            self.dim(Rdx, r.dims[0]);
            self.a.store(W64, len.mem(0), Rdx);
            return Ok((p, len));
        }
        // Text with steps of its own (a column, or a row of a block): its
        // characters are copied together first.
        let DimV::K(n) = r.dims[0] else {
            return Err(unsupported(
                h.span,
                "a hole of text with steps of its own and a length known only when the program runs is not supported natively yet",
            ));
        };
        let copy = self.temp_array(Sc::Char, &[n.max(1)], h.span)?;
        self.copy_array(&r, &copy, h.span, StoreMode::Declare)?;
        let (p, len) = (self.temp(), self.temp());
        self.addr_of(Rcx, copy.base);
        self.a.store(W64, p.mem(0), Rcx);
        self.a.store_imm(W64, len.mem(0), n as i32);
        Ok((p, len))
    }

    /// Write rcx = pointer, rdx = length to standard output or error.
    fn holes_out(&mut self, error: bool) {
        let routine = if error {
            self.io_routine(|io| io.err_out)
        } else {
            self.rt.out
        };
        self.a.call(routine);
    }

    /// A literal with holes as a value: text of `cap` characters, padded
    /// with spaces. With `used`, also a slot holding how many characters
    /// the parts filled (for a process built-in, which takes them exactly).
    pub(super) fn holes_value(
        &mut self,
        parts: &'p [HolePart],
        cap: Option<usize>,
        span: Span,
    ) -> CR<(ArrRef, Loc)> {
        let Some(cap) = cap else {
            return Err(unsupported(
                span,
                "the longest text these holes give isn't known when compiling",
            ));
        };
        let r = self.temp_array(Sc::Char, &[cap.max(1) as u64], span)?;
        // Digits of a whole number are formatted backwards into `digits`.
        let digits = self.temp_array(Sc::Char, &[32], span)?;
        let cursor = self.temp();
        self.addr_of(Rdi, r.base);
        self.imm(Rcx, cap as i64);
        self.a.mov_ri(W32, Rax, b' ' as i32);
        self.a.rep_stos(1);
        self.addr_of(Rdi, r.base);
        self.a.store(W64, cursor.mem(0), Rdi);
        for part in parts {
            match part {
                HolePart::Text(t) => {
                    let sym = self.string(t.as_bytes());
                    self.a.lea(Rsi, Mem::Symbol(sym, 0));
                    self.imm(Rcx, t.len() as i64);
                }
                HolePart::Value(h) if self.hole_is_text(h)? => {
                    let (p, n) = self.hole_text(h)?;
                    self.a.load(W64, Rcx, p.mem(0));
                    self.a.load(W64, Rdx, n.mem(0));
                    self.a.call(self.rt.text_size);
                    self.a.mov_rr(W64, Rsi, Rcx);
                    self.a.mov_rr(W64, Rcx, Rax);
                }
                HolePart::Value(h) => {
                    let v = self.expr(h)?;
                    match v.sc {
                        Sc::Int => {
                            self.a.mov_rr(W64, Rcx, Rax);
                            self.addr_of(Rdx, digits.base);
                            self.a.alu_ri(Alu::Add, W64, Rdx, 32);
                            self.a.call(self.rt.fmt_i64);
                            self.a.mov_rr(W64, Rsi, Rax);
                            self.addr_of(Rcx, digits.base);
                            self.a.alu_ri(Alu::Add, W64, Rcx, 32);
                            self.a.alu_rr(Alu::Sub, W64, Rcx, Rax);
                        }
                        Sc::Char => {
                            self.a.load(W64, Rdi, cursor.mem(0));
                            self.a.store8(Mem::Base(Rdi, 0), Rax);
                            self.a.alu_ri(Alu::Add, W64, Rdi, 1);
                            self.a.store(W64, cursor.mem(0), Rdi);
                            continue;
                        }
                        other => {
                            return Err(unsupported(
                                h.span,
                                format!(
                                    "a hole shows a whole number, a character, or text, not {}",
                                    other.describe()
                                ),
                            ))
                        }
                    }
                }
            }
            // rsi = the characters, rcx = how many: copy them on.
            self.a.load(W64, Rdi, cursor.mem(0));
            self.a.rep_movsb();
            self.a.store(W64, cursor.mem(0), Rdi);
        }
        let used = self.temp();
        self.a.load(W64, Rax, cursor.mem(0));
        self.addr_of(Rcx, r.base);
        self.a.alu_rr(Alu::Sub, W64, Rax, Rcx);
        self.a.store(W64, used.mem(0), Rax);
        Ok((r, used))
    }
}
