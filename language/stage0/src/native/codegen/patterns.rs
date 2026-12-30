//! The pattern methods natively (LN-476): `t.find_basic(p)`,
//! `t.find_extended(p)`, and the backtracking searches. The pattern is a
//! literal by now (`regex::resolve`, checked by `regex::check`), so it is
//! compiled here, when compiling, and its program put in read-only data;
//! the routines (`native/regex_runtime.rs`) run it, and the match is
//! written into the `pattern_match` (or `backtracked_match`) of the
//! language's recipe, zeroed first so its bytes are canonical.

use super::*;
use crate::regex::{self, INSTRUCTIONS_MAX};

/// Where a search's program is: a pattern known when compiling, encoded
/// in read-only data, or a compiled pattern's (LN-1836), its address kept
/// in a temporary.
#[derive(Clone, Copy)]
enum Code {
    Data(Symbol),
    At(Loc),
}

impl<'p> Cg<'p> {
    /// The text or bytes a pattern searches, into the slots `p` (address)
    /// and `n` (length): `recv_text`, and bytes too for a compiled pattern
    /// (a command line's words, LN-246).
    fn pattern_subject(&mut self, m: Method, receiver: Recv, span: Span) -> CR<(Loc, Loc)> {
        if m.compiled().is_none() {
            return self.recv_text(receiver, false, span);
        }
        let r = match receiver {
            Recv::Slot(slot) => match self.var(slot)?.var {
                Var::Array(r) => Some(r),
                _ => None,
            },
            Recv::Val(x) if self.is_array(x)? => Some(self.arr(x)?),
            Recv::Val(_) => None,
        };
        let Some(r) = r.filter(|r| r.elem == Sc::Bits(8) && r.dims.len() == 1) else {
            return self.recv_text(receiver, false, span);
        };
        self.needs_rows(&r, span, "a pattern search")?;
        let (p, n) = (self.temp(), self.temp());
        self.addr_of(Rcx, r.base);
        self.a.store(W64, p.mem(0), Rcx);
        self.dim(Rdx, r.dims[0]);
        self.a.store(W64, n.mem(0), Rdx);
        Ok((p, n))
    }

    /// A search's program, and where the captures of a match are: a
    /// constant pattern compiled now, or a compiled pattern's program,
    /// which `find_compiled` and `matches_compiled` refuse when it holds a
    /// back-reference (L1061).
    fn pattern_code(&mut self, m: Method, args: &[X], span: Span) -> CR<(Code, Symbol)> {
        if let Some(backtracking) = m.compiled() {
            let caps = self.regex.note(
                &mut self.img,
                INSTRUCTIONS_MAX,
                INSTRUCTIONS_MAX,
                backtracking,
            );
            let o = self.obj(args[0])?;
            let (program, elem) = self.pattern_field(o.sc, "program__byte");
            if elem.size() != 1 {
                return Err(unsupported(span, "a compiled pattern's program is bytes"));
            }
            let at = self.temp();
            self.addr_of(Rax, o.base);
            if !backtracking {
                let (flag, _) = self.pattern_field(o.sc, "back_references__flag");
                self.a.load_u8(Rcx, Mem::Base(Rax, flag));
                self.a.test_rr(W32, Rcx, Rcx);
                let message = regex::engine::back_reference_message(m);
                let stop = self.fail_stub("L1061", span, &message, vec![]);
                self.a.jcc(Cond::Ne, stop);
            }
            self.a.alu_ri(Alu::Add, W64, Rax, program);
            self.a.store(W64, at.mem(0), Rax);
            return Ok((Code::At(at), caps));
        }
        let (flavour, backtracking) = m.pattern().expect("a pattern method");
        let text = self
            .const_text(args[0])
            .ok_or_else(|| unsupported(span, "a pattern must be known when compiling (L1223)"))?;
        let program = regex::compile(&text, flavour, backtracking, INSTRUCTIONS_MAX)
            .map_err(|e| unsupported(span, e.message()))?;
        let caps = self.regex.note(
            &mut self.img,
            program.insts.len(),
            program.loops,
            backtracking,
        );
        let code = self.img.rdata(&program.encode(), 16);
        Ok((Code::Data(code), caps))
    }

    /// The program's address into rcx.
    fn load_code(&mut self, code: Code) {
        match code {
            Code::Data(s) => self.a.lea(Rcx, Mem::Symbol(s, 0)),
            Code::At(at) => self.a.load(W64, Rcx, at.mem(0)),
        }
    }

