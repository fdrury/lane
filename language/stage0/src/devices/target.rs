//! The target file (LN-560 (a)): one per chip, in the bakery's `key:
//! value` form, named by a bakery `target` block's `chip` key. It says
//! where things are on the chip: its memory regions, its peripherals, and
//! each register's address, width, access, reset value, and the encoding
//! and records that give its fields (5.9 of the design notes). `lane
//! import svd` writes one from the vendor's SVD file (`svd.rs`); it is then
//! checked in and reviewed, as R34 asks of generated sources.
//!
//! ```text
//! chip demo_mcu {
//!     core: "cortex-m4",
//!     widest_access__bits: 32,
//! }
//!
//! region sram {
//!     start: 0x2000_0000,
//!     size__kibibytes: 64,
//!     writable: true,
//! }
//!
//! peripheral timer1 {
//!     base: 0x4000_0000,
//!     description: "General-purpose timer",
//! }
//!
//! register timer1_control {
//!     peripheral: timer1,
//!     address: 0x4000_0000,
//!     width__bits: 32,
//!     access: read_write,
//!     reset: 0x0000_0000,
//!     encoding: timer1_control,
//!     reads: timer1_control,
//!     writes: timer1_control_setting,
//! }
//! ```
//!
//! This module reads one file and checks it on its own (L1260 its form,
//! L1261 its values, L1262 registers that overlap). What needs the program
//! (the encodings and records a register names) is checked where the
//! bakery wires a register to a step (`wire.rs`, L1263).

use crate::bakery::{self, Block, Value, Written};
use crate::diag::Diagnostic;
use crate::span::Span;

/// How a register may be used, from the program's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    ReadWrite,
    ReadOnly,
    WriteOnly,
}

impl Access {
    pub fn word(self) -> &'static str {
        match self {
            Access::ReadWrite => "read_write",
            Access::ReadOnly => "read_only",
            Access::WriteOnly => "write_only",
        }
    }

    pub fn readable(self) -> bool {
        self != Access::WriteOnly
    }

    pub fn writable(self) -> bool {
        self != Access::ReadOnly
    }
}

/// `chip demo_mcu { core: "cortex-m4", widest_access__bits: 32, }`.
#[derive(Debug, Clone)]
pub struct Chip {
    pub name: Written<String>,
    #[allow(dead_code)] // for the bare-metal target (LN-1879)
    pub core: Option<String>,
    /// The widest access the core makes in one instruction, aligned
    /// (section 5.2 of the proposal): a wider register is refused.
    pub widest_access_bits: u32,
}

/// `region sram { start: 0x2000_0000, size__kibibytes: 64, }`: memory
/// for later uses (DMA buffers and calibration data, LN-567, LN-569).
#[derive(Debug, Clone)]
#[allow(dead_code)] // read and checked; placement uses them later (LN-1887)
pub struct Region {
    pub name: Written<String>,
    pub start: u64,
    pub size_kibibytes: u64,
    pub writable: bool,
    pub cached: bool,
    pub dma: bool,
}

/// `peripheral timer1 { base: 0x4000_0000, }`.
#[derive(Debug, Clone)]
pub struct Peripheral {
    pub name: Written<String>,
    pub base: u64,
    #[allow(dead_code)] // the SVD file's words, kept for tools
    pub description: Option<String>,
}

/// One register: where it is, how wide, and the records a read gives and
/// a write takes (LN-562 (a)), encoded at its `encoding` boundary.
#[derive(Debug, Clone)]
pub struct Register {
    pub name: Written<String>,
    pub peripheral: Option<Written<String>>,
    pub address: u64,
    /// 8, 16, 32, or 64: one access of exactly this width (proposal 4.3).
    pub width_bits: u32,
    #[allow(dead_code)] // checked against `reads` and `writes`, which the rest use
    pub access: Access,
    pub reset: u64,
    /// The boundary its encodings are declared at, in a recipe.
    pub encoding: Written<String>,
    /// The record a read gives; none for a write-only register.
    pub reads: Option<Written<String>>,
    /// The record a write takes; none for a read-only register.
    pub writes: Option<Written<String>>,
    /// A read changes the register (clear on read, a FIFO pop): a debugger
    /// or calibration tool never reads it (proposal 4.4).
    #[allow(dead_code)] // no tool reads registers yet (LN-1880)
    pub read_clears: bool,
    /// Write-only, where writing 1 changes one bit and 0 changes nothing
    /// (a GPIO set and reset register): several steps may write it
    /// (LN-563).
    pub set_and_clear: bool,
    /// The runtime's own (the interrupt controller, the system timer):
    /// refused to steps (LN-563).
    pub runtime: bool,
}

