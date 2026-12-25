//! The unwind information `--debug-info` writes on Windows (LN-1628):
//! read back from the executables, it is what the code says
//! (`unwind.rs`), and Windows itself walks a running program's stack with
//! it, from every instruction the program runs.

use super::codegen::{DebugPlace, Output};
use super::dwarf_tests::all_builds_placed;
use super::target::Target;
use super::unwind;

fn le16(b: &[u8], at: usize) -> u32 {
    u16::from_le_bytes([b[at], b[at + 1]]) as u32
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// A section: name, RVA, virtual size, file offset, file size.
type Sect = (String, u32, u32, u32, u32);

fn sections(exe: &[u8]) -> Vec<Sect> {
    let pe = le32(exe, 0x3c) as usize;
    let table = pe + 24 + le16(exe, pe + 20) as usize;
    (0..le16(exe, pe + 6) as usize)
        .map(|k| {
            let h = table + 40 * k;
            let name: String = exe[h..h + 8]
                .iter()
                .take_while(|&&c| c != 0)
                .map(|&c| c as char)
                .collect();
            (
                name,
                le32(exe, h + 12),
                le32(exe, h + 8),
                le32(exe, h + 20),
                le32(exe, h + 16),
            )
        })
        .collect()
}

/// A section's bytes as loaded (its virtual size).
fn contents<'a>(exe: &'a [u8], s: &Sect) -> &'a [u8] {
    &exe[s.3 as usize..(s.3 + s.2) as usize]
}

