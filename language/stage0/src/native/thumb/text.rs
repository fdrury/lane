//! The text methods (R85) on the Cortex-M4: `starts_with`, `find`,
//! `find_last` and `parse_integer`, read in place as the VM reads them
//! (`collections::find`, `collections::parse_integer`): a plain scan, the
//! VM's steps. Two routines, emitted once after the program's code when a
//! method needs them (`emit_text_routines`).
//!
//! Text, a character array (of one dimension) and a single character (a
//! text of one, R21) are all read as a pointer to the characters and a
//! count. Compared: GCC's newlib `strstr` and Rust's `str::find` scan the
//! same way for short patterns (Rust moves to Two-Way for long ones);
//! GNAT's `Ada.Strings.Fixed.Index` is a plain scan too.

use super::*;
use crate::builtins::Method;

impl Gen<'_> {
    /// The text routines' labels, made the first time a method needs them.
    fn text_routines(&mut self) -> (Label, Label) {
        if let Some(r) = self.text_rt {
            return r;
        }
        let r = (self.a.new_label(), self.a.new_label());
        self.text_rt = Some(r);
        r
    }

    /// Characters and their count of a text-like value into `ptr` and
    /// `len`; r12 may change. A character is a text of one, kept in the
    /// frame for the call.
    fn text_ptr_len(&mut self, v: &V, d: usize, ptr: Reg, len: Reg, span: Span) -> G<()> {
        match v {
            V::Agg(p, Lay::Text(_)) => {
                self.addr(ptr, *p, 0);
                self.a.ldr(len, ptr, 0);
                self.a.addw(ptr, ptr, 8);
            }
            V::Agg(p, Lay::Arr(e, dims)) if **e == Lay::Sc(Sc::Char) && dims.len() == 1 => {
                self.addr(ptr, *p, 0);
                self.a.mov32(len, dims[0] as u32);
            }
            V::Str(s, n) => {
                self.a.data_address(ptr, *s, 8);
                self.a.mov32(len, *n as u32);
            }
            V::DynText(w) => {
                self.a.ldr(ptr, FP, *w as i64);
                self.a.ldr(len, ptr, 0);
                self.a.addw(ptr, ptr, 8);
            }
            V::Dyn(w, Lay::Sc(Sc::Char), 1) => {
                self.a.ldr(ptr, FP, *w as i64);
                self.a.ldr(len, FP, *w as i64 + 4);
            }
            v if Self::sc_of_v(v) == Some(Sc::Char) => {
                self.load(v, d, ptr, len, span)?;
                let at = self.alloc(4, 4);
                self.a.mem(false, Size::B, ptr, FP, at as i64);
                self.addr(ptr, Place::Frame(at), 0);
                self.a.movw(len, 1);
            }
            _ => return Err(unsupported(span, "a text method of this value")),
        }
        Ok(())
    }

    /// `MethodAt(slot, m, argc)` (`slot` given) or `MethodTop(m, argc)`
    /// on text: the result pushed, a flag or a nullable whole number.
    pub(super) fn text_method(
        &mut self,
        slot: Option<Slot>,
        m: Method,
        ty: &Type,
        span: Span,
    ) -> G<()> {
        let takes_one = match m {
            Method::StartsWith | Method::Find | Method::FindLast => true,
            Method::ParseInteger => false,
            _ => return Err(unsupported(span, format!("the method `{}`", m.name()))),
        };
        let arg = if takes_one { Some(self.pop()) } else { None };
        let receiver = match slot {
            Some(s) => match self.slot_storage(s, span)? {
                SlotLoc::Agg(p, lay) => (V::Agg(p, lay), 0),
                SlotLoc::Dyn(w, lay, rank) => (V::Dyn(w, lay, rank), 0),
                SlotLoc::DynText(w) => (V::DynText(w), 0),
                _ => return Err(unsupported(span, format!("the method `{}` here", m.name()))),
            },
            None => self.pop(),
        };
        let result = self.lay_of(ty, span)?;
        let whole = Lay::Sc(Sc::I64);
        let (find, parse) = self.text_routines();
        if let Some((p, pd)) = &arg {
            self.text_ptr_len(p, *pd, R2, R3, span)?;
        }
        self.text_ptr_len(&receiver.0, receiver.1, R0, R1, span)?;
        if takes_one {
            let mode = match m {
                Method::Find => 0,
                Method::FindLast => 1,
                _ => 2,
            };
            self.a.movw(R12, mode);
            self.a.bl(find);
            // r0:r1 the position, or -1.
            if m == Method::StartsWith {
                self.a.shift_imm(Shift::Lsr, false, R0, R1, 31);
                self.a.alu_imm(Alu::Eor, false, R0, R0, 1);
                self.a.movw(R1, 0);
                self.push_r0(Sc::Flag);
                return Ok(());
            }
            self.a.mvn(R2, R1);
            self.a.shift_imm(Shift::Lsr, false, R2, R2, 31);
            let present = self.a.new_label();
            self.a.cmp_imm(R2, 0);
            self.a.bcond(Cond::Ne, present);
            self.a.movw(R0, 0);
            self.a.movw(R1, 0);
            self.a.bind(present);
        } else {
            // Digits past 64 bits give null, as on the VM: the overflow
            // site the IR records is this routine's answer, not a stop.
            self.asked.borrow_mut().insert("L1009".to_string());
            self.a.bl(parse);
        }
        // r0:r1 the value (0 when absent), r2 the presence.
        if result == whole {
            // Known present (R82).
            self.push_r0(Sc::I64);
            return Ok(());
        }
        if result != Lay::Null(Box::new(whole.clone())) {
            return Err(unsupported(span, format!("the method `{}` here", m.name())));
        }
        let at = self.alloc(16, 8);
        self.a.str(R0, FP, at as i64);
        self.a.str(R1, FP, at as i64 + 4);
        self.a.movw(R3, 0);
        self.a.str(R2, FP, at as i64 + 8);
        self.a.str(R3, FP, at as i64 + 12);
        self.f
            .stack
            .push(V::Agg(Place::Frame(at), Lay::Null(Box::new(whole))));
        Ok(())
    }

    /// The text routines, after the program's code, if a method used them.
    pub fn emit_text_routines(&mut self) {
        let Some((find, parse)) = self.text_rt else {
            return;
        };
        let a = &mut self.a;
        // text_find(r0 = text, r1 = its count, r2 = pattern, r3 = its
        // count, r12 = mode: 0 the first, 1 the last, 2 only at the
        // start) -> r0:r1 the position, or -1.
        a.bind(find);
        a.name_label(find, "lane_text_find");
        let (none, outer, inner, next, found, back) = (
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
        );
        a.push(&[R4, R5, R6, R7, R8, LR]);
        a.cmp(R3, R1);
        a.bcond(Cond::Hi, none);
        // r4 the last start, r5 the start tried.
        a.alu(Alu::Sub, false, R4, R1, R3);
        a.movw(R5, 0);
        a.cmp_imm(R12, 1);
        a.bcond(Cond::Ne, outer);
        a.mov(R5, R4);
        a.bind(outer);
        a.movw(R6, 0);
        a.bind(inner);
        a.cmp(R6, R3);
        a.bcond(Cond::Cs, found);
        a.alu(Alu::Add, false, R7, R0, R5);
        a.mem_reg(true, Size::B, R7, R7, R6, 0);
        a.mem_reg(true, Size::B, R8, R2, R6, 0);
        a.cmp(R7, R8);
        a.bcond(Cond::Ne, next);
        a.addw(R6, R6, 1);
        a.b(inner);
        a.bind(next);
        a.cmp_imm(R12, 2);
        a.bcond(Cond::Eq, none);
        a.cmp_imm(R12, 1);
        a.bcond(Cond::Eq, back);
        a.cmp(R5, R4);
        a.bcond(Cond::Cs, none);
        a.addw(R5, R5, 1);
        a.b(outer);
        a.bind(back);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Eq, none);
        a.subw(R5, R5, 1);
        a.b(outer);
        a.bind(found);
        a.mov(R0, R5);
        a.movw(R1, 0);
        a.pop(&[R4, R5, R6, R7, R8, PC]);
        a.bind(none);
        a.mov32(R0, u32::MAX);
        a.mov(R1, R0);
        a.pop(&[R4, R5, R6, R7, R8, PC]);

        // text_parse(r0 = text, r1 = its count) -> r0:r1 the number (0 if
        // none), r2 1 if there is one: an optional sign and the digits at
        // the start, built negative so the smallest number parses, and no
        // number when they don't fit 64 bits (`collections::parse_whole`).
        a.bind(parse);
        a.name_label(parse, "lane_text_parse");
        let (none, top, end, ok, positive) = (
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
            a.new_label(),
        );
        a.push(&[R4, R5, R6, R7, R8, R9, R10, LR]);
        // r4 the position, r5 negative, r6:r7 the value, r8 the start.
        a.movw(R4, 0);
        a.movw(R5, 0);
        a.movw(R6, 0);
        a.movw(R7, 0);
        a.cmp_imm(R1, 0);
        a.bcond(Cond::Eq, none);
        a.mem(true, Size::B, R3, R0, 0);
        let plus = a.new_label();
        let signs = a.new_label();
        a.cmp_imm(R3, b'-');
        a.bcond(Cond::Ne, plus);
        a.movw(R5, 1);
        a.movw(R4, 1);
        a.b(signs);
        a.bind(plus);
        a.cmp_imm(R3, b'+');
        a.bcond(Cond::Ne, signs);
        a.movw(R4, 1);
        a.bind(signs);
        a.mov(R8, R4);
        a.bind(top);
        a.cmp(R4, R1);
        a.bcond(Cond::Cs, end);
        a.mem_reg(true, Size::B, R3, R0, R4, 0);
        a.subw(R3, R3, u16::from(b'0'));
        a.cmp_imm(R3, 9);
        a.bcond(Cond::Hi, end);
        // Below i64::MIN / 10, or equal to it with a digit above 8: no
        // number.
        const TENTH: i64 = i64::MIN / 10;
        a.mov32(R9, TENTH as u32);
        a.mov32(R10, (TENTH >> 32) as u32);
        a.cmp(R6, R9);
        a.alu(Alu::Sbc, true, R12, R7, R10);
        a.bcond(Cond::Lt, none);
        a.cmp(R6, R9);
        a.bcond(Cond::Ne, ok);
        a.cmp(R7, R10);
        a.bcond(Cond::Ne, ok);
        a.cmp_imm(R3, 8);
        a.bcond(Cond::Hi, none);
        a.bind(ok);
        // value * 10 - digit.
        a.movw(R12, 10);
        a.umull(R9, R10, R6, R12);
        a.mla(R10, R7, R12, R10);
        a.alu(Alu::Sub, true, R6, R9, R3);
        a.alu_imm(Alu::Sbc, false, R7, R10, 0);
        a.addw(R4, R4, 1);
        a.b(top);
        a.bind(end);
        a.cmp(R4, R8);
        a.bcond(Cond::Eq, none);
        a.cmp_imm(R5, 0);
        a.bcond(Cond::Eq, positive);
        a.mov(R0, R6);
        a.mov(R1, R7);
        a.movw(R2, 1);
        a.pop(&[R4, R5, R6, R7, R8, R9, R10, PC]);
        a.bind(positive);
        // i64::MIN has no negation.
        a.cmp_imm(R6, 0);
        let negate = a.new_label();
        a.bcond(Cond::Ne, negate);
        a.mov32(R9, 0x8000_0000);
        a.cmp(R7, R9);
        a.bcond(Cond::Eq, none);
        a.bind(negate);
        a.movw(R12, 0);
        a.alu(Alu::Sub, true, R0, R12, R6);
        a.alu(Alu::Sbc, false, R1, R12, R7);
        a.movw(R2, 1);
        a.pop(&[R4, R5, R6, R7, R8, R9, R10, PC]);
        a.bind(none);
        a.movw(R0, 0);
        a.movw(R1, 0);
        a.movw(R2, 0);
        a.pop(&[R4, R5, R6, R7, R8, R9, R10, PC]);
    }
}
