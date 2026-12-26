//! Memory-mapped device registers (LN-035, LN-560 to LN-563, LN-573):
//! the per-chip target file (`target.rs`), `lane import svd` (`svd.rs`,
//! with its own small XML reader, `xml.rs`), and reaching a register from
//! code.
//!
//! **Where a register is** is the chip's, not the program's: a target file
//! per chip, in the bakery's `key: value` form, generated from the
//! vendor's SVD file and reviewed (LN-560). **Its layout** is an ordinary
//! record with an encoding at a boundary (5.9), a read record and a write
//! record (LN-562). **Who uses it** is the bakery's: a `device` block
//! wires a register to a step's parameter by name, as a `shared` block
//! wires a shared value, and one task uses each register (LN-563).
//!
//! How others do it, and what Lane takes:
//! - **Ada and SPARK** place a record at an address with an address clause
//!   and give its bits with a representation clause; `Volatile`,
//!   `Atomic`, and `Volatile_Full_Access` make every access whole, once,
//!   and in order, if the programmer writes the aspects. Lane makes those
//!   rules fixed for every register access, with nothing to forget, and
//!   keeps addresses out of source.
//! - **Rust's svd2rust** generates a peripheral access crate: a reader and
//!   a writer type per register, `read()`, `write(|w| ...)` and
//!   `modify(|r, w| ...)`, and `Peripherals::take()` for one owner. Lane
//!   takes the separate read and write types and the one owner, as a read
//!   record, a write record, and the bakery's wiring; it has no closures,
//!   so no `modify`: a read-modify-write is a read and a write the source
//!   shows.
//! - **C with CMSIS headers** casts an address to a pointer to a struct of
//!   `volatile` fields, and leaves the width of each access to the
//!   compiler. Lane takes SVD as the source of truth and nothing else.
//! - **Zig** makes a pointer from an integer, `@ptrFromInt`, to a `packed
//!   struct` read and written whole. Lane takes the whole-word access, not
//!   the integer-to-pointer cast.
//! - **AUTOSAR MCAL** hides registers behind vendor drivers configured by
//!   generated tables. Lane's application code sees typed records, never an
//!   address, as MCAL's users do, and the drivers are Lane.

pub mod expand;
#[allow(dead_code)] // no bare-metal target calls it yet (LN-1879)
pub mod native;
pub mod svd;
pub mod target;
pub mod wire;
pub mod xml;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::diag::exit;

const IMPORT_USAGE: &str = "usage: lane import svd <file.svd> [--out <folder>]\n\nwrites <chip>.target and <chip>.recipe into the folder (by default the\nSVD file's own), to check in and review (LN-560)";

/// `lane import svd <file.svd> [--out <folder>]`: write the chip's target
/// file and recipe (LN-560 (a)). An SVD file that can't be imported is
/// L1266, with its line.
pub fn import_command(args: &[String]) -> ExitCode {
    let (file, out) = match args {
        [kind, file] if kind == "svd" => (file, None),
        [kind, file, flag, out] if kind == "svd" && flag == "--out" => (file, Some(out)),
        _ => {
            eprintln!("{IMPORT_USAGE}");
            return ExitCode::from(exit::USAGE);
        }
    };
    let source = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(exit::NO_INPUT);
        }
    };
    let path = Path::new(file);
    let shown = path
        .file_name()
        .map_or(file.clone(), |n| n.to_string_lossy().into_owned());
    let imported = match svd::import(&source, &shown) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("error[L1266]: {file}:{}: {}", e.line, e.message);
            eprintln!("  = help: `lane explain L1266` says what the importer reads");
            return ExitCode::from(exit::COMPILE);
        }
    };
    let folder: PathBuf = match out {
        Some(o) => PathBuf::from(o),
        None => path
            .parent()
            .map_or(PathBuf::from("."), |p| p.to_path_buf()),
    };
    for (ext, text) in [("target", &imported.target), ("recipe", &imported.recipe)] {
        let to = folder.join(format!("{}.{ext}", imported.chip));
        if let Err(e) = std::fs::write(&to, text) {
            eprintln!("cannot write `{}`: {e}", to.display());
            return ExitCode::from(exit::NO_INPUT);
        }
        println!("wrote {}", to.display());
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lane-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn import_writes_the_target_file_and_recipe() {
        let dir = folder("written");
        let svd = dir.join("demo_mcu.svd");
        std::fs::write(&svd, include_str!("testdata/demo_mcu.svd")).unwrap();
        let out = dir.join("chips");
        std::fs::create_dir_all(&out).unwrap();
        let code = import_command(&args(&[
            "svd",
            &svd.to_string_lossy(),
            "--out",
            &out.to_string_lossy(),
        ]));
        assert_eq!(code, ExitCode::SUCCESS);
        let target = std::fs::read_to_string(out.join("demo_mcu.target")).unwrap();
        assert_eq!(
            target.replace("\r\n", "\n"),
            include_str!("testdata/demo_mcu.target").replace("\r\n", "\n")
        );
        assert!(out.join("demo_mcu.recipe").is_file());
    }

    /// An SVD file the importer can't read is L1266; a missing file and
    /// a wrong command line are the usual exits.
    #[test]
    fn import_refuses_with_l1266() {
        let dir = folder("refused");
        let svd = dir.join("bad.svd");
        std::fs::write(&svd, "<device><name>BAD</name><peripherals>\n").unwrap();
        let code = import_command(&args(&["svd", &svd.to_string_lossy()]));
        assert_eq!(code, ExitCode::from(exit::COMPILE));
        assert!(!dir.join("bad.target").exists());
        let missing = dir.join("missing.svd");
        let code = import_command(&args(&["svd", &missing.to_string_lossy()]));
        assert_eq!(code, ExitCode::from(exit::NO_INPUT));
        assert_eq!(
            import_command(&args(&["dbc", "x.dbc"])),
            ExitCode::from(exit::USAGE)
        );
    }
}
