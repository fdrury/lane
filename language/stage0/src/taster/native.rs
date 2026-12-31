//! `lane taste --native` (LN-2390): the same coverage, measured on the
//! native executable instead of the VM.
//!
//! The program lowered with probes (`ir::lower_covered`) is built for the
//! machine running `lane` with each probe compiled into counting code
//! (`native/codegen/cover.rs`). The executable is written beside the
//! program, where the files it reads are (as `lane build` puts it), run
//! with this process's standard streams, and removed; as it ends it
//! writes its counters to a file in the temporary folder, which is read
//! back into a `Hits` for one run, exactly what the VM counts for the same
//! run, and removed. The `.taste` format is the same, so native and VM
//! runs merge.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use super::{Hits, Model};
use crate::native::codegen::{self, CoverSpec};
use crate::native::target::Target;

/// What a native run gave.
pub struct Ran {
    pub hits: Hits,
    /// The executable's exit status.
    pub status: u8,
    /// Whether a run-time check stopped it (its report is already on the
    /// error stream, written by the executable).
    pub stopped: bool,
    /// With `--object`: the object-code section of the report.
    pub object: Option<String>,
}

/// Build `ir` (with `model`, its coverage model) to start at `entry`, run
/// it, and read its counts. On failure, what to exit `lane taste` with,
/// the reason already reported.
pub fn run(
    loaded: &crate::project::Loaded,
    ir: &crate::ir::Program,
    model: &Model,
    entry: &str,
    program: &str,
    object: bool,
) -> Result<Ran, ExitCode> {
    let start = crate::start::find(&loaded.program, entry).map(|f| {
        (
            f.name.norm.clone(),
            crate::start::exit_codes(&loaded.program, f),
        )
    });
    let target = Target::host();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tag = format!("{}-{stamp}", std::process::id());
    let exe = exe_path(program, &tag, target);
    // The executable opens the counts file by a path in the system's
    // code page (`CreateFileA` on Windows): a temporary folder whose
    // path isn't plain ASCII may not survive that, so the file then goes
    // beside the executable, if that path is.
    let mut counts = std::env::temp_dir().join(format!("lane-taste-{tag}.counts"));
    if !counts.to_string_lossy().is_ascii() && exe.to_string_lossy().is_ascii() {
        let name = exe.file_name().map_or("".into(), |n| n.to_string_lossy());
        counts = exe.with_file_name(format!("{name}.counts"));
    }
    let spec = CoverSpec {
        model,
        counts_path: counts.display().to_string(),
        object,
    };
    let built = match codegen::build_covered(
        ir,
        start,
        entry,
        loaded.sources.file_table(),
        target,
        &spec,
    ) {
        Ok(b) => b,
        Err(d) => {
            eprint!("{}", loaded.sources.render(&d));
            return Err(ExitCode::from(crate::diag::exit::COMPILE));
        }
    };
    let layout = built.cover.as_ref().expect("a covered build's layout");
    // A probe the build compiled no counting code for would count 0, a
    // gap the run didn't leave: refuse rather than report one.
    if let Some(&at) = layout.unplaced.first() {
        let span = ir.spans.get(at as usize).copied().unwrap_or_default();
        let d = crate::diag::Diagnostic::error(
            "L1457",
            span,
            "the native build can't count this line's coverage",
        )
        .with_help(
            "measure the program on the VM (`lane taste` without `--native`); its counts merge with native runs'",
        );
        eprint!("{}", loaded.sources.render(&d));
        return Err(ExitCode::from(crate::diag::exit::COMPILE));
    }
    if let Err(e) = write_exe(&exe, &built.exe) {
        eprintln!("cannot write `{}`: {e}", exe.display());
        return Err(ExitCode::from(crate::diag::exit::CANT_CREATE));
    }
    let status = std::process::Command::new(&exe).status();
    let _ = std::fs::remove_file(&exe);
    let status = match status {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot run `{}`: {e}", exe.display());
            let _ = std::fs::remove_file(&counts);
            return Err(ExitCode::from(crate::diag::exit::CANT_CREATE));
        }
    };
    let bytes = std::fs::read(&counts);
    let _ = std::fs::remove_file(&counts);
    let run = bytes
        .map_err(|e| e.to_string())
        .and_then(|b| layout.hits(model, &b));
    match run {
        Ok(run) => Ok(Ran {
            object: object.then(|| {
                let files: Vec<String> = loaded
                    .sources
                    .files
                    .iter()
                    .map(|f| f.path.clone())
                    .collect();
                object_report(&layout.branches, &run.branches, model, &files)
            }),
            hits: run.hits,
            status: status.code().map_or(1, |c| c as u8),
            stopped: run.stopped.is_some(),
        }),
        Err(e) => {
            eprintln!(
                "error[L1456]: the native run of `{program}` left no coverage counts to read: {e}\n  = help: a native run writes them as it ends; one stopped from outside, or by a failed write to standard output, writes none. Run it again, or measure it on the VM (`lane taste` without `--native`)"
            );
            Err(ExitCode::from(crate::diag::exit::NO_INPUT))
        }
    }
}