    /// `t.matches_basic(p)`, `t.matches_extended(p)` and
    /// `t.matches_compiled(p)` (LN-1837): the Pike machine, stopping at the
    /// first match found; the flag in rax.
    pub(super) fn pattern_matches(
        &mut self,
        m: Method,
        receiver: Recv,
        args: &[X],
        span: Span,
    ) -> CR<()> {
        let (tp, tn) = self.pattern_subject(m, receiver, span)?;
        let (code, _) = self.pattern_code(m, args, span)?;
        self.load_code(code);
        self.a.load(W64, Rdx, tp.mem(0));
        self.a.load(W64, R8, tn.mem(0));
        self.a.mov_ri(W32, R9, 1);
        self.a.mov_rr(W64, R10, R8);
        self.a.alu_rr(Alu::Xor, W32, R11, R11);
        self.a.call(self.regex.pike);
        Ok(())
    }

    /// The record (or nullable record) a pattern method gives.
    pub(super) fn pattern_shape(&mut self, m: Method) -> CR<Sc> {
        let t = crate::typed::pattern_result(m).unwrap_or("pattern_match");
        let sc = self
            .record_type(t, Span::default())?
            .ok_or_else(|| unsupported(Span::default(), format!("`{t}` is not a record")))?;
        Ok(if t == "pattern_match" {
            self.nullable(sc)
        } else {
            sc
        })
    }

    /// The text of a constant argument, known when compiling.
    fn const_text(&self, x: X) -> Option<Vec<u8>> {
        let Op::Const(k) = *self.op(x) else {
            return None;
        };
        match &self.ir.consts[k as usize] {
            Value::Char(c) => Some(vec![*c]),
            Value::Array(items) => items
                .iter()
                .map(|v| match v {
                    Value::Char(c) => Some(*c),
                    _ => None,
                })
                .collect(),
            _ => None,
        }
    }

    /// The offset of field `norm` of record `sc`, and its element type.
    fn pattern_field(&self, sc: Sc, norm: &str) -> (i32, Sc) {
        self.fields(sc)
            .into_iter()
            .find(|f| f.norm == norm)
            .map(|f| (f.offset as i32, f.elem))
            .unwrap_or_else(|| panic!("the language's recipe declares `{norm}`"))
    }

    /// `t.find_basic(p)` and the others, into `dest`.
    pub(super) fn pattern_find(
        &mut self,
        m: Method,
        receiver: Recv,
        args: &[X],
        dest: ABase,
        span: Span,
    ) -> CR<()> {
        let backtracking = m
            .compiled()
            .unwrap_or_else(|| m.pattern().is_some_and(|p| p.1));
        // The receiver, the pattern, the budget, the start, then the end, as
        // the VM evaluates them.
        let (tp, tn) = self.pattern_subject(m, receiver, span)?;
        let (code, caps) = self.pattern_code(m, args, span)?;
        let budget = if backtracking {
            Some(self.int_operand(args[1])?)
        } else {
            None
        };
        let from = if m.starts_at() {
            let at = args.len() - if m.ends_at() { 2 } else { 1 };
            Some(self.int_operand(args[at])?)
        } else {
            None
        };
        let end = if m.ends_at() {
            Some(self.int_operand(*args.last().expect("an end"))?)
        } else {
            None
        };
        // A start past the text's end is refused (L1062, LN-1838).
        if let Some(f) = from {
            self.a.load(W64, Rax, f.mem(0));
            self.a.load(W64, Rcx, tn.mem(0));
            self.a.cmp_rr(W64, Rax, Rcx);
            let message = regex::engine::start_message(m);
            let stop = self.fail_stub("L1062", span, &message, vec![]);
            self.a.jcc(Cond::A, stop);
        }
        // An end past the text's end, or before the start, is refused
        // (L1063, LN-2084).
        if let (Some(f), Some(e)) = (from, end) {
            let message = regex::engine::end_message(m);
            let stop = self.fail_stub("L1063", span, &message, vec![]);
            self.a.load(W64, Rax, e.mem(0));
            self.a.load(W64, Rcx, tn.mem(0));
            self.a.cmp_rr(W64, Rax, Rcx);
            self.a.jcc(Cond::A, stop);
            self.a.load(W64, Rcx, f.mem(0));
            self.a.cmp_rr(W64, Rax, Rcx);
            self.a.jcc(Cond::B, stop);
        }
        self.load_code(code);
        self.a.load(W64, Rdx, tp.mem(0));
        // The search is cut at the end, and `$` matches only at the text's
        // whole length (LN-2084): r10 for the Pike machine, r9 for
        // backtracking.
        match end {
            Some(e) => self.a.load(W64, R8, e.mem(0)),
            None => self.a.load(W64, R8, tn.mem(0)),
        }
        if backtracking {
            self.a.load(W64, R9, tn.mem(0));
        } else {
            self.a.alu_rr(Alu::Xor, W32, R9, R9);
            self.a.load(W64, R10, tn.mem(0));
        }
        match from {
            Some(f) => self.a.load(W64, R11, f.mem(0)),
            None => self.a.alu_rr(Alu::Xor, W32, R11, R11),
        }
        let match_sc = self
            .record_type("pattern_match", span)?
            .ok_or_else(|| unsupported(span, "`pattern_match` is not a record"))?;
        if let Some(b) = budget {
            self.a.load(W64, R10, b.mem(0));
            self.a.call(self.regex.backtrack);
            // FOUND (0) with the match, NOT_FOUND (1), or BUDGET_SPENT (2).
            let sc = self.pattern_shape(m)?;
            let (found, elem) = self.pattern_field(sc, "found__pattern_match");
            let status = self.temp();
            self.a.store(W64, status.mem(0), Rax);
            self.zero(dest, sc.size() as u64);
            let (matched, done) = (self.a.new_label(), self.a.new_label());
            self.a.load(W64, Rax, status.mem(0));
            self.a.cmp_ri(W64, Rax, 1);
            self.a.jcc(Cond::E, matched);
            // 0 for none, 2 for spent: members 1 and 2.
            self.a.test_rr(W64, Rax, Rax);
            let spent = self.a.new_label();
            self.a.jcc(Cond::Ne, spent);
            self.addr_of(Rcx, dest);
            self.a.store_imm(W32, Mem::Base(Rcx, 0), 1);
            self.a.jmp(done);
            self.a.bind(spent);
            self.addr_of(Rcx, dest);
            self.a.store_imm(W32, Mem::Base(Rcx, 0), 2);
            self.a.jmp(done);
            self.a.bind(matched);
            // FOUND is member 0, already zero.
            let present = self.nullable_base(elem).map(|b| b.size() as i32);
            self.fill_match(dest, found, match_sc, present, caps);
            self.a.bind(done);
        } else {
            self.a.call(self.regex.pike);
            let status = self.temp();
            self.a.store(W64, status.mem(0), Rax);
            let whole = self.nullable(match_sc).size() as u64;
            self.zero(dest, whole);
            let done = self.a.new_label();
            self.a.load(W64, Rax, status.mem(0));
            self.a.test_rr(W64, Rax, Rax);
            self.a.jcc(Cond::E, done);
            self.fill_match(dest, 0, match_sc, Some(match_sc.size() as i32), caps);
            self.a.bind(done);
        }
        Ok(())
    }

