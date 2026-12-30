//! `--checks needed|all|none` (LN-1334): which run-time checks a build
//! keeps, one option on every command that builds, runs or writes code.
//!
//! - `needed`, the default: every check the ranges can't prove is kept,
//!   and the rest are left out (R100), each recorded with its proof.
//! - `all`: every check is kept, whatever the ranges prove, and one the
//!   ranges proved that fails is reported as a bug in `lane` (L1090), not
//!   in the program. It replaces `--keep-checks` and `--audit-checks`.
//! - `none`: a proven build (R115): it builds only if every check is
//!   proven, and lists each one that isn't (L0853). It replaces
//!   `--proven`.
//!
//! Compared: GCC and Clang choose checks by many flags
//! (`-fsanitize=...`, `-ftrapv`); Rust has one switch per kind
//! (`-C overflow-checks`, `debug-assertions`); GNAT has `-gnatp`
//! (suppress all) and `-gnato` (overflow) and SPARK's GNATprove proves
//! them absent as a separate tool. Lane has one option with three
//! values, named by what the build keeps.

/// The value of `--checks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Checks {
    #[default]
    Needed,
    All,
    None,
}

impl Checks {
    /// The value written after `--checks`, if it is one.
    pub fn parse(word: &str) -> Option<Checks> {
        match word {
            "needed" => Some(Checks::Needed),
            "all" => Some(Checks::All),
            "none" => Some(Checks::None),
            _ => None,
        }
    }

    /// A proven build (`none`, R115).
    pub fn proven(self) -> bool {
        self == Checks::None
    }

    /// Turn on what `all` means for the engines: every check kept
    /// (recorded as kept in the IR), and a proved one that fails reported
    /// as a bug in `lane` (L1090).
    pub fn apply(self) {
        if self == Checks::All {
            crate::ranges::set_keep_checks(true);
            crate::ranges::set_audit(true);
        }
    }
}

/// Read `--checks <value>` at `args[k]`: `Some(Ok(value))` when it is
/// there, `Some(Err(message))` when the option is misspelt, retired, or
/// its value isn't one of the three, and `None` when `args[k]` is some
/// other option. The caller steps past two words for `Ok`.
pub fn read(args: &[String], k: usize) -> Option<Result<Checks, String>> {
    let arg = args.get(k)?.as_str();
    if let Some(message) = retired(arg) {
        return Some(Err(message));
    }
    if arg != "--checks" {
        return None;
    }
    Some(match args.get(k + 1).map(String::as_str) {
        Some(word) => Checks::parse(word).ok_or_else(|| {
            format!("`--checks {word}`: the values are `needed` (the default), `all` and `none` (LN-1334)")
        }),
        None => Err(
            "`--checks` takes a value: `needed` (the default), `all` or `none` (LN-1334)".into(),
        ),
    })
}

/// The message for an option `--checks` replaced (LN-1334).
fn retired(arg: &str) -> Option<String> {
    let new = match arg {
        "--proven" => "--checks none",
        "--keep-checks" | "--audit-checks" => "--checks all",
        _ => return None,
    };
    Some(format!(
        "`{arg}` is now `{new}`: one option, `--checks needed|all|none`, says which run-time checks a build keeps (LN-1334); `lane help` explains each"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn checks_reads_its_three_values() {
        assert_eq!(read(&words("--checks needed"), 0), Some(Ok(Checks::Needed)));
        assert_eq!(read(&words("--checks all"), 0), Some(Ok(Checks::All)));
        assert_eq!(read(&words("x --checks none"), 1), Some(Ok(Checks::None)));
        assert_eq!(read(&words("--main solve"), 0), None);
        assert!(matches!(read(&words("--checks some"), 0), Some(Err(m)) if m.contains("`needed`")));
        assert!(matches!(read(&words("--checks"), 0), Some(Err(_))));
        assert!(Checks::None.proven() && !Checks::All.proven() && !Checks::default().proven());
    }

    #[test]
    fn the_retired_options_name_the_new_spelling() {
        for (old, new) in [
            ("--proven", "--checks none"),
            ("--keep-checks", "--checks all"),
            ("--audit-checks", "--checks all"),
        ] {
            let Some(Err(m)) = read(&words(old), 0) else {
                panic!("{old}");
            };
            assert!(m.contains(&format!("`{new}`")), "{m}");
        }
    }
}
