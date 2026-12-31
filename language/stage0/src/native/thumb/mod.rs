//! The second native back end: Arm Thumb-2 for bare-metal Cortex-M
//! (ARMv7E-M, a Cortex-M4 class core), `lane build --target cortex-m4`.
//!
//! Lane IR in, an ELF32 executable out: a vector table, a reset handler
//! that copies `.data` and zeroes `.bss`, the program's code and the
//! runtime's, static memory only, laid out in the chip's memory regions
//! (`layout.rs`, LN-1887) or in a documented default. Nothing else is
//! involved: no assembler, no linker, no C library (R15, R52), as for the
//! x86-64 targets.
//!
//! | File | Role |
//! |------|------|
//! | `asm.rs` | The Thumb-2 encoder: the 32-bit forms, labels, `movw`/`movt` addresses |
//! | `gen.rs` | The IR's instructions as Thumb-2 templates: values, checks, calls, arrays, records |
//! | `runtime.rs` | Reset, output and exit through semihosting, number printing, 64-bit division and multiplication, the stop |
//! | `data.rs` | Read-only data and `.bss` |
//! | `layout.rs` | Flash and RAM from the chip's target file, or the default |
//! | `elf32.rs` | The ELF32 writer |
//! | `device.rs` | A register access: one load or store of its width (LN-2006) |
//! | `kernel.rs` | Oven on SysTick: a test program's tasks, their budgets, the health step (LN-2005) |
//! | `tests.rs` | The encoder against Capstone, and programs against the VM in the Unicorn emulator |

// The encoder has forms, and the image fields, that only the tests use.
#[allow(dead_code)]
pub mod asm;
pub mod data;
#[allow(dead_code)]
pub mod device;
#[allow(dead_code)]
pub mod elf32;
pub mod gen;
pub mod layout;
pub mod runtime;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashSet;
use std::process::ExitCode;

use crate::diag::Diagnostic;
use crate::ir::{self, Op, Program};
use crate::span::Span;
use crate::types::Type;

pub use layout::Layout;

/// The name `--target` takes for the Cortex-M4 with the default memory
/// map; a bakery `target` block whose chip's `core` is `cortex-m4` takes
/// the chip's.
pub const TARGET: &str = "cortex-m4";

/// The cores this back end builds for.
pub const CORES: &[&str] = &["cortex-m4", "cortex-m4f"];

/// A built executable and what `lane build` says about it.
pub struct Output {
    pub elf: Vec<u8>,
    pub code_bytes: usize,
    pub functions: usize,
    pub stack_bytes: u64,
    pub flash_bytes: u64,
    pub ram_bytes: u64,
    /// The failure paths left in the code, for a proven build (LN-2009).
    pub trace: crate::native::listing::Trace,
}

/// The runtime's own stack: its deepest routine and the stop.
const RUNTIME_STACK: u32 = 256;

/// Refuse what the Cortex-M4 can't hold: binary64 floats (L1304).
fn refuse_binary64(ir: &Program) -> Result<(), Diagnostic> {
    let is64 = |t: &Type| -> bool {
        fn has(t: &Type) -> bool {
            match t {
                Type::Float => true,
                Type::Array(e, _) | Type::Nullable(e) => has(e),
                _ => false,
            }
        }
        has(t)
    };
    for (at, _) in ir.code.iter().enumerate() {
        if is64(ir.ty(at as u32)) {
            return Err(binary64(ir.spans[at]));
        }
    }
    for f in &ir.funcs {
        for l in &f.locals {
            if is64(&l.ty) {
                return Err(binary64(l.name.span));
            }
        }
    }
    Ok(())
}

fn binary64(span: Span) -> Diagnostic {
    Diagnostic::error(
        "L1304",
        span,
        "a binary64 float: the Cortex-M4's floating-point unit computes binary32 only",
    )
    .with_help("give the unit `float 32` in its recipe (LN-620), so its floats are binary32, which the Cortex-M4 computes in hardware; binary64 in software is not built (LN-2004)")
}

