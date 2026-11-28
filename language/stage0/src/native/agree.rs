//! The tests' second engine: every program a test runs on the VM is also
//! built as a native executable for the machine running the tests and run
//! (`tests::run_in` and the other test helpers call `vm_and_native`).
//! Standard output, the error report (rendered as `lane run` renders it),
//! and the exit status must match the VM's exactly.
//!
//! A program that native code doesn't support yet (L0701) runs on the VM
//! alone, unless it uses floats (R116) or fixed point (LN-108): those
//! always build, so that every float and fixed-point value a test computes
//! is computed by both engines and compared to the bit (each result's
//! exact decimal is in the output, `floats::show` and `fixed::show`). A
//! build that stops with the VM's own run-time type error
//! (L1010, L1017: certain from types, so nothing is compiled, R100) must
//! stop with the error the VM stopped with. `differential.rs` also runs
//! its programs as Linux executables in WSL.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::target::Target;
use crate::ast::Program;
use crate::diag::{Diagnostic, Severity};
use crate::process::Process;

/// What a run showed: standard output, the error report on standard
/// error (empty when the program finished), and the exit status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ran {
    pub stdout: String,
    pub stderr: String,
    pub exit: i32,
}

/// What `run_process` gives: the warnings and the exit status, or the
/// errors that stopped the program.
pub(crate) type VmResult = Result<(Vec<Diagnostic>, u8), Vec<Diagnostic>>;

/// Run a program (checked, with its diagnostics) on the VM as `lane run`
/// does, from `dir`, and natively too when native code supports it; the
/// two must agree. `files` are the program's sources (as
/// `project::Sources::file_table`), and `render` shows a diagnostic as
/// `lane run` does. Gives the VM's standard output and its result, as
/// `run_process` gives it.
pub(crate) fn vm_and_native(
    program: Program,
    diags: Vec<Diagnostic>,
    files: Vec<(String, String)>,
    entry: &str,
    dir: &Path,
    render: &dyn Fn(&Diagnostic) -> String,
) -> (String, VmResult) {
    let checked = !diags.iter().any(|d| d.severity == Severity::Error);
    // A checked program has every expression typed (LN-320).
    if checked {
        if let Some(at) = program.typed.first_unknown(&program) {
            panic!("an expression at {at:?} has no type");
        }
    }
    let floats = checked && program.typed.uses_floats(&program);
    let fixed = checked && program.typed.uses_fixed(&program);
    // Built before the VM runs, so the build sees the program the VM gets.
    let built =
        checked.then(|| super::codegen::build_files_for(&program, entry, files, Target::host()));
    let mut out = Vec::new();
    let process = Process::real(Vec::new());
    let r = crate::run_process(program, diags, entry, dir.to_path_buf(), &mut out, process);
    let stdout = String::from_utf8(out).unwrap();
    let vm = match &r {
        Ok((_, status)) => Ran {
            stdout: stdout.clone(),
            stderr: String::new(),
            exit: i32::from(*status),
        },
        Err(errors) => Ran {
            stdout: stdout.clone(),
            stderr: errors.iter().map(render).collect(),
            exit: i32::from(crate::diag::exit::of_failure(errors)),
        },
    };
    match built {
        // Stopped before running (a check error, or no such start): there
        // is nothing to build.
        None => {}
        // Native code doesn't support this program yet; floats and fixed
        // point it always does.
        Some(Err(d)) if d.code == "L0701" => assert!(
            !floats && !fixed,
            "a program with floats or fixed point must build natively:
{}",
            render(&d)
        ),
        Some(Err(d)) => assert!(
            vm.exit != 0 && vm.stderr.contains(&format!("[{}]", d.code)),
            "the native build stopped, but the VM didn't stop with its error:\n{}\nVM: {vm:?}",
            render(&d)
        ),
        Some(Ok(o)) => {
            let native = run_native(&o.exe, dir);
            assert_eq!(native, vm, "native and VM disagree");
        }
    }
    (stdout, r)
}

/// Run the executable `exe` from `dir`, where the files it reads are
/// (native paths are relative to the executable's folder), or from a
/// fresh folder when `dir` is the current one.
fn run_native(exe: &[u8], dir: &Path) -> Ran {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("lane-agree-{}-{n}", std::process::id());
    let fresh = dir.as_os_str().is_empty() || dir == Path::new(".");
    let folder = if fresh {
        let f = std::env::temp_dir().join(&name);
        std::fs::create_dir_all(&f).unwrap();
        f
    } else {
        dir.to_path_buf()
    };
    let path = match Target::host().extension() {
        Some(ext) => folder.join(format!("{name}.{ext}")),
        None => folder.join(&name),
    };
    std::fs::write(&path, exe).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = std::process::Command::new(&path).output().unwrap();
    if fresh {
        let _ = std::fs::remove_dir_all(&folder);
    } else {
        let _ = std::fs::remove_file(&path);
    }
    Ran {
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
        exit: out.status.code().unwrap_or(-1),
    }
}

/// Programs whose every statement native code must compile: here the VM
/// and native code can't agree by the native build stepping aside (L0701).
#[cfg(test)]
pub(crate) fn native_too(src: &str) -> String {
    let (program, diags) = crate::front_end(src);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let files = vec![("main.lane".to_string(), src.to_string())];
    if let Err(d) = super::codegen::build_files_for(&program, "main", files.clone(), Target::host())
    {
        panic!("native code doesn't compile it: {d:?}");
    }
    let render = |d: &Diagnostic| crate::render(d, "main.lane", src, &[]);
    let (out, r) = vm_and_native(program, diags, files, "main", Path::new("."), &render);
    assert!(r.is_ok(), "{r:?}");
    out
}

#[cfg(test)]
mod tests {
    /// Array operations, reductions, `.each`, and renaming views (LN-590
    /// to LN-599) become loops before the engines see them, so native code
    /// runs every one, and agrees with the VM.
    #[test]
    fn array_operations_run_natively() {
        use crate::tests_arrays as t;
        for (src, out) in [
            (t::ELEMENT_BY_ELEMENT, t::ELEMENT_BY_ELEMENT_OUTPUT),
            (t::EACH_ELEMENT, t::EACH_ELEMENT_OUTPUT),
            (t::RENAMED_VIEWS, t::RENAMED_VIEWS_OUTPUT),
        ] {
            assert_eq!(super::native_too(src), out);
        }
    }

    /// Bounded recursion (R5, LN-065): native code compiles every
    /// recursive routine, direct and mutual, functions and procedures,
    /// with a frame per call, and agrees with the VM. (Its failures,
    /// L1040 and L1041, agree in `tests_recursion` through `run_in`.)
    #[test]
    fn recursion_runs_natively() {
        use crate::tests_recursion as t;
        let factorial = t::factorial("20", 10);
        for (src, out) in [
            (factorial.as_str(), "3628800\n"),
            (t::EVEN_ODD, "0 1 1\n"),
            (t::HANOI, "AC AB CB AC BA BC AC \n"),
            (t::OVER_AN_ARRAY, "8\n8 is there\n9 isn't there\n"),
        ] {
            assert_eq!(super::native_too(src), out);
        }
    }
}
