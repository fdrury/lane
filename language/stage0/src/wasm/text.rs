//! The text methods (R85): `starts_with`, `find`, `find_last` and
//! `parse_integer`, read in place as the VM reads them
//! (`collections::read`).
//!
//! Text and a character array share a layout here: the count in use at
//! offset 0, the characters from offset 8, so one routine reads either. A
//! character where text is wanted is a text of one (`gen::retype`).
//! Compared: Rust's `str::find` and Zig's `std.mem.indexOf` search the
//! same way for short patterns (a plain scan; Rust switches to Two-Way
//! for longer ones); AssemblyScript's `String#indexOf` is a plain scan of
//! UTF-16. A plain scan is what the VM does, so the steps agree.

use super::arrays::Shape;
use super::encode::{Code, Val};
use super::gen::{describe, unsupported, FnGen, G};
use crate::builtins::Method;
use crate::ir::Slot;
use crate::types::Type;

/// The text routines, made when first needed.
#[derive(Clone, Copy)]
pub struct TextRt {
    /// `find(text, pattern, mode) -> i64`: the position, or -1; mode 0
    /// the first, 1 the last, 2 only at the start.
    pub find: u32,
    /// `parse(text) -> (i64, i32)`: the number and whether there was
    /// one.
    pub parse: u32,
}