    /// The `pattern_match` at `offset` in `dest`, from the captures at
    /// `caps`: its start and length, and each group present that took part.
    /// `present`: the offset of its presence byte, for a nullable one.
    fn fill_match(&mut self, dest: ABase, offset: i32, sc: Sc, present: Option<i32>, caps: Symbol) {
        let (at, _) = self.pattern_field(sc, "at__index_i");
        let (length, _) = self.pattern_field(sc, "length__count_i");
        let (groups, group) = self.pattern_field(sc, "groups__pattern_span_n");
        let span_sc = self
            .nullable_base(group)
            .expect("a group is a nullable pattern_span");
        let (span_at, _) = self.pattern_field(span_sc, "at__index_i");
        let (span_length, _) = self.pattern_field(span_sc, "length__count_i");
        self.addr_of(Rcx, dest);
        if offset != 0 {
            self.a.alu_ri(Alu::Add, W64, Rcx, offset);
        }
        self.a.load(W64, Rax, Mem::Symbol(caps, 0));
        self.a.load(W64, Rdx, Mem::Symbol(caps, 8));
        self.a.store(W64, Mem::Base(Rcx, at), Rax);
        self.a.alu_rr(Alu::Sub, W64, Rdx, Rax);
        self.a.store(W64, Mem::Base(Rcx, length), Rdx);
        for g in 1..=regex::GROUPS as i32 {
            let skip = self.a.new_label();
            let base = groups + (g - 1) * group.size() as i32;
            self.a.load(W64, Rax, Mem::Symbol(caps, 16 * g));
            self.a.load(W64, Rdx, Mem::Symbol(caps, 16 * g + 8));
            self.a.cmp_ri(W64, Rax, -1);
            self.a.jcc(Cond::E, skip);
            self.a.cmp_ri(W64, Rdx, -1);
            self.a.jcc(Cond::E, skip);
            self.a.store(W64, Mem::Base(Rcx, base + span_at), Rax);
            self.a.alu_rr(Alu::Sub, W64, Rdx, Rax);
            self.a.store(W64, Mem::Base(Rcx, base + span_length), Rdx);
            self.a.mov_ri(W32, Rax, 1);
            self.a
                .store8(Mem::Base(Rcx, base + span_sc.size() as i32), Rax);
            self.a.bind(skip);
        }
        if let Some(p) = present {
            self.a.mov_ri(W32, Rax, 1);
            self.a.store8(Mem::Base(Rcx, p), Rax);
        }
    }
}
