//! Runtime routines for patterns (LN-476), written with the encoder: the
//! search that never backtracks (a Pike machine) and the backtracking
//! search with its budget. Both run a program encoded by
//! `regex::Program::encode`, which code generation puts in read-only data
//! at each call (`codegen/patterns.rs`), and follow `regex/run.rs` step for
//! step, so the VM and native code give the same match, the same groups,
//! and run out of a budget at the same step.
//!
//! Every buffer is static (R5): the threads, marks and stack of the Pike
//! machine are sized when the routines are emitted, by the largest program
//! the code uses, and the backtracking stack by the largest budget allowed
//! ([`BUDGET_MAX`]), one 16-byte entry per step. A capture is a
//! position, or -1 for none. The routines follow the runtime's convention
//! (`runtime.rs`): arguments in rcx, rdx, r8, r9 (and r10); any register
//! may change but rsp, rbp, and r12 to r15, which are saved here.

use super::pe::Image;
use super::x86::{Alu, Asm, Cond, Label, Mem, Reg, Shift, Symbol, Width};
use crate::regex::check::BUDGET_MAX;
use crate::regex::{code, INSTRUCTION_BYTES, SLOTS};

use Reg::*;
use Width::*;

/// One thread: its instruction, then its captures.
const THREAD: i32 = 8 + 8 * SLOTS as i32;

/// Labels of the routines, the captures they give, and how large their
/// buffers must be.
pub struct RegexRuntime {
    /// `pike(rcx = program, rdx = text, r8 = length, r9 = whether, r10 =
    /// where `$` matches, r11 = from) -> rax = 1 (a match, its captures in
    /// [`RegexRuntime::caps`]) or 0`. With `whether` 1 it stops at the
    /// first match found (LN-1837); it starts at position `from`, at most
    /// the length (LN-1838). The length is where the search is cut, and `$`
    /// matches only at the text's whole length, past a cut (LN-2084).
    pub pike: Label,
    /// `backtrack(rcx = program, rdx = text, r8 = length, r9 = where `$`
    /// matches, r10 = budget, r11 = from) -> rax = 1 (a match, its captures
    /// in [`RegexRuntime::caps`]), 0 (none), or 2 (the budget ran out)`, as
    /// `pike`.
    pub backtrack: Label,
    add: Label,
    /// The captures of the last match, made on first use.
    caps: Option<Symbol>,
    /// The most instructions, and loop registers, of the programs used.
    insts: usize,
    loops: usize,
    pike_used: bool,
    backtrack_used: bool,
}

impl RegexRuntime {
    pub fn new(a: &mut Asm) -> RegexRuntime {
        RegexRuntime {
            pike: a.new_label(),
            backtrack: a.new_label(),
            add: a.new_label(),
            caps: None,
            insts: 0,
            loops: 0,
            pike_used: false,
            backtrack_used: false,
        }
    }

    pub fn used(&self) -> bool {
        self.pike_used || self.backtrack_used
    }

    /// A program of `insts` instructions and `loops` loop registers is
    /// run by the backtracking search (`backtracking`) or the other; gives
    /// where the captures of a match are.
    pub fn note(
        &mut self,
        img: &mut Image,
        insts: usize,
        loops: usize,
        backtracking: bool,
    ) -> Symbol {
        self.insts = self.insts.max(insts);
        self.loops = self.loops.max(loops);
        if backtracking {
            self.backtrack_used = true;
        } else {
            self.pike_used = true;
        }
        *self
            .caps
            .get_or_insert_with(|| img.bss(8 * SLOTS as u32, 16))
    }

    pub fn name_labels(&self, a: &mut Asm) {
        a.name_label(self.pike, "pattern_search");
        a.name_label(self.backtrack, "pattern_backtrack");
        a.name_label(self.add, "pattern_add");
    }

    /// Emit the routines a program uses.
    pub fn emit(&self, a: &mut Asm, img: &mut Image) {
        let Some(caps) = self.caps else {
            return;
        };
        let work = img.bss(8 * SLOTS as u32, 16);
        let best = img.bss(8 * SLOTS as u32, 16);
        if self.pike_used {
            let n = self.insts.max(1) as u32;
            let lists = [
                img.bss(8 + n * THREAD as u32, 16),
                img.bss(8 + n * THREAD as u32, 16),
            ];
            let mark = img.bss(8 * n, 16);
            let stack = img.bss(16 * (2 * n + 4), 16);
            let vars = img.bss(64, 16);
            self.emit_pike(a, caps, work, best, lists, mark, stack, vars);
            self.emit_add(a, work, mark, stack, vars);
        }
        if self.backtrack_used {
            let stack = img.bss(16 * (BUDGET_MAX as u32 + 2), 16);
            let loops = img.bss(8 * self.loops.max(1) as u32, 16);
            let vars = img.bss(32, 16);
            self.emit_backtrack(a, caps, work, best, stack, loops, vars);
        }
    }

