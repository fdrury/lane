//! Native targets: what differs between the executables `lane build`
//! writes. The code generator and the operating-system-neutral runtime
//! routines are shared; a target picks the executable format (`pe.rs` or
//! `elf.rs`) and the routines that talk to the operating system
//! (`windows.rs` or `linux.rs`).

/// A processor, an operating system, and an executable format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Windows on x86-64: a PE32+ console executable calling kernel32.
    WindowsX64,
    /// Linux on x86-64: a static ELF64 executable making system calls
    /// directly (no libc, no dynamic loader).
    LinuxX64,
}

/// Every target, for messages.
pub const ALL: &[Target] = &[Target::WindowsX64, Target::LinuxX64];

impl Target {
    /// The name `--target` takes.
    pub fn name(self) -> &'static str {
        match self {
            Target::WindowsX64 => "windows-x86-64",
            Target::LinuxX64 => "linux-x86-64",
        }
    }

    pub fn parse(name: &str) -> Option<Target> {
        ALL.iter().copied().find(|t| t.name() == name)
    }

    /// The target of the machine running the compiler: the default.
    pub fn host() -> Target {
        if cfg!(windows) {
            Target::WindowsX64
        } else {
            Target::LinuxX64
        }
    }

    /// The executable's file extension, if the system expects one.
    pub fn extension(self) -> Option<&'static str> {
        match self {
            Target::WindowsX64 => Some("exe"),
            Target::LinuxX64 => None,
        }
    }

    /// Operating-system error codes when opening or reading a file, with
    /// the text Rust's `std::io::Error` shows for them on that system (as
    /// `lane run` there reports them).
    pub fn os_errors(self) -> &'static [(i32, &'static str)] {
        match self {
            Target::WindowsX64 => WINDOWS_ERRORS,
            Target::LinuxX64 => LINUX_ERRORS,
        }
    }
}

const WINDOWS_ERRORS: &[(i32, &str)] = &[
    (2, "The system cannot find the file specified."),
    (3, "The system cannot find the path specified."),
    (5, "Access is denied."),
    (
        32,
        "The process cannot access the file because it is being used by another process.",
    ),
    (
        123,
        "The filename, directory name, or volume label syntax is incorrect.",
    ),
];

/// `errno` values and glibc's `strerror` text for them.
const LINUX_ERRORS: &[(i32, &str)] = &[
    (2, "No such file or directory"),
    (13, "Permission denied"),
    (20, "Not a directory"),
    (21, "Is a directory"),
    (36, "File name too long"),
    (40, "Too many levels of symbolic links"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for t in ALL {
            assert_eq!(Target::parse(t.name()), Some(*t));
        }
        assert_eq!(Target::parse("linux"), None);
    }
}
