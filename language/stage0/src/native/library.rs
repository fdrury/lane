//! `lane build <package.lane> --library` and `lane header <package.lane>`
//! (R54, LN-023, design notes 13.4): a package's public routines, the ones
//! its `.liner` lists, as a relocatable object a C program links
//! (`object.rs`), and the C header that describes them
//! (`codegen/export.rs`).
//!
//! The package is checked as `lane check` checks a body with its spec;
//! every routine the `.liner` lists is exported, in its order, named
//! `<package>_<routine>` in C, beside `<package>__init` and
//! `<package>__detail` (a Lane name never starts with `_`, so these never
//! clash with one).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use super::codegen::export::{self, Exported, FieldRanges};
use super::target::Target;
use crate::ast::{Item, RangeSpec};
use crate::checks_option::Checks;
use crate::diag::{exit, Diagnostic};

fn usage() -> ExitCode {
    eprintln!(
        "usage: lane build <package.lane> --library [--target <target>] [-o <object>] [--header <file.h>] [--checks needed|all|none]\n       lane header <package.lane> [--target <target>] [-o <file.h>]"
    );
    ExitCode::from(exit::USAGE)
}

/// The options both commands take.
struct Request {
    file: String,
    target: Option<String>,
    output: Option<PathBuf>,
    header: Option<PathBuf>,
    checks: Checks,
}

fn read_args(args: &[String], header_only: bool) -> Option<Request> {
    let file = args.first()?.clone();
    let mut r = Request {
        file,
        target: None,
        output: None,
        header: None,
        checks: Checks::Needed,
    };
    let mut k = 1;
    while k < args.len() {
        if args[k] == "--library" && !header_only {
            k += 1;
            continue;
        }
        // `--checks needed|all|none` (LN-1334, LN-2335), as for an
        // executable: `none` builds only if every check is proven.
        match crate::checks_option::read(args, k) {
            Some(Ok(checks)) if !header_only => {
                r.checks = checks;
                k += 2;
                continue;
            }
            Some(Err(message)) => {
                eprintln!("{message}");
                return None;
            }
            _ => {}
        }
        match (args[k].as_str(), args.get(k + 1)) {
            ("--target", Some(t)) => r.target = Some(t.clone()),
            ("-o", Some(o)) => r.output = Some(PathBuf::from(o)),
            ("--header", Some(h)) if !header_only => r.header = Some(PathBuf::from(h)),
            _ => return None,
        }
        k += 2;
    }
    Some(r)
}

/// Whether `args` (after `build`) ask for a library.
pub fn wanted(args: &[String]) -> bool {
    args.iter().any(|a| a == "--library")
}

/// `lane build <package.lane> --library`.
pub fn build_command(args: &[String]) -> ExitCode {
    match read_args(args, false) {
        Some(r) => run(r, false),
        None => usage(),
    }
}

/// `lane header <package.lane>`.
pub fn header_command(args: &[String]) -> ExitCode {
    match read_args(args, true) {
        Some(r) => run(r, true),
        None => usage(),
    }
}

/// The routines a `.liner` lists, each with its signature as written
/// there (with its proof lines): the lines from its first to the `;` that
/// ends it.
fn listed(spec: &str, items: &[Item]) -> Vec<(String, String)> {
    let lines: Vec<&str> = spec.lines().collect();
    let mut out = Vec::new();
    for item in items {
        let Item::Function(f) = item else {
            continue;
        };
        let first = (f.name.span.line as usize).saturating_sub(1);
        let mut text = Vec::new();
        let mut k = first;
        while k < lines.len() {
            text.push(lines[k].trim_end());
            let ends = lines[k].trim_end().ends_with(';');
            let next_is_proof = lines
                .get(k + 1)
                .is_some_and(|l| l.trim_start().starts_with("--"));
            if ends && !next_is_proof {
                break;
            }
            k += 1;
        }
        out.push((f.name.norm.clone(), text.join("\n")));
    }
    out
}

/// Each record field's declared range, its bounds folded with the
/// program's constants.
fn field_ranges(program: &crate::ast::Program, ir: &crate::ir::Program) -> FieldRanges {
    let consts: std::collections::HashMap<&str, i128> = ir
        .global_names
        .iter()
        .filter_map(|g| g.konst.map(|v| (g.name.norm.as_str(), v)))
        .collect();
    let value = |n: &crate::ast::Name| consts.get(n.norm.as_str()).map(|v| (*v).into());
    let mut out = FieldRanges::default();
    for item in &program.items {
        let Item::Record(r) = item else {
            continue;
        };
        for f in &r.fields {
            let key = (r.name.norm.clone(), f.name.norm.clone());
            if let Some(steps) = fixed_range(&f.range, &f.delta) {
                out.fixed.insert(key.clone(), steps);
            }
            if let Some(RangeSpec::Bounds { low, high, .. }) = &f.range {
                if let (Some(lo), Some(hi)) = (
                    crate::ranges::fold(low, &value).and_then(|v| v.to_i128()),
                    crate::ranges::fold(high, &value).and_then(|v| v.to_i128()),
                ) {
                    out.whole.insert(key, (lo, hi));
                }
            }
        }
    }
    out
}