fn find<'a>(all: &'a [Sect], name: &str) -> &'a Sect {
    all.iter()
        .find(|s| s.0 == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

/// The exception table, data directory 3: (RVA, size).
fn exception_table(exe: &[u8]) -> (u32, u32) {
    let pe = le32(exe, 0x3c) as usize;
    let dirs = pe + 24 + 112;
    (le32(exe, dirs + 24), le32(exe, dirs + 28))
}

fn windows_builds() -> Vec<(String, Output, Output)> {
    all_builds_placed(Target::WindowsX64, |name| DebugPlace::Separate {
        name: format!("{name}.pdb"),
    })
}

/// `.pdata` and `.xdata` as written are the tables `unwind.rs` makes from
/// the code, the exception table names `.pdata`, the entries are in
/// address order inside `.text` and don't overlap, each `UNWIND_INFO` and
/// each chain is where it should be, and the model of Windows' unwinder
/// unwinds every instruction the program can reach, through the bytes as
/// written. A build without `--debug-info` has no exception table. The
/// same holds with `--debug-info=embedded`, whose tables follow the DWARF
/// (LN-1633).
#[test]
fn the_tables_are_the_codes_own() {
    let embedded = all_builds_placed(Target::WindowsX64, |_| DebugPlace::Embedded);
    for (name, plain, split) in windows_builds().into_iter().chain(embedded) {
        assert_eq!(exception_table(&plain.exe), (0, 0), "{name}");
        let all = sections(&split.exe);
        let (text, pdata, xdata) = (
            find(&all, ".text"),
            find(&all, ".pdata"),
            find(&all, ".xdata"),
        );
        assert_eq!(exception_table(&split.exe), (pdata.1, pdata.2), "{name}");
        let code = contents(&split.exe, text);
        let (p, x) = (contents(&split.exe, pdata), contents(&split.exe, xdata));
        let u = unwind::describe(code, &split.listing.names).unwrap();
        let (want_p, want_x) = u.tables(text.1, xdata.1);
        assert!(p == want_p && x == want_x, "{name}: the tables");
        u.check(code, p, x, text.1, xdata.1)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(p.len() % 12, 0);
        let mut last_end = text.1;
        for e in p.chunks_exact(12) {
            let (begin, end, info) = (le32(e, 0), le32(e, 4), le32(e, 8));
            assert!(begin >= last_end && begin < end, "{name}: {begin:#x}");
            assert!(end <= text.1 + text.2, "{name}: past .text");
            last_end = end;
            assert!(info % 4 == 0 && info >= xdata.1 && info < xdata.1 + xdata.2);
            let at = (info - xdata.1) as usize;
            assert_eq!(x[at] & 7, 1, "version 1");
            if x[at] >> 3 & 4 != 0 {
                // A chain names an entry of the table, its parent.
                let c = at + 4 + 2 * (x[at + 2] as usize).next_multiple_of(2);
                assert!(
                    p.chunks_exact(12).any(|q| q == &x[c..c + 12]),
                    "{name}: a chain to no entry"
                );
            }
        }
    }
}

/// Each routine's prologue as the unwind codes describe it, read from the
/// code. The runtime's routines that move rsp: `write`, `flush`,
/// `out_byte`, `out_f64` and `start` reserve their frame (`sub rsp`); `out`,
/// `fail` and `read_file` push the registers they keep first; `fmt_fixed`
/// has none, but pushes two values for a while. Lane's own set rbp, and
/// keep the home registers they use below it. `main` has one stretch:
/// the two routines compiled at its calls go before it.
#[test]
fn each_prologue_is_described() {
    let builds = windows_builds();
    let (_, _, values) = &builds[0];
    let all = sections(&values.exe);
    let code = contents(&values.exe, find(&all, ".text"));
    let u = unwind::describe(code, &values.listing.names).unwrap();
    let p = u.prologues();
    let get = |n: &str| {
        p.iter()
            .find(|r| r.0 == n)
            .unwrap_or_else(|| panic!("{n}: {p:#?}"))
            .clone()
    };
    for (n, prologue) in [
        ("write", "sub rsp, 0x38"),
        ("flush", "sub rsp, 0x28"),
        ("out_byte", "sub rsp, 0x28"),
        ("out_i64", "sub rsp, 0x48"),
        ("out_f64", "sub rsp, 0x28"),
        ("start", "sub rsp, 0x28"),
        ("out", "push rsi; push rdi; push rbx; sub rsp, 0x20"),
        ("fail", "push rbx; push rsi; sub rsp, 0x88"),
        (
            "read_file",
            "push rbx; push rsi; push rdi; push r12; push r13; push r14; push r15; sub rsp, 0x40",
        ),
        ("fmt_fixed", ""),
    ] {
        assert_eq!(get(n).1, prologue, "{n}");
    }
    // fmt_fixed: its first stretch, one and two values pushed, one again,
    // and what follows.
    assert_eq!(get("fmt_fixed").2, 5);
    assert!(get("twice__metres_i")
        .1
        .starts_with("push rbp; mov rbp, rsp; sub rsp, "));
    assert!(get("twice__metres_i")
        .1
        .ends_with("; mov [rbp-8], r12; mov [rbp-16], r13"));
    assert_eq!(get("main").2, 1);
    // No Lane routine is in more than one stretch.
    for (n, _, count) in &p {
        if n.contains("__") || n == "main" || n == "initialization" {
            assert_eq!(*count, 1, "{n}");
        }
    }
    // The leaves that never move rsp have no entry.
    for n in ["fmt_i64", "fmt_hex", "text_size", "text_find", "out_text"] {
        assert!(p.iter().all(|r| r.0 != n), "{n}");
    }
}

/// Windows walks the stack of a program as it runs, with
/// `RtlLookupFunctionEntry` and `RtlVirtualUnwind`, from every instruction
/// it runs: under the debugging API, a breakpoint on each (and on each
/// call each time it runs). At each stop the walk must come, frame by
/// frame, to calls that ran, just after them, with the stack pointer and
/// the registers the caller keeps (rbp, r12 to r15) as they were at the
/// call, and end at the entry point's caller in the system. The chained
/// stretches of `fmt_fixed` (where it has pushed values) are run, and
/// `fail`.
#[cfg(windows)]
#[test]
fn windows_walks_the_stack_from_every_instruction_run() {
    let dir = std::env::temp_dir().join(format!("lane-unwind-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let builds = windows_builds();
    for (name, _, split) in builds.iter().take(2) {
        let exe = dir.join(format!("{name}.exe"));
        std::fs::write(&exe, &split.exe).unwrap();
        // The main procedure keeps its caller's r12 to r15 in static
        // memory (LN-1125), which no unwind code describes.
        let main: Vec<u32> = split
            .listing
            .names
            .iter()
            .filter(|(_, n)| n == "main")
            .map(|(at, _)| 0x1000 + *at as u32)
            .collect();
        let walked =
            walk::every_instruction(&exe, &[], &main).unwrap_or_else(|e| panic!("{name}: {e}"));
        // Which entries of the table the stops were in.
        let all = sections(&split.exe);
        let pdata = contents(&split.exe, find(&all, ".pdata"));
        let xdata_sect = find(&all, ".xdata");
        let x = contents(&split.exe, xdata_sect);
        let mut chained_hit = 0;
        for e in pdata.chunks_exact(12) {
            let (begin, end, info) = (le32(e, 0), le32(e, 4), le32(e, 8));
            let hit = walked.stops.iter().any(|&s| s >= begin && s < end);
            if hit && x[(info - xdata_sect.1) as usize] >> 3 & 4 != 0 {
                chained_hit += 1;
            }
        }
        assert!(walked.stops.len() > 150, "{name}: {}", walked.stops.len());
        assert!(walked.deepest >= 3, "{name}: {}", walked.deepest);
        if name == "values" {
            assert!(chained_hit >= 2, "{name}: fmt_fixed's chained stretches");
            // The walk is no formality: with `write`'s reserve described
            // 8 bytes larger than it is, Windows' walk goes wrong.
            let mut wrong = split.exe.clone();
            let at = xdata_sect.3 as usize;
            assert_eq!(wrong[at + 5], 2 | 6 << 4, "write: sub rsp, 0x38");
            wrong[at + 5] += 1 << 4;
            let exe = dir.join("wrong.exe");
            std::fs::write(&exe, &wrong).unwrap();
            match walk::every_instruction(&exe, &[], &main) {
                Ok(_) => panic!("a wrong table passed"),
                Err(e) => eprintln!("with write's reserve 8 bytes too large: {e}"),
            }
        }
        eprintln!(
            "{name}: Windows walked the stack from {} instructions, at most {} frames deep",
            walked.stops.len(),
            walked.deepest
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A small debugger: run an executable under the debugging API, stop once
/// at each of its instructions, and walk the stack there with Windows'
/// own unwinder.
#[cfg(windows)]
pub(super) mod walk {
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::path::Path;

    use super::{le32, sections};

    type Handle = *mut c_void;

    /// `CONTEXT` (x64): 1,232 bytes, aligned to 16. The integer registers
    /// from rax are at word 15, in the order unwind codes number them;
    /// rip is word 31; the context's flags are the low half of word 6,
    /// and EFlags the high half of word 8.
    #[repr(C, align(16))]
    #[derive(Clone)]
    struct Context([u64; 154]);

    const CONTEXT_FULL: u64 = 0x10_000B;

    impl Context {
        fn new() -> Context {
            let mut c = Context([0; 154]);
            c.0[6] = CONTEXT_FULL;
            c
        }
        fn reg(&self, r: usize) -> u64 {
            self.0[15 + r]
        }
        fn set_reg(&mut self, r: usize, v: u64) {
            self.0[15 + r] = v;
        }
        fn rip(&self) -> u64 {
            self.0[31]
        }
        fn set_rip(&mut self, v: u64) {
            self.0[31] = v;
        }
    }

    const RSP: usize = 4;
    const RBP: usize = 5;
    /// The registers Lane keeps for its callers.
    const KEPT: [usize; 5] = [RBP, 12, 13, 14, 15];

    /// `DEBUG_EVENT`: the code, the process, the thread, then the union.
    #[repr(C)]
    struct DebugEvent {
        code: u32,
        pid: u32,
        tid: u32,
        u: [u64; 21],
    }

    #[repr(C)]
    #[derive(Default)]
    struct MemoryInfo {
        base: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition: u32,
        region_size: usize,
        state: u32,
        protect: u32,
        kind: u32,
        pad: u32,
    }

    #[link(name = "kernel32", kind = "raw-dylib")]
    extern "system" {
        fn WaitForDebugEvent(e: *mut DebugEvent, ms: u32) -> i32;
        fn ContinueDebugEvent(pid: u32, tid: u32, status: u32) -> i32;
        fn ReadProcessMemory(
            p: Handle,
            at: *const c_void,
            buf: *mut c_void,
            n: usize,
            read: *mut usize,
        ) -> i32;
        fn WriteProcessMemory(
            p: Handle,
            at: *mut c_void,
            buf: *const c_void,
            n: usize,
            written: *mut usize,
        ) -> i32;
        fn VirtualProtectEx(p: Handle, at: *mut c_void, n: usize, new: u32, old: *mut u32) -> i32;
        fn FlushInstructionCache(p: Handle, at: *const c_void, n: usize) -> i32;
        fn GetThreadContext(t: Handle, c: *mut Context) -> i32;
        fn SetThreadContext(t: Handle, c: *const Context) -> i32;
        fn VirtualQueryEx(p: Handle, at: *const c_void, info: *mut MemoryInfo, n: usize) -> usize;
        fn VirtualAlloc(at: *mut c_void, n: usize, kind: u32, protect: u32) -> *mut c_void;
        fn VirtualFree(at: *mut c_void, n: usize, kind: u32) -> i32;
        fn CloseHandle(h: Handle) -> i32;
        fn TerminateProcess(p: Handle, code: u32) -> i32;
        fn RtlAddFunctionTable(table: *const c_void, count: u32, base: u64) -> u8;
        fn RtlDeleteFunctionTable(table: *const c_void) -> u8;
        fn RtlLookupFunctionEntry(pc: u64, base: *mut u64, history: *mut c_void) -> *const c_void;
        fn RtlVirtualUnwind(
            kind: u32,
            base: u64,
            pc: u64,
            entry: *const c_void,
            ctx: *mut Context,
            handler_data: *mut *mut c_void,
            frame: *mut u64,
            pointers: *mut c_void,
        ) -> *mut c_void;
    }

    const DEBUG_ONLY_THIS_PROCESS: u32 = 2;
    const DBG_CONTINUE: u32 = 0x0001_0002;
    const DBG_EXCEPTION_NOT_HANDLED: u32 = 0x8001_0001;
    const EXCEPTION_BREAKPOINT: u32 = 0x8000_0003;
    const EXCEPTION_SINGLE_STEP: u32 = 0x8000_0004;
    const MEM_COMMIT_RESERVE: u32 = 0x3000;
    const MEM_RELEASE: u32 = 0x8000;
    const PAGE_READWRITE: u32 = 4;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    /// What a run showed: the RVA of each instruction stopped at, and the
    /// most frames a walk went through.
    pub struct Walked {
        pub stops: Vec<u32>,
        pub deepest: usize,
    }

    /// Memory of this process at the same addresses as the program's: its
    /// image (from the file, so the code is as written, without the
    /// breakpoints) and its stack, which `RtlVirtualUnwind` reads.
    struct Mirror {
        allocations: Vec<*mut c_void>,
        table: *const c_void,
    }

    impl Drop for Mirror {
        fn drop(&mut self) {
            unsafe {
                if !self.table.is_null() {
                    RtlDeleteFunctionTable(self.table);
                }
                for &a in &self.allocations {
                    VirtualFree(a, 0, MEM_RELEASE);
                }
            }
        }
    }

    /// Reserve and commit `n` bytes at `at` (64 KiB aligned) here.
    fn alloc_at(at: u64, n: u64) -> Option<*mut c_void> {
        let p = unsafe {
            VirtualAlloc(
                at as *mut c_void,
                n as usize,
                MEM_COMMIT_RESERVE,
                PAGE_READWRITE,
            )
        };
        (!p.is_null() && p as u64 == at).then_some(p)
    }

    /// Run `exe` with `args` and walk the stack from each instruction it
    /// runs. `exempt` names routines (by RVA) that keep their caller's
    /// r12 to r15 where no unwind code can say (the main procedure keeps
    /// them in static memory, LN-1125): past them, only rbp is compared.
    /// The mirror of the program's memory needs its addresses free here;
    /// when they aren't, the run is tried again (ASLR moves them).
    pub fn every_instruction(exe: &Path, args: &[&str], exempt: &[u32]) -> Result<Walked, String> {
        let mut last = String::new();
        for _ in 0..5 {
            match run(exe, args, exempt) {
                Ok(w) => return Ok(w),
                Err((true, e)) => last = e,
                Err((false, e)) => return Err(e),
            }
        }
        Err(format!(
            "no free addresses to mirror the program at: {last}"
        ))
    }

    /// The entry point's state: its rsp, the return address there (into
    /// the system), and its rbp.
    struct Entry {
        rsp: u64,
        ret: u64,
        rbp: u64,
    }

    /// At each call as it runs: by the return address and rsp after the
    /// return, the registers the caller keeps (rbp, r12 to r15), and the
    /// routine called (0: through a pointer).
    type Calls = HashMap<(u64, u64), (Vec<u64>, u64)>;

    /// What a stop needs to know of the run.
    struct Run<'a> {
        process: Handle,
        base: u64,
        image_size: u64,
        entry_rva: u64,
        exempt: &'a [u32],
        is_call_before: &'a dyn Fn(u64) -> bool,
    }

    /// One run; `Err((true, _))` if it should be tried again.
    fn run(path: &Path, args: &[&str], exempt: &[u32]) -> Result<Walked, (bool, String)> {
        let fail = |e: String| (false, e);
        let file = std::fs::read(path).map_err(|e| fail(e.to_string()))?;
        let pe = le32(&file, 0x3c) as usize;
        let opt = pe + 24;
        let image_size = le32(&file, opt + 56) as u64;
        let headers = le32(&file, opt + 60) as usize;
        let entry_rva = le32(&file, opt + 16) as u64;
        let (pdata_rva, pdata_len) = (le32(&file, opt + 112 + 24), le32(&file, opt + 112 + 28));
        if pdata_len == 0 {
            return Err(fail("no exception table".into()));
        }
        let all = sections(&file);
        let text = all
            .iter()
            .find(|s| s.0 == ".text")
            .ok_or_else(|| fail("no .text".into()))?;
        let code = &file[text.3 as usize..(text.3 + text.2) as usize];
        // Each instruction's offset in .text, and each call's length and
        // the routine it calls.
        let mut starts = Vec::new();
        let mut calls: HashMap<usize, (usize, u64)> = HashMap::new();
        let mut at = 0;
        while at < code.len() {
            let i = super::super::disasm::decode(code, at, at as u64)
                .ok_or_else(|| fail(format!("undecodable at {at:#x}")))?;
            starts.push(at);
            if i.text.starts_with("call") {
                calls.insert(at, (i.len, i.branch.unwrap_or(u64::MAX)));
            }
            at += i.len;
        }
        let mut patched = code.to_vec();
        for &s in &starts {
            patched[s] = 0xCC;
        }
        let is_call_before = |rva: u64| {
            let off = rva.wrapping_sub(text.1 as u64) as usize;
            [5usize, 6, 3, 2].iter().any(|&n| {
                off >= n
                    && super::super::disasm::decode(code, off - n, 0)
                        .is_some_and(|i| i.len == n && i.text.starts_with("call"))
            })
        };

        let mut child = std::process::Command::new(path)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(DEBUG_ONLY_THIS_PROCESS)
            .spawn()
            .map_err(|e| fail(e.to_string()))?;
        let process = child.as_raw_handle() as Handle;
        let mut threads: HashMap<u32, Handle> = HashMap::new();
        let mut base = 0u64;
        let text_at = |base: u64| base + text.1 as u64;
        let mut armed: HashMap<u64, u8> = HashMap::new();
        let mut seen = std::collections::HashSet::new();
        let mut rearm: Option<u64> = None;
        let mut records: Calls = HashMap::new();
        let mut mirror = Mirror {
            allocations: Vec::new(),
            table: std::ptr::null(),
        };
        let mut entry: Option<Entry> = None;
        let mut stack = (0u64, 0u64);
        let mut walked = Walked {
            stops: Vec::new(),
            deepest: 0,
        };
        let mut failure: Option<(bool, String)> = None;
        let write = |at: u64, byte: u8| unsafe {
            let mut n = 0;
            WriteProcessMemory(
                process,
                at as *mut c_void,
                &byte as *const u8 as *const c_void,
                1,
                &mut n,
            ) != 0
                && FlushInstructionCache(process, at as *const c_void, 1) != 0
        };
        loop {
            let mut e = DebugEvent {
                code: 0,
                pid: 0,
                tid: 0,
                u: [0; 21],
            };
            if unsafe { WaitForDebugEvent(&mut e, 60_000) } == 0 {
                unsafe { TerminateProcess(process, 1) };
                let _ = child.wait();
                return Err(fail("no debug event for a minute".into()));
            }
            let mut status = DBG_CONTINUE;
            match e.code {
                // CREATE_PROCESS: mirror the image, arm every instruction.
                3 => {
                    unsafe {
                        if e.u[0] != 0 {
                            CloseHandle(e.u[0] as Handle);
                        }
                    }
                    threads.insert(e.tid, e.u[2] as Handle);
                    base = e.u[3];
                    match alloc_at(base, image_size) {
                        None => failure = Some((true, format!("the image's {base:#x}"))),
                        Some(p) => unsafe {
                            mirror.allocations.push(p);
                            std::ptr::copy_nonoverlapping(file.as_ptr(), p as *mut u8, headers);
                            for s in &all {
                                std::ptr::copy_nonoverlapping(
                                    file.as_ptr().add(s.3 as usize),
                                    (p as *mut u8).add(s.1 as usize),
                                    s.4.min(s.2) as usize,
                                );
                            }
                            let table = (base + pdata_rva as u64) as *const c_void;
                            if RtlAddFunctionTable(table, pdata_len / 12, base) == 0 {
                                failure = Some((false, "RtlAddFunctionTable refused".into()));
                            } else {
                                mirror.table = table;
                            }
                            let at = text_at(base) as *mut c_void;
                            let (mut old, mut n) = (0, 0);
                            if VirtualProtectEx(
                                process,
                                at,
                                code.len(),
                                PAGE_EXECUTE_READWRITE,
                                &mut old,
                            ) == 0
                                || WriteProcessMemory(
                                    process,
                                    at,
                                    patched.as_ptr() as *const c_void,
                                    code.len(),
                                    &mut n,
                                ) == 0
                            {
                                failure = Some((false, "cannot set the breakpoints".into()));
                            }
                            FlushInstructionCache(process, at, code.len());
                            for &s in &starts {
                                armed.insert(text_at(base) + s as u64, code[s]);
                            }
                        },
                    }
                    if failure.is_some() {
                        unsafe { TerminateProcess(process, 1) };
                    }
                }
                // CREATE_THREAD
                2 => {
                    threads.insert(e.tid, e.u[0] as Handle);
                }
                // LOAD_DLL: its file handle is ours to close.
                6 => unsafe {
                    if e.u[0] != 0 {
                        CloseHandle(e.u[0] as Handle);
                    }
                },
                // EXCEPTION
                1 => {
                    let (code_, address) = (e.u[0] as u32, e.u[2]);
                    if code_ == EXCEPTION_SINGLE_STEP && rearm.is_some() {
                        // Past a call: arm it again, for its next run.
                        let at = rearm.take().unwrap_or(0);
                        if !write(at, 0xCC) {
                            failure = Some((false, "cannot arm a call again".into()));
                        }
                    } else if code_ == EXCEPTION_BREAKPOINT && armed.contains_key(&address) {
                        let byte = armed[&address];
                        let thread = threads[&e.tid];
                        let mut ctx = Context::new();
                        if unsafe { GetThreadContext(thread, &mut ctx) } == 0
                            || !write(address, byte)
                        {
                            failure = Some((false, "cannot step back over a breakpoint".into()));
                        }
                        ctx.set_rip(address);
                        if failure.is_none() && seen.insert(address) {
                            let r = Run {
                                process,
                                base,
                                image_size,
                                entry_rva,
                                exempt,
                                is_call_before: &is_call_before,
                            };
                            match stop(&r, &ctx, &mut entry, &mut stack, &mut mirror, &records) {
                                Ok(depth) => {
                                    walked.stops.push((address - base) as u32);
                                    walked.deepest = walked.deepest.max(depth);
                                }
                                Err(f) => failure = Some(f),
                            }
                        }
                        let off = (address - text_at(base)) as usize;
                        match calls.get(&off) {
                            // A call stays armed: each time it runs, what its
                            // caller keeps is noted, and a single step past
                            // it arms it again.
                            Some(&(len, target)) => {
                                let kept = KEPT.iter().map(|&r| ctx.reg(r)).collect();
                                let callee = if target == u64::MAX {
                                    0
                                } else {
                                    text.1 as u64 + target
                                };
                                records
                                    .insert((address + len as u64, ctx.reg(RSP)), (kept, callee));
                                ctx.0[8] |= 0x100 << 32; // the trap flag
                                rearm = Some(address);
                            }
                            None => {
                                armed.remove(&address);
                            }
                        }
                        if unsafe { SetThreadContext(thread, &ctx) } == 0 {
                            failure = Some((false, "cannot set the thread's registers".into()));
                        }
                        if failure.is_some() {
                            unsafe { TerminateProcess(process, 1) };
                        }
                    } else if code_ != EXCEPTION_BREAKPOINT {
                        // The program's own fault: its handler's.
                        status = DBG_EXCEPTION_NOT_HANDLED;
                    }
                }
                _ => {}
            }
            let exited = e.code == 5;
            unsafe { ContinueDebugEvent(e.pid, e.tid, status) };
            if exited {
                break;
            }
        }
        let _ = child.wait();
        drop(mirror);
        match failure {
            Some(f) => Err(f),
            None => Ok(walked),
        }
    }

    /// At a stop: on the first (the entry point), note the entry state and
    /// mirror the stack; then copy the stack and walk it. Each frame the
    /// walk comes to must be a call's, with what the caller keeps as it
    /// was at the call; the last, the system's, as at the entry point.
    fn stop(
        r: &Run,
        ctx: &Context,
        entry: &mut Option<Entry>,
        stack: &mut (u64, u64),
        mirror: &mut Mirror,
        records: &Calls,
    ) -> Result<usize, (bool, String)> {
        let fail = |e: String| (false, e);
        let (process, base) = (r.process, r.base);
        let rsp = ctx.reg(RSP);
        if entry.is_none() {
            if ctx.rip() != base + r.entry_rva {
                return Err(fail(format!(
                    "the first stop, {:#x}, is not the entry point",
                    ctx.rip()
                )));
            }
            let mut info = MemoryInfo::default();
            let n = unsafe {
                VirtualQueryEx(
                    process,
                    rsp as *const c_void,
                    &mut info,
                    std::mem::size_of::<MemoryInfo>(),
                )
            };
            if n == 0 {
                return Err(fail("cannot find the stack".into()));
            }
            let top = (info.base + info.region_size) as u64;
            // The whole stack, not only the pages in use at the start.
            let low = info.allocation_base as u64;
            let p = alloc_at(low, top - low).ok_or((true, format!("the stack's {low:#x}")))?;
            mirror.allocations.push(p);
            *stack = (low, top);
            let mut ret = 0u64;
            let mut n = 0;
            unsafe {
                ReadProcessMemory(
                    process,
                    rsp as *const c_void,
                    &mut ret as *mut u64 as *mut c_void,
                    8,
                    &mut n,
                );
            }
            *entry = Some(Entry {
                rsp,
                ret,
                rbp: ctx.reg(RBP),
            });
        }
        let (low, top) = *stack;
        if rsp < low || rsp >= top {
            return Err(fail(format!("rsp {rsp:#x} is off the stack")));
        }
        let mut n = 0;
        let ok = unsafe {
            ReadProcessMemory(
                process,
                rsp as *const c_void,
                rsp as *mut c_void,
                (top - rsp) as usize,
                &mut n,
            )
        };
        if ok == 0 {
            return Err(fail("cannot read the stack".into()));
        }
        let entry = entry.as_ref().unwrap();
        // The walk, as a debugger's: each frame by the table, or as a leaf.
        let mut c = ctx.clone();
        for depth in 0..256 {
            let pc = c.rip();
            let sp = c.reg(RSP);
            let here = |what: String| {
                fail(format!(
                    "stopped at rva {:#x}, frame {depth} (rip {pc:#x}, rsp {sp:#x}): {what}",
                    ctx.rip() - base,
                ))
            };
            if pc == entry.ret && sp == entry.rsp + 8 {
                if c.reg(RBP) != entry.rbp {
                    return Err(here(format!(
                        "rbp is {:#x}, not {:#x}",
                        c.reg(RBP),
                        entry.rbp
                    )));
                }
                return Ok(depth);
            }
            if pc < base || pc >= base + r.image_size {
                return Err(here("outside the program".into()));
            }
            if depth > 0 {
                if !(r.is_call_before)(pc - base) {
                    return Err(here("not just after a call".into()));
                }
                let Some((kept, callee)) = records.get(&(pc, sp)) else {
                    return Err(here("no call ran that returns here".into()));
                };
                let now: Vec<u64> = KEPT.iter().map(|&k| c.reg(k)).collect();
                let n = if r.exempt.contains(&(*callee as u32)) {
                    1
                } else {
                    KEPT.len()
                };
                if now[..n] != kept[..n] {
                    return Err(here(format!(
                        "rbp, r12 to r15 are {now:x?}, and at the call were {kept:x?}"
                    )));
                }
            }
            if sp < low || sp + 8 > top {
                return Err(here("rsp is off the stack".into()));
            }
            let mut image_base = 0u64;
            let f = unsafe { RtlLookupFunctionEntry(pc, &mut image_base, std::ptr::null_mut()) };
            if f.is_null() {
                let ret = unsafe { *(sp as *const u64) };
                c.set_rip(ret);
                c.set_reg(RSP, sp + 8);
            } else {
                if image_base != base {
                    return Err(here("found in another image".into()));
                }
                let mut data = std::ptr::null_mut();
                let mut frame = 0u64;
                unsafe {
                    RtlVirtualUnwind(
                        0,
                        image_base,
                        pc,
                        f,
                        &mut c,
                        &mut data,
                        &mut frame,
                        std::ptr::null_mut(),
                    );
                }
            }
        }
        Err(fail(format!("no end to the walk from {:#x}", ctx.rip())))
    }
}