    /// `count` 8-byte words of -1 at `at`.
    fn clear(a: &mut Asm, at: Symbol, count: i32) {
        a.lea(Rdi, Mem::Symbol(at, 0));
        a.mov_ri(W64, Rax, -1);
        a.mov_ri(W32, Rcx, count);
        a.rep_stos(8);
    }

    /// Copy the captures at `[rsi]` to `[rdi]`.
    fn copy_caps(a: &mut Asm) {
        a.mov_ri(W32, Rcx, SLOTS as i32);
        a.rep_movsq();
    }

    /// Whether the reading instruction at `[rdx]` (code in ecx) reads the
    /// character in eax: on to `yes`, else to `no`. Changes r8, r9, rcx.
    fn reads(a: &mut Asm, yes: Label, no: Label) {
        let (not_char, not_any) = (a.new_label(), a.new_label());
        a.cmp_ri(W32, Rcx, i32::from(code::CHAR));
        a.jcc(Cond::Ne, not_char);
        a.load(W32, R8, Mem::Base(Rdx, 4));
        a.cmp_rr(W32, Rax, R8);
        a.jcc(Cond::Ne, no);
        a.jmp(yes);
        a.bind(not_char);
        a.cmp_ri(W32, Rcx, i32::from(code::ANY));
        a.jcc(Cond::Ne, not_any);
        a.jmp(yes);
        a.bind(not_any);
        a.cmp_ri(W32, Rcx, i32::from(code::SET));
        a.jcc(Cond::Ne, no);
        // A byte from 128 up: the set's operand says whether it matches
        // (a negated bracket expression).
        let seven_bit = a.new_label();
        a.cmp_ri(W32, Rax, 128);
        a.jcc(Cond::B, seven_bit);
        a.load(W32, R8, Mem::Base(Rdx, 4));
        a.test_ri(W32, R8, 1);
        a.jcc(Cond::E, no);
        a.jmp(yes);
        a.bind(seven_bit);
        // Bit c of the set: byte c / 8 of the 16 at offset 16, bit c % 8.
        a.mov_rr(W64, R8, Rax);
        a.shift_ri(Shift::Shr, W64, R8, 3);
        a.alu_rr(Alu::Add, W64, R8, Rdx);
        a.load_u8(R9, Mem::Base(R8, 16));
        a.mov_rr(W32, Rcx, Rax);
        a.alu_ri(Alu::And, W32, Rcx, 7);
        a.shift_cl(Shift::Shr, W32, R9);
        a.test_ri(W32, R9, 1);
        a.jcc(Cond::E, no);
        a.jmp(yes);
    }