/// What a library build gives: the library and its target, or nothing;
/// and the messages (rendered warnings and errors) with the exit status.
pub struct Outcome {
    pub built: Option<(export::LibraryOutput, Target)>,
    pub messages: String,
    pub exit: u8,
}

/// The fixed-point parameters and result of the routine `norm` (LN-2327):
/// each one's delta 1/N and its range in steps, when both are written in
/// numbers (`range 0.0 .. 1_000.0__metres_q delta 0.001`).
fn fixed_steps(
    program: &crate::ast::Program,
    norm: &str,
) -> (Vec<Option<export::FixedSteps>>, Option<export::FixedSteps>) {
    let steps = fixed_range;
    for item in &program.items {
        if let Item::Function(f) = item {
            if f.name.norm.eq_ignore_ascii_case(norm) {
                let params = f.params.iter().map(|p| steps(&p.range, &p.delta)).collect();
                return (params, steps(&f.result_range, &f.result_delta));
            }
        }
    }
    (Vec::new(), None)
}

/// A fixed-point value's delta 1/N and range in steps, when both are
/// written in numbers and the range fits 64 bits. The checker has already
/// written each literal bound as its stored whole number of steps
/// (`units::fixed_bounds`); a bound that names a constant is left as it
/// is, and isn't taken.
fn fixed_range(
    range: &Option<RangeSpec>,
    delta: &Option<crate::ast::Delta>,
) -> Option<export::FixedSteps> {
    let den = crate::fixed::den(delta.as_ref()?).ok()?;
    let Some(RangeSpec::Bounds { low, high, .. }) = range else {
        return None;
    };
    let steps = |e: &crate::ast::Expr| match crate::fixed::exact(e) {
        Some((k, 1)) => Some(k),
        _ => None,
    };
    let (lo, hi) = (steps(low)?, steps(high)?);
    (i128::from(i64::MIN) <= lo && hi <= i128::from(i64::MAX)).then_some((den, lo, hi))
}

fn refused(d: Diagnostic) -> Outcome {
    Outcome {
        built: None,
        messages: crate::diag::render_human(&d, "", ""),
        exit: exit::COMPILE,
    }
}

/// Build the library of the package whose body is at `path` for
/// `target` (a system, or a bakery `target` block; the host's when none).
#[cfg(test)]
pub fn build(path: &Path, target: Option<&str>) -> Outcome {
    build_checked(path, target, Checks::Needed)
}