/// The routines `main` calls, directly or not, and itself; and whether
/// any of them recurses.
fn reachable(ir: &Program, roots: &[usize]) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut order = Vec::new();
    let mut work: Vec<usize> = roots.to_vec();
    while let Some(f) = work.pop() {
        if !seen.insert(f) {
            continue;
        }
        order.push(f);
        let info = &ir.funcs[f];
        for at in info.entry..info.end {
            if let Op::Call(g, ..) = ir.code[at as usize] {
                work.push(g as usize);
            }
        }
    }
    order
}

/// Compile `ir` for a Cortex-M4 with memory `layout`, starting at the
/// procedure `start` (lowercased) whose status gives `exit_codes`.
pub fn build_ir(
    ir: &Program,
    start: &str,
    exit_codes: Option<&[u8]>,
    files: Vec<(String, String)>,
    layout: &Layout,
) -> Result<Output, Diagnostic> {
    build_inner(ir, start, exit_codes, files, layout, None)
}

/// The kernel's own stack, above the deepest step or scenario: its
/// routines, and the exception frame of SysTick (LN-2005).
const KERNEL_STACK: u64 = 512;

/// Compile a test program's scenario and the program with tasks it
/// drives, `system`, with Oven on SysTick (`gen/kernel.rs`, LN-2005), the
/// core counting `cpu` cycles in one unit of the clock.
pub fn build_tasks_ir(
    ir: &Program,
    start: &str,
    exit_codes: Option<&[u8]>,
    files: Vec<(String, String)>,
    layout: &Layout,
    system: &crate::tasks::System,
    cpu: u64,
) -> Result<Output, Diagnostic> {
    build_inner(ir, start, exit_codes, files, layout, Some((system, cpu)))
}