impl super::gen::Gen<'_> {
    pub fn text_rt(&mut self) -> TextRt {
        if let Some(t) = self.text {
            return t;
        }
        use Val::{I32, I64};
        let find = self.m.declare(&[I32, I32, I32], &[I64], "text_find");
        // Params: 0 text, 1 pattern, 2 mode. Locals: 3 text's count,
        // 4 pattern's count, 5 last start, 6 i, 7 j.
        let mut c = Code::default();
        c.local_get(0);
        c.i32_load(0);
        c.local_set(3);
        c.local_get(1);
        c.i32_load(0);
        c.local_tee(4);
        c.local_get(3);
        c.i32_gt_u();
        c.if_();
        c.i64_const(-1);
        c.return_();
        c.end();
        c.local_get(3);
        c.local_get(4);
        c.i32_sub();
        c.local_set(5);
        // The first start: the last one when searching from the end.
        c.local_get(5);
        c.i32_const(0);
        c.local_get(2);
        c.i32_const(1);
        c.i32_eq();
        c.select();
        c.local_set(6);
        c.loop_();
        c.i32_const(0);
        c.local_set(7);
        c.block();
        c.loop_();
        c.local_get(7);
        c.local_get(4);
        c.i32_ge_u();
        c.if_();
        c.local_get(6);
        c.i64_extend_i32_u();
        c.return_();
        c.end();
        c.local_get(0);
        c.local_get(6);
        c.i32_add();
        c.local_get(7);
        c.i32_add();
        c.i32_load8_u(8);
        c.local_get(1);
        c.local_get(7);
        c.i32_add();
        c.i32_load8_u(8);
        c.i32_ne();
        c.br_if(1);
        c.local_get(7);
        c.i32_const(1);
        c.i32_add();
        c.local_set(7);
        c.br(0);
        c.end();
        c.end();
        // No match here: the next start, if there is one.
        c.local_get(2);
        c.i32_const(2);
        c.i32_eq();
        c.if_();
        c.i64_const(-1);
        c.return_();
        c.end();
        c.local_get(2);
        c.if_();
        c.local_get(6);
        c.i32_eqz();
        c.if_();
        c.i64_const(-1);
        c.return_();
        c.end();
        c.local_get(6);
        c.i32_const(1);
        c.i32_sub();
        c.local_set(6);
        c.else_();
        c.local_get(6);
        c.local_get(5);
        c.i32_ge_u();
        c.if_();
        c.i64_const(-1);
        c.return_();
        c.end();
        c.local_get(6);
        c.i32_const(1);
        c.i32_add();
        c.local_set(6);
        c.end();
        c.br(0);
        c.end();
        c.i64_const(-1);
        c.end();
        self.m.define(find, vec![I32, I32, I32, I32, I32], c.bytes);

        let parse = self.m.declare(&[I32], &[I64, I32], "text_parse");
        // Param 0 text. Locals: 1 count, 2 i, 3 negative, 4 start,
        // 5 value (i64, built negative), 6 digit (i64).
        let mut c = Code::default();
        c.local_get(0);
        c.i32_load(0);
        c.local_tee(1);
        c.if_();
        c.local_get(0);
        c.i32_load8_u(8);
        c.local_tee(2);
        c.i32_const(b'-' as i32);
        c.i32_eq();
        c.local_set(3);
        c.local_get(3);
        c.local_get(2);
        c.i32_const(b'+' as i32);
        c.i32_eq();
        c.i32_or();
        c.local_set(2);
        c.end();
        c.local_get(2);
        c.local_set(4);
        c.block();
        c.loop_();
        c.local_get(2);
        c.local_get(1);
        c.i32_ge_u();
        c.br_if(1);
        c.local_get(0);
        c.local_get(2);
        c.i32_add();
        c.i32_load8_u(8);
        c.i32_const(b'0' as i32);
        c.i32_sub();
        c.drop();
        c.local_get(0);
        c.local_get(2);
        c.i32_add();
        c.i32_load8_u(8);
        c.i32_const(b'0' as i32);
        c.i32_sub();
        c.i32_const(9);
        c.i32_gt_u();
        c.br_if(1);
        c.local_get(0);
        c.local_get(2);
        c.i32_add();
        c.i32_load8_u(8);
        c.i32_const(b'0' as i32);
        c.i32_sub();
        c.i64_extend_i32_u();
        c.local_set(6);
        // Past i64::MIN: no number.
        const TENTH: i64 = i64::MIN / 10;
        c.local_get(5);
        c.i64_const(TENTH);
        c.i64_lt_s();
        c.local_get(5);
        c.i64_const(TENTH);
        c.i64_eq();
        c.local_get(6);
        c.i64_const(-(i64::MIN % 10));
        c.i64_gt_s();
        c.i32_and();
        c.i32_or();
        c.if_();
        c.i64_const(0);
        c.i32_const(0);
        c.return_();
        c.end();
        c.local_get(5);
        c.i64_const(10);
        c.i64_mul();
        c.local_get(6);
        c.i64_sub();
        c.local_set(5);
        c.local_get(2);
        c.i32_const(1);
        c.i32_add();
        c.local_set(2);
        c.br(0);
        c.end();
        c.end();
        // No digits: no number.
        c.local_get(2);
        c.local_get(4);
        c.i32_eq();
        c.if_();
        c.i64_const(0);
        c.i32_const(0);
        c.return_();
        c.end();
        c.local_get(3);
        c.if_();
        c.local_get(5);
        c.i32_const(1);
        c.return_();
        c.end();
        // Positive: i64::MIN has no negation.
        c.local_get(5);
        c.i64_const(i64::MIN);
        c.i64_eq();
        c.if_();
        c.i64_const(0);
        c.i32_const(0);
        c.return_();
        c.end();
        c.i64_const(0);
        c.local_get(5);
        c.i64_sub();
        c.i32_const(1);
        c.end();
        self.m
            .define(parse, vec![I32, I32, I32, I32, I64, I64], c.bytes);
        let t = TextRt { find, parse };
        self.text = Some(t);
        t
    }
}

/// Is `t` read as text by these routines: text, or characters in one
/// dimension?
fn texty(t: &Type) -> bool {
    match super::arrays::shape_of(super::gen::plain(t)) {
        Some(Shape::Text(_)) => true,
        Some(Shape::Array(e, dims)) => e == Type::Character && dims.len() == 1,
        _ => false,
    }
}

