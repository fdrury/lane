//! Where a Cortex-M program goes: flash for the vector table, code and
//! read-only data; RAM for `.data`, `.bss` and the stack.
//!
//! `--target cortex-m4` uses the default map below. `--target <block>`
//! names a bakery `target` block whose `chip` is a target file (LN-560,
//! LN-1871); its chip's `core` must be one this back end builds for
//! (L1302), and its `region` blocks give the memory (LN-1887): the first
//! region that isn't `writable` is flash, the first that is, RAM. A chip
//! that gives neither keeps the default for it.
//!
//! The default is the common shape of a Cortex-M4 part: flash at
//! `0x0000_0000` (where the core reads its vector table after reset, and
//! where STM32, nRF52, Kinetis and SAM4 parts map or alias their flash),
//! 1 MiB of it, and SRAM at `0x2000_0000` (the start of the Cortex-M
//! SRAM region), 128 KiB of it. Compared: cortex-m-rt takes `memory.x`
//! from the board crate and refuses to link without one; GNU Arm
//! Embedded's examples ship a linker script per part; Ada's GNAT runtimes
//! are built per board. Lane takes the chip's target file, reviewed
//! once, and a default so a program builds and runs in an emulator with
//! no chip named.

use std::path::{Path, PathBuf};

use crate::diag::Diagnostic;
use crate::span::Span;

/// Words in the vector table: the stack pointer, reset, the thirteen
/// system exceptions and reserved words, SysTick, and sixteen interrupts.
pub const VECTORS: u32 = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The target's name, for messages.
    pub name: String,
    pub flash_name: String,
    pub flash_base: u32,
    pub flash_bytes: u32,
    pub ram_name: String,
    pub ram_base: u32,
    pub ram_bytes: u32,
}

impl Layout {
    pub fn default_map() -> Layout {
        Layout {
            name: super::TARGET.to_string(),
            flash_name: "flash".to_string(),
            flash_base: 0x0000_0000,
            flash_bytes: 1024 * 1024,
            ram_name: "sram".to_string(),
            ram_base: 0x2000_0000,
            ram_bytes: 128 * 1024,
        }
    }
}

/// The bakery `target` block named `name`, from the bakery above `file`,
/// and the project's root folder.
pub fn bakery_block(file: &Path, name: &str) -> Option<crate::bakery::TargetBlock> {
    bakery_block_at(file, name).map(|(b, _)| b)
}

fn bakery_block_at(file: &Path, name: &str) -> Option<(crate::bakery::TargetBlock, PathBuf)> {
    let start = file.parent().map(|p| {
        if p.as_os_str().is_empty() {
            Path::new(".")
        } else {
            p
        }
    })?;
    let mut at = std::fs::canonicalize(start).ok()?;
    loop {
        let path = at.join(crate::project::BAKERY);
        if path.is_file() {
            let text = std::fs::read_to_string(&path).ok()?;
            let (b, _) = crate::bakery::parse(&text);
            let lower = name.to_ascii_lowercase();
            return b
                .targets
                .into_iter()
                .find(|t| t.name.value == lower)
                .map(|t| (t, at));
        }
        at = at.parent()?.to_path_buf();
    }
}

/// The layout `--target <name>` gives.
pub fn of_target(file: &Path, name: &str) -> Result<Layout, Diagnostic> {
    if name.eq_ignore_ascii_case(super::TARGET) {
        return Ok(Layout::default_map());
    }
    let Some((block, root)) = bakery_block_at(file, name) else {
        return Err(Diagnostic::error(
            "L1302",
            Span::default(),
            format!("no bakery target `{name}` to build for"),
        ));
    };
    let Some(chip) = &block.chip else {
        return Err(Diagnostic::error(
            "L1302",
            block.name.span,
            format!("the target `{name}` names no chip, so it names no Cortex-M core"),
        ));
    };
    let path = root.join(&chip.value);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        Diagnostic::error(
            "L1302",
            chip.span,
            format!("cannot read the chip's target file `{}`: {e}", chip.value),
        )
    })?;
    let (tf, diags) = crate::devices::target::parse(&text);
    if let Some(d) = diags
        .into_iter()
        .find(|d| d.severity == crate::diag::Severity::Error)
    {
        return Err(d);
    }
    from_target_file(name, &tf, chip.span)
}

/// The layout a chip's target file gives (LN-1887).
pub fn from_target_file(
    name: &str,
    tf: &crate::devices::target::TargetFile,
    at: Span,
) -> Result<Layout, Diagnostic> {
    let core = tf.chip.as_ref().and_then(|c| c.core.clone());
    match core.as_deref() {
        Some(c) if super::CORES.contains(&c.to_ascii_lowercase().as_str()) => {}
        other => {
            return Err(Diagnostic::error(
                "L1302",
                at,
                format!(
                    "the chip's core is {}, and Lane builds Thumb-2 for {} only",
                    other.map_or("not named".to_string(), |c| format!("`{c}`")),
                    super::CORES.join(" and ")
                ),
            )
            .with_help("name the core in the target file's `chip` block, `core: \"cortex-m4\",`; other cores are not built yet (LN-2002)"))
        }
    }
    let mut l = Layout::default_map();
    l.name = name.to_string();
    let fits = |start: u64, kib: u64| start + kib * 1024 <= 1 << 32;
    if let Some(r) = tf.regions.iter().find(|r| !r.writable) {
        if !fits(r.start, r.size_kibibytes) {
            return Err(Diagnostic::error(
                "L1302",
                r.name.span,
                "a region past the 32-bit address space",
            ));
        }
        l.flash_name = r.name.value.clone();
        l.flash_base = r.start as u32;
        l.flash_bytes = (r.size_kibibytes * 1024).min(u32::MAX as u64) as u32;
    }
    if let Some(r) = tf.regions.iter().find(|r| r.writable) {
        if !fits(r.start, r.size_kibibytes) {
            return Err(Diagnostic::error(
                "L1302",
                r.name.span,
                "a region past the 32-bit address space",
            ));
        }
        l.ram_name = r.name.value.clone();
        l.ram_base = r.start as u32;
        l.ram_bytes = (r.size_kibibytes * 1024).min(u32::MAX as u64) as u32;
    }
    Ok(l)
}
