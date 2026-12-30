//! Oven's clock layer for real-time mode on a host (LN-2242): the only
//! part of the kernel that calls the operating system, besides the
//! output routine every program uses. The kernel calls three routines:
//! `start` (note the host's time now), `now` (nanoseconds since then, in
//! rax) and `wait_until` (until a time of the clock, in rcx). A target
//! would give the same three from a timer such as SysTick.
//!
//! On Windows the clock is `QueryPerformanceCounter`, and a wait sleeps
//! (`Sleep`) while more than 2 ms remain, then yields (`Sleep(0)`) until
//! the time comes; on Linux it is `clock_gettime(CLOCK_MONOTONIC)`, and a
//! wait is `nanosleep` for what remains.

use super::*;
use crate::native::linux::syscall;

/// `clock_gettime`, `nanosleep`, and the monotonic clock.
const SYS_CLOCK_GETTIME: i32 = 228;
const SYS_NANOSLEEP: i32 = 35;
const CLOCK_MONOTONIC: i32 = 1;
const BILLION: i32 = 1_000_000_000;

/// The clock layer's labels.
#[derive(Clone, Copy)]
pub(super) struct Clock {
    pub start: Label,
    pub now: Label,
    pub wait_until: Label,
    /// Nanoseconds in one unit of the program's clock.
    pub tick: i64,
}

impl Clock {
    pub fn new(a: &mut Asm, tick: i64) -> Clock {
        Clock {
            start: a.new_label(),
            now: a.new_label(),
            wait_until: a.new_label(),
            tick,
        }
    }
}

/// Nanoseconds in one unit named `unit`, if it is one of the units of
/// time the real-time mode knows by name (LN-2248).
pub(super) fn tick_of(unit: &str) -> Option<i64> {
    let u = unit.to_ascii_lowercase();
    let u = u.strip_suffix('s').unwrap_or(&u);
    match u {
        "nanosecond" => Some(1),
        "microsecond" => Some(1_000),
        "millisecond" => Some(1_000_000),
        "second" => Some(1_000_000_000),
        _ => None,
    }
}

impl<'p> Cg<'p> {
    /// Emit the clock layer's routines for the target.
    pub(super) fn k_clock(&mut self, c: Clock) {
        let g = self.oven().g;
        let windows = self.target == Target::WindowsX64;
        let (counter, frequency, sleep) = if windows {
            let k32 = "kernel32.dll";
            (
                Some(self.img.import(k32, "QueryPerformanceCounter")),
                Some(self.img.import(k32, "QueryPerformanceFrequency")),
                Some(self.img.import(k32, "Sleep")),
            )
        } else {
            (None, None, None)
        };
        // raw(): rax = the host's clock (Windows: counts; Linux: ns).
        let raw = self.a.new_label();
        self.a.bind(raw);
        self.a.name_label(raw, "oven_clock_raw");
        self.k_frame();
        if let Some(counter) = counter {
            self.a.lea(Rcx, Mem::Symbol(g, RT_TS));
            self.a.call_mem(Mem::Symbol(counter, 0));
            self.a.load(W64, Rax, Mem::Symbol(g, RT_TS));
        } else {
            self.a.mov_ri(W32, Rax, SYS_CLOCK_GETTIME);
            self.a.mov_ri(W32, Rdi, CLOCK_MONOTONIC);
            self.a.lea(Rsi, Mem::Symbol(g, RT_TS));
            syscall(&mut self.a);
            self.a.load(W64, Rax, Mem::Symbol(g, RT_TS));
            self.a.imul_rri(W64, Rax, Rax, BILLION);
            self.a.alu_rm(Alu::Add, W64, Rax, Mem::Symbol(g, RT_TS + 8));
        }
        self.k_leave();
        // start(): the host's clock now, and (Windows) its frequency.
        self.a.bind(c.start);
        self.a.name_label(c.start, "oven_clock_start");
        self.k_frame();
        if let Some(frequency) = frequency {
            self.a.lea(Rcx, Mem::Symbol(g, RT_FREQ));
            self.a.call_mem(Mem::Symbol(frequency, 0));
        }
        self.a.call(raw);
        self.a.store(W64, Mem::Symbol(g, RT_START), Rax);
        self.k_leave();
        // now(): rax = nanoseconds since start.
        self.a.bind(c.now);
        self.a.name_label(c.now, "oven_clock_now");
        self.k_frame();
        self.a.call(raw);
        self.a.alu_rm(Alu::Sub, W64, Rax, Mem::Symbol(g, RT_START));
        if windows {
            self.a.mov_ri(W32, Rcx, BILLION);
            self.a.mul(W64, Rcx);
            self.a.load(W64, Rcx, Mem::Symbol(g, RT_FREQ));
            self.a.div(W64, Rcx);
        }
        self.k_leave();
        // wait_until(rcx = a time of the clock).
        self.a.bind(c.wait_until);
        self.a.name_label(c.wait_until, "oven_clock_wait_until");
        self.k_frame();
        self.imm(Rax, c.tick);
        self.a.imul_rr(W64, Rax, Rcx);
        self.a.store(W64, Mem::Symbol(g, RT_TARGET), Rax);
        let (top, done) = (self.a.new_label(), self.a.new_label());
        self.a.bind(top);
        self.a.call(c.now);
        self.a.load(W64, Rcx, Mem::Symbol(g, RT_TARGET));
        self.a.alu_rr(Alu::Sub, W64, Rcx, Rax);
        self.a.cmp_ri(W64, Rcx, 0);
        self.a.jcc(Cond::Le, done);
        if let Some(sleep) = sleep {
            // More than 2 ms left: sleep all but the last; else yield.
            let short = self.a.new_label();
            let call = self.a.new_label();
            self.a.cmp_ri(W64, Rcx, 2_000_000);
            self.a.jcc(Cond::L, short);
            self.a.mov_rr(W64, Rax, Rcx);
            self.a.cqo();
            self.a.mov_ri(W32, Rcx, 1_000_000);
            self.a.idiv(W64, Rcx);
            self.a.lea(Rcx, Mem::Base(Rax, -1));
            self.a.jmp(call);
            self.a.bind(short);
            self.a.mov_ri(W32, Rcx, 0);
            self.a.bind(call);
            self.a.call_mem(Mem::Symbol(sleep, 0));
        } else {
            self.a.mov_rr(W64, Rax, Rcx);
            self.a.cqo();
            self.a.mov_ri(W32, Rcx, BILLION);
            self.a.idiv(W64, Rcx);
            self.a.store(W64, Mem::Symbol(g, RT_TS), Rax);
            self.a.store(W64, Mem::Symbol(g, RT_TS + 8), Rdx);
            self.a.mov_ri(W32, Rax, SYS_NANOSLEEP);
            self.a.lea(Rdi, Mem::Symbol(g, RT_TS));
            self.a.mov_ri(W32, Rsi, 0);
            syscall(&mut self.a);
        }
        self.a.jmp(top);
        self.a.bind(done);
        self.k_leave();
    }
}