impl FnGen<'_, '_> {
    /// `MethodAt(slot, m, argc)` (`slot` given) or `MethodTop(m, argc)`.
    pub(super) fn text_method(&mut self, slot: Option<Slot>, m: Method, at: u32) -> G<()> {
        let span = self.span(at);
        let what = |m: Method| format!("the method `{}`", m.name());
        let takes_one = match m {
            Method::StartsWith | Method::Find | Method::FindLast => true,
            Method::ParseInteger => false,
            _ => return Err(unsupported(span, what(m))),
        };
        let receiver_ty = match slot {
            Some(s) => self.slot_type(s).clone(),
            None => self.ty(self.operand(at, 0)).clone(),
        };
        if !texty(&receiver_ty) {
            return Err(unsupported(
                span,
                format!("{} of {}", what(m), describe(&receiver_ty)),
            ));
        }
        let p = self.temp(Val::I32, 247);
        let t = self.temp(Val::I32, 248);
        if takes_one {
            let k = usize::from(slot.is_none());
            let arg_ty = self.ty(self.operand(at, k)).clone();
            if !texty(&arg_ty) {
                return Err(unsupported(
                    span,
                    format!("{} of {}", what(m), describe(&arg_ty)),
                ));
            }
            self.code.local_set(p);
        }
        if let Some(s) = slot {
            self.load(s, at)?;
        }
        self.code.local_set(t);
        let rt = self.g.text_rt();
        if !takes_one {
            if *super::gen::plain(self.ty(at)) != Type::Whole {
                return Err(unsupported(span, format!("{} here", what(m))));
            }
            self.code.local_get(t);
            self.code.call(rt.parse);
            return Ok(());
        }
        self.code.local_get(t);
        self.code.local_get(p);
        self.code.i32_const(match m {
            Method::Find => 0,
            Method::FindLast => 1,
            _ => 2,
        });
        self.code.call(rt.find);
        if m == Method::StartsWith {
            self.code.i64_const(0);
            self.code.i64_ge_s();
            return Ok(());
        }
        // The position and whether there is one.
        let r = self.temp(Val::I64, 249);
        self.code.local_tee(r);
        self.code.i64_const(0);
        self.code.local_get(r);
        self.code.i64_const(0);
        self.code.i64_ge_s();
        self.code.local_tee(t);
        self.code.select();
        self.code.local_get(t);
        Ok(())
    }
}

impl FnGen<'_, '_> {
    /// `Fit` to a named text type of `n` characters (R95): a copy, in a
    /// text of that capacity, of text no longer than it (L1011, as
    /// `value::fit_into_text`).
    pub(super) fn fit_named_text(&mut self, depth: u8, n: u32, at: u32) -> G<()> {
        let span = self.span(at);
        if depth != 0 {
            return Err(unsupported(span, "arrays of a named text type"));
        }
        let o = self.operand(at, 0);
        let src_ty = self.ty(o).clone();
        if src_ty == Type::Null {
            // `null` stays null.
            return Ok(());
        }
        if super::gen::nullable_val(&src_ty).is_some() || !texty(&src_ty) {
            return Err(unsupported(
                span,
                format!("{} as a named text type", describe(&src_ty)),
            ));
        }
        self.no_objects_here(at, "a named text type's value")?;
        let shape = Shape::Text(Some(n));
        let buf = self.static_object(&shape, span)?;
        let src = self.temp(Val::I32, 250);
        let d = self.temp(Val::I32, 251);
        self.code.local_set(src);
        self.code.i32_const(buf as i32);
        self.code.local_set(d);
        self.copy_object(d, &shape, src, &src_ty, None, false, at)?;
        self.code.i32_const(buf as i32);
        Ok(())
    }

