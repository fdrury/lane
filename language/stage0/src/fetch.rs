//! `lane fetch`: copy each dependency into the project and write its
//! content hash into the bakery (LN-521, LN-522).
//!
//! A dependency lives in the project, in `dependencies/<name>/` unless its
//! `directory` says otherwise, and is kept under version control. `lane
//! fetch` is the one step that reads from outside the project: for each
//! dependency with a `url`, it replaces the folder with a fresh copy, and
//! for every dependency it writes `sha256` beside the version. A build
//! never fetches; it checks the hash (L0883).
//!
//! Stage 0 fetches from a folder: a `file:` URL or a plain path, relative
//! to the project root. Fetching over the network is not built yet
//! (LN-661): for an `https:` URL, copy the package into its folder by hand,
//! and `lane fetch` hashes it.
//!
//! Compared: `go mod vendor` and `cargo vendor` copy every dependency into
//! the project from a module cache; Zig's `zig fetch` downloads a URL and
//! prints the hash for `build.zig.zon`; Alire's `alr pin --use` points at a
//! local folder. Lane copies, as the vendoring commands do, and writes the
//! hash into the bakery itself, as `zig fetch --save` does.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::bakery;
use crate::diag::{exit, Severity};
use crate::project::{content_hash, BAKERY};

/// Where a `url` points.
enum Source {
    Folder(PathBuf),
    Network,
}

/// A `file:` URL or a plain path (relative to `root`), or a network URL.
fn source_of(url: &str, root: &Path) -> Source {
    let lower = url.to_ascii_lowercase();
    let path = if let Some(rest) = url.strip_prefix("file://") {
        // `file:///C:/x` on Windows, `file:///home/x` elsewhere.
        let rest = rest.strip_prefix('/').map_or(rest.to_string(), |r| {
            if r.as_bytes().get(1) == Some(&b':') {
                r.to_string()
            } else {
                format!("/{r}")
            }
        });
        rest
    } else if let Some(rest) = url.strip_prefix("file:") {
        rest.to_string()
    } else if lower.contains("://") || lower.starts_with("git@") {
        return Source::Network;
    } else {
        url.to_string()
    };
    let p = PathBuf::from(&path);
    Source::Folder(if p.is_absolute() { p } else { root.join(p) })
}

/// Copy the folder `from` to `to`, leaving out names that start with `.`
/// (version control's own folders), as the hash does.
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("cannot create `{}`: {e}", to.display()))?;
    let entries =
        std::fs::read_dir(from).map_err(|e| format!("cannot list `{}`: {e}", from.display()))?;
    for e in entries {
        let e = e.map_err(|e| format!("cannot list `{}`: {e}", from.display()))?;
        let name = e.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&name));
        if src.is_dir() {
            copy_tree(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)
                .map_err(|e| format!("cannot copy `{}`: {e}", src.display()))?;
        }
    }
    Ok(())
}

/// The byte offset of a (1-based) line and column.
fn offset(text: &str, line: u32, col: u32) -> usize {
    let mut at = 0;
    for _ in 1..line {
        at += text[at..].find('\n').map_or(text.len() - at, |k| k + 1);
    }
    (at + col.saturating_sub(1) as usize).min(text.len())
}

