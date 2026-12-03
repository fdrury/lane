//! Text literals with holes (LN-253): `"Flew {distance__kilometres_i} km"`.
//! The semantics are `crate::collections::holes_text`, which the VM uses:
//! a whole number in decimal, a character as it is, and text without its
//! padding (R21).
//!
//! Written by `write_output` or `write_error`, each part is written in
//! turn, so nothing is built. Used as a value, the text is built in fresh
//! storage of the literal's longest length (`cap`, worked out when
//! compiling), filled with spaces first, so it is padded as text is.

use super::*;
use crate::formats::{Plan, Shown};
use crate::native::format_runtime::RAW;

//// A part of a text with holes: written text, or the instruction that
/// gives a hole's value, with the hole's bakery format if it names one.
pub(super) enum HolePart {
    Text(String),
    /// A hole's value, and the N of its fixed-point delta 1/N (0: not
    /// fixed point, LN-108).
    Value(X, u64),
    Formatted(X, Plan),
}

impl<'p> Cg<'p> {
    /// The parts of the text with holes `x` (an IR `Holes`), in order.
    fn hole_parts(&self, x: X) -> Vec<HolePart> {
        let Op::Holes(id) = self.op(x) else {
            unreachable!("text with holes")
        };
        let mut values = self.argv(x).into_iter();
        let mut plans = self.ir.hole_plans[*id as usize].iter();
        let (texts, _, dens) = &self.ir.holes[*id as usize];
        let mut dens = dens.iter().copied();
        texts
            .iter()
            .map(|p| match p {
                Some(t) => HolePart::Text(t.clone()),
                None => {
                    let value = values.next().expect("a hole");
                    let den = dens.next().unwrap_or(0);
                    match plans.next() {
                        Some(Some(plan)) => HolePart::Formatted(value, plan.clone()),
                        _ => HolePart::Value(value, den),
                    }
                }
            })
            .collect()
    }

    /// A hole shown with a bakery format (LN-484), `formats::show`: its
    /// raw text (from `fmt_i64`, `fmt_radix`, `fmt_ratio`, `fmt_f64`, or
    /// the text itself), then `fmt_apply` into the destination that
    /// `dest` loads into r9. Leaves rax one past the last character.
    fn hole_formatted(&mut self, h: X, plan: &Plan, dest: impl Fn(&mut Self)) -> CR<()> {
        let (raw, _) = self.fmt.buffers(&mut self.img);
        let (start, end) = (self.temp(), self.temp());
        let kind = if self.hole_is_text(h)? {
            let (p, n) = self.hole_text(h)?;
            self.a.load(W64, Rcx, p.mem(0));
            self.a.load(W64, Rdx, n.mem(0));
            self.a.call(self.rt.text_size);
            self.a.load(W64, Rcx, p.mem(0));
            self.a.store(W64, start.mem(0), Rcx);
            self.a.alu_rr(Alu::Add, W64, Rcx, Rax);
            self.a.store(W64, end.mem(0), Rcx);
            Shown::Text
        } else {
            let v = self.expr(h)?;
            match v.sc {
                Sc::Char => {
                    self.a.store8(Mem::Symbol(raw, 0), Rax);
                    self.a.lea(Rcx, Mem::Symbol(raw, 0));
                    self.a.store(W64, start.mem(0), Rcx);
                    self.a.lea(Rcx, Mem::Symbol(raw, 1));
                    self.a.store(W64, end.mem(0), Rcx);
                    Shown::Text
                }
                Sc::Int => {
                    match plan.convert {
                        Some((num, add, den)) => {
                            let places = i64::from(plan.places.unwrap_or(0));
                            let record: Vec<u8> = [num, add, den, places]
                                .iter()
                                .flat_map(|n| n.to_le_bytes())
                                .collect();
                            let record = self.string(&record);
                            self.a.mov_rr(W64, Rcx, Rax);
                            self.a.lea(Rdx, Mem::Symbol(record, 0));
                            self.a.lea(R8, Mem::Symbol(raw, 0));
                            self.a.call(self.fmt.ratio);
                            self.a.store(W64, end.mem(0), Rax);
                            self.a.lea(Rcx, Mem::Symbol(raw, 0));
                            self.a.store(W64, start.mem(0), Rcx);
                        }
                        None => {
                            self.a.mov_rr(W64, Rcx, Rax);
                            self.a.lea(Rdx, Mem::Symbol(raw, RAW));
                            if plan.base == 10 {
                                self.a.call(self.rt.fmt_i64);
                            } else {
                                self.imm(R8, i64::from(plan.base));
                                self.a.call(self.fmt.radix);
                            }
                            self.a.store(W64, start.mem(0), Rax);
                            self.a.lea(Rcx, Mem::Symbol(raw, RAW));
                            self.a.store(W64, end.mem(0), Rcx);
                        }
                    }
                    Shown::Whole
                }
                // Its exact decimal (`floats::show`), every digit; a binary32
                // float is held as the binary64 equal to it (LN-620).
                Sc::Float | Sc::Float32 => {
                    let text = self.rt.float_text;
                    self.a.mov_rr(W64, Rcx, Rax);
                    self.a.lea(Rdx, Mem::Symbol(text, 0));
                    self.a.call(self.rt.fmt_f64);
                    self.a.store(W64, end.mem(0), Rax);
                    self.a.lea(Rcx, Mem::Symbol(text, 0));
                    self.a.store(W64, start.mem(0), Rcx);
                    Shown::Float
                }
                other => {
                    return Err(unsupported(
                        self.sp(h),
                        format!(
                            "a format shows a whole number, a float, a character, or text, not {}",
                            other.describe()
                        ),
                    ))
                }
            }
        };
        let spec = self.string(&plan.spec(kind).bytes());
        dest(self);
        self.a.load(W64, Rcx, start.mem(0));
        self.a.load(W64, Rdx, end.mem(0));
        self.a.lea(R8, Mem::Symbol(spec, 0));
        self.a.call(self.fmt.apply);
        Ok(())
    }

