//! Native back end: Lane to x86-64 executables for Windows and Linux.
//!
//! Lane stands alone (R52): no C compiler, no external linker, no libc.
//! The compiler writes machine code and executable files itself:
//! `codegen` turns the checked syntax tree into machine code with the
//! `x86` encoder, `runtime` adds the support routines (output, files,
//! error reports) with the operating system's part from `windows` or
//! `linux`, and `pe` or `elf` writes the executable (`target` says which).
//! `lane build` drives it; `lane native-selftest` exercises the encoder
//! and writer alone. See `README.md` in this folder for the design.

#[cfg(test)]
pub(crate) mod agree;
pub mod certify;
pub mod codegen;
#[cfg(all(test, windows))]
mod cover_tests;
#[cfg(all(test, windows))]
mod differential;
pub mod disasm;
pub mod dwarf;
#[cfg(test)]
mod dwarf_tests;
pub mod elf;
pub mod format_runtime;
pub mod io_runtime;
pub mod kernel;
pub mod library;
#[cfg(test)]
mod library_tests;
pub mod linux;
pub mod listing;
#[cfg(test)]
mod listing_tests;
#[cfg(all(test, windows))]
mod lldb_tests;
// Parts of the encoder and writer API are only used by tests so far.
pub mod huge_runtime;
#[allow(dead_code)]
pub mod object;
pub mod pdb;
#[cfg(test)]
mod pdb_tests;
pub mod pe;
pub mod regex_runtime;
pub mod runtime;
pub mod target;
pub mod thumb;
pub mod unwind;
#[cfg(test)]
mod unwind_tests;
pub mod wide_runtime;
pub mod windows;
#[allow(dead_code)]
pub mod x86;

use pe::Image;
use std::process::ExitCode;
use x86::{Alu, Asm, Cond, Mem, Reg, Width};

const STD_OUTPUT_HANDLE: i32 = -11;