/// `lane fetch [<folder>]`: the bakery at or above the folder (the current
/// one by default).
pub fn command(args: &[String]) -> ExitCode {
    let start = match args {
        [] => PathBuf::from("."),
        [d] if !d.starts_with('-') => PathBuf::from(d),
        _ => {
            eprintln!("usage: lane fetch [<folder>]");
            return ExitCode::from(exit::USAGE);
        }
    };
    let Ok(mut root) = std::fs::canonicalize(&start) else {
        eprintln!("cannot read folder `{}`", start.display());
        return ExitCode::from(exit::NO_INPUT);
    };
    while !root.join(BAKERY).is_file() {
        let Some(up) = root.parent() else {
            eprintln!(
                "lane fetch: no `{BAKERY}` in `{}` or a folder above it",
                start.display()
            );
            return ExitCode::from(exit::NO_INPUT);
        };
        root = up.to_path_buf();
    }
    let file = root.join(BAKERY);
    let shown = file.display().to_string();
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot read `{shown}`: {e}");
            return ExitCode::from(exit::NO_INPUT);
        }
    };
    let (b, diags) = bakery::parse(&text);
    if diags.iter().any(|d| d.severity == Severity::Error) {
        for d in &diags {
            eprint!("{}", crate::diag::render_human(d, &shown, &text));
        }
        return ExitCode::from(exit::COMPILE);
    }
    let mut failed = false;
    // (where in the text, what to remove, what to write), for each hash.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    for dep in &b.dependencies {
        let name = &dep.name.value;
        let rel = dep.directory();
        let dest = root.join(&rel);
        match dep.url.as_ref().map(|u| (u, source_of(&u.value, &root))) {
            Some((url, Source::Folder(from))) => {
                let Ok(from) = std::fs::canonicalize(&from) else {
                    eprintln!("error: `{name}`: `{}` is not a folder", url.value);
                    failed = true;
                    continue;
                };
                let inside = std::fs::canonicalize(&dest)
                    .is_ok_and(|d| d.starts_with(&from) || from.starts_with(&d))
                    || dest.starts_with(&from);
                if inside {
                    eprintln!(
                        "error: `{name}`: `{}` and `{rel}` overlap, so one can't be copied into the other",
                        url.value
                    );
                    failed = true;
                    continue;
                }
                if dest.exists() {
                    if let Err(e) = std::fs::remove_dir_all(&dest) {
                        eprintln!("error: cannot replace `{}`: {e}", dest.display());
                        failed = true;
                        continue;
                    }
                }
                if let Err(e) = copy_tree(&from, &dest) {
                    eprintln!("error: `{name}`: {e}");
                    failed = true;
                    continue;
                }
                println!("copied `{name}` from `{}` into `{rel}`", url.value);
            }
            Some((url, Source::Network)) => {
                if !dest.is_dir() {
                    eprintln!(
                        "error: `{name}`: `{}` is on the network, and fetching over the network is not built yet (LN-661): copy the package into `{rel}` and run `lane fetch` again to hash it",
                        url.value
                    );
                    failed = true;
                    continue;
                }
                println!(
                    "`{name}`: not downloaded (fetching over the network is not built yet, LN-661); hashing the copy in `{rel}`"
                );
            }
            None => {
                if !dest.is_dir() {
                    eprintln!(
                        "error: `{name}` has no `url` and no folder `{rel}`: add `url: \"file:../{name}\",`, for example, or copy it there"
                    );
                    failed = true;
                    continue;
                }
            }
        }
        // The copy's own bakery should name the version pinned here; the
        // build checks it (L0882).
        let theirs = std::fs::read_to_string(dest.join(BAKERY))
            .ok()
            .and_then(|t| bakery::parse(&t).0.project)
            .and_then(|p| p.version)
            .map(|v| v.value);
        let pinned = dep.version.as_ref().map(|v| v.value.clone());
        if theirs != pinned {
            eprintln!(
                "warning: `{name}` is pinned at {}, and the copy in `{rel}` is {}: the build will refuse it (L0882)",
                pinned.as_deref().unwrap_or("no version"),
                theirs.as_deref().unwrap_or("no version")
            );
        }
        let hash = match content_hash(&dest) {
            Ok(h) => h,
            Err(e) => {
                eprintln!("error: {e}");
                failed = true;
                continue;
            }
        };
        println!("`{name}` sha256 {hash}");
        match &dep.sha256 {
            Some(h) => {
                let from = offset(&text, h.span.line, h.span.col);
                let to = offset(&text, h.span.end_line, h.span.end_col);
                edits.push((from, to, format!("\"{hash}\"")));
            }
            None => {
                let at = offset(&text, dep.close.line, 1);
                edits.push((at, at, format!("    sha256: \"{hash}\",{newline}")));
            }
        }
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = text.clone();
    for (from, to, with) in edits {
        out.replace_range(from..to, &with);
    }
    if out != text {
        if let Err(e) = std::fs::write(&file, &out) {
            eprintln!("cannot write `{shown}`: {e}");
            return ExitCode::from(exit::WRITE_FAILED);
        }
        println!("wrote the hashes into `{shown}`");
    }
    if failed {
        ExitCode::from(exit::NO_INPUT)
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_name_folders_or_the_network() {
        let root = Path::new("/project");
        let folder = |u: &str| match source_of(u, root) {
            Source::Folder(p) => p,
            Source::Network => panic!("{u} is a folder"),
        };
        assert_eq!(folder("file:../geodesy"), root.join("../geodesy"));
        assert_eq!(folder("../geodesy"), root.join("../geodesy"));
        assert!(matches!(
            source_of("https://example.org/geodesy-2.1.0.tar", root),
            Source::Network
        ));
        assert!(matches!(
            source_of("git@example.org:geodesy", root),
            Source::Network
        ));
        assert_eq!(offset("ab\ncd\n", 2, 2), 4);
    }
}