fn build_inner(
    ir: &Program,
    start: &str,
    exit_codes: Option<&[u8]>,
    files: Vec<(String, String)>,
    layout: &Layout,
    tasks: Option<(&crate::tasks::System, u64)>,
) -> Result<Output, Diagnostic> {
    refuse_binary64(ir)?;
    for (at, op) in ir.code.iter().enumerate() {
        if tasks.is_some() {
            break;
        }
        match op {
            Op::CallBuiltin(ir::Builtin::Task(k), _) => {
                let name = crate::builtins::TASK_BUILTINS[*k as usize];
                return Err(gen::unsupported(
                    ir.spans[at],
                    format!("`{name}`, which belongs to a program with tasks"),
                ));
            }
            _ => {}
        }
    }
    let Some(&entry) = ir.func_index.get(start) else {
        return Err(Diagnostic::error(
            "L0623",
            Span::default(),
            format!("no procedure `{start}` to start at"),
        ));
    };
    let entry = entry as usize;
    let mut g = gen::Gen::new(ir, files);
    g.declare_funcs()?;
    if let Some((system, cpu)) = tasks {
        g.k_setup(system, entry, cpu)?;
    }
    let init = g.a.new_label();
    g.a.name_label(init, "lane_init");
    // The initialisation code's calls, and the main procedure's.
    let mut roots = vec![entry];
    for at in ir.init_entry..ir.init_end {
        if let Op::Call(f, ..) = ir.code[at as usize] {
            roots.push(f as usize);
        }
    }
    if tasks.is_some() {
        roots.extend(g.k_roots());
    }
    let order = reachable(ir, &roots);
    g.compile(None, init)?;
    for &f in &order {
        let label = g.funcs[f].label;
        g.compile(Some(f), label)?;
    }
    g.emit_text_routines();
    if tasks.is_some() {
        g.k_emit()?;
    }
    // The stack: the deepest chain of frames from the main procedure or
    // the initialisation code. A recursion cycle (`-- recursion <= N;`)
    // runs at most N + 1 calls of its routines at once (the VM's depth
    // check, `Op::RecursionEnter`), so it takes at most N + 1 of its
    // largest frame, then the deepest chain any of them calls outside it.
    fn deepest(g: &gen::Gen, ir: &Program, f: usize, seen: &mut Vec<usize>) -> Option<u64> {
        if seen.contains(&f) {
            return None;
        }
        seen.push(f);
        let cycle = ir.cycles.iter().find(|c| c.members.contains(&(f as u32)));
        let result = match cycle {
            Some(c) => {
                let members: Vec<usize> = c.members.iter().map(|&m| m as usize).collect();
                seen.extend(members.iter().copied());
                let mut most = 0u64;
                let mut frame = 0u64;
                for &m in &members {
                    frame = frame.max(g.funcs[m].frame as u64);
                    for &callee in &g.funcs[m].callees {
                        if !members.contains(&callee) {
                            most = most.max(deepest(g, ir, callee, seen)?);
                        }
                    }
                }
                seen.truncate(seen.len() - members.len());
                Some(
                    c.depth
                        .saturating_add(1)
                        .saturating_mul(frame)
                        .saturating_add(most),
                )
            }
            None => {
                let mut most = 0u64;
                for &c in &g.funcs[f].callees {
                    most = most.max(deepest(g, ir, c, seen)?);
                }
                Some(g.funcs[f].frame as u64 + most)
            }
        };
        seen.pop();
        result
    }
    let mut stack = 0u64;
    for &f in std::iter::once(&entry).chain(g.init_calls.iter()) {
        let d = deepest(&g, ir, f, &mut Vec::new()).ok_or_else(|| {
            gen::unsupported(ir.funcs[f].span, "recursion outside a stated cycle")
        })?;
        stack = stack.max(d);
    }
    // With tasks, a job runs below the scenario's `run_until` and the
    // kernel's routines: the deepest step on top of the deepest
    // scenario.
    let mut tick = None;
    let main_label = match &g.kern {
        Some(k) => {
            let (steps, main) = (k.k_steps(), k.main);
            tick = Some(k.tick);
            let mut most = 0u64;
            for f in steps {
                let d = deepest(&g, ir, f, &mut Vec::new()).ok_or_else(|| {
                    gen::unsupported(ir.funcs[f].span, "recursion outside a stated cycle")
                })?;
                most = most.max(d);
            }
            stack += most + KERNEL_STACK;
            main
        }
        None => g.funcs[entry].label,
    };
    stack = stack.max(g.init_frame as u64) + RUNTIME_STACK as u64;
    let (reset, patches) =
        g.rt.emit_reset(&mut g.a, &mut g.d, init, main_label, exit_codes, g.uses_fpu);
    let functions = order.len();
    let gen::Gen {
        a, d, rt, trace, ..
    } = g;
    let fault = rt.fault;
    let code = a.finish().map_err(|e| {
        Diagnostic::error(
            "L1300",
            Span::default(),
            format!("internal code generation error: {e}"),
        )
    })?;
    // Flash: the vector table, the code, the read-only data.
    let vectors = layout::VECTORS;
    let code_base = layout.flash_base + 4 * vectors;
    let code_len = code.code.len() as u32;
    let rodata_at = (4 * vectors + code_len).div_ceil(8) * 8;
    let rodata_base = layout.flash_base + rodata_at;
    let bss_base = layout.ram_base;
    let bss_len = d.bss.div_ceil(8) * 8;
    let mut code_bytes = code.code.clone();
    for &(at, s, add) in &code.data_fixes {
        let addr = d.address(s, rodata_base, bss_base) as i64 + add;
        asm::patch_pair(&mut code_bytes, at as usize, addr as u32);
    }
    for &(at, target) in &code.code_fixes {
        asm::patch_pair(&mut code_bytes, at as usize, (code_base + target) | 1);
    }
    let data_lma = elf32::data_load_address(layout.flash_base, rodata_at as usize + d.rodata.len());
    let reset_at = code.label(reset);
    for (k, value) in [data_lma, bss_base, 0, bss_base, bss_len]
        .into_iter()
        .enumerate()
    {
        let _ = reset_at;
        asm::patch_pair(&mut code_bytes, patches[k] as usize, value);
    }
    // RAM: `.bss`, then the stack, growing down from the top.
    let stack_top = layout.ram_base + layout.ram_bytes;
    let ram_needed = bss_len as u64 + stack;
    if ram_needed > layout.ram_bytes as u64 {
        return Err(Diagnostic::error(
            "L1301",
            Span::default(),
            format!(
                "the program needs {} bytes of RAM ({} of static memory and {} of stack), and the target's RAM `{}` has {}",
                ram_needed, bss_len, stack, layout.ram_name, layout.ram_bytes
            ),
        )
        .with_help("keep less in each procedure's locals, or name a chip whose target file has a larger writable `region` (LN-2001)"));
    }
    let mut flash = Vec::new();
    let mut table = vec![stack_top, (code_base + code.label(reset)) | 1];
    let fault_addr = (code_base + code.label(fault)) | 1;
    while table.len() < vectors as usize {
        // SysTick, exception 15: the kernel's timer (LN-2005).
        if table.len() == 15 {
            if let Some(t) = tick {
                table.push((code_base + code.label(t)) | 1);
                continue;
            }
        }
        // NMI, the four faults, the reserved words, SVCall, PendSV,
        // SysTick and the interrupts: the fault handler (the reserved
        // words are never taken).
        table.push(fault_addr);
    }
    for w in table {
        flash.extend_from_slice(&w.to_le_bytes());
    }
    flash.extend_from_slice(&code_bytes);
    while flash.len() < rodata_at as usize {
        flash.push(0);
    }
    flash.extend_from_slice(&d.rodata);
    let flash_bytes = flash.len() as u64;
    if flash_bytes > layout.flash_bytes as u64 {
        return Err(Diagnostic::error(
            "L1301",
            Span::default(),
            format!(
                "the program needs {} bytes of flash, and the target's flash `{}` has {}",
                flash_bytes, layout.flash_name, layout.flash_bytes
            ),
        )
        .with_help("name a chip whose target file has a larger read-only `region` (LN-2001)"));
    }
    // Symbols: each routine, to the next one's start.
    let mut symbols: Vec<(String, u32, u32)> = Vec::new();
    let names = &code.names;
    for (k, (off, name)) in names.iter().enumerate() {
        let end = names.get(k + 1).map_or(code_len, |n| n.0);
        symbols.push((name.clone(), (code_base + off) | 1, end - off));
    }
    let elf = elf32::write(&elf32::Image {
        flash_base: layout.flash_base,
        flash: &flash,
        code_at: 4 * vectors,
        rodata_at,
        ram_base: layout.ram_base,
        data: &[],
        bss: bss_len,
        entry: (code_base + code.label(reset)) | 1,
        symbols: &symbols,
    });
    Ok(Output {
        elf,
        code_bytes: code_len as usize,
        functions,
        stack_bytes: stack,
        flash_bytes,
        ram_bytes: ram_needed,
        trace,
    })
}