impl Register {
    pub fn bytes(&self) -> u32 {
        self.width_bits / 8
    }
}

/// A whole target file, checked.
#[derive(Debug, Clone, Default)]
pub struct TargetFile {
    pub chip: Option<Chip>,
    pub regions: Vec<Region>,
    pub peripherals: Vec<Peripheral>,
    pub registers: Vec<Register>,
}

impl TargetFile {
    pub fn register(&self, name: &str) -> Option<&Register> {
        self.registers.iter().find(|r| r.name.value == name)
    }
}

/// What a key's value must be.
#[derive(Clone, Copy)]
enum Want {
    Text,
    Name,
    Flag,
    Number,
    Bits,
}

struct Key {
    name: &'static str,
    want: Want,
    required: bool,
}

const fn key(name: &'static str, want: Want) -> Key {
    Key {
        name,
        want,
        required: false,
    }
}

const fn required(name: &'static str, want: Want) -> Key {
    Key {
        name,
        want,
        required: true,
    }
}

struct Kind {
    name: &'static str,
    keys: &'static [Key],
}

const KINDS: &[Kind] = &[
    Kind {
        name: "chip",
        keys: &[
            key("core", Want::Text),
            required("widest_access__bits", Want::Number),
        ],
    },
    Kind {
        name: "region",
        keys: &[
            required("start", Want::Bits),
            required("size__kibibytes", Want::Number),
            key("writable", Want::Flag),
            key("cached", Want::Flag),
            key("dma", Want::Flag),
        ],
    },
    Kind {
        name: "peripheral",
        keys: &[required("base", Want::Bits), key("description", Want::Text)],
    },
    Kind {
        name: "register",
        keys: &[
            key("peripheral", Want::Name),
            required("address", Want::Bits),
            required("width__bits", Want::Number),
            required("access", Want::Name),
            required("reset", Want::Bits),
            required("encoding", Want::Name),
            key("reads", Want::Name),
            key("writes", Want::Name),
            key("read_clears", Want::Flag),
            key("set_and_clear", Want::Flag),
            key("owner", Want::Name),
        ],
    },
];

/// The register widths a target file may give.
pub const WIDTHS: [u32; 4] = [8, 16, 32, 64];

struct Checker {
    diags: Vec<Diagnostic>,
    file: TargetFile,
}

/// Read and check a target file. Diagnostics carry no file: the caller
/// names it.
pub fn parse(source: &str) -> (TargetFile, Vec<Diagnostic>) {
    let (blocks, diags) = bakery::read_blocks(source);
    let mut c = Checker {
        diags,
        file: TargetFile::default(),
    };
    for b in blocks {
        c.block(b);
    }
    c.finish();
    (c.file, c.diags)
}

/// A bit pattern as a target file writes it: hex, grouped by fours from
/// the right (R105), with `digits` hex digits at least.
pub fn hex(value: u64, digits: usize) -> String {
    let raw = format!("{value:0digits$X}");
    let mut out = String::new();
    for (k, ch) in raw.chars().enumerate() {
        if k > 0 && (raw.len() - k) % 4 == 0 {
            out.push('_');
        }
        out.push(ch);
    }
    format!("0x{out}")
}

impl Checker {
    fn form(&mut self, span: Span, message: String, help: impl Into<String>) {
        self.diags
            .push(Diagnostic::error("L1260", span, message).with_help(help));
    }