/// A console program that prints `Hello from Lane`, then each of `values`
/// in decimal on its own line, then exits with code 0. If writing to
/// standard output fails it exits with code 1.
///
/// Every call follows the Windows x64 convention: arguments in rcx, rdx,
/// r8, r9, then the stack; 32 bytes of shadow space above the return
/// address; rsp 16-byte aligned at each `call`.
fn print_program(values: &[i64]) -> Vec<u8> {
    use Reg::*;
    use Width::*;

    let mut img = Image::new();
    // Deepest path: entry (0x28) + print_i64 (0x48) + write_bytes (0x40)
    // plus what kernel32 needs; 64 KiB is ample, committed up front.
    img.set_stack(0x1_0000, 0x1_0000);
    let k32 = "kernel32.dll";
    let get_std_handle = img.import(k32, "GetStdHandle");
    let write_file = img.import(k32, "WriteFile");
    for f in ["ReadFile", "CreateFileA", "GetFileSize", "CloseHandle"] {
        img.import(k32, f);
    }
    let exit_process = img.import(k32, "ExitProcess");
    let greeting_text = b"Hello from Lane\n";
    let greeting = img.rdata(greeting_text, 1);
    let numbers: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    let numbers = img.data(&numbers, 8);
    let stdout = img.bss(8, 8);

    let mut a = Asm::new();
    let write_bytes = a.new_label();
    let print_i64 = a.new_label();

    // Entry. rsp = 8 (mod 16) here (the caller pushed a return address);
    // 0x28 restores alignment and leaves the 32-byte shadow space.
    let entry = a.offset();
    a.sub_rsp_imm32(0x28);
    a.mov_ri(W32, Rcx, STD_OUTPUT_HANDLE);
    a.call_mem(Mem::Symbol(get_std_handle, 0));
    a.store(W64, Mem::Symbol(stdout, 0), Rax);
    a.lea(Rcx, Mem::Symbol(greeting, 0));
    a.mov_ri(W32, Rdx, greeting_text.len() as i32);
    a.call(write_bytes);
    for i in 0..values.len() {
        a.load(W64, Rcx, Mem::Symbol(numbers, 8 * i as i32));
        a.call(print_i64);
    }
    a.alu_rr(Alu::Xor, W32, Rcx, Rcx);
    a.call_mem(Mem::Symbol(exit_process, 0));
    a.int3();

    // write_bytes(rcx = pointer, rdx = length): WriteFile to stdout.
    // Frame 0x38: shadow space, the fifth argument at [rsp+0x20], and the
    // bytes-written result at [rsp+0x28].
    let fail = a.new_label();
    a.bind(write_bytes);
    a.sub_rsp_imm32(0x38);
    a.mov_rr(W64, R8, Rdx); // nNumberOfBytesToWrite
    a.mov_rr(W64, Rdx, Rcx); // lpBuffer
    a.load(W64, Rcx, Mem::Symbol(stdout, 0)); // hFile
    a.lea(R9, Mem::Base(Rsp, 0x28)); // lpNumberOfBytesWritten
    a.store_imm(W64, Mem::Base(Rsp, 0x20), 0); // lpOverlapped = NULL
    a.call_mem(Mem::Symbol(write_file, 0));
    a.test_rr(W32, Rax, Rax);
    a.jcc(Cond::E, fail);
    a.add_rsp_imm32(0x38);
    a.ret();
    a.bind(fail);
    a.mov_ri(W32, Rcx, 1);
    a.call_mem(Mem::Symbol(exit_process, 0));
    a.int3();

    // print_i64(rcx = value): decimal digits and a newline.
    // The digits are produced from a non-positive copy of the value, so
    // i64::MIN needs no special case: idiv truncates toward zero, giving
    // remainders in -9..=0 and digit = '0' - remainder.
    // After push rbx and 0x40, rsp is aligned; the digit buffer is
    // [rsp+0x20, rsp+0x40), filled backwards from its end.
    let not_positive = a.new_label();
    let digit = a.new_label();
    let unsigned = a.new_label();
    a.bind(print_i64);
    a.push(Rbx);
    a.sub_rsp_imm32(0x40);
    a.mov_rr(W64, Rbx, Rcx); // keep the sign (rbx is callee-saved)
    a.mov_rr(W64, Rax, Rcx);
    a.test_rr(W64, Rax, Rax);
    a.jcc(Cond::Le, not_positive);
    a.neg(W64, Rax);
    a.bind(not_positive);
    a.lea(R8, Mem::Base(Rsp, 0x40)); // one past the end of the buffer
    a.alu_ri(Alu::Sub, W64, R8, 1);
    a.mov_ri(W32, R10, b'\n' as i32);
    a.store8(Mem::Base(R8, 0), R10);
    a.mov_ri(W32, Rcx, 10);
    a.bind(digit);
    a.cqo();
    a.idiv(W64, Rcx);
    a.mov_ri(W32, R10, b'0' as i32);
    a.alu_rr(Alu::Sub, W64, R10, Rdx);
    a.alu_ri(Alu::Sub, W64, R8, 1);
    a.store8(Mem::Base(R8, 0), R10);
    a.test_rr(W64, Rax, Rax);
    a.jcc(Cond::Ne, digit);
    a.test_rr(W64, Rbx, Rbx);
    a.jcc(Cond::Ns, unsigned);
    a.alu_ri(Alu::Sub, W64, R8, 1);
    a.mov_ri(W32, R10, b'-' as i32);
    a.store8(Mem::Base(R8, 0), R10);
    a.bind(unsigned);
    a.mov_rr(W64, Rcx, R8);
    a.lea(Rdx, Mem::Base(Rsp, 0x40));
    a.alu_rr(Alu::Sub, W64, Rdx, R8);
    a.call(write_bytes);
    a.add_rsp_imm32(0x40);
    a.pop(Rbx);
    a.ret();

    let code = a.finish().expect("self-test labels are all bound");
    img.write(&code, entry)
        .expect("self-test image is well formed")
}

/// The self-test executable: prints `Hello from Lane` and
/// `-1234567890123`, then exits with code 0.
pub fn selftest_exe() -> Vec<u8> {
    print_program(&[-1_234_567_890_123])
}

/// `lane native-selftest <out.exe>`.
pub fn selftest_command(args: &[String]) -> ExitCode {
    let [path] = args else {
        eprintln!("usage: lane native-selftest <out.exe>");
        return ExitCode::from(crate::diag::exit::USAGE);
    };
    match std::fs::write(path, selftest_exe()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: cannot write {path}: {e}");
            ExitCode::from(crate::diag::exit::CANT_CREATE)
        }
    }
}