    /// `FitText(slot, depth, n)`: the text parameter in the slot, fitted to
    /// a named text type of `n` characters: copied into a text of that
    /// capacity, or the stop the VM gives, at the call.
    pub(super) fn fit_text_param(&mut self, slot: u32, depth: u8, n: u32, at: u32) -> G<()> {
        let span = self.span(at);
        let ty = self.slot_type(Slot::Local(slot)).clone();
        if depth != 0 {
            return Err(unsupported(span, "arrays of a named text type"));
        }
        if super::gen::nullable_val(&ty).is_some() || !texty(&ty) {
            return Err(unsupported(
                span,
                format!("{} as a named text type", describe(&ty)),
            ));
        }
        self.no_objects_here(at, "a named text type's parameter")?;
        let buf = self.static_object(&Shape::Text(Some(n)), span)?;
        let l = self.slot_local(Slot::Local(slot), at)?;
        let used = self.temp(Val::I64, 252);
        self.code.local_get(l);
        self.code.i64_load32_u(0);
        self.code.local_tee(used);
        self.code.i64_const(i64::from(n));
        self.code.i64_gt_s();
        self.code.if_();
        // The VM names the call: each call of this routine, by the call
        // that is running (`call_site`).
        let msg = |span| {
            crate::value::rt(
                "L1011",
                span,
                format!("text of \u{1}d0\u{1} characters doesn't fit in a text of {n}"),
            )
            .with_help("text longer than where it is stored is never cut (LN-232)")
        };
        let me = self.func.expect("a parameter's routine") as u32;
        let calls: Vec<u32> = (0..self.ir().code.len() as u32)
            .filter(
                |&c| matches!(self.ir().code[c as usize], crate::ir::Op::Call(f, ..) if f == me),
            )
            .collect();
        for c in calls {
            let d = msg(self.ir().spans[c as usize]);
            self.code.global_get(self.g.call_site);
            self.code.i32_const(c as i32);
            self.code.i32_eq();
            self.stop_if(&d, &[used]);
        }
        let d = msg(span);
        self.stop(&d, &[used]);
        self.code.end();
        // The characters, the count in use; the capacity is the type's.
        self.code.i32_const(buf as i32 + 8);
        self.code.local_get(l);
        self.code.i32_const(8);
        self.code.i32_add();
        self.code.local_get(used);
        self.code.i32_wrap_i64();
        self.code.memory_copy();
        self.code.i32_const(buf as i32);
        self.code.local_get(used);
        self.code.i64_store32(0);
        self.code.i32_const(buf as i32);
        self.code.local_set(l);
        Ok(())
    }
}

impl FnGen<'_, '_> {
    /// `Fit` of text to a size on the stack (`x.name__text := "zz";`):
    /// text no longer than it (L1011, as `value::fit_into_text`), which
    /// the place it goes to then copies.
    pub(super) fn fit_sized_text(&mut self, at: u32) -> G<()> {
        let span = self.span(at);
        let src_ty = self.ty(self.operand(at, 1)).clone();
        if src_ty == Type::Null {
            // `null` stays null; its size isn't needed.
            self.code.drop();
            return Ok(());
        }
        if super::gen::nullable_val(&src_ty).is_some() || !texty(&src_ty) {
            return Err(unsupported(
                span,
                format!("{} stored as text", describe(&src_ty)),
            ));
        }
        let v = self.temp(Val::I32, 253);
        let size = self.temp(Val::I64, 254);
        let n = self.temp(Val::I64, 255);
        self.code.local_set(v);
        self.code.local_set(size);
        self.code.local_get(v);
        self.code.i64_load32_u(0);
        self.code.local_tee(n);
        self.code.local_get(size);
        self.code.i64_gt_s();
        let msg = crate::value::rt(
            "L1011",
            span,
            "text of \u{1}d0\u{1} characters doesn't fit in a text of \u{1}d1\u{1}",
        )
        .with_help("text longer than where it is stored is never cut (LN-232)");
        self.stop_if(&msg, &[n, size]);
        self.code.local_get(v);
        Ok(())
    }
}

impl FnGen<'_, '_> {
    /// `a == b` (or `!=`, `not_equal`) of two texts on the stack: by the
    /// characters in use, so texts of different lengths are unequal
    /// whatever their capacities (LN-233).
    pub(super) fn text_equal(&mut self, not_equal: bool) -> G<()> {
        let a = self.temp(Val::I32, 256);
        let b = self.temp(Val::I32, 257);
        self.code.local_set(b);
        self.code.local_set(a);
        let rt = self.g.text_rt();
        // The same length, and `a` starts with `b`.
        self.code.local_get(a);
        self.code.i32_load(0);
        self.code.local_get(b);
        self.code.i32_load(0);
        self.code.i32_eq();
        self.code.local_get(a);
        self.code.local_get(b);
        self.code.i32_const(2);
        self.code.call(rt.find);
        self.code.i64_eqz();
        self.code.i32_and();
        if not_equal {
            self.code.i32_eqz();
        }
        Ok(())
    }
}