    fn value(&mut self, span: Span, message: String, help: impl Into<String>) {
        self.diags
            .push(Diagnostic::error("L1261", span, message).with_help(help));
    }

    fn block(&mut self, b: Block) {
        let Some(kind) = KINDS.iter().find(|k| k.name == b.kind.value) else {
            self.form(
                b.kind.span,
                format!("`{}` is not a kind of target file block", b.kind.value),
                "a target file holds one `chip` block, and `region`, `peripheral`, and `register` blocks (LN-560)",
            );
            return;
        };
        let name = match &b.name {
            Some(n) if n.value.len() == 1 => Written {
                value: n.value[0].clone(),
                span: n.span,
            },
            Some(n) => {
                self.form(
                    n.span,
                    format!("a `{}` block's name is one word", kind.name),
                    "write a name of letters, digits, and `_`, such as `timer1_control`",
                );
                return;
            }
            None => {
                self.form(
                    b.kind.span,
                    format!("a `{}` block needs a name", kind.name),
                    format!("write `{} timer1 {{`", kind.name),
                );
                return;
            }
        };
        // Each key once, known, and of its kind.
        let mut kept: Vec<&bakery::Pair> = Vec::new();
        for p in &b.pairs {
            let Some(k) = kind.keys.iter().find(|k| k.name == p.key.value) else {
                let all: Vec<String> = kind.keys.iter().map(|k| format!("`{}`", k.name)).collect();
                self.form(
                    p.key.span,
                    format!("a `{}` block has no key `{}`", kind.name, p.key.value),
                    format!("a `{}` block's keys are {}", kind.name, all.join(", ")),
                );
                continue;
            };
            if kept.iter().any(|q| q.key.value == p.key.value) {
                self.form(
                    p.key.span,
                    format!("`{}` is written twice", p.key.value),
                    "write each key once",
                );
                continue;
            }
            let ok = matches!(
                (k.want, &p.value.value),
                (Want::Text, Value::Text(_))
                    | (Want::Name, Value::Name(_))
                    | (Want::Flag, Value::Flag(_))
                    | (Want::Number, Value::Number(_))
                    | (Want::Bits, Value::Bits(_))
            );
            if !ok {
                let want = match k.want {
                    Want::Text => "text, in quotes",
                    Want::Name => "a name, with no quotes",
                    Want::Flag => "`true` or `false`",
                    Want::Number => "a whole number",
                    Want::Bits => "a bit pattern in hex, `0x4000_0000`",
                };
                self.form(
                    p.value.span,
                    format!(
                        "`{}` takes {want}, not {}",
                        p.key.value,
                        p.value.value.kind()
                    ),
                    "addresses, bases, and reset values are bit patterns, written in hex; widths and sizes are whole numbers (LN-560)",
                );
                continue;
            }
            kept.push(p);
        }
        let mut missing = false;
        for k in kind.keys.iter().filter(|k| k.required) {
            if !kept.iter().any(|p| p.key.value == k.name) {
                missing = true;
                self.form(
                    b.kind.span,
                    format!("the `{} {}` block needs `{}`", kind.name, name.value, k.name),
                    "a target file states every register's address, width, access, reset value, and encoding: nothing has a default (LN-560)",
                );
            }
        }
        if missing {
            return;
        }
        let get = |key: &str| kept.iter().find(|p| p.key.value == key).map(|p| &p.value);
        let text = |key: &str| {
            get(key).and_then(|v| match &v.value {
                Value::Text(s) | Value::Name(s) => Some(Written {
                    value: s.clone(),
                    span: v.span,
                }),
                _ => None,
            })
        };
        let number = |key: &str| {
            get(key).and_then(|v| match v.value {
                Value::Number(n) | Value::Bits(n) => Some((n, v.span)),
                _ => None,
            })
        };
        let flag = |key: &str| get(key).is_some_and(|v| matches!(v.value, Value::Flag(true)));
        match kind.name {
            "chip" => {
                if let Some(first) = &self.file.chip {
                    let line = first.name.span.line;
                    self.form(
                        b.kind.span,
                        "a target file describes one chip".to_string(),
                        format!("the `chip` block is first written on line {line}: keep one"),
                    );
                    return;
                }
                let (widest, span) = number("widest_access__bits").expect("required");
                let widest = u32::try_from(widest).unwrap_or(0);
                if !WIDTHS.contains(&widest) {
                    self.value(
                        span,
                        format!("`widest_access__bits` is {widest}, and a core accesses 8, 16, 32, or 64 bits at once"),
                        "write the widest access the core makes in one aligned instruction: 32 on a Cortex-M (section 5.2 of the proposal)",
                    );
                    return;
                }
                self.file.chip = Some(Chip {
                    name,
                    core: text("core").map(|t| t.value),
                    widest_access_bits: widest,
                });
            }
            "region" => {
                let (start, _) = number("start").expect("required");
                let (size, span) = number("size__kibibytes").expect("required");
                if size == 0 {
                    self.value(
                        span,
                        "a region's size is at least 1 kibibyte".to_string(),
                        "write its size in kibibytes, `size__kibibytes: 64,`",
                    );
                    return;
                }
                self.file.regions.push(Region {
                    name,
                    start,
                    size_kibibytes: size,
                    writable: flag("writable"),
                    cached: flag("cached"),
                    dma: flag("dma"),
                });
            }
            "peripheral" => {
                let (base, _) = number("base").expect("required");
                self.file.peripherals.push(Peripheral {
                    name,
                    base,
                    description: text("description").map(|t| t.value),
                });
            }
            "register" => self.register(name, &text, &number, &flag),
            _ => unreachable!("every kind is read"),
        }
    }

