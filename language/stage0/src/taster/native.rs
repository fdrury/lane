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
    let counts = std::env::temp_dir().join(format!("lane-taste-{tag}.counts"));
    let spec = CoverSpec {
        model,
        counts_path: counts.display().to_string(),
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
    let exe = exe_path(program, &tag, target);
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