/// Where the executable goes: beside the program, where the files it
/// reads are (paths are relative to the executable's folder), under a
/// name of its own.
fn exe_path(program: &str, tag: &str, target: Target) -> PathBuf {
    let path = Path::new(program);
    let dir = path.parent().unwrap_or(Path::new(""));
    let stem = path
        .file_stem()
        .map_or("program".into(), |s| s.to_string_lossy());
    let mut name = format!(".{stem}.taste-{tag}");
    if let Some(ext) = target.extension() {
        name = format!("{name}.{ext}");
    }
    let exe = dir.join(name);
    if exe.is_relative() && exe.parent().is_none_or(|p| p.as_os_str().is_empty()) {
        // A bare name would be looked for on the PATH.
        Path::new(".").join(exe)
    } else {
        exe
    }
}

fn write_exe(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// The object-code section of the report (`--object`, LN-2392): each
/// conditional jump of the executable, from the listing's tags, taken and
/// not taken, by source line and by what the code is (a source
/// operation's template, or the inserted code's catalogue entry), and
/// which no source decision accounts for.
pub fn object_report(
    branches: &[codegen::ObjectBranch],
    counts: &[[u64; 2]],
    model: &Model,
    files: &[String],
) -> String {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fmt::Write;
    // The lines a decision or a branch point is written on.
    let mut decided: BTreeSet<(u16, u32)> = BTreeSet::new();
    let spans = model
        .decisions
        .iter()
        .map(|d| d.span)
        .chain(model.branch_points.iter().map(|b| b.span));
    for s in spans {
        for line in s.line..=s.end_line.max(s.line) {
            decided.insert((s.file, line));
        }
    }
    // (file, line, what) or the routine for code of no line: [branches,
    // both ways, taken only, not taken only, never reached].
    let mut rows: BTreeMap<(u16, u32, String), [u64; 5]> = BTreeMap::new();
    let mut totals = [[0u64; 5]; 2];
    for (b, c) in branches.iter().zip(counts) {
        let accounted = b.inserted.is_none() && decided.contains(&(b.span.file, b.span.line));
        let what = match (&b.inserted, b.span.line) {
            (None, _) if accounted => "source decision".to_string(),
            (None, 0) => format!("source, in `{}`", b.routine),
            (None, _) => "source, no decision".to_string(),
            (Some(id), 0) => format!("{id} `{}`", b.routine),
            (Some(id), _) => id.clone(),
        };
        let kind = match (c[0] > 0, c[1] > 0) {
            (true, true) => 1,
            (true, false) => 2,
            (false, true) => 3,
            (false, false) => 4,
        };
        let row = rows.entry((b.span.file, b.span.line, what)).or_default();
        row[0] += 1;
        row[kind] += 1;
        let total = &mut totals[usize::from(!accounted)];
        total[0] += 1;
        total[kind] += 1;
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "\nObject code: the conditional jumps of the native executable (LN-2392)\n\
         Each conditional jump the code generator emitted, counted taken and not\n\
         taken, traced to its source line or runtime routine as `lane build\n\
         --listing` traces it (catalogue entries: CHK-... checks, RUNTIME, ...). A\n\
         jump in a source operation's template on a line with a decision is\n\
         accounted for by it; no source decision accounts for the others.\n"
    );
    let _ = writeln!(
        out,
        "  {:<22} {:<30} {:>8} {:>6} {:>7} {:>7} {:>6}",
        "where", "what", "branches", "both", "taken", "not", "never"
    );
    for ((file, line, what), r) in &rows {
        let at = if *line == 0 {
            "(no line)".to_string()
        } else {
            let path = files.get(usize::from(*file)).map_or("?", |p| p.as_str());
            format!("{path}:{line}")
        };
        let mark = if r[1] == r[0] { "  " } else { "!!" };
        let _ = writeln!(
            out,
            "{mark}{at:<22} {what:<30} {:>8} {:>6} {:>7} {:>7} {:>6}",
            r[0], r[1], r[2], r[3], r[4]
        );
    }
    let percent = |t: &[u64; 5]| {
        if t[0] == 0 {
            "-".to_string()
        } else {
            format!("{:.1}%", t[1] as f64 * 100.0 / t[0] as f64)
        }
    };
    let all: [u64; 5] = std::array::from_fn(|k| totals[0][k] + totals[1][k]);
    let _ = writeln!(
        out,
        "\nObject-code summary (\"taken\": taken only; \"not\": not taken only)"
    );
    for (name, t) in [
        ("accounted for by a source decision", &totals[0]),
        ("no source decision accounts for", &totals[1]),
        ("all conditional jumps", &all),
    ] {
        let _ = writeln!(
            out,
            "  {name:<36} {:>6} branches, {:>6} both ways ({}), {} taken only, {} not taken only, {} never reached",
            t[0],
            t[1],
            percent(t),
            t[2],
            t[3],
            t[4]
        );
    }
    out
}