/// Print diagnostics as `lane check` does: rendered for a person, or as
/// one JSON document on standard output.
pub fn report(sources: &crate::project::Sources, diags: &[crate::diag::Diagnostic], json: bool) {
    if json {
        let all: Vec<(String, crate::diag::Diagnostic)> = diags
            .iter()
            .map(|d| (sources.file_of(d).0.to_string(), d.clone()))
            .collect();
        println!("{}", crate::diag::render_json(&all));
    } else {
        for d in diags {
            eprint!("{}", sources.render(d));
        }
    }
}

/// `--proven` (R115): the checks of a compiled program that remain
/// unproven, as errors (L0853), and a one-line summary; `None` if none
/// remains.
pub fn certify_output(
    built: &codegen::Output,
    program: &crate::ast::Program,
    entry: &str,
) -> Option<(Vec<crate::diag::Diagnostic>, String)> {
    certify_trace(&built.listing.trace, program, &[entry])
}

/// `certify_output` for compiled code's trace, with the proof lines of
/// every routine `entries` reach (a library's entry points, R54).
pub fn certify_trace(
    trace: &listing::Trace,
    program: &crate::ast::Program,
    entries: &[&str],
) -> Option<(Vec<crate::diag::Diagnostic>, String)> {
    let calls = certify::stopping_calls(program);
    let (list, refused) = certify::unproven(trace, &calls);
    // LN-552: every proof line written is proved too.
    let mut lines: Vec<crate::diag::Diagnostic> = Vec::new();
    for entry in entries {
        for d in certify::proof_lines(program, entry) {
            if !lines
                .iter()
                .any(|l| l.span == d.span && l.message == d.message)
            {
                lines.push(d);
            }
        }
    }
    if list.is_empty() && refused.is_empty() && lines.is_empty() {
        return None;
    }
    let mut diags = certify::diagnostics(&list, &program.ranges);
    diags.extend(certify::refusals(&refused));
    let mut summary = certify::summary(&list, &refused);
    if !lines.is_empty() {
        let part = format!("{} proof line(s) not proved", lines.len());
        summary = if list.is_empty() && refused.is_empty() {
            part
        } else {
            format!("{summary}; {part}")
        };
    }
    diags.extend(lines);
    diags.sort_by_key(|d| (d.span.file, d.span.line, d.span.col));
    Some((diags, summary))
}

/// The program as a proven build lowers it: no code for proof lines,
/// which are proved instead (LN-150, LN-542).
pub fn proven_program(program: &crate::ast::Program) -> crate::ast::Program {
    let mut p = program.clone();
    p.proven = true;
    p
}

