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
pub mod run;
mod runtime;
mod show;
pub mod stack;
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

/// The call stack the engine gives a module when the target doesn't say:
/// wasmtime's default `max_wasm_stack`, 512 KiB (LN-2034).
pub const DEFAULT_STACK_KIBIBYTES: u64 = 512;

/// A built module, and the deepest call stack it can use (LN-2034).
pub struct Built {
    pub bytes: Vec<u8>,
    pub stack: stack::Bound,
    /// The failure paths left in the code, for a proven build (LN-2403).
    pub trace: crate::native::listing::Trace,
}

/// Compile the Lane IR into a WebAssembly module that starts at its main
/// procedure: `start` is the main procedure's lowercased name and the
/// exit codes of its status (R122), or why it can't start there.
pub fn build_ir(
    ir: &Ir,
    start: Result<(String, Option<Vec<u8>>), Diagnostic>,
    entry: &str,
    files: Vec<(String, String)>,
) -> Result<Built, Diagnostic> {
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
    // Whole numbers of up to 128 bits are built (LN-1403); wider ones
    // (LN-1940) run on the VM and natively.
    if let Some((span, w)) = ir.wider_than(crate::types::Width::W128) {
        return Err(gen::unsupported(span, format!("{w}-bit whole numbers")));
    }
    let (bytes, stack, trace) = gen::Gen::new(ir, files).program(index as usize, exit_codes)?;
    Ok(Built {
        bytes,
        stack,
        trace,
    })
}

/// Compile a checked program from its main procedure `entry` (the tests
/// and the random programs' oracle; `lane build` goes through
/// `build_command`).
#[cfg(test)]
pub fn build(
    program: &crate::ast::Program,
    entry: &str,
    files: Vec<(String, String)>,
) -> Result<Vec<u8>, Diagnostic> {
    build_full(program, entry, files).map(|b| b.bytes)
}

/// `build`, with the module's stack bound.
pub fn build_full(
    program: &crate::ast::Program,
    entry: &str,
    files: Vec<(String, String)>,
) -> Result<Built, Diagnostic> {
    let ir = crate::ir::lower(program);
    let start = crate::start::find(program, entry)
        .map(|f| (f.name.norm.clone(), crate::start::exit_codes(program, f)));
    build_ir(&ir, start, entry, files)
}

/// Does `--target <name>` name the WebAssembly target: `wasi-wasm32`, or
/// a bakery `target` block above `file` whose `system` is (LN-2031)?
pub fn is_target(file: &str, name: &str) -> bool {
    name.eq_ignore_ascii_case(TARGET)
        || crate::native::thumb::layout::bakery_block(std::path::Path::new(file), name)
            .is_some_and(|b| b.wasm)
}

/// Does this `lane build` name the WebAssembly target?
pub fn wanted(args: &[String]) -> bool {
    let file = args.first().map_or("", String::as_str);
    args.windows(2)
        .any(|w| w[0] == "--target" && is_target(file, &w[1]))
}

/// L1460 and L1461: the module needs more stack or memory than the
/// target gives (LN-2034, LN-2031).
pub fn fits(built: &Built, target: &crate::project::Selected) -> Result<(), Diagnostic> {
    let at = target.at.as_ref().map(|(s, _)| *s).unwrap_or_default();
    let file = target.at.as_ref().map(|(_, f)| f.clone());
    let given = target.stack_kibibytes.saturating_mul(1024);
    if built.stack.bytes > given {
        let mut d = Diagnostic::error(
            "L1460",
            at,
            format!(
                "the module's call stack can reach {} bytes ({} calls deep), and the target `{}` gives the engine's stack {} KiB",
                built.stack.bytes, built.stack.calls, target.name, target.stack_kibibytes
            ),
        )
        .with_help("lower a recursion's stated depth, or give the target a larger `stack__kibibytes` (a bakery `target` block with `system: \"wasi-wasm32\",`) and run the module with that stack (LN-2034)");
        d.file = file;
        return Err(d);
    }
    let memory = memory_bytes(&built.bytes);
    let room = target.memory_mebibytes.saturating_mul(1024 * 1024);
    if memory > room {
        let mut d = Diagnostic::error(
            "L1461",
            at,
            format!(
                "the module's memory is {memory} bytes, and the target `{}` gives {} MiB",
                target.name, target.memory_mebibytes
            ),
        )
        .with_help(
            "hold smaller arrays, or give the target a larger `memory__mebibytes` (LN-2031)",
        );
        d.file = file;
        return Err(d);
    }
    Ok(())
}

/// The bytes of a module's memory: its minimum pages, from the memory
/// section (id 5) the back end writes, one memory with a maximum.
fn memory_bytes(module: &[u8]) -> u64 {
    fn uleb(b: &[u8], k: &mut usize) -> u64 {
        let (mut v, mut shift) = (0u64, 0);
        while *k < b.len() {
            let byte = b[*k];
            *k += 1;
            v |= u64::from(byte & 0x7f) << shift;
            shift += 7;
            if byte & 0x80 == 0 || shift >= 64 {
                break;
            }
        }
        v
    }
    let mut k = 8;
    while k < module.len() {
        let id = module[k];
        k += 1;
        let len = uleb(module, &mut k) as usize;
        if id == 5 {
            let mut j = k;
            let _count = uleb(module, &mut j);
            let _flags = uleb(module, &mut j);
            return uleb(module, &mut j) * 65536;
        }
        k += len;
    }
    0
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
    let mut target = None;
    let mut proven = false;
    let mut k = 1;
    while k < args.len() {
        // `--checks all` keeps every check (LN-1334); `--checks none` is
        // a proven build, written only when no run-time check is left in
        // its code (R115, LN-2403), as natively.
        match crate::checks_option::read(args, k) {
            Some(Ok(c)) => {
                proven = c.proven();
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
            ("--target", Some(t)) if is_target(file, t) => target = Some(t.clone()),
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
    // The program is checked for the machine running the compiler; the
    // target (`wasi-wasm32`, or a bakery block whose `system` is) gives
    // the engine's stack and the memory (LN-2031).
    let options = crate::project::Options { target, proven };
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
    // A proven build lowers no code for proof lines, which are proved
    // instead (LN-150), as natively.
    let proven_program;
    let program = if proven {
        proven_program = crate::native::proven_program(&loaded.program);
        &proven_program
    } else {
        &loaded.program
    };
    let built = match build_full(program, &entry, loaded.sources.file_table())
        .and_then(|b| fits(&b, &loaded.target).map(|()| b))
    {
        Ok(b) => b,
        Err(d) => {
            crate::native::report(&loaded.sources, &[d], false);
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    };
    // R115: each run-time check left in the module is listed (L0853),
    // and the module isn't written.
    if proven {
        if let Some((diags, summary)) =
            crate::native::certify_trace(&built.trace, &loaded.program, &[&entry])
        {
            crate::native::report(&loaded.sources, &diags, false);
            eprintln!("proven build refused: {summary}");
            return ExitCode::from(crate::diag::exit::COMPILE);
        }
    }
    let bytes = built.bytes;
    if let Err(e) = std::fs::write(&output, &bytes) {
        eprintln!("error: cannot write {}: {e}", output.display());
        return ExitCode::from(crate::diag::exit::CANT_CREATE);
    }
    eprintln!(
        "built {} ({} bytes of WebAssembly, for WASI preview 1; call stack at most {} bytes of the target's {} KiB{})",
        output.display(),
        bytes.len(),
        built.stack.bytes,
        loaded.target.stack_kibibytes,
        if proven {
            "; proven: no run-time check remains"
        } else {
            ""
        }
    );
    ExitCode::SUCCESS
}