/// Build the test program `program`'s scenario `entry` and the program
/// with tasks `system` it drives, with Oven on SysTick (LN-2005): the core
/// clocked at `mhz` (`kernel::DEFAULT_MHZ` when the bakery names no
/// speed, LN-2341).
pub fn build_tasks(
    program: &crate::ast::Program,
    system: &crate::tasks::System,
    entry: &str,
    files: Vec<(String, String)>,
    layout: &Layout,
    mhz: u64,
) -> Result<Output, Diagnostic> {
    let Some(cpu) = gen::kernel::cycles_per_unit(&system.base, mhz) else {
        return Err(Diagnostic::error(
            "L1431",
            Span::default(),
            format!(
                "the cortex-m4 kernel needs a clock that counts a unit of time it knows by name, and `{}` counts `{}` (LN-2341)",
                system.program, system.base
            ),
        )
        .with_help("count the clock in seconds, milliseconds, microseconds or nanoseconds: `unit release_microseconds is reading of microseconds;`"));
    };
    let lowered = ir::lower(program);
    let (f, _) = crate::tasks::run::scenario(program, system, entry)?;
    let codes = if f.result.is_some() {
        crate::start::exit_codes(program, f)
    } else {
        None
    };
    build_tasks_ir(
        &lowered,
        &f.name.norm,
        codes.as_deref(),
        files,
        layout,
        system,
        cpu,
    )
}

