//! A program's devices, wired (LN-561, LN-563): each `device` block of
//! the bakery names a register of the program's target file, and the step
//! parameter of the same name reaches it.
//!
//! ```text
//! program brake {
//!     clock: release_microseconds,
//!     target: brake_ecu,
//! }
//!
//! target brake_ecu {
//!     chip: "devices/demo_mcu.target",
//! }
//!
//! device control__timer1_control_device {
//!     program: brake,
//!     register: timer1_control,
//! }
//! ```
//!
//! The chain is checked here, once the bakery is read and before the
//! program is (L1263): the program names its target, the target its chip,
//! the chip's target file reads and checks (L1260 to L1262), each device's
//! register is in it and not the runtime's, and each device's name says
//! the record its register reads (or writes, for a write-only register).
//! What needs the program's recipes (the register's encodings) is checked
//! where the reads and writes are written (`expand.rs`).

use crate::bakery::{Bakery, Written};
use crate::diag::{Diagnostic, Severity};
use crate::names::{self, ConnKind};
use crate::span::Span;

use super::target::{self, Register};

/// One device of the program, as the bakery wires it and its register
/// says: what `read_device` and `write_device` on it become, and what the
/// VM simulates.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wired {
    /// The connection's name, `control__timer1_control_device`.
    pub name: String,
    /// Its register in the target file.
    pub register: String,
    pub address: u64,
    /// The register's width in bytes: 1, 2, 4, or 8.
    pub bytes: u32,
    pub reset: u64,
    /// The boundary its records are encoded at.
    pub boundary: String,
    /// The record a read gives, and the record a write takes.
    pub reads: Option<String>,
    pub writes: Option<String>,
    pub set_and_clear: bool,
    /// The bakery's `device` block, for what is reported about it.
    pub span: Span,
    pub file: String,
    /// Its wiring failed (L1263, or its target file's errors), already
    /// reported: what uses it is not reported again.
    pub broken: bool,
}

impl Wired {
    fn of(name: &Written<String>, r: &Register, file: &str) -> Wired {
        Wired {
            name: name.value.clone(),
            register: r.name.value.clone(),
            address: r.address,
            bytes: r.bytes(),
            reset: r.reset,
            boundary: r.encoding.value.clone(),
            reads: r.reads.as_ref().map(|n| n.value.clone()),
            writes: r.writes.as_ref().map(|n| n.value.clone()),
            set_and_clear: r.set_and_clear,
            span: name.span,
            file: file.to_string(),
            broken: false,
        }
    }

    /// The record its name says: the read record, or for a write-only
    /// register the write record.
    pub fn named(&self) -> Option<&str> {
        self.reads.as_deref().or(self.writes.as_deref())
    }
}

/// Wire the devices of the bakery's program `shown`. `bakery_file` is the
/// bakery's name for its diagnostics; `read` reads a file named from the
/// project root, giving the name to show and its text.
pub fn wire(
    b: &Bakery,
    bakery_file: &str,
    shown: &str,
    read: &mut dyn FnMut(&str) -> Result<(String, String), String>,
) -> (Vec<Wired>, Vec<Diagnostic>) {
    let (mut wired, diags) = chain(b, bakery_file, shown, read);
    for c in b.connections_of(shown) {
        if c.kind == ConnKind::Device && !wired.iter().any(|w| w.name == c.name.value) {
            wired.push(Wired {
                name: c.name.value.clone(),
                span: c.name.span,
                file: bakery_file.to_string(),
                broken: true,
                ..Wired::default()
            });
        }
    }
    (wired, diags)
}