    /// The Pike machine, as `regex::run::search_with`. r12 = the first
    /// instruction, r13 = the text, r14 = its length, r15 = the position,
    /// rbx = the list of threads at it; `vars` holds the other list (0),
    /// whether a match was found (8), the thread being run (16), whether
    /// groups are wanted (24), and where `$` matches (32).
    #[allow(clippy::too_many_arguments)]
    fn emit_pike(
        &self,
        a: &mut Asm,
        caps: Symbol,
        work: Symbol,
        best: Symbol,
        lists: [Symbol; 2],
        mark: Symbol,
        stack: Symbol,
        vars: Symbol,
    ) {
        let _ = stack;
        let l = |a: &mut Asm| a.new_label();
        let (top, started, have, threads, threads_done) = (l(a), l(a), l(a), l(a), l(a));
        let (no_skip, not_match, take, next, advance, done, out) =
            (l(a), l(a), l(a), l(a), l(a), l(a), l(a));
        let read = l(a);
        let next_list = Mem::Symbol(vars, 0);
        let found = Mem::Symbol(vars, 8);
        let k = Mem::Symbol(vars, 16);
        let whether = Mem::Symbol(vars, 24);
        // Where `$` matches (LN-2084), read by `add`.
        let eol_at = Mem::Symbol(vars, 32);
        a.bind(self.pike);
        for r in [R12, R13, R14, R15] {
            a.push(r);
        }
        a.store(W64, whether, R9);
        a.store(W64, eol_at, R10);
        a.lea(R12, Mem::Base(Rcx, INSTRUCTION_BYTES as i32));
        a.mov_rr(W64, R13, Rdx);
        a.mov_rr(W64, R14, R8);
        // No instruction is marked at any position yet.
        a.load(W32, Rcx, Mem::Base(Rcx, 0));
        a.lea(Rdi, Mem::Symbol(mark, 0));
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.rep_stos(8);
        a.store_imm(W64, found, 0);
        a.lea(Rbx, Mem::Symbol(lists[0], 0));
        a.store_imm(W64, Mem::Base(Rbx, 0), 0);
        a.lea(Rax, Mem::Symbol(lists[1], 0));
        a.store_imm(W64, Mem::Base(Rax, 0), 0);
        a.store(W64, next_list, Rax);
        // The first position is `from` (LN-1838).
        a.mov_rr(W64, R15, R11);

        a.bind(top);
        // While nothing has matched, a thread starts here, last.
        a.load(W64, Rax, found);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, started);
        Self::clear(a, work, SLOTS as i32);
        a.mov_rr(W64, Rdi, Rbx);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.mov_rr(W64, R11, R15);
        a.call(self.add);
        a.bind(started);
        a.load(W64, Rax, Mem::Base(Rbx, 0));
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, have);
        a.load(W64, Rax, found);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, done);
        a.cmp_rr(W64, R15, R14);
        a.jcc(Cond::Ae, done);
        a.jmp(advance);

        a.bind(have);
        a.store_imm(W64, k, 0);
        a.bind(threads);
        a.load(W64, Rax, k);
        a.load(W64, Rcx, Mem::Base(Rbx, 0));
        a.cmp_rr(W64, Rax, Rcx);
        a.jcc(Cond::Ae, threads_done);
        // rsi = the thread.
        a.imul_rri(W64, Rsi, Rax, THREAD);
        a.lea(Rsi, Mem::Index(Rbx, Rsi, 1, 8));
        // A thread that started after the match found is dropped.
        a.load(W64, Rax, found);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::E, no_skip);
        a.load(W64, Rax, Mem::Base(Rsi, 8));
        a.load(W64, Rcx, Mem::Symbol(best, 0));
        a.cmp_rr(W64, Rax, Rcx);
        a.jcc(Cond::A, next);
        a.bind(no_skip);
        // rdx = its instruction, ecx = the instruction's code.
        a.load(W64, Rdx, Mem::Base(Rsi, 0));
        a.shift_ri(Shift::Shl, W64, Rdx, 5);
        a.alu_rr(Alu::Add, W64, Rdx, R12);
        a.load_u8(Rcx, Mem::Base(Rdx, 0));
        a.cmp_ri(W32, Rcx, i32::from(code::MATCH));
        a.jcc(Cond::Ne, not_match);
        // A match: the first, one that starts earlier, or a longer one.
        a.load(W64, Rax, found);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::E, take);
        a.load(W64, Rax, Mem::Base(Rsi, 8));
        a.load(W64, Rcx, Mem::Symbol(best, 0));
        a.cmp_rr(W64, Rax, Rcx);
        a.jcc(Cond::B, take);
        a.jcc(Cond::A, next);
        a.load(W64, Rax, Mem::Base(Rsi, 16));
        a.load(W64, Rcx, Mem::Symbol(best, 8));
        a.cmp_rr(W64, Rax, Rcx);
        a.jcc(Cond::Be, next);
        a.bind(take);
        a.alu_ri(Alu::Add, W64, Rsi, 8);
        a.lea(Rdi, Mem::Symbol(best, 0));
        Self::copy_caps(a);
        a.store_imm(W64, found, 1);
        // Only whether it matches: this match will do.
        a.load(W64, Rax, whether);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, done);
        a.jmp(next);

        a.bind(not_match);
        a.cmp_rr(W64, R15, R14);
        a.jcc(Cond::Ae, next);
        a.load_u8(Rax, Mem::Index(R13, R15, 1, 0));
        Self::reads(a, read, next);
        a.bind(read);
        // It reads the character: its next instruction, at the next
        // position, with its captures.
        a.load(W64, R10, Mem::Base(Rsi, 0));
        a.alu_ri(Alu::Add, W64, Rsi, 8);
        a.lea(Rdi, Mem::Symbol(work, 0));
        Self::copy_caps(a);
        a.load(W64, Rdi, next_list);
        a.lea(Rax, Mem::Base(R10, 1));
        a.lea(R11, Mem::Base(R15, 1));
        a.call(self.add);
        a.bind(next);
        a.load(W64, Rax, k);
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.store(W64, k, Rax);
        a.jmp(threads);

        a.bind(threads_done);
        a.cmp_rr(W64, R15, R14);
        a.jcc(Cond::Ae, done);
        a.bind(advance);
        // The next list becomes this one, and this one, emptied, the next.
        a.load(W64, Rax, next_list);
        a.store(W64, next_list, Rbx);
        a.store_imm(W64, Mem::Base(Rbx, 0), 0);
        a.mov_rr(W64, Rbx, Rax);
        a.alu_ri(Alu::Add, W64, R15, 1);
        a.jmp(top);

        a.bind(done);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.load(W64, Rcx, found);
        a.test_rr(W64, Rcx, Rcx);
        a.jcc(Cond::E, out);
        a.lea(Rsi, Mem::Symbol(best, 0));
        a.lea(Rdi, Mem::Symbol(caps, 0));
        Self::copy_caps(a);
        a.mov_ri(W32, Rax, 1);
        a.bind(out);
        for r in [R15, R14, R13, R12] {
            a.pop(r);
        }
        a.ret();
    }

    /// `add(rdi = list, rax = instruction, r11 = position)`: every thread
    /// the instruction leads to without reading, with the captures in
    /// `work`, added to the list in priority order, as `regex::run::add`.
    /// A stack entry is (-1, instruction) to explore, or (slot, value) to
    /// restore. r8 = the stack's top, r9 = its base, r10 = the mark.
    /// `$` matches where `pike` stored (`vars` at 32). Keeps rbx and r12
    /// to r15.
    fn emit_add(&self, a: &mut Asm, work: Symbol, mark: Symbol, stack: Symbol, vars: Symbol) {
        let eol_at = Mem::Symbol(vars, 32);
        let l = |a: &mut Asm| a.new_label();
        let (pop, explore, done, step, keep, copy) = (l(a), l(a), l(a), l(a), l(a), l(a));
        let (no_jump, no_split, no_save, no_start, no_end) = (l(a), l(a), l(a), l(a), l(a));
        // Push (-1, rax): explore it.
        let push = |a: &mut Asm| {
            a.store_imm(W64, Mem::Base(R8, 0), -1);
            a.store(W64, Mem::Base(R8, 8), Rax);
            a.alu_ri(Alu::Add, W64, R8, 16);
        };
        a.bind(self.add);
        a.lea(R8, Mem::Symbol(stack, 0));
        a.mov_rr(W64, R9, R8);
        push(a);
        a.lea(R10, Mem::Base(R11, 1));
        a.bind(pop);
        a.cmp_rr(W64, R8, R9);
        a.jcc(Cond::E, done);
        a.alu_ri(Alu::Sub, W64, R8, 16);
        a.load(W64, Rax, Mem::Base(R8, 0));
        a.load(W64, Rcx, Mem::Base(R8, 8));
        a.cmp_ri(W64, Rax, -1);
        a.jcc(Cond::E, explore);
        a.lea(Rdx, Mem::Symbol(work, 0));
        a.store(W64, Mem::Index(Rdx, Rax, 8, 0), Rcx);
        a.jmp(pop);

        a.bind(explore);
        // Each instruction once at this position.
        a.lea(Rdx, Mem::Symbol(mark, 0));
        a.load(W64, Rax, Mem::Index(Rdx, Rcx, 8, 0));
        a.cmp_rr(W64, Rax, R10);
        a.jcc(Cond::E, pop);
        a.store(W64, Mem::Index(Rdx, Rcx, 8, 0), R10);
        a.mov_rr(W64, Rsi, Rcx);
        a.shift_ri(Shift::Shl, W64, Rsi, 5);
        a.alu_rr(Alu::Add, W64, Rsi, R12);
        a.load_u8(Rdx, Mem::Base(Rsi, 0));
        a.cmp_ri(W32, Rdx, i32::from(code::JUMP));
        a.jcc(Cond::Ne, no_jump);
        a.load(W32, Rax, Mem::Base(Rsi, 4));
        push(a);
        a.jmp(pop);
        a.bind(no_jump);
        a.cmp_ri(W32, Rdx, i32::from(code::SPLIT));
        a.jcc(Cond::Ne, no_split);
        a.load(W32, Rax, Mem::Base(Rsi, 8));
        push(a);
        a.load(W32, Rax, Mem::Base(Rsi, 4));
        push(a);
        a.jmp(pop);
        a.bind(no_split);
        a.cmp_ri(W32, Rdx, i32::from(code::SAVE));
        a.jcc(Cond::Ne, no_save);
        // Restore the slot after what follows is explored.
        a.load(W32, Rax, Mem::Base(Rsi, 4));
        a.lea(Rdx, Mem::Symbol(work, 0));
        a.store(W64, Mem::Base(R8, 0), Rax);
        a.load(W64, Rsi, Mem::Index(Rdx, Rax, 8, 0));
        a.store(W64, Mem::Base(R8, 8), Rsi);
        a.alu_ri(Alu::Add, W64, R8, 16);
        a.store(W64, Mem::Index(Rdx, Rax, 8, 0), R11);
        a.jmp(step);
        a.bind(no_save);
        a.cmp_ri(W32, Rdx, i32::from(code::START));
        a.jcc(Cond::Ne, no_start);
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::Ne, pop);
        a.jmp(step);
        a.bind(no_start);
        a.cmp_ri(W32, Rdx, i32::from(code::END));
        a.jcc(Cond::Ne, no_end);
        a.load(W64, Rdx, eol_at);
        a.cmp_rr(W64, R11, Rdx);
        a.jcc(Cond::Ne, pop);
        a.jmp(step);
        a.bind(no_end);
        a.cmp_ri(W32, Rdx, i32::from(code::MARK));
        a.jcc(Cond::E, step);
        a.cmp_ri(W32, Rdx, i32::from(code::MOVED));
        a.jcc(Cond::E, step);
        a.cmp_ri(W32, Rdx, i32::from(code::BACK));
        a.jcc(Cond::E, pop);
        a.jmp(keep);
        a.bind(step);
        a.lea(Rax, Mem::Base(Rcx, 1));
        push(a);
        a.jmp(pop);

        // A reading instruction or the match: a thread, with its captures.
        a.bind(keep);
        a.load(W64, Rax, Mem::Base(Rdi, 0));
        a.imul_rri(W64, Rax, Rax, THREAD);
        a.lea(Rax, Mem::Index(Rdi, Rax, 1, 8));
        a.store(W64, Mem::Base(Rax, 0), Rcx);
        a.lea(Rsi, Mem::Symbol(work, 0));
        a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
        a.bind(copy);
        a.load(W64, Rcx, Mem::Index(Rsi, Rdx, 8, 0));
        a.store(W64, Mem::Index(Rax, Rdx, 8, 8), Rcx);
        a.alu_ri(Alu::Add, W64, Rdx, 1);
        a.cmp_ri(W64, Rdx, SLOTS as i32);
        a.jcc(Cond::B, copy);
        a.load(W64, Rax, Mem::Base(Rdi, 0));
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.store(W64, Mem::Base(Rdi, 0), Rax);
        a.jmp(pop);
        a.bind(done);
        a.ret();
    }

    /// The backtracking search, as `regex::run::backtrack`. r12 = the first
    /// instruction, r13 = the text, r14 = its length, r15 = the start,
    /// rbx = the steps left, r8 = the stack's top; rsi = the instruction,
    /// rdi = the position. A stack entry is (kind << 32 | operand, value):
    /// kind 0 tries the operand's instruction at the value's position, 1
    /// restores a capture slot, 2 a loop register. `vars` holds whether a
    /// match was found from this start (0), whether a back-reference
    /// ignores case (8), and where `$` matches (16).
    #[allow(clippy::too_many_arguments)]
    fn emit_backtrack(
        &self,
        a: &mut Asm,
        caps: Symbol,
        work: Symbol,
        best: Symbol,
        stack: Symbol,
        loops: Symbol,
        vars: Symbol,
    ) {
        let l = |a: &mut Asm| a.new_label();
        let (start, pop, try_, run, fail, start_done) = (l(a), l(a), l(a), l(a), l(a), l(a));
        let (restore_loop, found, not_found, spent, out) = (l(a), l(a), l(a), l(a), l(a));
        let (no_char, no_any, no_set, no_split, no_jump, no_save) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        let (no_start, no_end, no_mark, no_moved, no_back, set_read) =
            (l(a), l(a), l(a), l(a), l(a), l(a));
        let (same, take, back_top, back_ok) = (l(a), l(a), l(a), l(a));
        let back_same = l(a);
        let matched = Mem::Symbol(vars, 0);
        // Whether the back-reference being matched ignores case (LN-1838).
        let folded = Mem::Symbol(vars, 8);
        // Where `$` matches (LN-2084).
        let eol_at = Mem::Symbol(vars, 16);
        a.bind(self.backtrack);
        for r in [R12, R13, R14, R15] {
            a.push(r);
        }
        a.store(W64, eol_at, R9);
        a.lea(R12, Mem::Base(Rcx, INSTRUCTION_BYTES as i32));
        a.mov_rr(W64, R13, Rdx);
        a.mov_rr(W64, R14, R8);
        a.mov_rr(W64, Rbx, R10);
        // Every loop register unmarked.
        a.load(W32, Rax, Mem::Base(Rcx, 8));
        a.mov_rr(W64, Rcx, Rax);
        a.lea(Rdi, Mem::Symbol(loops, 0));
        a.mov_ri(W64, Rax, -1);
        a.rep_stos(8);
        // The first start is `from` (LN-1838).
        a.mov_rr(W64, R15, R11);

        a.bind(start);
        a.cmp_rr(W64, R15, R14);
        a.jcc(Cond::A, not_found);
        Self::clear(a, work, SLOTS as i32);
        a.store_imm(W64, matched, 0);
        a.lea(R8, Mem::Symbol(stack, 0));
        a.store_imm(W64, Mem::Base(R8, 0), 0);
        a.store(W64, Mem::Base(R8, 8), R15);
        a.alu_ri(Alu::Add, W64, R8, 16);

        a.bind(pop);
        a.lea(Rax, Mem::Symbol(stack, 0));
        a.cmp_rr(W64, R8, Rax);
        a.jcc(Cond::E, start_done);
        a.alu_ri(Alu::Sub, W64, R8, 16);
        a.load(W64, Rax, Mem::Base(R8, 0));
        a.load(W64, Rdx, Mem::Base(R8, 8));
        a.mov_rr(W64, Rcx, Rax);
        a.shift_ri(Shift::Shr, W64, Rcx, 32);
        a.mov_rr(W32, Rax, Rax);
        a.test_rr(W32, Rcx, Rcx);
        a.jcc(Cond::E, try_);
        a.cmp_ri(W32, Rcx, 1);
        a.jcc(Cond::Ne, restore_loop);
        a.lea(Rcx, Mem::Symbol(work, 0));
        a.store(W64, Mem::Index(Rcx, Rax, 8, 0), Rdx);
        a.jmp(pop);
        a.bind(restore_loop);
        a.lea(Rcx, Mem::Symbol(loops, 0));
        a.store(W64, Mem::Index(Rcx, Rax, 8, 0), Rdx);
        a.jmp(pop);

        a.bind(try_);
        a.mov_rr(W64, Rsi, Rax);
        a.mov_rr(W64, Rdi, Rdx);
        a.bind(run);
        // Each instruction run is a step.
        a.test_rr(W64, Rbx, Rbx);
        a.jcc(Cond::E, spent);
        a.alu_ri(Alu::Sub, W64, Rbx, 1);
        a.mov_rr(W64, R9, Rsi);
        a.shift_ri(Shift::Shl, W64, R9, 5);
        a.alu_rr(Alu::Add, W64, R9, R12);
        a.load_u8(Rcx, Mem::Base(R9, 0));

        a.cmp_ri(W32, Rcx, i32::from(code::CHAR));
        a.jcc(Cond::Ne, no_char);
        a.cmp_rr(W64, Rdi, R14);
        a.jcc(Cond::Ae, fail);
        a.load_u8(Rax, Mem::Index(R13, Rdi, 1, 0));
        a.load(W32, Rdx, Mem::Base(R9, 4));
        a.cmp_rr(W32, Rax, Rdx);
        a.jcc(Cond::Ne, fail);
        a.bind(same);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.alu_ri(Alu::Add, W64, Rdi, 1);
        a.jmp(run);
        a.bind(no_char);
        a.cmp_ri(W32, Rcx, i32::from(code::ANY));
        a.jcc(Cond::Ne, no_any);
        a.cmp_rr(W64, Rdi, R14);
        a.jcc(Cond::Ae, fail);
        a.jmp(same);
        a.bind(no_any);
        a.cmp_ri(W32, Rcx, i32::from(code::SET));
        a.jcc(Cond::Ne, no_set);
        a.cmp_rr(W64, Rdi, R14);
        a.jcc(Cond::Ae, fail);
        a.load_u8(Rax, Mem::Index(R13, Rdi, 1, 0));
        a.mov_rr(W64, Rdx, R9);
        // `reads` takes the instruction in rdx and the code in ecx, and
        // changes r8 and r9: kept on the machine stack meanwhile.
        a.push(R8);
        a.push(R9);
        let unread = fail_pop(a, fail);
        Self::reads(a, set_read, unread);
        a.bind(set_read);
        a.pop(R9);
        a.pop(R8);
        a.jmp(same);
        a.bind(no_set);
        a.cmp_ri(W32, Rcx, i32::from(code::SPLIT));
        a.jcc(Cond::Ne, no_split);
        a.load(W32, Rax, Mem::Base(R9, 8));
        a.store(W64, Mem::Base(R8, 0), Rax);
        a.store(W64, Mem::Base(R8, 8), Rdi);
        a.alu_ri(Alu::Add, W64, R8, 16);
        a.load(W32, Rsi, Mem::Base(R9, 4));
        a.jmp(run);
        a.bind(no_split);
        a.cmp_ri(W32, Rcx, i32::from(code::JUMP));
        a.jcc(Cond::Ne, no_jump);
        a.load(W32, Rsi, Mem::Base(R9, 4));
        a.jmp(run);
        a.bind(no_jump);
        a.cmp_ri(W32, Rcx, i32::from(code::SAVE));
        a.jcc(Cond::Ne, no_save);
        a.load(W32, Rax, Mem::Base(R9, 4));
        a.mov_ri(W32, Rdx, 1);
        a.shift_ri(Shift::Shl, W64, Rdx, 32);
        a.alu_rr(Alu::Or, W64, Rdx, Rax);
        a.store(W64, Mem::Base(R8, 0), Rdx);
        a.lea(Rcx, Mem::Symbol(work, 0));
        a.load(W64, Rdx, Mem::Index(Rcx, Rax, 8, 0));
        a.store(W64, Mem::Base(R8, 8), Rdx);
        a.alu_ri(Alu::Add, W64, R8, 16);
        a.store(W64, Mem::Index(Rcx, Rax, 8, 0), Rdi);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.jmp(run);
        a.bind(no_save);
        a.cmp_ri(W32, Rcx, i32::from(code::START));
        a.jcc(Cond::Ne, no_start);
        a.test_rr(W64, Rdi, Rdi);
        a.jcc(Cond::Ne, fail);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.jmp(run);
        a.bind(no_start);
        a.cmp_ri(W32, Rcx, i32::from(code::END));
        a.jcc(Cond::Ne, no_end);
        a.load(W64, Rcx, eol_at);
        a.cmp_rr(W64, Rdi, Rcx);
        a.jcc(Cond::Ne, fail);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.jmp(run);
        a.bind(no_end);
        a.cmp_ri(W32, Rcx, i32::from(code::MARK));
        a.jcc(Cond::Ne, no_mark);
        a.load(W32, Rax, Mem::Base(R9, 4));
        a.mov_ri(W32, Rdx, 2);
        a.shift_ri(Shift::Shl, W64, Rdx, 32);
        a.alu_rr(Alu::Or, W64, Rdx, Rax);
        a.store(W64, Mem::Base(R8, 0), Rdx);
        a.lea(Rcx, Mem::Symbol(loops, 0));
        a.load(W64, Rdx, Mem::Index(Rcx, Rax, 8, 0));
        a.store(W64, Mem::Base(R8, 8), Rdx);
        a.alu_ri(Alu::Add, W64, R8, 16);
        a.store(W64, Mem::Index(Rcx, Rax, 8, 0), Rdi);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.jmp(run);
        a.bind(no_mark);
        a.cmp_ri(W32, Rcx, i32::from(code::MOVED));
        a.jcc(Cond::Ne, no_moved);
        a.load(W32, Rax, Mem::Base(R9, 4));
        a.lea(Rcx, Mem::Symbol(loops, 0));
        a.load(W64, Rdx, Mem::Index(Rcx, Rax, 8, 0));
        a.cmp_rr(W64, Rdx, Rdi);
        a.jcc(Cond::E, fail);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.jmp(run);
        a.bind(no_moved);
        a.cmp_ri(W32, Rcx, i32::from(code::BACK));
        a.jcc(Cond::Ne, no_back);
        // What group g matched, text[s .. e], again at the position, in
        // either case if its operand y says so.
        a.load(W32, Rax, Mem::Base(R9, 8));
        a.store(W64, folded, Rax);
        a.load(W32, Rax, Mem::Base(R9, 4));
        a.lea(Rcx, Mem::Symbol(work, 0));
        a.shift_ri(Shift::Shl, W64, Rax, 4);
        a.load(W64, Rdx, Mem::Index(Rcx, Rax, 1, 0));
        a.load(W64, R10, Mem::Index(Rcx, Rax, 1, 8));
        a.cmp_ri(W64, Rdx, -1);
        a.jcc(Cond::E, fail);
        a.cmp_ri(W64, R10, -1);
        a.jcc(Cond::E, fail);
        a.alu_rr(Alu::Sub, W64, R10, Rdx);
        a.lea(R11, Mem::Index(Rdi, R10, 1, 0));
        a.cmp_rr(W64, R11, R14);
        a.jcc(Cond::A, fail);
        // r11 counts down the characters left; rdx and rax walk the two.
        a.alu_rr(Alu::Add, W64, Rdx, R13);
        a.lea(Rax, Mem::Index(R13, Rdi, 1, 0));
        a.mov_rr(W64, R11, R10);
        a.bind(back_top);
        a.test_rr(W64, R11, R11);
        a.jcc(Cond::E, back_ok);
        a.load_u8(Rcx, Mem::Base(Rdx, 0));
        a.load_u8(R9, Mem::Base(Rax, 0));
        a.cmp_rr(W32, Rcx, R9);
        a.jcc(Cond::E, back_same);
        // Different bytes: the same letter in the other case, if folded.
        a.load(W64, R9, folded);
        a.test_rr(W64, R9, R9);
        a.jcc(Cond::E, fail);
        a.load_u8(R9, Mem::Base(Rax, 0));
        a.alu_ri(Alu::Or, W32, Rcx, 0x20);
        a.alu_ri(Alu::Or, W32, R9, 0x20);
        a.cmp_rr(W32, Rcx, R9);
        a.jcc(Cond::Ne, fail);
        a.alu_ri(Alu::Sub, W32, Rcx, i32::from(b'a'));
        a.cmp_ri(W32, Rcx, 25);
        a.jcc(Cond::A, fail);
        a.bind(back_same);
        a.alu_ri(Alu::Add, W64, Rdx, 1);
        a.alu_ri(Alu::Add, W64, Rax, 1);
        a.alu_ri(Alu::Sub, W64, R11, 1);
        a.jmp(back_top);
        a.bind(back_ok);
        a.alu_rr(Alu::Add, W64, Rdi, R10);
        a.alu_ri(Alu::Add, W64, Rsi, 1);
        a.jmp(run);
        a.bind(no_back);
        // The match: the first from this start, or a longer one.
        a.load(W64, Rax, matched);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::E, take);
        a.load(W64, Rax, Mem::Symbol(work, 8));
        a.load(W64, Rdx, Mem::Symbol(best, 8));
        a.cmp_rr(W64, Rax, Rdx);
        a.jcc(Cond::Be, fail);
        a.bind(take);
        a.lea(Rsi, Mem::Symbol(work, 0));
        a.lea(Rdi, Mem::Symbol(best, 0));
        Self::copy_caps(a);
        a.store_imm(W64, matched, 1);
        a.bind(fail);
        a.jmp(pop);

        a.bind(start_done);
        a.load(W64, Rax, matched);
        a.test_rr(W64, Rax, Rax);
        a.jcc(Cond::Ne, found);
        a.alu_ri(Alu::Add, W64, R15, 1);
        a.jmp(start);
        a.bind(found);
        a.lea(Rsi, Mem::Symbol(best, 0));
        a.lea(Rdi, Mem::Symbol(caps, 0));
        Self::copy_caps(a);
        a.mov_ri(W32, Rax, 1);
        a.jmp(out);
        a.bind(not_found);
        a.alu_rr(Alu::Xor, W32, Rax, Rax);
        a.jmp(out);
        a.bind(spent);
        a.mov_ri(W32, Rax, 2);
        a.bind(out);
        for r in [R15, R14, R13, R12] {
            a.pop(r);
        }
        a.ret();
    }
}

/// A label for `reads` to fail to, which first drops the two registers
/// pushed around it, then goes on to `fail`.
fn fail_pop(a: &mut Asm, fail: Label) -> Label {
    let here = a.new_label();
    let past = a.new_label();
    a.jmp(past);
    a.bind(here);
    a.pop(R9);
    a.pop(R8);
    a.jmp(fail);
    a.bind(past);
    here
}