/// Build a checked program (tests): lower it and compile it.
#[cfg(test)]
pub fn build_program(
    program: &crate::ast::Program,
    entry: &str,
    files: Vec<(String, String)>,
    layout: &Layout,
) -> Result<Output, Diagnostic> {
    let lowered = ir::lower(program);
    let found = crate::start::find(program, entry)
        .map(|ef| (ef.name.norm.clone(), crate::start::exit_codes(program, ef)))?;
    build_ir(&lowered, &found.0, found.1.as_deref(), files, layout)
}

/// Whether `lane build --target <name>` names this back end: `cortex-m4`,
/// or a bakery `target` block with a `chip` and no `system`. Read from
/// the bakery above `file`, before the program is loaded.
pub fn is_target(file: &str, name: &str) -> bool {
    if name.eq_ignore_ascii_case(TARGET) {
        return true;
    }
    layout::bakery_block(std::path::Path::new(file), name)
        .is_some_and(|b| b.system.is_none() && b.chip.is_some())
}

/// `lane build <file.lane> --target cortex-m4 [--main <procedure>] [-o
/// out]`, or `--target <block>` naming a bakery target whose chip is a
/// Cortex-M4.
pub fn build_command(args: &[String]) -> ExitCode {
    let usage = || {
        eprintln!("usage: lane build <file.lane> --target cortex-m4|<target> [--main <procedure>] [-o out] [--checks needed|all|none]");
        ExitCode::from(crate::diag::exit::USAGE)
    };
    let Some(file) = args.first() else {
        return usage();
    };
    let (mut entry, mut output, mut target) = (None, None, None);
    let mut proven = false;
    let mut k = 1;
    while k < args.len() {
        // `--checks needed|all|none` (LN-1334): `all` keeps every check,
        // and `none` is a proven build (R115, LN-2009), as on x86-64.
        match crate::checks_option::read(args, k) {
            Some(Ok(checks)) => {
                proven = checks.proven();
                checks.apply();
                k += 2;
                continue;
            }
            Some(Err(message)) => {
                eprintln!("{message}");
                return ExitCode::from(crate::diag::exit::USAGE);
            }
            None => {}
        }
        match (args[k].as_str(), args.get(k + 1)) {
            ("--main", Some(e)) => entry = Some(e.clone()),
            ("-o", Some(o)) => output = Some(std::path::PathBuf::from(o)),
            ("--target", Some(t)) => target = Some(t.clone()),
            (flag, _) => {
                eprintln!("`{flag}`: the cortex-m4 target takes `--main`, `-o`, `--target` and `--checks needed|all|none` only (LN-2000)");
                return usage();
            }
        }
        k += 2;
    }
    let Some(target) = target else {
        return usage();
    };
    let source = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    let path = std::path::Path::new(file);
    let layout = match layout::of_target(path, &target) {
        Ok(l) => l,
        Err(d) => {
            eprint!(
                "{}",
                crate::diag::render_human(&d, d.file.as_deref().unwrap_or(file), "")
            );
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    };
    // The program is checked as for the host (its target block names no
    // system); what differs is the code.
    let options = crate::project::Options {
        proven,
        ..crate::project::Options::default()
    };
    let loaded = match crate::project::load_with(path, &source, &options) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(e.exit_code());
        }
    };
    // A test program: its scenario and the program with tasks it drives,
    // with Oven on SysTick (LN-2005).
    if let (Some(_), Some(system)) = (&loaded.tests, &loaded.system) {
        crate::native::report(&loaded.sources, &loaded.diags, false);
        if loaded
            .diags
            .iter()
            .any(|d| d.severity == crate::diag::Severity::Error)
        {
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
        let Some(entry) = loaded.entry(entry.as_deref()) else {
            eprintln!("{}", crate::no_main_of(&loaded, "lane build"));
            return ExitCode::from(crate::diag::exit::USAGE);
        };
        let output = output.unwrap_or_else(|| path.with_extension("elf"));
        let built = match build_tasks(
            &loaded.program,
            system,
            &entry,
            loaded.sources.file_table(),
            &layout,
            gen::kernel::DEFAULT_MHZ,
        ) {
            Ok(b) => b,
            Err(d) => {
                crate::native::report(&loaded.sources, &[d], false);
                return ExitCode::from(crate::diag::exit::COMPILE);
            }
        };
        if let Err(e) = std::fs::write(&output, &built.elf) {
            eprintln!("error: cannot write {}: {e}", output.display());
            return ExitCode::from(crate::diag::exit::CANT_CREATE);
        }
        eprintln!(
            "built {} for {} with Oven on SysTick at {} MHz ({} bytes: {} bytes of code, {} function(s); flash {} bytes, RAM {} bytes with {} of stack)",
            output.display(),
            layout.name,
            gen::kernel::DEFAULT_MHZ,
            built.elf.len(),
            built.code_bytes,
            built.functions,
            built.flash_bytes,
            built.ram_bytes,
            built.stack_bytes
        );
        return ExitCode::SUCCESS;
    }
    if loaded.has_tasks && entry.is_none() {
        crate::native::report(&loaded.sources, &loaded.diags, false);
        eprintln!("error[L1300]: a program with tasks has no main of its own: build the test program that drives it, whose image runs its tasks with Oven on SysTick (LN-2005)");
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    let Some(entry) = loaded.entry(entry.as_deref()) else {
        eprintln!("{}", crate::no_main_of(&loaded, "lane build"));
        return ExitCode::from(crate::diag::exit::USAGE);
    };
    crate::native::report(&loaded.sources, &loaded.diags, false);
    if loaded
        .diags
        .iter()
        .any(|d| d.severity == crate::diag::Severity::Error)
    {
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    let output = output.unwrap_or_else(|| path.with_extension("elf"));
    // A proven build lowers no code for proof lines, which are proved
    // instead (LN-150), as on x86-64.
    let proven_program;
    let program = if proven {
        proven_program = crate::native::proven_program(&loaded.program);
        &proven_program
    } else {
        &loaded.program
    };
    let start = match crate::start::find(program, &entry) {
        Ok(ef) => (ef.name.norm.clone(), crate::start::exit_codes(program, ef)),
        Err(d) => {
            crate::native::report(&loaded.sources, &[d], false);
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    };
    let lowered = ir::lower(program);
    let built = match build_ir(
        &lowered,
        &start.0,
        start.1.as_deref(),
        loaded.sources.file_table(),
        &layout,
    ) {
        Ok(b) => b,
        Err(d) => {
            crate::native::report(&loaded.sources, &[d], false);
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    };
    // R115: a proven build is written only when no run-time check is
    // left in its code (LN-2009); each one left is listed (L0853).
    if proven {
        if let Some((diags, summary)) =
            crate::native::certify_trace(&built.trace, &loaded.program, &[&entry])
        {
            crate::native::report(&loaded.sources, &diags, false);
            eprintln!("proven build refused: {summary}");
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    }
    if let Err(e) = std::fs::write(&output, &built.elf) {
        eprintln!("error: cannot write {}: {e}", output.display());
        return ExitCode::from(crate::diag::exit::CANT_CREATE);
    }
    eprintln!(
        "built {}{} for {} ({} bytes: {} bytes of code, {} function(s); flash {} bytes, RAM {} bytes with {} of stack)",
        output.display(),
        if proven {
            ", proven: no run-time check remains"
        } else {
            ""
        },
        layout.name,
        built.elf.len(),
        built.code_bytes,
        built.functions,
        built.flash_bytes,
        built.ram_bytes,
        built.stack_bytes
    );
    ExitCode::SUCCESS
}
