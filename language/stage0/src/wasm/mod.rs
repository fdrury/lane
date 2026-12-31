//! WebAssembly back end: Lane to a `.wasm` module for WASI preview 1.
//!
//! `lane build <file.lane> --target wasi-wasm32 [--main <procedure>] [-o
//! out.wasm]` compiles the program's IR (`../ir/mod.rs`), the same
//! instructions the VM runs and native code compiles, into a WebAssembly
//! module written directly in the binary format (`encode.rs`), with no
//! tool or crate involved. The module imports WASI preview 1
//! (`wasi_snapshot_preview1`): `fd_write` for standard output and error,
//! `proc_exit` for the exit status. It runs under wasmtime, and in a
//! browser with a small WASI shim. See `README.md` in this folder.
//!
//! | File | Role |
//! |------|------|
//! | `encode.rs` | The binary format: LEB128, sections, one function's instructions |
//! | `cfg.rs` | Basic blocks, dominators, loop headers and merge points: the IR's jumps as structured control flow |
//! | `gen.rs` | The IR to WebAssembly, instruction by instruction, with every run-time check |
//! | `arrays.rs` | Arrays and text: objects in static memory, indexing, copying, lengths |
//! | `records.rs` | Records: their layout, and paths into them (`a[i].b.c[j]`) |
//! | `runtime.rs` | The routines every module carries: buffered output, numbers, stops |

mod arrays;
mod cfg;
mod colls;
mod encode;
mod files;
mod floats;
mod gen;
mod records;
mod runtime;
mod show;
#[cfg(test)]
pub(crate) mod tests;
mod text;
mod views;
mod wide;

use std::process::ExitCode;

use crate::diag::Diagnostic;
use crate::ir::Program as Ir;
use crate::span::Span;

/// The name `--target` takes: the system, then the processor, as
/// `windows-x86-64` and `linux-x86-64` are named.
pub const TARGET: &str = "wasi-wasm32";

/// Compile the Lane IR into a WebAssembly module that starts at its main
/// procedure: `start` is the main procedure's lowercased name and the
/// exit codes of its status (R122), or why it can't start there.
pub fn build_ir(
    ir: &Ir,
    start: Result<(String, Option<Vec<u8>>), Diagnostic>,
    entry: &str,
    files: Vec<(String, String)>,
) -> Result<Vec<u8>, Diagnostic> {
    // LN-511: a job's built-ins need the kernel, which isn't built.
    let (norm, exit_codes) = start?;
    let Some(&index) = ir.func_index.get(&norm) else {
        return Err(Diagnostic::error(
            "L0623",
            Span::default(),
            format!("no procedure `{entry}` to start at"),
        ));
    };
    if let Some(at) = (0..ir.code.len())
        .find(|&at| matches!(ir.code[at], crate::ir::Op::Call(f, ..) if f == index))
    {
        return Err(Diagnostic::error(
            "L0640",
            ir.spans[at],
            format!("`{entry}` is the main procedure, and nothing may call it"),
        ));
    }
    gen::Gen::new(ir, files).program(index as usize, exit_codes)
}

/// Compile a checked program from its main procedure `entry`.
pub fn build(
    program: &crate::ast::Program,
    entry: &str,
    files: Vec<(String, String)>,
) -> Result<Vec<u8>, Diagnostic> {
    let ir = crate::ir::lower(program);
    let start = crate::start::find(program, entry)
        .map(|f| (f.name.norm.clone(), crate::start::exit_codes(program, f)));
    build_ir(&ir, start, entry, files)
}

/// Does this `lane build` name the WebAssembly target?
pub fn wanted(args: &[String]) -> bool {
    args.windows(2)
        .any(|w| w[0] == "--target" && w[1] == TARGET)
}

/// `lane build <file.lane> --target wasi-wasm32 [--main <procedure>] [-o
/// out.wasm] [--checks needed|all|none]` (LN-1334).
pub fn build_command(args: &[String]) -> ExitCode {
    let usage = || {
        eprintln!("usage: lane build <file.lane> --target {TARGET} [--main <procedure>] [-o out.wasm] [--checks needed|all|none]");
        ExitCode::from(crate::diag::exit::USAGE)
    };
    let Some(file) = args.first() else {
        return usage();
    };
    let mut entry = None;
    let mut output = None;
    let mut k = 1;
    while k < args.len() {
        // `--checks all` keeps every check (LN-1334). A proven build,
        // `--checks none`, lists the checks left in the code it built,
        // which only the native back ends can do yet (LN-2035).
        match crate::checks_option::read(args, k) {
            Some(Ok(crate::checks_option::Checks::None)) => {
                eprintln!("`lane build --target {TARGET} --checks none`: a proven build isn't made for WebAssembly yet; build with `--checks needed` or `--checks all`, or prove the program with `lane check --checks none` (LN-2035)");
                return ExitCode::from(crate::diag::exit::USAGE);
            }
            Some(Ok(c)) => {
                c.apply();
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
            ("--target", Some(t)) if t == TARGET => {}
            (other, _) => {
                eprintln!(
                    "`{other}`: with `--target {TARGET}`, `lane build` takes `--main`, `-o` and `--checks`"
                );
                return usage();
            }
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
    // The program is checked for the machine running the compiler: the
    // WebAssembly target has no bakery `target` block of its own yet
    // (LN-2031).
    let options = crate::project::Options {
        target: None,
        proven: false,
    };
    let loaded = match crate::project::load_with(std::path::Path::new(file), &source, &options) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(e.exit_code());
        }
    };
    if loaded.has_tasks && entry.is_none() {
        let d = gen::unsupported(
            Span::default(),
            "a program with tasks: Lane's kernel, which runs them, isn't built (LN-511)",
        );
        crate::native::report(&loaded.sources, &[d], false);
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
    let output = output.unwrap_or_else(|| std::path::Path::new(file).with_extension("wasm"));
    let bytes = match build(&loaded.program, &entry, loaded.sources.file_table()) {
        Ok(b) => b,
        Err(d) => {
            crate::native::report(&loaded.sources, &[d], false);
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    };
    if let Err(e) = std::fs::write(&output, &bytes) {
        eprintln!("error: cannot write {}: {e}", output.display());
        return ExitCode::from(crate::diag::exit::CANT_CREATE);
    }
    eprintln!(
        "built {} ({} bytes of WebAssembly, for WASI preview 1)",
        output.display(),
        bytes.len()
    );
    ExitCode::SUCCESS
}