    fn register(
        &mut self,
        name: Written<String>,
        text: &dyn Fn(&str) -> Option<Written<String>>,
        number: &dyn Fn(&str) -> Option<(u64, Span)>,
        flag: &dyn Fn(&str) -> bool,
    ) {
        let (address, address_span) = number("address").expect("required");
        let (width, width_span) = number("width__bits").expect("required");
        let (reset, reset_span) = number("reset").expect("required");
        let access_word = text("access").expect("required");
        let access = match access_word.value.as_str() {
            "read_write" => Access::ReadWrite,
            "read_only" => Access::ReadOnly,
            "write_only" => Access::WriteOnly,
            other => {
                self.value(
                    access_word.span,
                    format!("`{other}` is no register access"),
                    "a register's access is `read_write`, `read_only`, or `write_only`",
                );
                return;
            }
        };
        let width = u32::try_from(width).unwrap_or(0);
        if !WIDTHS.contains(&width) {
            self.value(
                width_span,
                format!("`width__bits` is {width}, and a register is 8, 16, 32, or 64 bits wide"),
                "a register is read and written in one access of its width (proposal 4.3)",
            );
            return;
        }
        let mut ok = true;
        if address % u64::from(width / 8) != 0 {
            ok = false;
            self.value(
                address_span,
                format!(
                    "`{}` is at {}, which is not a multiple of {} bytes",
                    name.value,
                    hex(address, 8),
                    width / 8
                ),
                "a register of N bits sits at a multiple of N / 8 bytes, so the core reads it in one aligned access (section 5.2 of the proposal)",
            );
        }
        if width < 64 && reset >> width != 0 {
            ok = false;
            self.value(
                reset_span,
                format!(
                    "the reset value {} is wider than the register's {width} bits",
                    hex(reset, 1)
                ),
                "write the register's value after reset, as the datasheet gives it",
            );
        }
        let reads = text("reads");
        let writes = text("writes");
        let set_and_clear = flag("set_and_clear");
        match (access, &reads, &writes) {
            (Access::ReadWrite, Some(_), Some(_))
            | (Access::ReadOnly, Some(_), None)
            | (Access::WriteOnly, None, Some(_)) => {}
            (Access::WriteOnly, Some(r), _) => {
                ok = false;
                self.value(
                    r.span,
                    format!("`{}` is write_only, so a read gives nothing", name.value),
                    "a write-only register names only the record a write takes, `writes:` (LN-562)",
                );
            }
            (Access::ReadOnly, _, Some(w)) => {
                ok = false;
                self.value(
                    w.span,
                    format!("`{}` is read_only, so nothing is written", name.value),
                    "a read-only register names only the record a read gives, `reads:` (LN-562)",
                );
            }
            _ => {
                ok = false;
                let need = match (
                    access.readable() && reads.is_none(),
                    access.writable() && writes.is_none(),
                ) {
                    (true, true) => "`reads:` and `writes:`",
                    (true, false) => "`reads:`",
                    _ => "`writes:`",
                };
                self.value(
                    access_word.span,
                    format!("`{}` is {}, and names no {need}", name.value, access.word()),
                    "a register names the record a read gives and the record a write takes, the same record when every field reads and writes alike (LN-562)",
                );
            }
        }
        if set_and_clear && access != Access::WriteOnly {
            ok = false;
            self.value(
                access_word.span,
                format!("`{}` is set_and_clear, so it is write_only", name.value),
                "a set-and-clear register (writing 1 changes one bit, 0 changes nothing) is written, never read: no write depends on a read, which is why several steps may write it (LN-563)",
            );
        }
        let runtime = match text("owner") {
            None => false,
            Some(o) if o.value == "runtime" => true,
            Some(o) => {
                self.value(
                    o.span,
                    format!("`owner: {}` names no owner", o.value),
                    "the one owner a target file names is the runtime, `owner: runtime,`: registers the runtime itself uses, which steps may not (LN-563)",
                );
                return;
            }
        };
        if !ok {
            return;
        }
        self.file.registers.push(Register {
            name,
            peripheral: text("peripheral"),
            address,
            width_bits: width,
            access,
            reset,
            encoding: text("encoding").expect("required"),
            reads,
            writes,
            read_clears: flag("read_clears"),
            set_and_clear,
            runtime,
        });
    }

