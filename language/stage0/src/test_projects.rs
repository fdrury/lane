//! The project folders the tests read (`projects/advent-of-code`,
//! `projects/coreutils`, `projects/examples`). They live in the monorepo,
//! and each is published as its own repository, so the published `lane`
//! repository has none of them. A test that reads one skips that part,
//! with a note, when the folder is absent; in the monorepo it always runs.

use std::io::Write;
use std::path::PathBuf;

/// `projects/<rel>` of the monorepo, or `None` when that folder is absent,
/// after a note on standard error (written past the test harness's capture,
/// so `cargo test` shows it; once per folder).
pub(crate) fn project_dir(rel: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../projects")
        .join(rel);
    if dir.is_dir() {
        return Some(dir);
    }
    static NOTED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
    if !noted.iter().any(|n| n == rel) {
        noted.push(rel.to_string());
        let _ = writeln!(
            std::io::stderr(),
            "note: projects/{rel} is absent (it is published as its own repository); \
             the tests that read it are skipped"
        );
    }
    None
}

/// Whether every one of the project folders `rels` is present (a note for
/// each absent one, as `project_dir` writes).
pub(crate) fn all_present(rels: &[&str]) -> bool {
    rels.iter()
        .map(|rel| project_dir(rel).is_some())
        .fold(true, |all, present| all && present)
}

/// A file of `projects/advent-of-code/testdata/<rel>` (the puzzles' worked
/// examples with their answers, and older versions of some days), or `None`
/// when the project is absent. Advent of Code asks that its puzzle text and
/// examples not be redistributed, so they live only in the private
/// project, never in the compiler's tests.
pub(crate) fn aoc_testdata(rel: &str) -> Option<String> {
    let dir = project_dir("advent-of-code/testdata")?;
    let path = dir.join(rel);
    Some(std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

/// A worked example's input, `testdata/examples/<name>.example`.
pub(crate) fn aoc_example(name: &str) -> Option<String> {
    aoc_testdata(&format!("examples/{name}.example"))
}

/// A worked example's expected output, `testdata/examples/<name>.answer`.
pub(crate) fn aoc_answer(name: &str) -> Option<String> {
    aoc_testdata(&format!("examples/{name}.answer"))
}

/// The three project folders: the monorepo has them all, the published
/// `lane` repository none.
pub(crate) const PROJECTS: [&str; 3] = ["advent-of-code", "coreutils", "examples"];