    /// `write_output(...)` or `write_error(...)` of a literal with holes:
    /// every part, exactly.
    pub(super) fn holes_write(&mut self, error: bool, x: X) -> CR<()> {
        for part in self.hole_parts(x) {
            match part {
                HolePart::Text(t) => {
                    let sym = self.string(t.as_bytes());
                    self.a.lea(Rcx, Mem::Symbol(sym, 0));
                    self.imm(Rdx, t.len() as i64);
                    self.holes_out(error);
                }
                // Laid out in the format runtime's buffer, then written.
                HolePart::Formatted(h, plan) => {
                    let (_, out) = self.fmt.buffers(&mut self.img);
                    self.hole_formatted(h, &plan, |cg| cg.a.lea(R9, Mem::Symbol(out, 0)))?;
                    self.a.lea(Rcx, Mem::Symbol(out, 0));
                    self.a.mov_rr(W64, Rdx, Rax);
                    self.a.alu_rr(Alu::Sub, W64, Rdx, Rcx);
                    self.holes_out(error);
                }
                HolePart::Value(h, _) if self.hole_is_text(h)? => {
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
                // A 128-bit whole number's decimal (LN-1403).
                HolePart::Value(h, _) if self.ir.ty(h).present() == &Type::Wide => {
                    let o = self.wide_obj(h)?;
                    self.wide_text(&o);
                    self.a.mov_rr(W64, Rcx, Rax);
                    self.a.alu_rr(Alu::Sub, W64, Rdx, Rax);
                    self.holes_out(error);
                }
                // A fixed-point value's exact decimal (`fixed::show`).
                HolePart::Value(h, den) if den > 0 => {
                    self.expr(h)?;
                    let text = self.rt.float_text;
                    self.a.mov_rr(W64, Rcx, Rax);
                    self.a.lea(Rdx, Mem::Symbol(text, 0));
                    self.fixed_args(den);
                    self.a.call(self.rt.fmt_fixed);
                    self.a.lea(Rcx, Mem::Symbol(text, 0));
                    self.a.mov_rr(W64, Rdx, Rax);
                    self.a.alu_rr(Alu::Sub, W64, Rdx, Rcx);
                    self.holes_out(error);
                }
                HolePart::Value(h, _) => {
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
                        // Its exact decimal (`floats::show`).
                        Sc::Float | Sc::Float32 if error => {
                            let text = self.rt.float_text;
                            self.a.mov_rr(W64, Rcx, Rax);
                            self.a.lea(Rdx, Mem::Symbol(text, 0));
                            self.a.call(self.rt.fmt_f64);
                            self.a.lea(Rcx, Mem::Symbol(text, 0));
                            self.a.mov_rr(W64, Rdx, Rax);
                            self.a.alu_rr(Alu::Sub, W64, Rdx, Rcx);
                            self.holes_out(true);
                        }
                        Sc::Float | Sc::Float32 => {
                            self.a.mov_rr(W64, Rcx, Rax);
                            self.a.call(self.rt.out_f64);
                        }
                        other => {
                            return Err(unsupported(
                                self.sp(h),
                                format!(
                                    "a hole shows a whole number, a float, a character, or text, not {}",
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

    /// r8, r10 = the N of a delta 1/N and its p places, for `fmt_fixed`
    /// (LN-108).
    pub(super) fn fixed_args(&mut self, den: u64) {
        self.imm(R8, den as i64);
        self.imm(R10, i64::from(crate::fixed::places(den)));
    }

    /// Whether a hole holds text: an array of characters, or a named text
    /// kept as one value (a field, an item, or a nullable one known
    /// present, whose characters start at offset 0).
    fn hole_is_text(&mut self, h: X) -> CR<bool> {
        Ok(match self.shape(h)? {
            Shape::Array => true,
            Shape::Obj(s) => self.text_len(s).is_some(),
            _ => false,
        })
    }

    /// A text hole as (slot holding its address, slot holding its length).
    fn hole_text(&mut self, h: X) -> CR<(Loc, Loc)> {
        let r = self.arr(h)?;
        if r.dims.len() != 1 || r.elem != Sc::Char {
            return Err(unsupported(
                self.sp(h),
                "a hole shows text, not another array",
            ));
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
                self.sp(h),
                "a hole of text with steps of its own and a length known only when the program runs is not supported natively yet",
            ));
        };
        let copy = self.temp_array(Sc::Char, &[n.max(1)], self.sp(h))?;
        self.copy_array(&r, &copy, self.sp(h), StoreMode::Declare)?;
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

    /// A literal with holes as a value: text of capacity `cap` holding the
    /// characters the parts give (LN-195), and the slot holding how many
    /// that is (for a process built-in, which takes them exactly).
    pub(super) fn holes_value(&mut self, x: X, id: u32) -> CR<(ArrRef, Loc)> {
        let (span, cap) = (self.sp(x), self.ir.holes[id as usize].1);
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
        self.a.store(W64, cursor.mem(0), Rdi);
        for part in self.hole_parts(x) {
            match part {
                HolePart::Text(t) => {
                    let sym = self.string(t.as_bytes());
                    self.a.lea(Rsi, Mem::Symbol(sym, 0));
                    self.imm(Rcx, t.len() as i64);
                }
                // Laid out in place: the literal's length counts the
                // format's longest text (`formats::whole_len` and kin).
                HolePart::Formatted(h, plan) => {
                    self.hole_formatted(h, &plan, |cg| cg.a.load(W64, R9, cursor.mem(0)))?;
                    self.a.store(W64, cursor.mem(0), Rax);
                    continue;
                }
                HolePart::Value(h, _) if self.hole_is_text(h)? => {
                    let (p, n) = self.hole_text(h)?;
                    self.a.load(W64, Rsi, p.mem(0));
                    self.a.load(W64, Rcx, n.mem(0));
                }
                // A 128-bit whole number's decimal (LN-1403).
                HolePart::Value(h, _) if self.ir.ty(h).present() == &Type::Wide => {
                    let o = self.wide_obj(h)?;
                    self.wide_text(&o);
                    self.a.mov_rr(W64, Rsi, Rax);
                    self.a.mov_rr(W64, Rcx, Rdx);
                    self.a.alu_rr(Alu::Sub, W64, Rcx, Rax);
                }
                // A fixed-point value's exact decimal, written in place.
                HolePart::Value(h, den) if den > 0 => {
                    self.expr(h)?;
                    self.a.mov_rr(W64, Rcx, Rax);
                    self.a.load(W64, Rdx, cursor.mem(0));
                    self.fixed_args(den);
                    self.a.call(self.rt.fmt_fixed);
                    self.a.store(W64, cursor.mem(0), Rax);
                    continue;
                }
                HolePart::Value(h, _) => {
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
                        // Its exact decimal, written in place.
                        Sc::Float | Sc::Float32 => {
                            self.a.mov_rr(W64, Rcx, Rax);
                            self.a.load(W64, Rdx, cursor.mem(0));
                            self.a.call(self.rt.fmt_f64);
                            self.a.store(W64, cursor.mem(0), Rax);
                            continue;
                        }
                        other => {
                            return Err(unsupported(
                                self.sp(h),
                                format!(
                                    "a hole shows a whole number, a float, a character, or text, not {}",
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
        // Text of capacity `cap`, holding the characters the parts gave
        // (LN-195).
        let text = ArrRef {
            base: r.base,
            elem: Sc::Char,
            dims: vec![DimV::At(used)],
            steps: None,
            text: Some(DimV::K(cap as u64)),
        };
        Ok((text, used))
    }
}