/// `build`, keeping the run-time checks `checks` says (LN-1334): a proven
/// build (`none`) is refused while a check remains unproven (L0853). The
/// boundary's own checks of what C passes are kept in every build.
pub fn build_checked(path: &Path, target: Option<&str>, checks: Checks) -> Outcome {
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            return Outcome {
                built: None,
                messages: format!("cannot read `{}`: {e}\n", path.display()),
                exit: exit::NO_INPUT,
            }
        }
    };
    let spec_path = path.with_extension("liner");
    let Ok(spec) = std::fs::read_to_string(&spec_path) else {
        return refused(
            Diagnostic::error(
                "L1420",
                crate::span::Span::default(),
                format!(
                    "`{}` is not a package: a library C calls is built from a package's body and its `.liner`, and `{}` can't be read",
                    path.display(),
                    spec_path.display()
                ),
            )
            .with_help("write the routines C may call in the package's `.liner` (`pid.liner` beside `pid.lane`), then `lane build pid.lane --library`"),
        );
    };
    if let Some(t) = target {
        if super::thumb::is_target(&path.display().to_string(), t) || t.starts_with("wasm") {
            return refused(Diagnostic::error(
                "L1423",
                crate::span::Span::default(),
                format!("a library C calls is built for x86-64 Windows and Linux so far, and `{t}` is neither (LN-2330)"),
            )
            .with_help("build with `--target windows-x86-64` or `--target linux-x86-64`"));
        }
    }
    let options = crate::project::Options {
        target: target.map(str::to_string),
        proven: checks.proven(),
    };
    checks.apply();
    let loaded = match crate::project::load_with(path, &source, &options) {
        Ok(l) => l,
        Err(e) => {
            return Outcome {
                built: None,
                messages: format!("{e}\n"),
                exit: e.exit_code(),
            }
        }
    };
    let mut messages: String = loaded
        .diags
        .iter()
        .map(|d| loaded.sources.render(d))
        .collect();
    if loaded
        .diags
        .iter()
        .any(|d| d.severity == crate::diag::Severity::Error)
    {
        return Outcome {
            built: None,
            messages,
            exit: exit::COMPILE,
        };
    }
    let target = loaded.target.system;
    let mut diags = Vec::new();
    let items = crate::project::parse_spec(&spec, 0, &crate::limits::Limits::default(), &mut diags);
    // A proven build lowers no code for proof lines, which are proved
    // instead (LN-150), as an executable's.
    let lowered;
    let program = if checks.proven() {
        lowered = super::proven_program(&loaded.program);
        &lowered
    } else {
        &loaded.program
    };
    let ir = crate::ir::lower(program);
    let mut exports = Vec::new();
    for (norm, signature) in listed(&spec, &items) {
        let Some(&func) = ir.func_index.get(&norm) else {
            continue;
        };
        let (fixed, fixed_result) = fixed_steps(&loaded.program, &norm);
        exports.push(Exported {
            func: func as usize,
            signature,
            fixed,
            fixed_result,
        });
    }
    if exports.is_empty() {
        return refused(
            Diagnostic::error(
                "L1420",
                crate::span::Span::default(),
                format!(
                    "`{}` lists no function or procedure, so the library would have nothing for C to call",
                    spec_path.display()
                ),
            )
            .with_help("list the routines C may call in the `.liner`, each signature as the body writes it"),
        );
    }
    // A proven build lowers no precondition check, as each is proved at
    // every call (LN-150); a call from C is proved nowhere, so an entry
    // point's `requires` would go unchecked (LN-2337).
    if checks.proven() {
        for item in &loaded.program.items {
            let Item::Function(f) = item else {
                continue;
            };
            let exported = exports
                .iter()
                .any(|e| ir.funcs[e.func].name.eq_ignore_ascii_case(&f.name.norm));
            if exported && !f.requires.is_empty() {
                let d = Diagnostic::error(
                    "L1424",
                    f.name.span,
                    format!(
                        "`{}` has a precondition (`requires`), which a proven build proves at each call instead of checking, and a call from C is proved nowhere",
                        f.name.text
                    ),
                )
                .with_help("build the library with `--checks needed`, which checks each precondition when C calls; or give C a routine with no precondition that checks the condition and calls this one");
                messages.push_str(&loaded.sources.render(&d));
                return Outcome {
                    built: None,
                    messages,
                    exit: exit::COMPILE,
                };
            }
        }
    }
    let prefix = path.file_stem().map_or("lane".to_string(), |s| {
        s.to_string_lossy().to_ascii_lowercase()
    });
    let ranges = field_ranges(&loaded.program, &ir);
    let routines: Vec<String> = exports
        .iter()
        .map(|e| ir.funcs[e.func].name.clone())
        .collect();
    match export::build_library(
        &ir,
        &exports,
        &prefix,
        loaded.sources.file_table(),
        target,
        &ranges,
    ) {
        Ok(b) => {
            // R115: a proven build refuses while a run-time check the
            // entry points reach remains unproven (L0853).
            if checks.proven() {
                let entries: Vec<&str> = routines.iter().map(String::as_str).collect();
                if let Some((diags, summary)) = super::certify_trace(&b.trace, program, &entries) {
                    for d in &diags {
                        messages.push_str(&loaded.sources.render(d));
                    }
                    messages.push_str(&format!("proven build refused: {summary}\n"));
                    return Outcome {
                        built: None,
                        messages,
                        exit: exit::COMPILE,
                    };
                }
            }
            Outcome {
                built: Some((b, target)),
                messages,
                exit: 0,
            }
        }
        Err(d) => {
            messages.push_str(&loaded.sources.render(&d));
            Outcome {
                built: None,
                messages,
                exit: exit::COMPILE,
            }
        }
    }
}

fn run(r: Request, header_only: bool) -> ExitCode {
    let path = Path::new(&r.file);
    let outcome = build_checked(path, r.target.as_deref(), r.checks);
    eprint!("{}", outcome.messages);
    let Some((built, target)) = outcome.built else {
        return ExitCode::from(outcome.exit);
    };
    let ext = match target {
        Target::WindowsX64 => "obj",
        Target::LinuxX64 => "o",
    };
    let object_path = r.output.clone().unwrap_or_else(|| path.with_extension(ext));
    let header_path = if header_only {
        r.output.clone().unwrap_or_else(|| path.with_extension("h"))
    } else {
        r.header
            .clone()
            .unwrap_or_else(|| object_path.with_extension("h"))
    };
    if !header_only {
        if let Err(e) = std::fs::write(&object_path, &built.object) {
            eprintln!("error: cannot write {}: {e}", object_path.display());
            return ExitCode::from(exit::CANT_CREATE);
        }
    }
    if let Err(e) = std::fs::write(&header_path, &built.header) {
        eprintln!("error: cannot write {}: {e}", header_path.display());
        return ExitCode::from(exit::CANT_CREATE);
    }
    if header_only {
        eprintln!(
            "wrote {} ({} entry points)",
            header_path.display(),
            built.symbols.len()
        );
    } else {
        eprintln!(
            "built {} ({} bytes: {} bytes of code; {} entry points: {}; stack {} KiB) and {}",
            object_path.display(),
            built.object.len(),
            built.code_bytes,
            built.symbols.len(),
            built.symbols.join(", "),
            built.stack_bytes / 1024,
            header_path.display()
        );
    }
    ExitCode::SUCCESS
}