/// The devices whose chain checks, and what is wrong with the others.
fn chain(
    b: &Bakery,
    bakery_file: &str,
    shown: &str,
    read: &mut dyn FnMut(&str) -> Result<(String, String), String>,
) -> (Vec<Wired>, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let mut report = |span: Span, message: String, help: &str| {
        let mut d = Diagnostic::error("L1263", span, message).with_help(help);
        d.file = Some(bakery_file.to_string());
        diags.push(d);
    };
    let devices: Vec<_> = b
        .connections_of(shown)
        .filter(|c| c.kind == ConnKind::Device)
        .collect();
    let Some(first) = devices.first() else {
        return (Vec::new(), diags);
    };
    let Some(program) = b.program(shown) else {
        return (Vec::new(), diags);
    };
    let Some(target_name) = &program.target else {
        report(
            first.name.span,
            format!("`{}` is a device of `{shown}`, whose `program` block names no target", first.name.value),
            "a program with devices names the target it runs on, `target: brake_ecu,`, whose `chip` is the target file that says where each register is (LN-560)",
        );
        return (Vec::new(), diags);
    };
    let Some(block) = b.targets.iter().find(|t| t.name.value == target_name.value) else {
        report(
            target_name.span,
            format!(
                "`{shown}` runs on `{}`, and no `target` block is named so",
                target_name.value
            ),
            "declare it, `target brake_ecu {`, with its `chip`, the target file (LN-560)",
        );
        return (Vec::new(), diags);
    };
    let Some(chip) = &block.chip else {
        report(
            target_name.span,
            format!("`{shown}` has devices, and its target `{}` names no chip", target_name.value),
            "a target with devices names its chip's target file, `chip: \"devices/demo_mcu.target\",`, written by `lane import svd` (LN-560)",
        );
        return (Vec::new(), diags);
    };
    let (file, text) = match read(&chip.value) {
        Ok(found) => found,
        Err(why) => {
            report(
                chip.span,
                format!("the target file `{}` can't be read: {why}", chip.value),
                "a chip's target file is named from the project's root; `lane import svd chip.svd` writes one (LN-560)",
            );
            return (Vec::new(), diags);
        }
    };
    let (t, mut found) = target::parse(&text);
    for d in &mut found {
        d.file = Some(file.clone());
    }
    let broken = found.iter().any(|d| d.severity == Severity::Error);
    diags.append(&mut found);
    if broken {
        return (Vec::new(), diags);
    }
    let mut wired = Vec::new();
    let mut report = |span: Span, message: String, help: String| {
        let mut d = Diagnostic::error("L1263", span, message).with_help(help);
        d.file = Some(bakery_file.to_string());
        diags.push(d);
    };
    for d in devices {
        let Some(reg_name) = &d.register else {
            continue;
        };
        let Some(r) = t.register(&reg_name.value) else {
            let mut near: Vec<&str> = t
                .registers
                .iter()
                .map(|r| r.name.value.as_str())
                .filter(|n| n.split('_').next() == reg_name.value.split('_').next())
                .collect();
            near.truncate(6);
            let help = if near.is_empty() {
                format!("the registers are the target file's `register` blocks, in `{file}`")
            } else {
                format!(
                    "its registers with a name like it are {}",
                    near.iter()
                        .map(|n| format!("`{n}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            report(
                reg_name.span,
                format!(
                    "the target file `{file}` has no register `{}`",
                    reg_name.value
                ),
                help,
            );
            continue;
        };
        if r.runtime {
            report(
                reg_name.span,
                format!("`{}` is the runtime's own (`owner: runtime`), so no step uses it", r.name.value),
                "the runtime uses the interrupt controller, the system timer, and the like itself (LN-563): a step that needs what one does asks the runtime".to_string(),
            );
            continue;
        }
        let w = Wired::of(&d.name, r, bakery_file);
        let carried = names::connection_of(&d.name.value).map(|(_, u)| u.to_string());
        let named = w.named().unwrap_or("").to_string();
        if carried.as_deref() != Some(named.as_str()) {
            let what = if w.reads.is_some() {
                "reads"
            } else {
                "writes, and can't be read"
            };
            report(
                d.name.span,
                format!(
                    "`{}` says `{}`, and its register `{}` {what} `{named}`",
                    d.name.value,
                    carried.unwrap_or_default(),
                    r.name.value
                ),
                format!("a device is named for the record its register's read gives (its write takes, if it can't be read), as a shared value is for what it carries: `{}__{named}_device`", d.name.value.split("__").next().unwrap_or("control")),
            );
            continue;
        }
        wired.push(w);
    }
    (wired, diags)
}