/// `lane build <file.lane> --main <procedure> [--target <target>] [-o out]
/// [--listing <file> [--listing-format text|json]] [--checks
/// needed|all|none [--format human|json]] [--debug-info[=embedded]]`.
pub fn build_command(args: &[String]) -> ExitCode {
    let usage = || {
        eprintln!(
            "usage: lane build <file.lane> [--main <procedure>] [--target <target>] [-o out] [--listing <file> [--listing-format text|json]] [--checks needed|all|none] [--debug-info[=embedded]] [--real-time] [--format human|json]\n       lane build --ir <file.ir> [--target <system>] [-o out] [--debug-info[=embedded]]\n       lane build <package.lane> --library [--target <system>] [-o <object>] [--header <file.h>] [--checks needed|all|none]"
        );
        ExitCode::from(crate::diag::exit::USAGE)
    };
    if args.first().is_some_and(|a| a == "--ir") {
        return build_ir_command(&args[1..]);
    }
    // A library C calls (R54): a package's public routines as an object
    // file and a C header (`library.rs`).
    if library::wanted(args) {
        return library::build_command(args);
    }
    // The WebAssembly target has a back end of its own (`../wasm/`).
    if crate::wasm::wanted(args) {
        return crate::wasm::build_command(args);
    }
    let Some(file) = args.first() else {
        return usage();
    };
    // The Cortex-M target (LN-1879): `--target cortex-m4`, or a bakery
    // target whose chip is one, has a back end of its own.
    if let Some(k) = args.iter().position(|a| a == "--target") {
        if args.get(k + 1).is_some_and(|t| thumb::is_target(file, t)) {
            return thumb::build_command(args);
        }
    }
    let mut entry = None;
    let mut output = None;
    let mut target_name = None;
    let mut listing_path = None;
    let mut listing_json = false;
    let mut proven = false;
    let mut json = false;
    let mut debug_info: Option<bool> = None;
    let mut real_time = false;
    let mut k = 1;
    while k < args.len() {
        // `--checks needed|all|none` (LN-1334): `none` is a proven build
        // (R115), `all` keeps every check, whatever the ranges prove.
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
        if args[k] == "--real-time" {
            // A test program's tasks paced by the host's clock, each job
            // measured against its budget (LN-2248).
            real_time = true;
            k += 1;
            continue;
        }
        if let Some(place) = debug_flag(&args[k]) {
            // Debug information in a file of its own, or DWARF in the
            // executable (LN-1586, LN-1610): the code and data are the
            // same without it.
            match place {
                Some(embedded) => debug_info = Some(embedded),
                None => return usage(),
            }
            k += 1;
            continue;
        }
        match (args[k].as_str(), args.get(k + 1)) {
            ("--format", Some(f)) => match f.as_str() {
                "human" => json = false,
                "json" => json = true,
                _ => return usage(),
            },
            ("--main", Some(e)) => entry = Some(e.clone()),
            ("-o", Some(o)) => output = Some(std::path::PathBuf::from(o)),
            ("--listing", Some(l)) => listing_path = Some(std::path::PathBuf::from(l)),
            ("--listing-format", Some(f)) => match f.as_str() {
                "text" => listing_json = false,
                "json" => listing_json = true,
                _ => {
                    eprintln!("unknown listing format `{f}`: the formats are text and json");
                    return ExitCode::from(crate::diag::exit::USAGE);
                }
            },
            ("--target", Some(t)) => target_name = Some(t.clone()),
            _ => return usage(),
        }
        k += 2;
    }
    let source = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    // The program and every module it imports, merged into one program
    // and so into one executable, for the target `--target` names (a
    // bakery `target` block, or a system, LN-524).
    let options = crate::project::Options {
        target: target_name.clone(),
        proven,
    };
    let loaded = match crate::project::load_with(std::path::Path::new(file), &source, &options) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(e.exit_code());
        }
    };
    let target = loaded.target.system;
    // LN-511: Oven, Lane's kernel, runs tasks only from a test program
    // that drives them (`build_tasks`), in logical time; a program with
    // tasks alone has no main to build. A proven build refuses a deadline
    // not shown met, a step over its budget, and a step with no WCET bound
    // (L0873 to L0875, LN-1310), so those come first.
    if loaded.has_tasks && entry.is_none() && loaded.tests.is_none() {
        report(&loaded.sources, &loaded.diags, json);
        if let (true, Some(_)) = (proven, loaded.system.as_ref()) {
            let bakery = loaded.bakery.as_ref().map(|(b, _)| &**b);
            match crate::timing::report::model(bakery, target_name.as_deref()) {
                Ok(model) => {
                    let (_, diags) = crate::timing::report::analyse(&loaded, &model, true);
                    report(&loaded.sources, &diags, json);
                }
                Err(e) => eprintln!("lane build: {e}"),
            }
        }
        eprintln!("error[L0701]: `lane build` builds a program with tasks through a test program that drives it: Oven, Lane's own kernel, runs its tasks in the scenario's logical time (LN-511); a target's real-time kernel isn't built yet (LN-2242)
  = help: build the test program whose bakery block names this one in `tests` (LN-1265), `lane build idle_speed_test.lane`");
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    // R45: the main procedure is the bakery's for this program, unless
    // `--main` names another.
    let Some(entry) = loaded.entry(entry.as_deref()) else {
        eprintln!("{}", crate::no_main_of(&loaded, "lane build"));
        return ExitCode::from(crate::diag::exit::USAGE);
    };
    // By default the executable goes next to the source, where the files
    // it reads are (paths are relative to the executable's folder).
    let output = output.unwrap_or_else(|| {
        std::path::Path::new(file).with_extension(target.extension().unwrap_or(""))
    });
    let failed = loaded
        .diags
        .iter()
        .any(|d| d.severity == crate::diag::Severity::Error);
    if json && (failed || proven) {
        if failed {
            report(&loaded.sources, &loaded.diags, true);
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    } else {
        report(&loaded.sources, &loaded.diags, false);
    }
    if failed {
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    let lowered;
    let program = if proven {
        lowered = proven_program(&loaded.program);
        &lowered
    } else {
        &loaded.program
    };
    let debug_path = debug_info.map(|embedded| debug_path(&output, target, embedded));
    let debug = debug_info.map(|embedded| codegen::DebugOptions {
        dens: crate::debug::values::Dens::of(program),
        comp_dir: build_folder(),
        place: debug_place(embedded, &output, target),
    });
    if real_time && (loaded.tests.is_none() || loaded.system.is_none()) {
        eprintln!("error[L1402]: `--real-time` builds a test program, whose scenario drives a program with tasks in time (LN-2248), and `{file}` is none
  = help: build without `--real-time`, or build the test program whose bakery block names a program with tasks in `tests` (LN-1265)");
        return ExitCode::from(crate::diag::exit::USAGE);
    }
    // A test program (LN-1265): its scenario drives the program with
    // tasks it tests, under Oven, Lane's kernel, in logical time (LN-511),
    // or with `--real-time` paced by the host's clock (LN-2248).
    let built = match (&loaded.tests, &loaded.system) {
        (Some(_), Some(system)) => codegen::build_tasks_with(
            program,
            system,
            &entry,
            loaded.sources.file_table(),
            target,
            debug.as_ref(),
            real_time,
        ),
        _ => codegen::build_files_debug(
            program,
            &entry,
            loaded.sources.file_table(),
            target,
            debug.as_ref(),
        ),
    };
    let built = match built {
        Ok(b) => b,
        Err(d) => {
            report(&loaded.sources, &[d], json && proven);
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    };
    // LN-525: the computed stack fits in the target's.
    let stack_limit = loaded.target.stack_kibibytes.saturating_mul(1024);
    if built.stack_bytes > stack_limit {
        let (span, file) = loaded.target.at.clone().unzip();
        let mut d = crate::diag::Diagnostic::error(
            "L0888",
            span.unwrap_or_default(),
            format!(
                "the program needs {} KiB of stack, and target `{}` has {} KiB",
                built.stack_bytes.div_ceil(1024),
                loaded.target.name,
                loaded.target.stack_kibibytes
            ),
        )
        .with_help("give the target more stack (`stack__kibibytes` in its bakery `target` block), or keep less in each procedure's locals (a large array belongs in the main procedure, whose locals are static memory, LN-1125, passed down to the routines that use it)");
        d.file = file;
        report(&loaded.sources, &[d], json && proven);
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    // R115: a proven build refuses to build while a run-time check
    // remains unproven; one that passes writes the same executable.
    if proven {
        match certify_output(&built, &loaded.program, &entry) {
            Some((diags, summary)) => {
                let mut all = loaded.diags.clone();
                all.extend(diags);
                report(&loaded.sources, &all, json);
                eprintln!("proven build refused: {summary}");
                return ExitCode::from(crate::diag::exit::COMPILE);
            }
            None if json => report(&loaded.sources, &loaded.diags, true),
            None => {}
        }
    }
    if let Err(e) = std::fs::write(&output, &built.exe) {
        eprintln!("error: cannot write {}: {e}", output.display());
        return ExitCode::from(crate::diag::exit::CANT_CREATE);
    }
    if let Err(code) = write_debug_file(&built, debug_path.flatten()) {
        return code;
    }
    if let Some(path) = listing_path {
        let name = output
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let text = match listing::render(
            &built.listing,
            &built.exe,
            &name,
            &loaded.program.ranges,
            listing_json,
        ) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("error: cannot write the listing: {e}");
                return ExitCode::from(crate::diag::exit::CANT_CREATE);
            }
        };
        if let Err(e) = std::fs::write(&path, text) {
            eprintln!("error: cannot write {}: {e}", path.display());
            return ExitCode::from(crate::diag::exit::CANT_CREATE);
        }
    }
    eprintln!(
        "built {}{} ({} bytes: {} bytes of code, {} function(s); stack {} KiB)",
        output.display(),
        if proven {
            ", proven: no run-time check remains"
        } else {
            ""
        },
        built.exe.len(),
        built.code_bytes,
        built.functions,
        built.stack_bytes / 1024
    );
    ExitCode::SUCCESS
}

/// `lane build --ir <file.ir> [--target <system>] [-o out]` (LN-1129):
/// compile the Lane IR a compiler wrote (`lane ir`, or stage 1) into an
/// executable. The IR names its main procedure, its status's exit codes,
/// and the target it was checked for, whose stack the build must fit
/// (L0888); `--target` names another system (`windows-x86-64`,
/// `linux-x86-64`). Its run-time errors name the file and line, with no
/// source line: the IR carries no source.
pub fn build_ir_command(args: &[String]) -> ExitCode {
    let usage = || {
        eprintln!("usage: lane build --ir <file.ir> [--target <system>] [-o out] [--debug-info[=embedded]]: the IR names its main procedure (its `start` line) and keeps the checks it was written with (`lane ir --checks all`)");
        ExitCode::from(crate::diag::exit::USAGE)
    };
    let Some(file) = args.first() else {
        return usage();
    };
    let mut output = None;
    let mut system = None;
    let mut debug_info: Option<bool> = None;
    let mut k = 1;
    while k < args.len() {
        if let Some(place) = debug_flag(&args[k]) {
            match place {
                Some(embedded) => debug_info = Some(embedded),
                None => return usage(),
            }
            k += 1;
            continue;
        }
        match (args[k].as_str(), args.get(k + 1)) {
            ("-o", Some(o)) => output = Some(std::path::PathBuf::from(o)),
            ("--target", Some(t)) => match target::Target::parse(t) {
                Some(t) => system = Some(t),
                None => {
                    let names: Vec<&str> = target::ALL.iter().map(|t| t.name()).collect();
                    eprintln!(
                        "`{t}` is no system Lane builds for: with `--ir`, `--target` names one of {}",
                        names.join(", ")
                    );
                    return ExitCode::from(crate::diag::exit::USAGE);
                }
            },
            _ => return usage(),
        }
        k += 2;
    }
    let read = match crate::read_ir_file(file) {
        Ok(r) => r,
        Err(code) => return code,
    };
    let header = &read.header;
    let (name, default_system, stack_kibibytes) = header.target.clone().unwrap_or_else(|| {
        let host = target::Target::host();
        (
            host.name().to_string(),
            host,
            crate::limits::DEFAULT_STACK_KIBIBYTES,
        )
    });
    let system = system.unwrap_or(default_system);
    let output = output.unwrap_or_else(|| {
        std::path::Path::new(file).with_extension(system.extension().unwrap_or(""))
    });
    let start = header.start.to_ascii_lowercase();
    // The reader has checked the main procedure (R37).
    let files = header
        .files
        .iter()
        .map(|f| (f.clone(), String::new()))
        .collect();
    // The IR keeps no deltas: fixed-point values are described as their
    // stored whole numbers.
    let debug_path = debug_info.map(|embedded| debug_path(&output, system, embedded));
    let debug = debug_info.map(|embedded| codegen::DebugOptions {
        dens: Default::default(),
        comp_dir: build_folder(),
        place: debug_place(embedded, &output, system),
    });
    let built = match codegen::build_ir_debug(
        &read.program,
        Ok((start, header.exit_codes.clone())),
        &header.start,
        files,
        system,
        debug.as_ref(),
    ) {
        Ok(b) => b,
        Err(d) => {
            eprint!("{}", crate::render_from_ir(&d, header));
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    };
    // LN-525: the computed stack fits in the target's.
    if built.stack_bytes > stack_kibibytes.saturating_mul(1024) {
        let d = crate::diag::Diagnostic::error(
            "L0888",
            crate::span::Span::default(),
            format!(
                "the program needs {} KiB of stack, and target `{name}` has {stack_kibibytes} KiB",
                built.stack_bytes.div_ceil(1024)
            ),
        )
        .with_help("give the target more stack (`stack__kibibytes` in its bakery `target` block) and write the IR again, or keep less in each procedure's locals");
        eprint!("{}", crate::diag::render_human(&d, file, ""));
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    if let Err(e) = std::fs::write(&output, &built.exe) {
        eprintln!("error: cannot write {}: {e}", output.display());
        return ExitCode::from(crate::diag::exit::CANT_CREATE);
    }
    if let Err(code) = write_debug_file(&built, debug_path.flatten()) {
        return code;
    }
    eprintln!(
        "built {} from {file} ({} bytes: {} bytes of code, {} function(s); stack {} KiB)",
        output.display(),
        built.exe.len(),
        built.code_bytes,
        built.functions,
        built.stack_bytes / 1024
    );
    ExitCode::SUCCESS
}

/// `--debug-info` (`Some(Some(false))`: a file of its own) or
/// `--debug-info=embedded` (`Some(Some(true))`, LN-1610); `Some(None)` for
/// another value; `None` for another argument.
fn debug_flag(arg: &str) -> Option<Option<bool>> {
    match arg.strip_prefix("--debug-info")? {
        "" => Some(Some(false)),
        "=embedded" => Some(Some(true)),
        other => {
            eprintln!(
                "`--debug-info{other}`: write `--debug-info` (a file of its own beside the executable) or `--debug-info=embedded` (DWARF inside it)"
            );
            Some(None)
        }
    }
}

/// The separate debug file beside `output` (LN-1610): `x.exe` has `x.pdb`
/// on Windows, `x` has `x.debug` on Linux; `None` when it is embedded.
fn debug_path(
    output: &std::path::Path,
    target: target::Target,
    embedded: bool,
) -> Option<std::path::PathBuf> {
    if embedded {
        return None;
    }
    Some(match target {
        target::Target::WindowsX64 => output.with_extension("pdb"),
        target::Target::LinuxX64 => {
            let mut name = output.as_os_str().to_owned();
            name.push(".debug");
            std::path::PathBuf::from(name)
        }
    })
}

/// Where the debug information goes: the separate file is named in the
/// executable without its folder, so the two can be moved together.
fn debug_place(
    embedded: bool,
    output: &std::path::Path,
    target: target::Target,
) -> codegen::DebugPlace {
    match debug_path(output, target, embedded) {
        None => codegen::DebugPlace::Embedded,
        Some(path) => codegen::DebugPlace::Separate {
            name: path
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned()),
        },
    }
}

/// Write the separate debug file, when the build made one.
fn write_debug_file(
    built: &codegen::Output,
    path: Option<std::path::PathBuf>,
) -> Result<(), ExitCode> {
    if let (Some(bytes), Some(path)) = (&built.debug_file, path) {
        if let Err(e) = std::fs::write(&path, bytes) {
            eprintln!("error: cannot write {}: {e}", path.display());
            return Err(ExitCode::from(crate::diag::exit::CANT_CREATE));
        }
    }
    Ok(())
}

/// The folder a build runs in, which the debug information names as the
/// compile unit's (`DW_AT_comp_dir`), as C compilers do.
fn build_folder() -> String {
    std::env::current_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selftest_exe_is_deterministic() {
        let a = selftest_exe();
        assert_eq!(&a[..2], b"MZ");
        assert_eq!(a, selftest_exe());
    }

    /// Write `exe` to a fresh temporary directory, run it, and return
    /// (exit code, stdout).
    #[cfg(windows)]
    fn run_exe(name: &str, exe: &[u8]) -> (Option<i32>, Vec<u8>) {
        let dir = std::env::temp_dir().join(format!("lane-native-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.exe"));
        std::fs::write(&path, exe).unwrap();
        let out = std::process::Command::new(&path).output().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        (out.status.code(), out.stdout)
    }

    #[cfg(windows)]
    #[test]
    fn selftest_exe_runs() {
        let (code, stdout) = run_exe("selftest", &selftest_exe());
        assert_eq!(
            String::from_utf8_lossy(&stdout),
            "Hello from Lane\n-1234567890123\n"
        );
        assert_eq!(code, Some(0));
    }

    #[cfg(windows)]
    #[test]
    fn decimal_printing_edge_cases() {
        let values = [0, 7, -1, 10, -10, 1_000_000, i64::MAX, i64::MIN];
        let (code, stdout) = run_exe("decimal", &print_program(&values));
        let mut expected = String::from("Hello from Lane\n");
        for v in values {
            expected.push_str(&format!("{v}\n"));
        }
        assert_eq!(String::from_utf8_lossy(&stdout), expected);
        assert_eq!(code, Some(0));
    }
}