    /// What one block alone can't show: a chip, names used once, each
    /// register's peripheral and width against the chip, and no two
    /// registers on one byte.
    fn finish(&mut self) {
        let widest = match &self.file.chip {
            Some(c) => c.widest_access_bits,
            None => {
                self.form(
                    Span::default(),
                    "a target file has no `chip` block".to_string(),
                    "start it with the chip, `chip demo_mcu {`, its `core` and `widest_access__bits` (LN-560)",
                );
                64
            }
        };
        let mut names: Vec<(String, Span)> = Vec::new();
        let all = self
            .file
            .regions
            .iter()
            .map(|r| &r.name)
            .chain(self.file.peripherals.iter().map(|p| &p.name))
            .chain(self.file.registers.iter().map(|r| &r.name))
            .cloned()
            .collect::<Vec<_>>();
        for n in all {
            if let Some((_, first)) = names.iter().find(|(m, _)| *m == n.value) {
                let line = first.line;
                self.diags.push(
                    Diagnostic::error("L1262", n.span, format!("`{}` is named twice", n.value))
                        .with_help(format!("it is first named on line {line}: each region, peripheral, and register has a name of its own")),
                );
            } else {
                names.push((n.value.clone(), n.span));
            }
        }
        let registers = self.file.registers.clone();
        for (k, r) in registers.iter().enumerate() {
            if r.width_bits > widest {
                self.value(
                    r.name.span,
                    format!(
                        "`{}` is {} bits wide, and the core accesses at most {widest} bits at once",
                        r.name.value, r.width_bits
                    ),
                    "a register wider than one access would be read in two, and could tear: describe it as two registers, which the program reads high, low, high (section 5.2 of the proposal, LN-565)",
                );
            }
            if let Some(p) = &r.peripheral {
                match self.file.peripherals.iter().find(|q| q.name.value == p.value) {
                    None => self.value(
                        p.span,
                        format!("`{}` is no peripheral of the target file", p.value),
                        "declare it, `peripheral timer1 {` with its `base`, or leave out `peripheral:`",
                    ),
                    Some(q) if r.address < q.base => self.value(
                        r.name.span,
                        format!(
                            "`{}` is at {}, below its peripheral's base {}",
                            r.name.value,
                            hex(r.address, 8),
                            hex(q.base, 8)
                        ),
                        "a register's address is its peripheral's base plus its offset",
                    ),
                    _ => {}
                }
            }
            let end = r.address + u64::from(r.bytes());
            for q in &registers[..k] {
                let q_end = q.address + u64::from(q.bytes());
                if r.address < q_end && q.address < end {
                    self.diags.push(
                        Diagnostic::error(
                            "L1262",
                            r.name.span,
                            format!(
                                "`{}` ({} to {}) overlaps `{}`",
                                r.name.value,
                                hex(r.address, 8),
                                hex(end - 1, 8),
                                q.name.value
                            ),
                        )
                        .with_help(format!(
                            "`{}` is at {}, {} bits wide: two registers never share a byte, so each access reaches one register",
                            q.name.value,
                            hex(q.address, 8),
                            q.width_bits
                        )),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "chip demo_mcu {
    core: \"cortex-m4\",
    widest_access__bits: 32,
}

region sram {
    start: 0x2000_0000,
    size__kibibytes: 64,
    writable: true,
}

peripheral timer1 {
    base: 0x4000_0000,
    description: \"General-purpose timer\",
}

register timer1_control {
    peripheral: timer1,
    address: 0x4000_0000,
    width__bits: 32,
    access: read_write,
    reset: 0x0000_0000,
    encoding: timer1_control,
    reads: timer1_control,
    writes: timer1_control_setting,
}

register timer1_count {
    peripheral: timer1,
    address: 0x4000_0004,
    width__bits: 16,
    access: read_only,
    reset: 0x0000,
    encoding: timer1_count,
    reads: timer1_count,
    read_clears: true,
}
";

    fn codes(src: &str) -> Vec<(&'static str, String)> {
        parse(src)
            .1
            .into_iter()
            .map(|d| (d.code, d.message))
            .collect()
    }

    #[test]
    fn a_target_file_reads() {
        let (t, diags) = parse(GOOD);
        assert!(diags.is_empty(), "{diags:#?}");
        let chip = t.chip.as_ref().unwrap();
        assert_eq!(chip.name.value, "demo_mcu");
        assert_eq!(chip.widest_access_bits, 32);
        assert_eq!(t.regions.len(), 1);
        assert_eq!(t.peripherals[0].base, 0x4000_0000);
        let r = t.register("timer1_control").unwrap();
        assert_eq!(r.address, 0x4000_0000);
        assert_eq!(r.width_bits, 32);
        assert_eq!(r.access, Access::ReadWrite);
        assert_eq!(r.writes.as_ref().unwrap().value, "timer1_control_setting");
        let c = t.register("timer1_count").unwrap();
        assert!(c.read_clears);
        assert_eq!(c.access, Access::ReadOnly);
        assert!(c.writes.is_none());
    }

    #[test]
    fn hex_groups_by_fours() {
        assert_eq!(hex(0x4000_0000, 8), "0x4000_0000");
        assert_eq!(hex(0x1F, 2), "0x1F");
        assert_eq!(hex(0, 4), "0x0000");
        assert_eq!(hex(0x12345, 1), "0x1_2345");
    }

    #[test]
    fn form_errors() {
        // An unknown kind, an unknown key, a missing key, a key twice, a
        // value of the wrong kind.
        let src = "chip c {\n    widest_access__bits: 32,\n}\n\nmemory m {\n    start: 0x0,\n}\n\nregister r {\n    address: 0x4000_0000,\n    width__bits: 32,\n    access: read_only,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n    colour: \"red\",\n}\n\nregister s {\n    address: 0x4000_0004,\n    width__bits: 32,\n    access: read_only,\n    encoding: e,\n    reads: e,\n}\n\nregister t {\n    address: 1_073_741_832,\n    address: 0x4000_0008,\n    width__bits: 32,\n    access: read_only,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n}\n";
        let found = codes(src);
        let msgs: Vec<&str> = found.iter().map(|(_, m)| m.as_str()).collect();
        assert!(found.iter().all(|(c, _)| *c == "L1260"), "{found:#?}");
        assert!(
            msgs.iter().any(|m| m.contains("`memory` is not a kind")),
            "{msgs:#?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("no key `colour`")),
            "{msgs:#?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("`register s` block needs `reset`")),
            "{msgs:#?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("takes a bit pattern")),
            "{msgs:#?}"
        );
        // No chip at all.
        let found = codes("peripheral p {\n    base: 0x0,\n}\n");
        assert_eq!(found[0].0, "L1260");
        assert!(found[0].1.contains("no `chip`"), "{found:#?}");
        // The grammar's own errors are the bakery's (L0883).
        let found = codes("chip c {\n    widest_access__bits 32,\n}\n");
        assert!(found.iter().any(|(c, _)| *c == "L0883"), "{found:#?}");
    }

    #[test]
    fn value_errors() {
        let reg = |body: &str| {
            format!("chip c {{\n    widest_access__bits: 32,\n}}\n\nregister r {{\n{body}}}\n")
        };
        let cases = [
            (
                "    address: 0x4000_0002,\n    width__bits: 32,\n    access: read_write,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n    writes: e,\n",
                "not a multiple of 4 bytes",
            ),
            (
                "    address: 0x4000_0000,\n    width__bits: 12,\n    access: read_write,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n    writes: e,\n",
                "8, 16, 32, or 64 bits wide",
            ),
            (
                "    address: 0x4000_0000,\n    width__bits: 64,\n    access: read_write,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n    writes: e,\n",
                "at most 32 bits at once",
            ),
            (
                "    address: 0x4000_0000,\n    width__bits: 8,\n    access: read_write,\n    reset: 0x100,\n    encoding: e,\n    reads: e,\n    writes: e,\n",
                "wider than the register's 8 bits",
            ),
            (
                "    address: 0x4000_0000,\n    width__bits: 32,\n    access: read_only,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n    writes: e,\n",
                "read_only, so nothing is written",
            ),
            (
                "    address: 0x4000_0000,\n    width__bits: 32,\n    access: read_write,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n",
                "names no `writes:`",
            ),
            (
                "    address: 0x4000_0000,\n    width__bits: 32,\n    access: sometimes,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n",
                "no register access",
            ),
            (
                "    address: 0x4000_0000,\n    width__bits: 32,\n    access: read_write,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n    writes: e,\n    set_and_clear: true,\n",
                "set_and_clear, so it is write_only",
            ),
            (
                "    peripheral: gpio,\n    address: 0x4000_0000,\n    width__bits: 32,\n    access: read_only,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n",
                "no peripheral",
            ),
            (
                "    address: 0x4000_0000,\n    width__bits: 32,\n    access: read_only,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n    owner: me,\n",
                "names no owner",
            ),
        ];
        for (body, want) in cases {
            let found = codes(&reg(body));
            assert!(
                found.iter().any(|(c, m)| *c == "L1261" && m.contains(want)),
                "{want}: {found:#?}"
            );
        }
    }

    #[test]
    fn registers_never_overlap() {
        let src = "chip c {\n    widest_access__bits: 32,\n}\n\nregister a {\n    address: 0x4000_0000,\n    width__bits: 32,\n    access: read_only,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n}\n\nregister b {\n    address: 0x4000_0002,\n    width__bits: 16,\n    access: read_only,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n}\n\nregister a {\n    address: 0x4000_0010,\n    width__bits: 8,\n    access: read_only,\n    reset: 0x0,\n    encoding: e,\n    reads: e,\n}\n";
        let found = codes(src);
        assert!(
            found.iter().any(|(c, m)| *c == "L1262"
                && m.contains("`b` (0x4000_0002 to 0x4000_0003) overlaps `a`")),
            "{found:#?}"
        );
        assert!(
            found
                .iter()
                .any(|(c, m)| *c == "L1262" && m.contains("`a` is named twice")),
            "{found:#?}"
        );
    }
}
